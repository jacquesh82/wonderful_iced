//! The glass of [`crate::glass`] on the graphics card (feature `wgpu`).
//!
//! iced gives no way to read the window while it draws it: what is behind the
//! pane is still captured by the processor. The blur and the refraction, the
//! larger share of the work, are done here.

use std::sync::{Arc, Weak};

use iced::{Color, Point, Rectangle};
use iced_wgpu::graphics::Viewport;
use iced_wgpu::graphics::color::GAMMA_CORRECTION;
use iced_wgpu::primitive;
use iced_wgpu::wgpu;

use crate::capture::Shot;
use crate::glass::{Glow, Optics, SHADOW};
use crate::pixels::Pixels;

/// Format of the captures and of what is computed from them.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Size of `Params`, the larger of both uniforms of the shader.
const PARAMS: usize = 96;

/// What ties a pane to its textures, for as long as it lives.
pub(crate) type Key = Arc<()>;

/// A pane to draw over the area of its capture.
#[derive(Debug)]
pub(crate) struct Pane {
    pub key: Key,
    pub shot: Arc<Shot>,
    pub bounds: Rectangle,
    pub optics: Optics,
    pub tint: Color,
    pub glow: Option<Glow>,
}

/// What the graphics card keeps for a pane.
struct Kept {
    key: Weak<()>,
    shot: Arc<Shot>,
    blur: f32,
    source: wgpu::Texture,
    params: wgpu::Buffer,
    group: wgpu::BindGroup,
}

pub(crate) struct Pipeline {
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    reduce: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    glass: wgpu::RenderPipeline,
    linear: bool,
    panes: Vec<Kept>,
}

fn bytes<const N: usize>(values: [f32; N]) -> Vec<u8> {
    values.into_iter().flat_map(f32::to_ne_bytes).collect()
}

fn view(texture: &wgpu::Texture) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

impl Pipeline {
    fn texture(
        device: &wgpu::Device,
        (width, height): (u32, u32),
        usage: wgpu::TextureUsages,
    ) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("wonderful_iced glass"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: usage | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
    }

    fn uniform(device: &wgpu::Device, queue: &wgpu::Queue, contents: &[u8]) -> wgpu::Buffer {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("wonderful_iced glass"),
            size: PARAMS as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, contents);
        buffer
    }

    fn group(
        &self,
        device: &wgpu::Device,
        source: &wgpu::Texture,
        uniform: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("wonderful_iced glass"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view(source)),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
            ],
        })
    }

    /// `source` blurred by `sigma` of its pixels; like [`Pixels::blurred`], a
    /// wide blur is computed on a smaller image.
    fn blurred(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        source: &wgpu::Texture,
        sigma: f32,
    ) -> wgpu::Texture {
        let factor = match sigma {
            s if s >= 8.0 => 4,
            s if s >= 4.0 => 2,
            _ => 1,
        };
        let full = (source.width(), source.height());
        let size = (full.0.div_ceil(factor), full.1.div_ceil(factor));
        let (x, y) = (1.0 / size.0 as f32, 1.0 / size.1 as f32);
        let sigma = sigma / factor as f32;
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("wonderful_iced blur"),
        });
        let mut pass = |from: &wgpu::Texture, pipeline, step: (f32, f32), amount: f32| {
            let to = Self::texture(device, size, wgpu::TextureUsages::RENDER_ATTACHMENT);
            let uniform = Self::uniform(device, queue, &bytes([step.0, step.1, amount, 0.0]));
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("wonderful_iced blur"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view(&to),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &self.group(device, from, &uniform), &[]);
            pass.draw(0..3, 0..1);
            drop(pass);
            to
        };
        let small = (factor > 1).then(|| {
            let step = (1.0 / full.0 as f32, 1.0 / full.1 as f32);
            pass(source, &self.reduce, step, factor as f32)
        });
        let rows = pass(
            small.as_ref().unwrap_or(source),
            &self.blur,
            (x, 0.0),
            sigma,
        );
        let both = pass(&rows, &self.blur, (0.0, y), sigma);
        queue.submit([encoder.finish()]);
        both
    }

    /// Sends the capture to the graphics card, in `old` if it has the room.
    fn upload(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pixels: &Pixels,
        old: Option<wgpu::Texture>,
    ) -> wgpu::Texture {
        let size = pixels.size();
        let texture = old
            .filter(|old| (old.width(), old.height()) == size)
            .unwrap_or_else(|| Self::texture(device, size, wgpu::TextureUsages::COPY_DST));
        queue.write_texture(
            texture.as_image_copy(),
            pixels.bytes(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * size.0),
                rows_per_image: None,
            },
            texture.size(),
        );
        texture
    }
}

