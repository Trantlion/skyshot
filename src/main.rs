//! Skyshot – the part that runs in the background.
//!
//! Started with --settings it is Skyshot Settings instead (settings.rs).
//!
//! Super + Shift + 1 opens Settings, Super + Shift + 3 saves a picture of all screens, Super + Shift + 4 an area or a window;
//! Super + Shift + 5 records a whole screen, Super + Shift + 6 an area or a window. Everything goes
//! straight to the Desktop. While recording: the control (top centre) and a quiet line around what
//! is recorded, both left out of the video. Run it in a terminal; it says what it does.
mod blur;
mod capture;
mod config;
mod control;
mod frame;
mod icons;
mod keys;
mod overlay;
mod record;
mod save;
mod screencast;
mod settings;
mod shortcuts;
mod sound;
mod windows;

use std::cell::{Cell, RefCell};
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gtk::glib;
use gtk::prelude::*;
use zbus::blocking::Connection;

thread_local! {
    /// The overlay on every screen, made once at the start (invisible until needed).
    static OVERLAYS: RefCell<Option<overlay::Overlays>> = const { RefCell::new(None) };
    /// The video being recorded (Super + Shift + 5 starts and stops it)
    static RECORDING: RefCell<Option<record::Recording>> = const { RefCell::new(None) };
    /// The recording control (time and Stop) while a video records or is being saved
    static CONTROL: RefCell<Option<control::Control>> = const { RefCell::new(None) };
    /// The quiet line around what is being recorded
    static FRAME: RefCell<Option<frame::Frame>> = const { RefCell::new(None) };
    /// The window being recorded is followed (its frame moves with it)
    static FOLLOWING: Cell<bool> = const { Cell::new(false) };
    /// A recording is about to start (the control is on its way)
    static STARTING: Cell<bool> = const { Cell::new(false) };
    /// Skyshot's D-Bus address, where KWin delivers the window list (window mode).
    static WINDOW_LIST: RefCell<Option<Rc<windows::WindowList>>> = const { RefCell::new(None) };
}

/// The area overlay is open: other shortcuts wait.
fn choosing() -> bool {
    OVERLAYS.with_borrow(|o| o.as_ref().is_some_and(|o| o.is_active()))
}

fn main() -> ExitCode {
    // Skyshot Settings: the same program, its own window (launcher, or Super + Shift + 1)
    if std::env::args().any(|a| a == "--settings") {
        return settings::run();
    }
    let conn = match Connection::session() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Skyshot: can't reach the desktop session ({e}).");
            return ExitCode::FAILURE;
        }
    };
    // Only in KDE's Desktop Mode (KWin running). Elsewhere, e.g. in Game Mode, end quietly.
    if !kwin_is_running(&conn) {
        println!("Skyshot: not in KDE's Desktop Mode, nothing to do.");
        return ExitCode::SUCCESS;
    }
    // Only one Skyshot at a time: the first one owns Skyshot's D-Bus address.
    let window_list = match windows::start() {
        Ok(list) => list,
        Err(zbus::Error::NameTaken) => {
            println!("Skyshot: already running.");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("Skyshot: can't open its D-Bus address ({e}).");
            return ExitCode::FAILURE;
        }
    };
    WINDOW_LIST.set(Some(Rc::new(window_list)));

    // Skyshot's windows are called "skyshot" for KDE (so window mode can leave them out).
    glib::set_prgname(Some("skyshot"));
    if let Err(e) = gtk::init() {
        eprintln!("Skyshot: can't show anything on screen ({e}).");
        return ExitCode::FAILURE;
    }
    load_css();
    sound::init();
    OVERLAYS.set(Some(overlay::prepare()));

    if let Err(e) = shortcuts::register(&conn) {
        eprintln!("Skyshot: couldn't set up the shortcuts: {e}");
        return ExitCode::FAILURE;
    }
    println!("Skyshot: ready. Press Super + Shift + 3, 4, 5 or 6. (Ctrl + C here stops Skyshot.)");

    // Shortcuts arrive on their own thread and are handled on the main one (where the screen is).
    let listener = conn.clone();
    std::thread::spawn(move || {
        let worker = listener.clone();
        let result = shortcuts::listen(&listener, |action| {
            let (action, conn) = (action.to_string(), worker.clone());
            glib::idle_add_once(move || on_shortcut(&conn, &action));
        });
        if let Err(e) = result {
            eprintln!("Skyshot: stopped listening for shortcuts: {e}");
        }
    });

    // Ctrl + C (or the system stopping Skyshot): tell KDE we're gone, then end.
    let main_loop = glib::MainLoop::new(None, false);
    watch_for_stop(&main_loop, conn.clone());
    main_loop.run();
    ExitCode::SUCCESS
}

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_stop_signal(_: libc::c_int) {
    STOP.store(true, Ordering::SeqCst);
}

