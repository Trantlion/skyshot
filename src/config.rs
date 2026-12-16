//! Skyshot's settings, in ~/.config/skyshot/settings.json. Written by Skyshot Settings, read by the
//! background part at every capture (so a change counts at once, nothing needs restarting).
//! Unknown keys are kept, so newer settings survive older code.
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

/// How new files are named.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Naming {
    /// "Screenshot 2026-12-15 at 14.03.22.png" (default)
    LikeMacos,
    /// "2026-12-15 14.03.22.png"
    DateTime,
    /// "Screenshot 1.png", "Screenshot 2.png" …
    Numbered,
}

impl Naming {
    pub const ALL: [Naming; 3] = [Naming::LikeMacos, Naming::DateTime, Naming::Numbered];

    pub fn title(self) -> &'static str {
        match self {
            Naming::LikeMacos => "Like macOS",
            Naming::DateTime => "Date and time",
            Naming::Numbered => "Numbered",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Naming::LikeMacos => "like-macos",
            Naming::DateTime => "date-and-time",
            Naming::Numbered => "numbered",
        }
    }

    fn from_key(key: &str) -> Naming {
        Naming::ALL.into_iter().find(|n| n.key() == key).unwrap_or(Naming::LikeMacos)
    }

    /// The name of a new file of this `kind` ("Screenshot", "Screen Recording") in `folder`,
    /// without the extension, at the current time. Numbered looks for the next free number.
    pub fn name(self, folder: &Path, kind: &str, extension: &str) -> String {
        let now = chrono::Local::now();
        match self {
            Naming::LikeMacos => now.format(&format!("{kind} %Y-%m-%d at %H.%M.%S")).to_string(),
            Naming::DateTime => now.format("%Y-%m-%d %H.%M.%S").to_string(),
            Naming::Numbered => {
                let mut n = 1;
                while folder.join(format!("{kind} {n}.{extension}")).exists() {
                    n += 1;
                }
                format!("{kind} {n}")
            }
        }
    }

    /// An example for Settings ("Screenshot 2026-12-15 at 14.03.22.png").
    pub fn example(self) -> String {
        match self {
            Naming::Numbered => "Screenshot 1.png, Screenshot 2.png …".to_string(),
            _ => format!("{}.png", self.name(Path::new("/"), "Screenshot", "png")),
        }
    }
}

/// A choice stored by a short key in the settings file.
macro_rules! choice {
    ($(#[$doc:meta])* $name:ident { $($(#[$vdoc:meta])* $variant:ident = $key:literal, $title:literal;)+ } default $default:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum $name {
            $($(#[$vdoc])* $variant,)+
        }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant,)+];

            pub fn title(self) -> &'static str {
                match self {
                    $($name::$variant => $title,)+
                }
            }

            fn key(self) -> &'static str {
                match self {
                    $($name::$variant => $key,)+
                }
            }

            fn from_key(key: &str) -> $name {
                Self::ALL.iter().copied().find(|c| c.key() == key).unwrap_or($name::$default)
            }
        }
    };
}

choice! {
    /// File type of screenshots
    ShotFormat { Png = "png", "PNG"; Jpg = "jpg", "JPG"; Webp = "webp", "WebP"; } default Png
}

impl ShotFormat {
    pub fn extension(self) -> &'static str {
        self.key()
    }
}

choice! {
    /// File type of videos
    VideoFormat { Mp4 = "mp4", "MP4"; Mkv = "mkv", "MKV"; Webm = "webm", "WebM"; } default Mp4
}

impl VideoFormat {
    pub fn extension(self) -> &'static str {
        self.key()
    }

    /// The GStreamer element that puts video and sound into the file
    pub fn muxer(self) -> &'static str {
        match self {
            VideoFormat::Mp4 => "mp4mux",
            VideoFormat::Mkv => "matroskamux",
            VideoFormat::Webm => "webmmux",
        }
    }
}

choice! {
    /// How the video is compressed (on the graphics card, VA-API)
    Codec { H264 = "h264", "H.264"; Hevc = "hevc", "HEVC (H.265)"; Av1 = "av1", "AV1"; } default H264
}

impl Codec {
    /// The graphics card's encoder and the matching parser
    pub fn elements(self) -> (&'static str, &'static str) {
        match self {
            Codec::H264 => ("vah264enc", "h264parse"),
            Codec::Hevc => ("vah265enc", "h265parse"),
            Codec::Av1 => ("vaav1enc", "av1parse"),
        }
    }

