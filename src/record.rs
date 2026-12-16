//! Recording a video: KWin's screencast → GStreamer → a file in the chosen folder.
//! Format, codec, frame rate, quality, sound and pointer come from Settings → Recording.
//! Video is encoded on the graphics chip (VA-API). Sound: what the user hears (the default
//! output's monitor), never the microphone. If the chosen codec doesn't work, the video is
//! recorded with H.264 and Settings says so.
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gstreamer as gst;
use gstreamer::prelude::*;

use crate::config::{self, Codec, Config, VideoFormat};
use crate::save;
use crate::screencast;

pub struct Recording {
    pipeline: gst::Element,
    capture: screencast::Capture,
    part: PathBuf,
    path: PathBuf,
    started: Instant,
}

/// What to record.
pub enum Source {
    /// A rectangle of the desktop (a whole screen or a dragged area)
    Region(Region),
    /// One window, by KWin's id
    Window(String),
}

/// A rectangle of the desktop in logical pixels, and its pixels per logical pixel.
pub struct Region {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
}

/// Starts recording. Nothing appears on screen. `pixels`: the recorded size in real pixels
/// (for the bit rate).
pub fn start(source: &Source, pixels: (u32, u32)) -> Result<Recording, String> {
    let config = Config::load();
    let capture = match source {
        Source::Region(r) => screencast::region(r.x, r.y, r.width, r.height, r.scale, config.video_pointer)?,
        Source::Window(id) => screencast::window(id, config.video_pointer)?,
    };

    // What to try, best first: as chosen and tuned; as chosen, plain; H.264, plain.
    // WebM only holds AV1 (of these codecs).
    let chosen = (config.codec, config.video_format);
    let safe_format = if config.video_format == VideoFormat::Webm { VideoFormat::Mp4 } else { config.video_format };
    let mut tries: Vec<(Codec, VideoFormat, bool)> = Vec::new();
    let chosen_works = config.codec.available() && (config.video_format != VideoFormat::Webm || config.codec == Codec::Av1);
    if chosen_works {
        tries.push((chosen.0, chosen.1, true));
        tries.push((chosen.0, chosen.1, false));
    }
    if !chosen_works || config.codec != Codec::H264 {
        tries.push((Codec::H264, safe_format, true));
        tries.push((Codec::H264, safe_format, false));
    }

    let mut last_error = String::new();
    for (codec, format, tuned) in tries {
        match launch(&capture, &config, codec, format, tuned, pixels) {
            Ok((pipeline, part, path)) => {
                if (codec, format) != chosen {
                    eprintln!(
                        "Skyshot: {} in {} didn't work here, recording with {} in {}.",
                        chosen.0.title(),
                        chosen.1.title(),
                        codec.title(),
                        format.title()
                    );
                    config::note_fallback(chosen.0);
                } else if !tuned {
                    eprintln!("Skyshot: recording without the chosen quality and frame rate ({last_error}).");
                }
                return Ok(Recording { pipeline, capture, part, path, started: Instant::now() });
            }
            Err(e) => last_error = e,
        }
    }
    Err(last_error)
}

/// Builds and starts one recording pipeline. `tuned`: with the chosen bit rate and frame rate
/// (left out if the graphics card refuses them).
fn launch(
    capture: &screencast::Capture,
    config: &Config,
    codec: Codec,
    format: VideoFormat,
    tuned: bool,
    pixels: (u32, u32),
) -> Result<(gst::Element, PathBuf, PathBuf), String> {
    let (encoder, parser) = codec.elements();
    let (rate, encoder) = if tuned {
        let bits = pixels.0 as f64 * pixels.1 as f64 * config.fps as f64 * codec.bits_per_pixel(config.video_quality);
        let kbps = (bits / 1000.0).clamp(2_000.0, 150_000.0).round() as u32;
        (
            format!("videorate drop-only=true max-rate={} ! ", config.fps),
            format!("{encoder} rate-control=vbr bitrate={kbps}"),
        )
    } else {
        (String::new(), encoder.to_string())
    };
    let video = format!(
        "pipewiresrc path={} do-timestamp=true keepalive-time=1000 ! queue ! {rate}vapostproc \
         ! video/x-raw(memory:VAMemory),format=NV12 ! {encoder} ! {parser} ! queue ! mux.",
        capture.node
    );
    let sound = if config.video_sound {
        "pulsesrc device=@DEFAULT_MONITOR@ do-timestamp=true provide-clock=false ! queue \
         ! audioconvert ! audioresample ! opusenc ! queue ! mux."
    } else {
        ""
    };
    let description = format!("{video} {sound} {} name=mux ! filesink name=file", format.muxer());
    let pipeline = gst::parse::launch(&description).map_err(|e| format!("can't set up the recording: {e}"))?;
    let (part, path) = save::new_file("Screen Recording", format.extension())?;
    let file = pipeline
        .downcast_ref::<gst::Bin>()
        .and_then(|bin| bin.by_name("file"))
        .ok_or("can't set up the recording file")?;
    file.set_property("location", part.to_string_lossy().to_string());

    let fail = |pipeline: &gst::Element, why: String| {
        let _ = pipeline.set_state(gst::State::Null);
        let _ = std::fs::remove_file(&part);
        why
    };
    if let Err(e) = pipeline.set_state(gst::State::Playing) {
        return Err(fail(&pipeline, format!("the recording didn't start: {e}")));
    }
    // A broken part (missing encoder, refused setting, no sound device …) shows up right away.
    if let Some(bus) = pipeline.bus()
        && let Some(msg) = bus.timed_pop_filtered(gst::ClockTime::from_mseconds(400), &[gst::MessageType::Error])
        && let gst::MessageView::Error(err) = msg.view()
    {
        return Err(fail(&pipeline, format!("the recording didn't start: {} ({:?})", err.error(), err.debug())));
    }
    Ok((pipeline, part, path))
}

impl Recording {
    /// Ends the recording and finishes the file. Returns where it went and how long it is.
    pub fn stop(mut self) -> Result<(PathBuf, Duration), String> {
        let length = self.started.elapsed();
        // End of stream: the MP4 gets its index, so it can be played.
        self.pipeline.send_event(gst::event::Eos::new());
        let finished = self.pipeline.bus().and_then(|bus| {
            bus.timed_pop_filtered(gst::ClockTime::from_seconds(10), &[gst::MessageType::Eos, gst::MessageType::Error])
        });
        let _ = self.pipeline.set_state(gst::State::Null);
        self.capture.close();
        if let Some(msg) = finished
            && let gst::MessageView::Error(err) = msg.view()
        {
            return Err(format!("the video couldn't be finished: {}", err.error()));
        }
        std::fs::rename(&self.part, &self.path).map_err(|e| format!("{}: {e}", self.path.display()))?;
        Ok((self.path, length))
    }
}