/// Ctrl + C and the system's "please stop" only set a flag; the main loop checks it 5× a second.
fn watch_for_stop(main_loop: &glib::MainLoop, conn: Connection) {
    let handler = on_stop_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
    unsafe {
        libc::signal(libc::SIGINT, handler);
        libc::signal(libc::SIGTERM, handler);
    }
    let main_loop = main_loop.clone();
    glib::timeout_add_local(Duration::from_millis(200), move || {
        if !STOP.load(Ordering::SeqCst) {
            return glib::ControlFlow::Continue;
        }
        // A running recording is finished and saved first.
        if let Some(recording) = RECORDING.take() {
            match recording.stop() {
                Ok((path, _)) => println!("Skyshot: saved {}", path.display()),
                Err(e) => eprintln!("Skyshot: the recording couldn't be saved: {e}"),
            }
        }
        close_control_and_frame();
        shortcuts::set_inactive(&conn);
        println!("Skyshot: stopped.");
        main_loop.quit();
        glib::ControlFlow::Break
    });
}

/// KWin (KDE's window manager) is on the session bus.
fn kwin_is_running(conn: &Connection) -> bool {
    conn.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "NameHasOwner",
        &("org.kde.KWin",),
    )
    .ok()
    .and_then(|reply| reply.body().deserialize::<bool>().ok())
    .unwrap_or(false)
}

/// Starts this program again (with `args`) as a process of its own, which keeps running when this
/// one ends. Used for Settings (from the background part) and the background part (from Settings).
fn spawn_self(args: &[&str]) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    let exe = std::env::current_exe()?;
    let mut command = std::process::Command::new(exe);
    command.args(args);
    // Its own session: not stopped together with whatever started it.
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = command.spawn()?;
    // Collected when it ends, so it doesn't linger as a finished process.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn load_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(include_str!("style.css"));
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
}

fn on_shortcut(conn: &Connection, action: &str) {
    match action {
        shortcuts::EVERYTHING => take_everything(conn),
        shortcuts::AREA => take_area(conn),
        shortcuts::RECORD_SCREEN => toggle_screen_recording(conn),
        shortcuts::RECORD_AREA => toggle_area_recording(conn),
        shortcuts::OPEN_SETTINGS => {
            if let Err(e) = spawn_self(&["--settings"]) {
                eprintln!("Skyshot: couldn't open Settings: {e}");
            }
        }
        _ => {}
    }
}

/// Super + Shift + 3: all screens in one picture, straight to the Desktop.
fn take_everything(conn: &Connection) {
    if choosing() {
        return;
    }
    let started = std::time::Instant::now();
    let pointer = config::Config::load().shot_pointer;
    let picture = match capture::everything(conn, pointer) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Skyshot: no picture taken. {e}");
            return;
        }
    };
    // The picture is taken: the shutter plays now, while the file is being written.
    sound::shutter();
    let taken_ms = started.elapsed().as_millis();
    save_and_report(&picture, &format!("taken in {taken_ms} ms"));
}

