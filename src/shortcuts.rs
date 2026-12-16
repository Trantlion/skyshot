//! Global shortcuts through KDE's shortcut service (kglobalaccel), so they work everywhere
//! and show up in System Settings → Shortcuts under "Skyshot".
use zbus::MatchRule;
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type as MessageType;

use crate::keys;

const SERVICE: &str = "org.kde.kglobalaccel";
const PATH: &str = "/kglobalaccel";
const IFACE: &str = "org.kde.KGlobalAccel";

/// Our name in KDE's shortcut list.
const COMPONENT: &str = "skyshot";
const COMPONENT_NAME: &str = "Skyshot";

/// Action: all screens in one picture (Super + Shift + 3).
pub const EVERYTHING: &str = "capture-everything";
/// Action: drag an area (Super + Shift + 4).
pub const AREA: &str = "capture-area";
/// Action: record the whole screen; again to stop (Super + Shift + 5).
pub const RECORD_SCREEN: &str = "record-screen";
/// Action: record an area or a window; again to stop (Super + Shift + 6).
pub const RECORD_AREA: &str = "record-area";

/// Action: open Skyshot Settings from anywhere (Super + Shift + 1).
pub const OPEN_SETTINGS: &str = "open-settings";

/// Skyshot's shortcuts: action, name in System Settings, digit for Super + Shift + <digit>.
pub const ACTIONS: [(&str, &str, u32); 5] = [
    (OPEN_SETTINGS, "Open Skyshot Settings", 1),
    (EVERYTHING, "Screenshot of everything", 3),
    (AREA, "Screenshot of an area or a window", 4),
    (RECORD_SCREEN, "Record the whole screen (again to stop)", 5),
    (RECORD_AREA, "Record an area or a window (again to stop)", 6),
];

/// Tells KDE about the shortcuts. KDE remembers them; if the user changed one in System
/// Settings, theirs wins.
pub fn register(conn: &Connection) -> zbus::Result<()> {
    for (action, friendly, digit) in ACTIONS {
        let id = action_id(action, friendly);
        conn.call_method(Some(SERVICE), PATH, Some(IFACE), "doRegister", &(&id,))?;
        let active = set_keys(conn, &id, &keys::super_shift_digit(digit))?;
        if active.is_empty() {
            println!(
                "Skyshot: KDE gave no keys to “{friendly}” – another app may already use \
                 Super + Shift + {digit}. Check System Settings → Shortcuts → Skyshot."
            );
        } else {
            let names: Vec<String> = active.iter().map(|k| keys::name(*k)).collect();
            println!("Skyshot: “{friendly}” is on {}", names.join(" or "));
        }
    }
    Ok(())
}

/// Tells KDE that Skyshot has stopped, so its shortcuts can be removed in System Settings.
pub fn set_inactive(conn: &Connection) {
    for (action, friendly, _) in ACTIONS {
        let id = action_id(action, friendly);
        let _ = conn.call_method(Some(SERVICE), PATH, Some(IFACE), "setInactive", &(&id,));
    }
}

/// Waits for shortcuts and calls `on_press` with the action's name. Runs until the connection ends.
pub fn listen(conn: &Connection, mut on_press: impl FnMut(&str)) -> zbus::Result<()> {
    let rule = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .interface("org.kde.kglobalaccel.Component")?
        .member("globalShortcutPressed")?
        .build();
    for msg in MessageIterator::for_match_rule(rule, conn, Some(16))? {
        let msg = msg?;
        let body = msg.body();
        let Ok((component, action, _when)) = body.deserialize::<(String, String, i64)>() else {
            continue;
        };
        if component == COMPONENT {
            on_press(&action);
        }
    }
    Ok(())
}

fn action_id(action: &str, friendly: &str) -> Vec<String> {
    vec![
        COMPONENT.to_string(),
        action.to_string(),
        COMPONENT_NAME.to_string(),
        friendly.to_string(),
    ]
}

/// Makes `keys` the active shortcut (unless the user chose their own) and the default
/// (what "Use default" in System Settings goes back to). Returns the keys KDE actually uses.
fn set_keys(conn: &Connection, id: &[String], keys: &[i32]) -> zbus::Result<Vec<i32>> {
    const IS_DEFAULT: u32 = 1;
    const SET_PRESENT: u32 = 2;
    // Newer KDE: a list of key sequences, each four keys long.
    let seqs: Vec<(Vec<i32>,)> = keys.iter().map(|k| (vec![*k, 0, 0, 0],)).collect();
    match conn.call_method(Some(SERVICE), PATH, Some(IFACE), "setShortcutKeys", &(id, &seqs, SET_PRESENT)) {
        Ok(reply) => {
            let body = reply.body();
            let got: Vec<(Vec<i32>,)> = body.deserialize()?;
            conn.call_method(Some(SERVICE), PATH, Some(IFACE), "setShortcutKeys", &(id, &seqs, IS_DEFAULT))?;
            Ok(got.into_iter().filter_map(|(s,)| s.first().copied()).filter(|k| *k != 0).collect())
        }
        Err(_) => {
            // Older KDE: a plain list of keys.
            let list: Vec<i32> = keys.to_vec();
            let reply = conn.call_method(Some(SERVICE), PATH, Some(IFACE), "setShortcut", &(id, &list, SET_PRESENT))?;
            let body = reply.body();
            let got: Vec<i32> = body.deserialize()?;
            conn.call_method(Some(SERVICE), PATH, Some(IFACE), "setShortcut", &(id, &list, IS_DEFAULT))?;
            Ok(got.into_iter().filter(|k| *k != 0).collect())
        }
    }
}

