//! The theme of the Kinesis desktop, followed as it changes.
//!
//! The desktop publishes its theme in a file of the user's state directory:
//! nothing to connect to, and nothing is polled.
//!
//! ```
//! use iced::{Subscription, Theme};
//! use wonderful_iced::{kthemes, motion, themes::Pack};
//!
//! struct App {
//!     pack: Pack,
//! }
//!
//! enum Message {
//!     Desktop(kthemes::Desktop),
//! }
//!
//! impl App {
//!     fn new() -> Self {
//!         // Elsewhere than on Kinesis, a theme of the application.
//!         let pack = kthemes::read().map_or_else(Pack::slate, |desktop| desktop.pack);
//!         Self { pack }
//!     }
//!
//!     fn update(&mut self, message: Message) {
//!         match message {
//!             Message::Desktop(desktop) => {
//!                 self.pack = desktop.pack;
//!                 motion::set_reduced(desktop.reduced_motion);
//!             }
//!         }
//!     }
//!
//!     fn theme(&self) -> Theme {
//!         self.pack.theme.clone()
//!     }
//!
//!     fn subscription(&self) -> Subscription<Message> {
//!         kthemes::follow().map(Message::Desktop)
//!     }
//! }
//! ```

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use iced::futures::channel::mpsc;
use iced::futures::{Stream, StreamExt, stream};
use iced::{Color, Subscription, Theme, theme};
use notify::{RecursiveMode, Watcher};
use serde_json::Value;

use crate::themes::{Material, Pack};

/// The version of the file this understands.
const SCHEMA: u64 = 1;
const PALETTE: &str = "palette.json";
const PREFERENCES: &str = "desktop.json";
/// Least opacity once transparency is reduced, as on the desktop.
const SOLID: f32 = 0.96;

/// What the desktop asks of its applications.
#[derive(Debug, Clone, PartialEq)]
pub struct Desktop {
    pub pack: Pack,
    /// Asked for by the user, or by the theme; see
    /// [`motion::set_reduced`](crate::motion::set_reduced).
    pub reduced_motion: bool,
}

/// The theme in use, or `None` without this desktop.
pub fn read() -> Option<Desktop> {
    read_in(&directory()?)
}

/// The theme in use at once, then each new one.
///
/// Without this desktop, it says nothing; the desktop must have run once before
/// the application starts.
pub fn follow() -> Subscription<Desktop> {
    Subscription::run(|| stream::iter(directory()).map(changes_in).flatten())
}

fn directory() -> Option<PathBuf> {
    let set = |name| std::env::var_os(name).filter(|v| !v.is_empty());
    let state = match set("XDG_STATE_HOME") {
        Some(state) => PathBuf::from(state),
        None => Path::new(&set("HOME")?).join(".local/state"),
    };
    Some(state.join("hyprdesk/theme-engine"))
}

fn changes_in(directory: PathBuf) -> impl Stream<Item = Desktop> {
    let (changed, changes) = mpsc::unbounded();
    // The first look, once the directory is watched: nothing is missed.
    let _ = changed.unbounded_send(());
    let ours = |path: &PathBuf| {
        let name = path.file_name();
        name == Some(OsStr::new(PALETTE)) || name == Some(OsStr::new(PREFERENCES))
    };
    let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if event.is_ok_and(|event| !event.kind.is_access() && event.paths.iter().any(ours)) {
            let _ = changed.unbounded_send(());
        }
    });
    // The files are replaced, not written over: only their directory can be
    // watched. Without a watcher, the first look remains.
    let watcher = watcher.and_then(|mut watcher| {
        watcher.watch(&directory, RecursiveMode::NonRecursive)?;
        Ok(watcher)
    });
    stream::unfold(
        (changes, watcher, directory, None),
        |(mut changes, watcher, directory, mut last)| async move {
            loop {
                changes.next().await?;
                let now = read_in(&directory);
                if now.is_some() && now != last {
                    last.clone_from(&now);
                    return Some((now?, (changes, watcher, directory, last)));
                }
            }
        },
    )
}