/// Super + Shift + 4: the screen freezes; the dragged area is saved when the mouse is let go.
/// Space before dragging: window mode, a click saves that window.
fn take_area(conn: &Connection) {
    if choosing() {
        return;
    }
    let started = std::time::Instant::now();
    let picture = match capture::everything(conn, false) {
        Ok(p) => Rc::new(p),
        Err(e) => {
            eprintln!("Skyshot: can't freeze the screen. {e}");
            return;
        }
    };
    let frozen_ms = started.elapsed().as_millis();
    let whole = picture.clone();
    let (for_list, for_done) = (conn.clone(), conn.clone());
    let list = WINDOW_LIST.with_borrow(|l| l.clone());
    let list_windows = move || match &list {
        Some(list) => list.fetch(&for_list).unwrap_or_else(|e| {
            eprintln!("Skyshot: no window list. {e}");
            Vec::new()
        }),
        None => Vec::new(),
    };
    let done = move |choice: Option<overlay::Choice>| match choice {
        Some(overlay::Choice::Area(a)) => {
            sound::shutter();
            let part = whole.crop(a.x, a.y, a.width, a.height);
            save_and_report(&part, &format!("screen frozen in {frozen_ms} ms"));
        }
        Some(overlay::Choice::Window(win)) => {
            let started = std::time::Instant::now();
            let config = config::Config::load();
            match capture::window(&for_done, &win.id, config.window_shadow, config.shot_pointer) {
                Ok(picture) => {
                    sound::shutter();
                    save_and_report(&picture, &format!("window taken in {} ms", started.elapsed().as_millis()));
                }
                Err(e) => eprintln!("Skyshot: no picture of the window. {e}"),
            }
        }
        _ => println!("Skyshot: cancelled, nothing saved."),
    };
    let opened = OVERLAYS.with_borrow(|o| o.as_ref().is_some_and(|o| o.choose(&picture, list_windows, done)));
    if !opened {
        eprintln!("Skyshot: no screens found to show the overlay on.");
    }
}

/// Super + Shift + 5: starts recording a whole screen, or stops and saves the running recording.
/// With several screens the user clicks the one to record first.
fn toggle_screen_recording(conn: &Connection) {
    if STARTING.get() {
        return;
    }
    if RECORDING.with_borrow(|r| r.is_some()) {
        stop_recording();
        return;
    }
    // Still saving the last one, or choosing something
    if CONTROL.with_borrow(|c| c.is_some()) || choosing() {
        return;
    }
    let monitors: Vec<gtk::gdk::Monitor> = gtk::gdk::Display::default()
        .map(|d| {
            let model = d.monitors();
            (0..model.n_items()).filter_map(|i| model.item(i).and_downcast::<gtk::gdk::Monitor>()).collect()
        })
        .unwrap_or_default();
    match monitors.len() {
        0 => eprintln!("Skyshot: no screen to record."),
        1 => record_screen(conn, monitors[0].clone()),
        _ => {
            // Several screens: freeze them and let the user click one.
            let picture = match capture::everything(conn, false) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("Skyshot: can't freeze the screens. {e}");
                    return;
                }
            };
            let for_choice = conn.clone();
            let opened = OVERLAYS.with_borrow(|o| {
                o.as_ref().is_some_and(|o| {
                    o.choose_screen(&picture, move |choice| match choice {
                        Some(overlay::Choice::Screen(monitor)) => record_screen(&for_choice, monitor),
                        _ => println!("Skyshot: cancelled, nothing recorded."),
                    })
                })
            });
            if !opened {
                record_screen(conn, monitors[0].clone());
            }
        }
    }
}