// ---------- For Skyshot Settings → Keyboard shortcuts ----------

fn id_of(action: &str) -> Vec<String> {
    let friendly = ACTIONS.iter().find(|(a, _, _)| *a == action).map(|(_, f, _)| *f).unwrap_or(action);
    action_id(action, friendly)
}

/// The default keys of an action (Super + Shift + its digit, in both of KDE's spellings).
pub fn default_keys(action: &str) -> Vec<i32> {
    ACTIONS
        .iter()
        .find(|(a, _, _)| *a == action)
        .map(|(_, _, digit)| keys::super_shift_digit(*digit))
        .unwrap_or_default()
}

/// The keys an action is on now (empty: none).
pub fn current(conn: &Connection, action: &str) -> Vec<i32> {
    let id = id_of(action);
    if let Ok(reply) = conn.call_method(Some(SERVICE), PATH, Some(IFACE), "shortcutKeys", &(&id,))
        && let Ok(seqs) = reply.body().deserialize::<Vec<(Vec<i32>,)>>()
    {
        return seqs.into_iter().filter_map(|(s,)| s.first().copied()).filter(|k| *k != 0).collect();
    }
    // Older KDE
    conn.call_method(Some(SERVICE), PATH, Some(IFACE), "shortcut", &(&id,))
        .ok()
        .and_then(|reply| reply.body().deserialize::<Vec<i32>>().ok())
        .map(|k| k.into_iter().filter(|k| *k != 0).collect())
        .unwrap_or_default()
}

/// Puts an action on new keys (as System Settings does; it shows there too).
pub fn change(conn: &Connection, action: &str, codes: &[i32]) -> Result<(), String> {
    let id = id_of(action);
    let seqs: Vec<(Vec<i32>,)> = codes.iter().map(|k| (vec![*k, 0, 0, 0],)).collect();
    if conn.call_method(Some(SERVICE), PATH, Some(IFACE), "setForeignShortcutKeys", &(&id, &seqs)).is_ok() {
        return Ok(());
    }
    conn.call_method(Some(SERVICE), PATH, Some(IFACE), "setForeignShortcut", &(&id, &codes.to_vec()))
        .map(|_| ())
        .map_err(|e| format!("KDE didn't take the new shortcut: {e}"))
}

/// Who else uses these keys: None if they are free, otherwise a name for the help line, like
/// "Spectacle (“Capture rectangular region”)". Skyshot's own `action` doesn't count.
pub fn used_by(conn: &Connection, action: &str, codes: &[i32]) -> Option<String> {
    for code in codes {
        let seq = (vec![*code, 0, 0, 0],);
        // Who has it (KDE 6 spelling of a shortcut entry; then the older one)
        type Info6 = (String, String, String, String, String, String, Vec<i32>, Vec<i32>);
        type Info6b = (String, String, String, String, String, String, Vec<(Vec<i32>,)>, Vec<(Vec<i32>,)>);
        let mut owners: Option<Vec<(String, String, String, String)>> = None;
        if let Ok(reply) = conn.call_method(Some(SERVICE), PATH, Some(IFACE), "globalShortcutsByKey", &(&seq, 0i32)) {
            let body = reply.body();
            if let Ok(list) = body.deserialize::<Vec<Info6>>() {
                owners = Some(list.into_iter().map(|i| (i.0, i.1, i.2, i.3)).collect());
            } else if let Ok(list) = body.deserialize::<Vec<Info6b>>() {
                owners = Some(list.into_iter().map(|i| (i.0, i.1, i.2, i.3)).collect());
            }
        }
        match owners {
            Some(list) => {
                // (action, its name, app, app's name)
                if let Some((_, friendly, _, app)) =
                    list.into_iter().find(|(a, _, component, _)| !(component == COMPONENT && a == action))
                {
                    return Some(if friendly.is_empty() { app } else { format!("{app} (“{friendly}”)") });
                }
            }
            None => {
                // Can't ask who: at least whether it's free
                let free = conn
                    .call_method(Some(SERVICE), PATH, Some(IFACE), "isGlobalShortcutAvailable", &(&seq, COMPONENT))
                    .ok()
                    .and_then(|r| r.body().deserialize::<bool>().ok())
                    .unwrap_or(true);
                let ours = current(conn, action).contains(code);
                if !free && !ours {
                    return Some("another app or KDE".into());
                }
            }
        }
    }
    None
}

/// While a new shortcut is typed in Settings, KDE's shortcuts must not fire (Super + Shift + 3
/// would take a picture instead of being typed).
pub fn block(conn: &Connection, blocked: bool) {
    let _ = conn.call_method(Some(SERVICE), PATH, Some(IFACE), "blockGlobalShortcuts", &(blocked,));
}
