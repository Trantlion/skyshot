//! Where the windows are, asked from KWin when window mode starts; and leaving Skyshot's own
//! windows out of recordings.
//!
//! KWin has no plain "list the windows" call for apps, so Skyshot loads a tiny KWin script that
//! reads the window list and sends it back to Skyshot over D-Bus.
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use zbus::blocking::Connection;

const OUR_NAME: &str = "io.github.trantlion.Skyshot";
const OUR_PATH: &str = "/io/github/trantlion/Skyshot";
const SCRIPT_NAME: &str = "skyshot";

/// A window on the current desktop, in KDE's desktop layout (logical pixels).
#[derive(Clone)]
pub struct Win {
    /// KWin's id for the window (for taking its picture)
    pub id: String,
    /// The app it belongs to (for the diagnostic mode)
    pub app: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The script, filled in by KWin. Windows come bottom to top.
const SCRIPT: &str = r#"
const out = [];
const desk = workspace.currentDesktop;
const activity = workspace.currentActivity;
for (const w of workspace.stackingOrder) {
    if (!(w.normalWindow || w.dialog) || w.minimized || w.deleted) continue;
    // Not Skyshot's own (invisible) overlays
    if (w.resourceClass === "skyshot" || w.resourceName === "skyshot") continue;
    if (!w.onAllDesktops && !w.desktops.some(d => d.id === desk.id)) continue;
    if (w.activities.length > 0 && w.activities.indexOf(activity) < 0) continue;
    const g = w.frameGeometry;
    out.push({ id: w.internalId.toString(), x: g.x, y: g.y, w: g.width, h: g.height, name: w.resourceClass });
}
callDBus("io.github.trantlion.Skyshot", "/io/github/trantlion/Skyshot",
         "io.github.trantlion.Skyshot", "Windows", JSON.stringify(out));
"#;

/// Skyshot's own D-Bus address, where the script delivers the list.
pub struct WindowList {
    answers: Receiver<String>,
    /// Skyshot's own address on the bus (also used to stop the follow script)
    service: Connection,
}

struct Mailbox {
    tx: Mutex<Sender<String>>,
}

#[zbus::interface(name = "io.github.trantlion.Skyshot")]
impl Mailbox {
    /// Called by the KWin script with the window list as JSON.
    #[zbus(name = "Windows")]
    fn windows(&self, json: String) {
        if let Ok(tx) = self.tx.lock() {
            let _ = tx.send(json);
        }
    }

    /// Called by the follow script whenever the recorded window moves, changes size, is
    /// minimised or closes. Handed to the main thread.
    #[zbus(name = "Moved")]
    fn moved(&self, json: String) {
        gtk::glib::MainContext::default().invoke(move || {
            if let Some(change) = parse_change(&json) {
                crate::window_changed(change);
            }
        });
    }
}

/// What happened to the window being recorded.
pub enum Change {
    /// Where it is now (logical pixels); `shown` is false while it is minimised
    Moved { x: f64, y: f64, width: f64, height: f64, shown: bool },
    Closed,
}

fn parse_change(json: &str) -> Option<Change> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    if v.get("closed").and_then(|c| c.as_bool()) == Some(true) {
        return Some(Change::Closed);
    }
    let num = |k: &str| v.get(k).and_then(|n| n.as_f64()).unwrap_or(0.0);
    Some(Change::Moved {
        x: num("x"),
        y: num("y"),
        width: num("w"),
        height: num("h"),
        shown: v.get("shown").and_then(|s| s.as_bool()).unwrap_or(true),
    })
}

/// Stays loaded while a window is recorded: tells Skyshot where the window is, so the recording
/// frame can follow it. WINDOW_ID is filled in.
const FOLLOW_SCRIPT: &str = r#"
const id = "WINDOW_ID";
const tell = (what) => callDBus("io.github.trantlion.Skyshot", "/io/github/trantlion/Skyshot",
                                "io.github.trantlion.Skyshot", "Moved", JSON.stringify(what));
for (const w of workspace.stackingOrder) {
    if (w.internalId.toString() !== id) continue;
    const where = () => {
        const g = w.frameGeometry;
        tell({ x: g.x, y: g.y, w: g.width, h: g.height, shown: !w.minimized });
    };
    w.frameGeometryChanged.connect(where);
    w.minimizedChanged.connect(where);
    w.closed.connect(() => tell({ closed: true }));
    where();
}
"#;
const FOLLOW: &str = "follow";

/// Opens Skyshot's D-Bus address. Fails if another Skyshot is already running.
pub fn start() -> zbus::Result<WindowList> {
    let (tx, answers) = channel();
    let service = zbus::blocking::connection::Builder::session()?
        .name(OUR_NAME)?
        .serve_at(OUR_PATH, Mailbox { tx: Mutex::new(tx) })?
        .build()?;
    Ok(WindowList { answers, service })
}