/// A whole screen, with the control at its top centre.
fn record_screen(conn: &Connection, monitor: gtk::gdk::Monitor) {
    let g = monitor.geometry();
    let region = record::Region {
        x: g.x(),
        y: g.y(),
        width: g.width() as u32,
        height: g.height() as u32,
        scale: monitor.scale(),
    };
    let what = format!(
        "screen {} ({} × {} at {}×)",
        monitor.connector().map(|c| c.to_string()).unwrap_or_default(),
        region.width,
        region.height,
        region.scale
    );
    let rect = frame::Rect { x: g.x() as f64, y: g.y() as f64, width: g.width() as f64, height: g.height() as f64 };
    start_recording(conn, record::Source::Region(region), monitor, rect, what);
}

/// Super + Shift + 6: drag an area (or Space and click a window), then it records; the same
/// shortcut, Super + Shift + 5 or Stop ends it.
fn toggle_area_recording(conn: &Connection) {
    if STARTING.get() {
        return;
    }
    if RECORDING.with_borrow(|r| r.is_some()) {
        stop_recording();
        return;
    }
    if CONTROL.with_borrow(|c| c.is_some()) || choosing() {
        return;
    }
    let picture = match capture::everything(conn, false) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Skyshot: can't freeze the screen. {e}");
            return;
        }
    };
    let (for_list, for_done) = (conn.clone(), conn.clone());
    let list = WINDOW_LIST.with_borrow(|l| l.clone());
    let list_windows = move || match &list {
        Some(list) => list.fetch(&for_list).unwrap_or_else(|e| {
            eprintln!("Skyshot: no window list. {e}");
            Vec::new()
        }),
        None => Vec::new(),
    };
    let done = move |choice: Option<overlay::Choice>| match choice {
        Some(overlay::Choice::Area(a)) => {
            let r = a.logical;
            let region = record::Region {
                x: r.x.round() as i32,
                y: r.y.round() as i32,
                width: r.width.round().max(1.0) as u32,
                height: r.height.round().max(1.0) as u32,
                scale: a.scale,
            };
            let what = format!("an area ({} × {})", a.width, a.height);
            let rect = frame::Rect { x: r.x, y: r.y, width: r.width, height: r.height };
            start_recording(&for_done, record::Source::Region(region), a.monitor, rect, what);
        }
        Some(overlay::Choice::Window(win)) => {
            let Some(monitor) = monitor_at(win.x + win.width / 2.0, win.y + win.height / 2.0) else {
                eprintln!("Skyshot: the window isn't on any screen.");
                return;
            };
            let rect = frame::Rect { x: win.x, y: win.y, width: win.width, height: win.height };
            let what = format!("a window ({})", win.app);
            start_recording(&for_done, record::Source::Window(win.id), monitor, rect, what);
        }
        _ => println!("Skyshot: cancelled, nothing recorded."),
    };
    let opened = OVERLAYS.with_borrow(|o| o.as_ref().is_some_and(|o| o.choose(&picture, list_windows, done)));
    if !opened {
        eprintln!("Skyshot: no screens found to show the overlay on.");
    }
}

/// The screen with this point of the desktop (logical pixels).
fn monitor_at(x: f64, y: f64) -> Option<gtk::gdk::Monitor> {
    let display = gtk::gdk::Display::default()?;
    let model = display.monitors();
    let monitors: Vec<gtk::gdk::Monitor> =
        (0..model.n_items()).filter_map(|i| model.item(i).and_downcast::<gtk::gdk::Monitor>()).collect();
    monitors
        .iter()
        .find(|m| {
            let g = m.geometry();
            x >= g.x() as f64 && x < (g.x() + g.width()) as f64 && y >= g.y() as f64 && y < (g.y() + g.height()) as f64
        })
        .or(monitors.first())
        .cloned()
}

