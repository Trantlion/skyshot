//! Saving: straight into the folder chosen in Settings (the Desktop by default), named as chosen
//! there. If that folder is gone (deleted, or on a drive that isn't connected), the file goes to
//! the Desktop instead and Settings says so – nothing is lost.
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use crate::capture::Picture;
use crate::config::{Config, ShotFormat};

/// Saves a picture in the format chosen in Settings (PNG, JPG or WebP) and returns where it went.
pub fn picture(picture: &Picture) -> Result<PathBuf, String> {
    let config = Config::load();
    let format = config.shot_format;
    let (part, path) = new_file("Screenshot", format.extension())?;
    let written = match format {
        ShotFormat::Png => write_png(&part, picture),
        _ => write_lossy(&part, picture, format, config.shot_quality),
    };
    written.inspect_err(|_| {
        let _ = std::fs::remove_file(&part);
    })?;
    std::fs::rename(&part, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// JPG or WebP with the chosen quality, written by GTK's picture library (WebP through its small
/// WebP helper). JPG has no transparency: a window's shadow becomes black there; WebP keeps it.
fn write_lossy(path: &Path, picture: &Picture, format: ShotFormat, quality: u32) -> Result<(), String> {
    use gtk::gdk_pixbuf::{Colorspace, Pixbuf};
    use gtk::glib;
    let (w, h) = (picture.width as i32, picture.height as i32);
    let pixbuf = if format == ShotFormat::Jpg {
        // JPG gets plain RGB: GTK's JPG writer turned pictures with transparency grey. Transparent
        // parts (a window's shadow) are laid over black.
        let mut rgb = Vec::with_capacity((picture.width * picture.height * 3) as usize);
        for px in picture.rgba.chunks_exact(4) {
            let a = px[3] as u32;
            for c in &px[..3] {
                rgb.push(((*c as u32 * a + 127) / 255) as u8);
            }
        }
        Pixbuf::from_bytes(&glib::Bytes::from_owned(rgb), Colorspace::Rgb, false, 8, w, h, w * 3)
    } else {
        Pixbuf::from_bytes(&glib::Bytes::from(&picture.rgba[..]), Colorspace::Rgb, true, 8, w, h, w * 4)
    };
    let kind = if format == ShotFormat::Jpg { "jpeg" } else { "webp" };
    let quality = quality.to_string();
    pixbuf
        .savev(path, kind, &[("quality", quality.as_str())])
        .map_err(|e| format!("the picture couldn't be saved as {}: {e}", format.title()))
}

/// A new file in the chosen folder, e.g. "Screenshot 2026-12-15 at 14.03.22.png", with " (2)" if
/// that one exists. Returns the hidden name to write to first (so the folder never shows a
/// half-written file) and the final name.
pub fn new_file(kind: &str, extension: &str) -> Result<(PathBuf, PathBuf), String> {
    let config = Config::load();
    let mut folder = config.chosen_folder();
    if config.folder.is_some() {
        if folder.is_dir() {
            crate::config::clear_missing();
        } else {
            eprintln!("Skyshot: {} isn't there; saving to the Desktop instead.", folder.display());
            crate::config::note_missing(&folder);
            folder = crate::config::desktop();
        }
    }
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;

    let name = config.naming.name(&folder, kind, extension);
    let mut path = folder.join(format!("{name}.{extension}"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{name} ({n}).{extension}"));
        n += 1;
    }
    let part = folder.join(format!(".{}.part", path.file_name().unwrap_or_default().to_string_lossy()));
    Ok((part, path))
}

fn write_png(path: &Path, picture: &Picture) -> Result<(), String> {
    let file = File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), picture.width, picture.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&picture.rgba).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())
}
