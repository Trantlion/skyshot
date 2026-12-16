//! A live video of part of the desktop, from KWin, without asking the user each time.
//!
//! This uses KDE's own screencast protocol (the one Spectacle uses). KWin only offers it to
//! programs it knows: the hidden app entry lists `X-KDE-Wayland-Interfaces=zkde_screencast_unstable_v1`
//! (install.sh writes it). KWin answers with a PipeWire stream number that GStreamer records.
use std::time::{Duration, Instant};

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry;
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle};

#[allow(dead_code, non_upper_case_globals, non_camel_case_types, unused_imports, clippy::all)]
mod protocol {
    use wayland_client;
    use wayland_client::protocol::*;

    pub mod __interfaces {
        use wayland_client::backend as wayland_backend;
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/zkde-screencast-unstable-v1.xml");
    }
    use self::__interfaces::*;

    wayland_scanner::generate_client_code!("protocols/zkde-screencast-unstable-v1.xml");
}

use protocol::zkde_screencast_stream_unstable_v1::{self as stream_v1, ZkdeScreencastStreamUnstableV1 as Stream};
use protocol::zkde_screencast_unstable_v1::{self as screencast_v1, ZkdeScreencastUnstableV1 as Screencast};

/// pointer: 1 = hidden, 2 = drawn into the video
const POINTER_HIDDEN: u32 = 1;
const POINTER_EMBEDDED: u32 = 2;

#[derive(Default)]
struct Events {
    node: Option<u32>,
    failed: Option<String>,
    closed: bool,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Events {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<Screencast, ()> for Events {
    fn event(_: &mut Self, _: &Screencast, _: screencast_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<Stream, ()> for Events {
    fn event(state: &mut Self, _: &Stream, event: stream_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            stream_v1::Event::Created { node } => state.node = Some(node),
            stream_v1::Event::Failed { error } => state.failed = Some(error),
            stream_v1::Event::Closed => state.closed = true,
        }
    }
}

/// A running screencast. Dropping it (or `close`) ends the stream.
pub struct Capture {
    conn: Connection,
    _queue: EventQueue<Events>,
    screencast: Screencast,
    stream: Option<Stream>,
    /// PipeWire's number for the video
    pub node: u32,
}

/// A rectangle of the desktop (logical pixels, as KDE arranges the screens), recorded at `scale`
/// pixels per logical pixel.
pub fn region(x: i32, y: i32, width: u32, height: u32, scale: f64, with_pointer: bool) -> Result<Capture, String> {
    let pointer = if with_pointer { POINTER_EMBEDDED } else { POINTER_HIDDEN };
    open(|screencast, qh| screencast.stream_region(x, y, width, height, scale, pointer, qh, ()))
}

/// One window (KWin's id), wherever it goes, also when covered by others.
pub fn window(id: &str, with_pointer: bool) -> Result<Capture, String> {
    let pointer = if with_pointer { POINTER_EMBEDDED } else { POINTER_HIDDEN };
    let id = id.to_string();
    open(move |screencast, qh| screencast.stream_window(id, pointer, qh, ()))
}

/// Connects to KWin's screencast, asks for a stream and waits for its PipeWire number.
fn open(ask: impl FnOnce(&Screencast, &QueueHandle<Events>) -> Stream) -> Result<Capture, String> {
    let conn = Connection::connect_to_env().map_err(|e| format!("can't reach the screen ({e})"))?;
    let (globals, mut queue) =
        registry_queue_init::<Events>(&conn).map_err(|e| format!("can't ask the screen ({e})"))?;
    let qh = queue.handle();
    let screencast: Screencast = globals.bind(&qh, 3..=4, ()).map_err(|_| {
        "KWin doesn't let Skyshot record the screen (screencast not offered – permission entry \
         not recognised – installing again usually fixes this)."
            .to_string()
    })?;
    let stream = ask(&screencast, &qh);

    let mut events = Events::default();
    let deadline = Instant::now() + Duration::from_secs(5);
    while events.node.is_none() && events.failed.is_none() && !events.closed {
        queue.roundtrip(&mut events).map_err(|e| format!("lost the screen ({e})"))?;
        if events.node.is_some() || Instant::now() > deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    if let Some(error) = events.failed {
        return Err(format!("KWin couldn't start the recording: {error}"));
    }
    let Some(node) = events.node else {
        return Err("KWin didn't start the recording in time.".into());
    };
    Ok(Capture { conn, _queue: queue, screencast, stream: Some(stream), node })
}

impl Capture {
    /// Ends the stream.
    pub fn close(&mut self) {
        if let Some(stream) = self.stream.take() {
            stream.close();
            self.screencast.destroy();
            let _ = self.conn.flush();
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.close();
    }
}