/// Leaves Skyshot's own windows (the recording control) out of videos.
const EXCLUDE_SCRIPT: &str = r#"
let n = 0;
for (const w of workspace.stackingOrder) {
    if (w.resourceClass === "skyshot" || w.resourceName === "skyshot") {
        w.excludeFromCapture = true;
        n++;
    }
}
callDBus("io.github.trantlion.Skyshot", "/io/github/trantlion/Skyshot",
         "io.github.trantlion.Skyshot", "Windows", JSON.stringify({ excluded: n }));
"#;

impl WindowList {
    /// The windows on the current desktop, bottom to top.
    pub fn fetch(&self, conn: &Connection) -> Result<Vec<Win>, String> {
        let json = self.run(conn, SCRIPT, "windows", Duration::from_secs(2))?;
        parse(&json)
    }

    /// Marks Skyshot's own windows so KWin leaves them out of recordings. Returns how many.
    pub fn exclude_own_windows(&self, conn: &Connection) -> Result<u64, String> {
        let json = self.run(conn, EXCLUDE_SCRIPT, "exclude", Duration::from_secs(1))?;
        let answer: serde_json::Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;
        Ok(answer.get("excluded").and_then(|n| n.as_u64()).unwrap_or(0))
    }

    /// Starts telling Skyshot where the window `id` is, until `unfollow`.
    pub fn follow(&self, conn: &Connection, id: &str) -> Result<(), String> {
        let id: String = id.chars().filter(|c| c.is_ascii_hexdigit() || *c == '-' || *c == '{' || *c == '}').collect();
        load_and_run(conn, &FOLLOW_SCRIPT.replace("WINDOW_ID", &id), FOLLOW)
    }

    /// Stops following the recorded window.
    pub fn unfollow(&self) {
        unload(&self.service, FOLLOW);
    }

    /// Runs a KWin script that answers through `callDBus(… "Windows", text)`; returns the text.
    fn run(&self, conn: &Connection, source: &str, name: &str, wait: Duration) -> Result<String, String> {
        while self.answers.try_recv().is_ok() {} // old answers
        load_and_run(conn, source, name)?;
        let answer = self.answers.recv_timeout(wait);
        unload(conn, name);
        answer.map_err(|_| "KWin's script didn't answer.".to_string())
    }
}

/// Calls KWin's script manager.
fn scripting(conn: &Connection, method: &str, args: &[&str]) -> zbus::Result<zbus::message::Message> {
    let (service, path, iface) = ("org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting");
    match args {
        [one] => conn.call_method(Some(service), path, Some(iface), method, &(*one,)),
        [one, two] => conn.call_method(Some(service), path, Some(iface), method, &(*one, *two)),
        _ => conn.call_method(Some(service), path, Some(iface), method, &()),
    }
}

fn unload(conn: &Connection, name: &str) {
    let _ = scripting(conn, "unloadScript", &[format!("{SCRIPT_NAME}-{name}").as_str()]);
}

/// Hands a script to KWin and starts it (it stays loaded until `unload`).
fn load_and_run(conn: &Connection, source: &str, name: &str) -> Result<(), String> {
    // In the home folder: KWin runs outside Skyshot's container and can't see its temp folder.
    let folder = dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("skyshot");
    std::fs::create_dir_all(&folder).map_err(|e| format!("couldn't make {}: {e}", folder.display()))?;
    let file = folder.join(format!("{name}.js"));
    std::fs::write(&file, source).map_err(|e| format!("couldn't write the KWin script: {e}"))?;
    let plugin = format!("{SCRIPT_NAME}-{name}");
    let _ = scripting(conn, "unloadScript", &[plugin.as_str()]);
    let path = file.to_string_lossy().to_string();
    let reply = scripting(conn, "loadScript", &[path.as_str(), plugin.as_str()])
        .map_err(|e| format!("KWin didn't load the script: {e}"))?;
    let id: i32 = reply.body().deserialize().map_err(|e| e.to_string())?;
    if id < 0 {
        return Err("KWin refused the script.".into());
    }
    conn.call_method(
        Some("org.kde.KWin"),
        format!("/Scripting/Script{id}").as_str(),
        Some("org.kde.kwin.Script"),
        "run",
        &(),
    )
    .map_err(|e| format!("KWin didn't run the script: {e}"))?;
    Ok(())
}

fn parse(json: &str) -> Result<Vec<Win>, String> {
    let list: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let num = |v: &serde_json::Value, k: &str| v.get(k).and_then(|n| n.as_f64()).unwrap_or(0.0);
    Ok(list
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|w| {
                    Some(Win {
                        id: w.get("id")?.as_str()?.to_string(),
                        app: w.get("name").and_then(|n| n.as_str()).unwrap_or_default().to_string(),
                        x: num(w, "x"),
                        y: num(w, "y"),
                        width: num(w, "w"),
                        height: num(w, "h"),
                    })
                })
                .filter(|w| w.width > 0.0 && w.height > 0.0)
                .collect()
        })
        .unwrap_or_default())
}