    /// The graphics card can encode it (GStreamer only offers VA encoders the card has).
    /// GStreamer must be started first.
    pub fn available(self) -> bool {
        gstreamer::ElementFactory::find(self.elements().0).is_some()
    }

    /// Bits per pixel and frame for the quality (H.264; the newer codecs need about 60 %)
    pub fn bits_per_pixel(self, quality: VideoQuality) -> f64 {
        let base = match quality {
            VideoQuality::Standard => 0.04,
            VideoQuality::High => 0.08,
            VideoQuality::Best => 0.16,
        };
        if self == Codec::H264 { base } else { base * 0.6 }
    }
}

choice! {
    /// How much detail videos keep
    VideoQuality { Standard = "standard", "Standard"; High = "high", "High"; Best = "best", "Best"; } default High
}

impl VideoQuality {
    /// What the level means, in plain words (Settings → Recording → Quality)
    pub fn meaning(self) -> &'static str {
        match self {
            VideoQuality::Standard => "Smaller files, fine for sharing. Small text and fast movement can look soft.",
            VideoQuality::High => "Sharp text and smooth movement. Right for most recordings.",
            VideoQuality::Best => "As close to the screen as it gets, for fine detail. Large files.",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    /// Where pictures and videos go; None = the Desktop
    pub folder: Option<PathBuf>,
    pub naming: Naming,
    /// The shutter sound after a picture
    pub shutter_sound: bool,
    // Screenshots
    pub shot_format: ShotFormat,
    /// 50–100 %, for JPG and WebP
    pub shot_quality: u32,
    pub shot_pointer: bool,
    pub window_shadow: bool,
    // Recording
    pub video_format: VideoFormat,
    pub codec: Codec,
    /// 30 or 60
    pub fps: u32,
    pub video_quality: VideoQuality,
    pub video_sound: bool,
    pub video_pointer: bool,
    /// Everything as read, so unknown keys are written back unchanged
    raw: Map<String, Value>,
}

impl Default for Config {
    fn default() -> Self {
        Config::from_raw(Map::new())
    }
}

fn config_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".config")).join("skyshot")
}

fn file() -> PathBuf {
    config_dir().join("settings.json")
}

/// The Desktop folder (also when it has another name in another language).
pub fn desktop() -> PathBuf {
    dirs::desktop_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Desktop")))
        .unwrap_or_else(|| PathBuf::from("Desktop"))
}

impl Config {
    /// The settings as saved (defaults for anything missing or unreadable).
    pub fn load() -> Config {
        let raw: Map<String, Value> = std::fs::read_to_string(file())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Config::from_raw(raw)
    }

    fn from_raw(raw: Map<String, Value>) -> Config {
        let text = |k: &str| raw.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        let on = |k: &str, default: bool| raw.get(k).and_then(|v| v.as_bool()).unwrap_or(default);
        let number = |k: &str, default: u64| raw.get(k).and_then(|v| v.as_u64()).unwrap_or(default);
        Config {
            folder: raw.get("folder").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(PathBuf::from),
            naming: Naming::from_key(&text("file-names")),
            shutter_sound: on("shutter-sound", true),
            shot_format: ShotFormat::from_key(&text("screenshot-format")),
            shot_quality: (number("screenshot-quality", 90) as u32).clamp(50, 100) / 5 * 5,
            shot_pointer: on("screenshot-pointer", false),
            window_shadow: on("window-shadow", true),
            video_format: VideoFormat::from_key(&text("video-format")),
            codec: Codec::from_key(&text("video-codec")),
            fps: if number("frame-rate", 60) == 30 { 30 } else { 60 },
            video_quality: VideoQuality::from_key(&text("video-quality")),
            video_sound: on("system-sound", true),
            video_pointer: on("video-pointer", true),
            raw,
        }
    }