/// Starts recording: the control (top centre of `monitor`) and the quiet line around `rect` appear
/// first; once KWin shows them, they are left out of the video and the recording starts.
fn start_recording(conn: &Connection, source: record::Source, monitor: gtk::gdk::Monitor, rect: frame::Rect, what: String) {
    STARTING.set(true);
    CONTROL.set(Some(control::show(&monitor, stop_recording)));
    FRAME.set(Some(frame::show(rect)));
    let scale = monitor.scale();
    let conn = conn.clone();
    glib::timeout_add_local_once(Duration::from_millis(150), move || {
        match WINDOW_LIST.with_borrow(|l| l.as_ref().map(|l| l.exclude_own_windows(&conn))) {
            Some(Ok(n)) if n > 0 => {}
            Some(Ok(_)) => eprintln!("Skyshot: KWin didn't find the recording control; it may show in the video."),
            Some(Err(e)) => eprintln!("Skyshot: the recording control may show in the video ({e})."),
            None => {}
        }
        let pixels = ((rect.width * scale).round() as u32, (rect.height * scale).round() as u32);
        match record::start(&source, pixels) {
            Ok(recording) => {
                RECORDING.set(Some(recording));
                // A window: its line follows it when it moves.
                if let record::Source::Window(id) = &source {
                    match WINDOW_LIST.with_borrow(|l| l.as_ref().map(|l| l.follow(&conn, id))) {
                        Some(Ok(())) => FOLLOWING.set(true),
                        Some(Err(e)) => eprintln!("Skyshot: the line won't follow the window ({e})."),
                        None => {}
                    }
                }
                CONTROL.with_borrow(|c| {
                    if let Some(c) = c {
                        c.started();
                    }
                });
                println!("Skyshot: recording {what}. Stop, or the shortcut again.");
            }
            Err(e) => {
                eprintln!("Skyshot: no recording. {e}");
                close_control_and_frame();
            }
        }
        STARTING.set(false);
    });
}

/// Takes the control and the line away (and stops following a window).
fn close_control_and_frame() {
    if let Some(c) = CONTROL.take() {
        c.close();
    }
    if let Some(f) = FRAME.take() {
        f.close();
    }
    if FOLLOWING.replace(false) {
        WINDOW_LIST.with_borrow(|l| {
            if let Some(l) = l {
                l.unfollow();
            }
        });
    }
}

/// The recorded window moved, was minimised or closed (KWin tells us while it is recorded).
pub fn window_changed(change: windows::Change) {
    if !FOLLOWING.get() {
        return;
    }
    match change {
        windows::Change::Moved { x, y, width, height, shown } => FRAME.with_borrow(|f| {
            if let Some(f) = f {
                f.move_to(frame::Rect { x, y, width, height });
                f.set_shown(shown);
            }
        }),
        windows::Change::Closed => {
            println!("Skyshot: the recorded window was closed.");
            stop_recording();
        }
    }
}

/// Stop (in the control) or the shortcut again: the video is finished and saved.
fn stop_recording() {
    let Some(recording) = RECORDING.take() else { return };
    // The line goes at once; the control stays for "Saving…".
    if let Some(f) = FRAME.take() {
        f.close();
    }
    CONTROL.with_borrow(|c| {
        if let Some(c) = c {
            c.saving();
        }
    });
    // Let "Saving…" show before the file is finished (that holds Skyshot up for a moment).
    glib::timeout_add_local_once(Duration::from_millis(60), move || {
        match recording.stop() {
            Ok((path, length)) => println!("Skyshot: saved {} ({} s)", path.display(), length.as_secs()),
            Err(e) => eprintln!("Skyshot: the recording couldn't be saved: {e}"),
        }
        close_control_and_frame();
    });
}

fn save_and_report(picture: &capture::Picture, timing: &str) {
    let started = std::time::Instant::now();
    match save::picture(picture) {
        Ok(path) => println!(
            "Skyshot: saved {} ({} × {}; {timing}, saved in {} ms)",
            path.display(),
            picture.width,
            picture.height,
            started.elapsed().as_millis()
        ),
        Err(e) => eprintln!("Skyshot: the picture couldn't be saved: {e}"),
    }
}
