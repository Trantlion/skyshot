//! The shutter sound (E1 “soft shutter bloom”), played through the system's sound output.
use std::path::PathBuf;

use gstreamer as gst;
use gstreamer::prelude::*;

/// Starts GStreamer once. Without it there is simply no sound.
pub fn init() {
    if let Err(e) = gst::init() {
        eprintln!("Skyshot: no shutter sound ({e}).");
    }
}

/// Plays the shutter once, without waiting for it to finish (unless it's off in Settings).
pub fn shutter() {
    if !crate::config::Config::load().shutter_sound {
        return;
    }
    let Some(path) = sound_file() else {
        eprintln!("Skyshot: shutter sound file not found.");
        return;
    };
    std::thread::spawn(move || {
        if let Err(e) = play(&path) {
            eprintln!("Skyshot: the shutter sound didn't play: {e}");
        }
    });
}

fn play(path: &PathBuf) -> Result<(), String> {
    let uri = gst::glib::filename_to_uri(path, None).map_err(|e| e.to_string())?;
    let player = gst::ElementFactory::make("playbin")
        .property("uri", uri.as_str())
        .build()
        .map_err(|e| e.to_string())?;
    player.set_state(gst::State::Playing).map_err(|e| e.to_string())?;
    if let Some(bus) = player.bus() {
        // The sound is 0.6 s; give up after 3 s whatever happens.
        for msg in bus.iter_timed(gst::ClockTime::from_seconds(3)) {
            match msg.view() {
                gst::MessageView::Eos(..) => break,
                gst::MessageView::Error(err) => {
                    let _ = player.set_state(gst::State::Null);
                    return Err(err.error().to_string());
                }
                _ => {}
            }
        }
    }
    let _ = player.set_state(gst::State::Null);
    Ok(())
}

/// Installed copy first (install.sh), then the one in the project folder (cargo run).
fn sound_file() -> Option<PathBuf> {
    let installed = dirs::data_dir().map(|d| d.join("skyshot/sounds/shutter.wav"));
    let project = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/data/sounds/shutter.wav"));
    installed.into_iter().chain([project]).find(|p| p.exists())
}