fn read_in(directory: &Path) -> Option<Desktop> {
    let json = |name| -> Option<Value> {
        let text = std::fs::read_to_string(directory.join(name)).ok()?;
        serde_json::from_str(&text).ok()
    };
    let palette = json(PALETTE)?;
    let asked = |v: &Value| v.as_bool().unwrap_or(false);
    Some(Desktop {
        pack: pack(&palette)?,
        reduced_motion: asked(&palette["design"]["motion"]["reduced"])
            || json(PREFERENCES).is_some_and(|v| asked(&v["reduced_motion"])),
    })
}

/// `#rrggbb` or `#rrggbbaa`.
fn color(v: &Value) -> Option<Color> {
    v.as_str()?.parse().ok()
}

fn pack(doc: &Value) -> Option<Pack> {
    if doc["schema"].as_u64() != Some(SCHEMA) {
        return None;
    }
    let colors = &doc["colors"];
    let base = if doc["variant"] == "light" {
        theme::Palette::LIGHT
    } else {
        theme::Palette::DARK
    };
    let palette = theme::Palette {
        background: color(&colors["bg"])?,
        text: color(&colors["fg"])?,
        primary: color(&colors["accent"])?,
        success: color(&colors["success"]).unwrap_or(base.success),
        warning: color(&colors["warning"]).unwrap_or(base.warning),
        danger: color(&colors["danger"]).unwrap_or(base.danger),
    };
    let name = doc["pack"].as_str().unwrap_or("Kinesis").to_owned();

    let contrast = &doc["design"]["contrast"];
    let clear = !contrast["reduced_transparency"].as_bool().unwrap_or(false);
    // Surfaces to read are never clearer than this.
    let least = number(&contrast["min_opacity"]).unwrap_or(0.0);
    let material = |surface: &str, least: f32| {
        let mut material = material(&doc["effects"][surface], &doc["design"]["glass"][surface]);
        material.opacity = material.opacity.max(least);
        if !clear {
            material.opacity = material.opacity.max(SOLID);
            material.refraction = 0.0;
            material.highlight = 0.0;
            material.follows_pointer = false;
        }
        material
    };
    Some(Pack {
        theme: Theme::custom(name, palette),
        bar: material("bar", 0.0),
        menus: material("menus", least),
        launcher: material("launcher", least),
        settings: material("settings", least),
        widgets: material("widgets", 0.0),
    })
}

fn number(v: &Value) -> Option<f32> {
    v.as_f64().map(|v| v as f32)
}