impl primitive::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("wonderful_iced glass"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "const SHADOW: f32 = {SHADOW:?};\n{}",
                    include_str!("gpu.wgsl")
                )
                .into(),
            ),
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("wonderful_iced glass"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
                entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("wonderful_iced glass"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        // The blend iced uses for its own images.
        let over = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::OVER,
        };
        let pipeline = |name, format, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(name),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("cover"),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(name),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            })
        };
        Self {
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("wonderful_iced glass"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            reduce: pipeline("reduce", FORMAT, None),
            blur: pipeline("blur", FORMAT, None),
            glass: pipeline("glass", format, Some(over)),
            linear: GAMMA_CORRECTION && format.is_srgb(),
            layout,
            panes: Vec::new(),
        }
    }

    fn trim(&mut self) {
        self.panes.retain(|pane| pane.key.strong_count() > 0);
    }
}

impl primitive::Primitive for Pane {
    type Pipeline = Pipeline;

    fn prepare(
        &self,
        pipeline: &mut Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _bounds: &Rectangle,
        _viewport: &Viewport,
    ) {
        let Self {
            shot,
            optics,
            tint,
            bounds,
            glow,
            ..
        } = self;
        let (half, radius, bezel) = optics.shape(*bounds);
        let center = bounds.center() - shot.area.position();
        let glow = glow.unwrap_or(Glow {
            at: Point::ORIGIN,
            strength: 0.0,
            radius: 1.0,
        });
        let params = bytes([
            shot.area.width,
            shot.area.height,
            center.x,
            center.y,
            half.width,
            half.height,
            radius,
            bezel,
            optics.refraction,
            optics.dispersion,
            shot.scale,
            if pipeline.linear { 1.0 } else { 0.0 },
            tint.r,
            tint.g,
            tint.b,
            tint.a,
            glow.at.x,
            glow.at.y,
            glow.strength,
            glow.radius,
            optics.highlight,
            0.0,
            0.0,
            0.0,
        ]);

        let at = pipeline
            .panes
            .iter()
            .position(|kept| std::ptr::eq(kept.key.as_ptr(), Arc::as_ptr(&self.key)));
        if let Some(at) = at {
            let kept = &pipeline.panes[at];
            if Arc::ptr_eq(&kept.shot, shot) && kept.blur == optics.blur {
                queue.write_buffer(&kept.params, 0, &params);
                return;
            }
        }

        let old = at.map(|at| pipeline.panes.swap_remove(at));
        let source = match old {
            Some(old) if Arc::ptr_eq(&old.shot, shot) => old.source,
            old => {
                // A pane wider than what the graphics card takes: fewer pixels.
                let most = device.limits().max_texture_dimension_2d;
                let (width, height) = shot.pixels.size();
                let factor = width.max(height).div_ceil(most);
                let old = old.map(|old| old.source);
                if factor > 1 {
                    let fewer = shot.pixels.reduced(factor as usize);
                    Pipeline::upload(device, queue, &fewer, old)
                } else {
                    Pipeline::upload(device, queue, &shot.pixels, old)
                }
            }
        };
        let sigma = optics.blur * source.width() as f32 / shot.area.width;
        let blurred =
            (optics.blur >= 0.05).then(|| pipeline.blurred(device, queue, &source, sigma));
        let uniform = Pipeline::uniform(device, queue, &params);
        let group = pipeline.group(device, blurred.as_ref().unwrap_or(&source), &uniform);
        pipeline.panes.push(Kept {
            key: Arc::downgrade(&self.key),
            shot: Arc::clone(shot),
            blur: optics.blur,
            source,
            params: uniform,
            group,
        });
    }

    fn draw(&self, pipeline: &Pipeline, pass: &mut wgpu::RenderPass<'_>) -> bool {
        let kept = pipeline
            .panes
            .iter()
            .find(|kept| std::ptr::eq(kept.key.as_ptr(), Arc::as_ptr(&self.key)));
        if let Some(kept) = kept {
            pass.set_pipeline(&pipeline.glass);
            pass.set_bind_group(0, &kept.group, &[]);
            pass.draw(0..3, 0..1);
        }
        true
    }
}
