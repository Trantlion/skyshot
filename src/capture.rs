//! Taking pictures through KWin (KDE's window manager), without asking the user each time.
//!
//! KWin only allows this for programs it knows: a hidden app entry with
//! `X-KDE-DBUS-Restricted-Interfaces=org.kde.KWin.ScreenShot2` whose Exec is this program's
//! path (install.sh writes it).
use std::collections::HashMap;
use std::io::Read;
use std::os::fd::AsFd;

use zbus::blocking::Connection;
use zbus::zvariant::{Fd, OwnedValue, Value};

const SERVICE: &str = "org.kde.KWin.ScreenShot2";
const PATH: &str = "/org/kde/KWin/ScreenShot2";
const IFACE: &str = "org.kde.KWin.ScreenShot2";

/// A picture as RGBA, 8 bits per channel, rows without gaps.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    /// A part of the picture (clamped to its edges).
    pub fn crop(&self, x: u32, y: u32, width: u32, height: u32) -> Picture {
        let x = x.min(self.width);
        let y = y.min(self.height);
        let width = width.min(self.width - x);
        let height = height.min(self.height - y);
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for row in y..y + height {
            let start = ((row * self.width + x) * 4) as usize;
            rgba.extend_from_slice(&self.rgba[start..start + (width * 4) as usize]);
        }
        Picture { width, height, rgba }
    }
}

/// All screens together, as KDE arranges them, at their real resolution. With `pointer`, the
/// mouse pointer is in the picture.
pub fn everything(conn: &Connection, pointer: bool) -> Result<Picture, String> {
    let mut options: HashMap<&str, Value> = HashMap::new();
    options.insert("include-cursor", Value::from(pointer));
    options.insert("native-resolution", Value::from(true));
    take(|pipe| conn.call_method(Some(SERVICE), PATH, Some(IFACE), "CaptureWorkspace", &(&options, pipe)))
}

/// One window, whole (also the parts hidden behind other windows), with its title bar.
/// With `shadow`, its shadow is included on a transparent background; with `pointer`, the mouse
/// pointer (if it is over the window).
pub fn window(conn: &Connection, id: &str, shadow: bool, pointer: bool) -> Result<Picture, String> {
    let mut options: HashMap<&str, Value> = HashMap::new();
    options.insert("include-cursor", Value::from(pointer));
    options.insert("include-decoration", Value::from(true));
    options.insert("include-shadow", Value::from(shadow));
    options.insert("native-resolution", Value::from(true));
    take(|pipe| conn.call_method(Some(SERVICE), PATH, Some(IFACE), "CaptureWindow", &(id, &options, pipe)))
}

/// Asks KWin for a picture; KWin writes the pixels into a pipe, we read them from the other end.
fn take(ask: impl FnOnce(Fd<'_>) -> zbus::Result<zbus::message::Message>) -> Result<Picture, String> {
    let (mut reader, writer) = std::io::pipe().map_err(|e| format!("No pipe for the picture: {e}"))?;
    let reply = ask(Fd::from(writer.as_fd())).map_err(explain)?;
    drop(writer); // so reading ends when KWin is done writing

    let body = reply.body();
    let info: HashMap<String, OwnedValue> =
        body.deserialize().map_err(|e| format!("KWin's answer was unexpected: {e}"))?;
    let width = number(&info, "width").ok_or("KWin didn't say how wide the picture is.")?;
    let height = number(&info, "height").ok_or("KWin didn't say how high the picture is.")?;
    let stride = number(&info, "stride").ok_or("KWin didn't say how long a row is.")?;
    let format = number(&info, "format").ok_or("KWin didn't say how the pixels are stored.")?;

    let mut raw = Vec::with_capacity((stride * height) as usize);
    reader.read_to_end(&mut raw).map_err(|e| format!("Reading the picture failed: {e}"))?;
    if raw.len() < (stride * height) as usize {
        return Err(format!("The picture arrived incomplete ({} of {} bytes).", raw.len(), stride * height));
    }
    let rgba = to_rgba(&raw, width, height, stride, format)?;
    Ok(Picture { width, height, rgba })
}

fn number(info: &HashMap<String, OwnedValue>, key: &str) -> Option<u32> {
    match &**info.get(key)? {
        Value::U32(n) => Some(*n),
        Value::I32(n) => u32::try_from(*n).ok(),
        Value::U64(n) => u32::try_from(*n).ok(),
        Value::I64(n) => u32::try_from(*n).ok(),
        _ => None,
    }
}

/// KWin sends Qt image formats; turns them into plain RGBA.
fn to_rgba(raw: &[u8], width: u32, height: u32, stride: u32, format: u32) -> Result<Vec<u8>, String> {
    // Qt: 4 RGB32, 5 ARGB32, 6 ARGB32 premultiplied → bytes B G R A (little endian)
    //     17 RGBX8888, 18 RGBA8888, 19 RGBA8888 premultiplied → bytes R G B A
    let (bgr, premultiplied, opaque) = match format {
        4 => (true, false, true),
        5 => (true, false, false),
        6 => (true, true, false),
        17 => (false, false, true),
        18 => (false, false, false),
        19 => (false, true, false),
        other => return Err(format!("KWin sent pixels in a format Skyshot can't read yet (Qt format {other}).")),
    };
    let (w, h, stride) = (width as usize, height as usize, stride as usize);
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let row = &raw[y * stride..y * stride + w * 4];
        for px in row.chunks_exact(4) {
            let (mut r, mut g, mut b) = if bgr { (px[2], px[1], px[0]) } else { (px[0], px[1], px[2]) };
            let a = if opaque { 255 } else { px[3] };
            if premultiplied && a != 0 && a != 255 {
                let un = |c: u8| ((c as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8;
                (r, g, b) = (un(r), un(g), un(b));
            }
            out.extend_from_slice(&[r, g, b, a]);
        }
    }
    Ok(out)
}

/// Plain words for KWin's errors.
fn explain(e: zbus::Error) -> String {
    if let zbus::Error::MethodError(name, desc, _) = &e {
        let name = name.as_str();
        if name.ends_with("NoAuthorized") {
            return "KWin doesn't allow Skyshot to take pictures silently (NoAuthorized). \
                    Its permission entry wasn't recognised – installing again usually fixes this."
                .to_string();
        }
        if name.ends_with("Cancelled") {
            return "KWin cancelled the picture.".to_string();
        }
        return format!("KWin said no: {name} {}", desc.clone().unwrap_or_default());
    }
    format!("KWin couldn't be asked: {e}")
}