fn material(effect: &Value, glass: &Value) -> Material {
    let plain = Material::default();
    Material {
        opacity: number(&effect["opacity"]).unwrap_or(plain.opacity),
        blur: effect["blur"].as_bool().unwrap_or(plain.blur),
        tint: color(&glass["tint"]),
        tint_strength: number(&glass["tint_strength"]).unwrap_or(plain.tint_strength),
        refraction: number(&glass["refraction"]).unwrap_or(plain.refraction),
        refraction_width: number(&glass["refraction_width"]).unwrap_or(plain.refraction_width),
        highlight: number(&glass["highlight"]).unwrap_or(plain.highlight),
        follows_pointer: glass["pointer_response"]
            .as_bool()
            .unwrap_or(plain.follows_pointer),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::futures::executor::block_on;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    /// A state directory of its own, removed at the end.
    struct Files(PathBuf);

    impl Files {
        fn new(name: &str) -> Self {
            let name = format!("wonderful_iced-{name}-{}", std::process::id());
            let path = std::env::temp_dir().join(name);
            std::fs::create_dir_all(&path).expect("a directory");
            Self(path)
        }

        /// As the desktop does: written aside, then renamed.
        fn publish(&self, name: &str, text: &str) {
            let aside = self.0.join("aside");
            std::fs::write(&aside, text).expect("written");
            std::fs::rename(aside, self.0.join(name)).expect("renamed");
        }

        fn theme(&self, accent: &str, more: &str) {
            let text = format!(
                r##"{{"schema": 1, "pack": "mine", "variant": "dark", "revision": 1,
                "colors": {{"bg": "#101820", "fg": "#f0f0f0", "accent": "{accent}"}},
                "effects": {{"bar": {{"opacity": 0.3, "blur": true}},
                             "menus": {{"opacity": 0.3, "blur": true}}}}
                {more}}}"##
            );
            self.publish(PALETTE, &text);
        }
    }

    impl Drop for Files {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const GLASS: &str = r##", "design": {
        "glass": {"bar": {"tint": "#ff0000ff", "tint_strength": 0.5, "refraction": 0.35,
                          "refraction_width": 12, "highlight": 0.14, "pointer_response": true}},
        "contrast": {"min_opacity": 0.5, "reduced_transparency": REDUCED},
        "motion": {"reduced": false}}"##;

    #[test]
    fn the_file_gives_colors_and_materials() {
        let files = Files::new("read");
        assert_eq!(read_in(&files.0), None);
        files.theme("#ff8800", &GLASS.replace("REDUCED", "false"));
        let Desktop {
            pack,
            reduced_motion,
        } = read_in(&files.0).expect("a theme");
        assert!(!reduced_motion);
        assert_eq!(pack.to_string(), "mine");
        let palette = pack.theme.palette();
        assert_eq!(palette.primary, Color::from_rgb8(0xff, 0x88, 0));
        assert_eq!(palette.danger, theme::Palette::DARK.danger);
        let bar = Material {
            opacity: 0.3,
            blur: true,
            tint: Some(Color::from_rgb8(0xff, 0, 0)),
            tint_strength: 0.5,
            refraction: 0.35,
            refraction_width: 12.0,
            highlight: 0.14,
            follows_pointer: true,
        };
        assert_eq!(pack.bar, bar);
        // The least opacity is for what is read, not for the bar.
        assert_eq!(pack.menus.opacity, 0.5);

        files.theme("#ff8800", &GLASS.replace("REDUCED", "true"));
        let bar = read_in(&files.0).expect("a theme").pack.bar;
        assert_eq!((bar.opacity, bar.refraction), (SOLID, 0.0));
        assert!(!bar.follows_pointer);
    }

    #[test]
    fn the_user_or_the_theme_reduces_motion() {
        let files = Files::new("motion");
        let reduced = || read_in(&files.0).expect("a theme").reduced_motion;
        files.theme("#ff8800", "");
        assert!(!reduced());
        files.publish(PREFERENCES, r#"{"reduced_motion": true}"#);
        assert!(reduced());
        files.publish(PREFERENCES, "{}");
        files.theme("#ff8800", r#", "design": {"motion": {"reduced": true}}"#);
        assert!(reduced());
    }

    #[test]
    fn a_file_it_does_not_understand_is_left() {
        let files = Files::new("odd");
        for text in [
            "",
            "{",
            "[]",
            r#"{"schema": 2}"#,
            r##"{"schema": 1, "colors": {"bg": "#000000"}}"##,
            r##"{"schema": 1, "colors": {"bg": "no", "fg": "#ffffff", "accent": "#ffffff"}}"##,
        ] {
            files.publish(PALETTE, text);
            assert_eq!(read_in(&files.0), None, "{text}");
        }
    }

    /// Listens on a thread, as an application would on its executor.
    fn listen(files: &Files) -> Receiver<Desktop> {
        let (tell, told) = channel();
        let changes = changes_in(files.0.clone());
        std::thread::spawn(move || {
            block_on(async move {
                let mut changes = std::pin::pin!(changes);
                while let Some(desktop) = changes.next().await {
                    if tell.send(desktop).is_err() {
                        break;
                    }
                }
            });
        });
        told
    }

    #[test]
    fn it_tells_the_theme_then_each_new_one() {
        let files = Files::new("follow");
        files.theme("#ff8800", "");
        let told = listen(&files);
        let next = || told.recv_timeout(Duration::from_secs(5)).expect("told");
        let accent = |desktop: &Desktop| desktop.pack.theme.palette().primary;
        assert_eq!(accent(&next()), Color::from_rgb8(0xff, 0x88, 0));

        files.theme("#00ff88", "");
        assert_eq!(accent(&next()), Color::from_rgb8(0, 0xff, 0x88));

        // The same theme again, another file and a broken one say nothing.
        files.theme("#00ff88", "");
        files.publish("other.json", "{}");
        files.publish(PALETTE, "{");
        assert!(told.recv_timeout(Duration::from_millis(400)).is_err());

        files.theme("#00ff88", "");
        files.publish(PREFERENCES, r#"{"reduced_motion": true}"#);
        assert!(next().reduced_motion);
    }
}
