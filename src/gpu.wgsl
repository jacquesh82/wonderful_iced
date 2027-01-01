// The glass of `glass.rs`, computed by the graphics card. Colors are those of
// the capture: premultiplied, and not linear, as on the processor.

struct Params {
    // Size of the area, then center of the pane in it, in logical pixels.
    area: vec4<f32>,
    // Half of the size of the pane, radius of its corners, bezel.
    pane: vec4<f32>,
    // Refraction, dispersion, pixels per logical pixel, 1 for a linear target.
    light: vec4<f32>,
    tint: vec4<f32>,
    // Light under the pointer: its place from the center of the pane, its
    // strength, its radius.
    glow: vec4<f32>,
    // Brightness of the edge, then nothing.
    highlight: vec4<f32>,
}

struct Pass {
    // From one pixel of the source to the next, along the blur.
    step: vec2<f32>,
    // Deviation in pixels; or, to reduce, the number of pixels made into one.
    amount: f32,
    unused: f32,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var smooth_sampler: sampler;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(2) var<uniform> pass_: Pass;

struct Corner {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

// One triangle that covers the whole viewport.
@vertex
fn cover(@builtin(vertex_index) n: u32) -> Corner {
    let uv = vec2<f32>(f32((n << 1u) & 2u), f32(n & 2u));
    return Corner(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}

fn read(uv: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(source, smooth_sampler, uv, 0.0);
}

// Averages squares of `amount` pixels, an even number: each reading between
// four pixels is their average.
@fragment
fn reduce(in: Corner) -> @location(0) vec4<f32> {
    let half_count = i32(pass_.amount) / 2;
    var sum = vec4<f32>(0.0);
    for (var y = 0; y < half_count; y++) {
        for (var x = 0; x < half_count; x++) {
            let at = vec2<f32>(f32(x), f32(y)) * 2.0 + 1.0 - f32(half_count);
            sum += read(in.uv + at * pass_.step);
        }
    }
    return sum / f32(half_count * half_count);
}

// Gaussian blur along one axis; each reading between two pixels weighs both.
@fragment
fn blur(in: Corner) -> @location(0) vec4<f32> {
    let sigma = max(pass_.amount, 0.01);
    let reach = i32(ceil(3.0 * sigma));
    var sum = read(in.uv);
    var weight = 1.0;
    for (var n = 1; n <= reach; n += 2) {
        let near = f32(n);
        let a = exp(-0.5 * near * near / (sigma * sigma));
        let b = exp(-0.5 * (near + 1.0) * (near + 1.0) / (sigma * sigma));
        let both = a + b;
        if both < 0.0001 {
            break;
        }
        let at = (near + b / both) * pass_.step;
        sum += (read(in.uv + at) + read(in.uv - at)) * both;
        weight += 2.0 * both;
    }
    return sum / weight;
}

// Direction of the nearest edge of the pane, and distance to it, negative
// inside.
fn edge(p: vec2<f32>) -> vec3<f32> {
    let radius = params.pane.z;
    let q = abs(p) - params.pane.xy + radius;
    let side = select(vec2<f32>(-1.0), vec2<f32>(1.0), p >= vec2<f32>(0.0));
    if q.x > 0.0 && q.y > 0.0 {
        let far = length(q);
        return vec3<f32>(q / far * side, far - radius);
    }
    if q.x > q.y {
        return vec3<f32>(side.x, 0.0, q.x - radius);
    }
    return vec3<f32>(0.0, side.y, q.y - radius);
}

fn look(p: vec2<f32>) -> vec4<f32> {
    return read((p + params.area.zw) / params.area.xy);
}

fn finish(color: vec3<f32>, alpha: f32) -> vec4<f32> {
    if params.light.w > 0.5 {
        let low = color / 12.92;
        let high = pow((color + 0.055) / 1.055, vec3<f32>(2.4));
        return vec4<f32>(select(high, low, color <= vec3<f32>(0.04045)), alpha);
    }
    return vec4<f32>(color, alpha);
}

// Keep in step with `refract` in `glass.rs`, where each part is explained.
@fragment
fn glass(in: Corner) -> @location(0) vec4<f32> {
    let refraction = params.light.x;
    let dispersion = params.light.y;
    let bezel = params.pane.w;
    let tint = params.tint;

    let p = in.uv * params.area.xy - params.area.zw;
    let nearest = edge(p);
    let normal = nearest.xy;
    let depth = nearest.z;
    let below = edge(p - vec2<f32>(0.0, 5.0)).z;
    let dim = 1.0 - clamp(below / (SHADOW - 6.0), 0.0, 1.0);
    let shade = 0.28 * dim * dim * dim;
    let cover = clamp(0.5 - depth * params.light.z, 0.0, 1.0);
    if cover <= 0.0 {
        return vec4<f32>(0.0, 0.0, 0.0, shade);
    }

    var t = 0.0;
    if bezel > 0.0 {
        t = clamp(1.0 + depth / bezel, 0.0, 1.0);
    }
    let shift = refraction * (1.0 - sqrt(1.0 - t * t));
    var light = look(p - normal * shift);
    if shift > 0.5 && dispersion > 0.0 {
        light.r = look(p - normal * (shift * (1.0 - dispersion))).r;
        light.b = look(p - normal * (shift * (1.0 + dispersion))).b;
    }

    let gray = dot(light.rgb, vec3<f32>(0.3, 0.59, 0.11));
    let facing = dot(normal, vec2<f32>(-0.5, -0.866));
    let line = clamp(1.0 - abs(depth + 0.8), 0.0, 1.0);
    let bright = line * (0.12 + 0.7 * facing * facing) + 0.06 * t * t * t;
    let shine = min(bright * params.highlight.x, 1.0);
    let vivid = clamp(gray + (light.rgb - gray) * 1.15, vec3<f32>(0.0), vec3<f32>(1.0));
    let tinted = mix(vivid, tint.rgb, tint.a);
    let lit = tinted + (1.0 - tinted) * shine;

    let solid = cover * (light.a + (1.0 - light.a) * max(tint.a, shine));
    let alpha = solid + (1.0 - cover) * shade;
    let color = lit * solid / max(alpha, 0.001);

    // White laid over the pane, as `shine` in `glass.rs` paints it.
    let far = distance(p, params.glow.xy) / params.glow.w;
    let white = cover * params.glow.z * exp(-far * far);
    let whole = alpha + (1.0 - alpha) * white;
    return finish(mix(color * alpha, vec3<f32>(1.0), white) / max(whole, 0.001), whole);
}