    /// Writes the settings (through a temporary file, so a half-written file is never read).
    pub fn save(&self) -> Result<(), String> {
        let mut raw = self.raw.clone();
        let folder = self.folder.as_ref().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        raw.insert("folder".into(), Value::String(folder));
        raw.insert("file-names".into(), Value::String(self.naming.key().into()));
        raw.insert("shutter-sound".into(), Value::Bool(self.shutter_sound));
        raw.insert("screenshot-format".into(), Value::String(self.shot_format.key().into()));
        raw.insert("screenshot-quality".into(), Value::from(self.shot_quality));
        raw.insert("screenshot-pointer".into(), Value::Bool(self.shot_pointer));
        raw.insert("window-shadow".into(), Value::Bool(self.window_shadow));
        raw.insert("video-format".into(), Value::String(self.video_format.key().into()));
        raw.insert("video-codec".into(), Value::String(self.codec.key().into()));
        raw.insert("frame-rate".into(), Value::from(self.fps));
        raw.insert("video-quality".into(), Value::String(self.video_quality.key().into()));
        raw.insert("system-sound".into(), Value::Bool(self.video_sound));
        raw.insert("video-pointer".into(), Value::Bool(self.video_pointer));
        let dir = config_dir();
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let text = serde_json::to_string_pretty(&Value::Object(raw)).map_err(|e| e.to_string())?;
        let part = dir.join(".settings.json.part");
        std::fs::write(&part, text).map_err(|e| format!("{}: {e}", part.display()))?;
        std::fs::rename(&part, file()).map_err(|e| format!("{}: {e}", file().display()))
    }

    /// The folder chosen in Settings, or the Desktop.
    pub fn chosen_folder(&self) -> PathBuf {
        self.folder.clone().unwrap_or_else(desktop)
    }
}

// ---------- When the chosen folder is missing ----------
// Skyshot then saves to the Desktop and counts it here, so Settings can say so
// "The folder … wasn't found, so 3 pictures were saved to the Desktop instead").

fn missing_file() -> PathBuf {
    config_dir().join("missing-folder.json")
}

/// One more file went to the Desktop because `folder` was missing.
pub fn note_missing(folder: &Path) {
    let (old_folder, count) = missing().unwrap_or_default();
    let count = if old_folder == folder { count + 1 } else { 1 };
    let value = serde_json::json!({ "folder": folder.to_string_lossy(), "count": count });
    let _ = std::fs::create_dir_all(config_dir());
    let _ = std::fs::write(missing_file(), value.to_string());
}

/// The missing folder and how many files went to the Desktop instead.
pub fn missing() -> Option<(PathBuf, u64)> {
    let text = std::fs::read_to_string(missing_file()).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    Some((PathBuf::from(v.get("folder")?.as_str()?), v.get("count")?.as_u64()?))
}

/// The note is no longer needed (a new folder was chosen, or the folder is back).
pub fn clear_missing() {
    let _ = std::fs::remove_file(missing_file());
}

// ---------- When the chosen codec didn't work ----------
// The video was then recorded with H.264; Settings says so until a codec is picked again
//.

fn fallback_file() -> PathBuf {
    config_dir().join("codec-fallback.json")
}

/// The last video used H.264 because `codec` didn't work.
pub fn note_fallback(codec: Codec) {
    let _ = std::fs::create_dir_all(config_dir());
    let _ = std::fs::write(fallback_file(), serde_json::json!({ "codec": codec.key() }).to_string());
}

/// The codec that didn't work, if the note is still there.
pub fn fallback() -> Option<Codec> {
    let text = std::fs::read_to_string(fallback_file()).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    Some(Codec::from_key(v.get("codec")?.as_str()?))
}

pub fn clear_fallback() {
    let _ = std::fs::remove_file(fallback_file());
}

// ---------- Starting with the computer ----------
// The entry in KDE's Autostart (written by install.sh). Off = "Hidden=true" in it, which is how
// KDE's own Autostart page switches an entry off.

pub const APP_ID: &str = "io.github.trantlion.Skyshot";

fn autostart_file() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".config")).join("autostart").join(format!("{APP_ID}.desktop"))
}

pub fn starts_with_computer() -> bool {
    match std::fs::read_to_string(autostart_file()) {
        Ok(text) => !text.lines().any(|l| l.trim() == "Hidden=true"),
        Err(_) => false,
    }
}

pub fn set_starts_with_computer(on: bool) -> Result<(), String> {
    let path = autostart_file();
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(_) => {
            let launcher = dirs::home_dir().unwrap_or_default().join(".local/bin/skyshot");
            format!(
                "[Desktop Entry]\nType=Application\nName=Skyshot\nComment=Screenshots and recordings with Super + Shift + 3, 4, 5 and 6\n\
                 Exec={}\nTerminal=false\nOnlyShowIn=KDE;\nX-KDE-autostart-phase=2\n",
                launcher.display()
            )
        }
    };
    let mut lines: Vec<&str> = text.lines().filter(|l| l.trim() != "Hidden=true").collect();
    if !on {
        lines.push("Hidden=true");
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(&path, lines.join("\n") + "\n").map_err(|e| format!("{}: {e}", path.display()))
}
