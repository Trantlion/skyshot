//! Which key code KDE expects for "Super + Shift + 3" on the user's keyboard layout.
//!
//! When Shift turns a key into another symbol, KDE drops the Shift: on a German keyboard, for example,
//! Super + Shift + 3 arrives as "Meta+§", on a US keyboard as "Meta+#". So we look up what
//! Shift + 3 types on the user's first layout (from KDE's keyboard settings).
use xkbcommon::xkb;

// Qt key codes (what KDE stores for a shortcut)
pub const META: i32 = 0x1000_0000;
pub const SHIFT: i32 = 0x0200_0000;
pub const CTRL: i32 = 0x0400_0000;
pub const ALT: i32 = 0x0800_0000;

/// Key codes for Super + Shift + <digit>: the plain one, plus the symbol version for this layout.
pub fn super_shift_digit(digit: u32) -> Vec<i32> {
    let mut keys = vec![META | SHIFT | (0x30 + digit as i32)];
    if let Some(symbol) = shifted_digit(digit) {
        let code = META | symbol;
        if !keys.contains(&code) {
            keys.push(code);
        }
    }
    keys
}

/// The Qt key of what Shift + <digit> types on the first keyboard layout, e.g. § or #.
fn shifted_digit(digit: u32) -> Option<i32> {
    let (layout, variant) = kde_layout();
    let ctx = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    let none = String::new(); // rules and model: the defaults
    let keymap = xkb::Keymap::new_from_names(&ctx, &none, &none, &layout, &variant, None, xkb::COMPILE_NO_FLAGS)?;
    // Linux key numbers: 1 → 2 … 9 → 10, 0 → 11; keymaps count 8 higher.
    let evdev = if digit == 0 { 11 } else { digit + 1 };
    let syms = keymap.key_get_syms_by_level(xkb::Keycode::new(evdev + 8), 0, 1);
    let sym = syms.first()?.raw();
    // Latin-1 symbols have the same number in Qt (letters as capitals).
    match sym {
        0x61..=0x7a => Some(sym as i32 - 0x20),
        0x21..=0x7e | 0xa0..=0xff => Some(sym as i32),
        _ => None,
    }
}

/// First layout and variant from KDE's keyboard settings; "us" if there are none.
fn kde_layout() -> (String, String) {
    let file = dirs::config_dir().map(|d| d.join("kxkbrc"));
    let text = file.and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
    let first = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key))
            .and_then(|v| v.split(',').next())
            .map(|v| v.trim().to_string())
            .unwrap_or_default()
    };
    let layout = first("LayoutList=");
    let variant = first("VariantList=");
    if layout.is_empty() {
        (std::env::var("XKB_DEFAULT_LAYOUT").unwrap_or_else(|_| "us".into()), String::new())
    } else {
        (layout, variant)
    }
}

/// "Super + Shift + 3" from a Qt key code (terminal, help lines).
pub fn name(code: i32) -> String {
    caps(code).join(" + ")
}

/// The parts of a shortcut as key caps: modifiers first, then the key ("Super", "Shift", "3").
pub fn caps(code: i32) -> Vec<String> {
    let mut parts = Vec::new();
    for (flag, label) in [(META, "Super"), (CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift")] {
        if code & flag != 0 {
            parts.push(label.to_string());
        }
    }
    let key = code & !(META | CTRL | ALT | SHIFT | KEYPAD);
    if key != 0 {
        parts.push(key_label(key));
    }
    parts
}

/// Of the codes KDE keeps for one shortcut, the one to show: the one with Shift if there is
/// one ("Super + Shift + 3" rather than "Super + §").
pub fn preferred(codes: &[i32]) -> Option<i32> {
    codes.iter().copied().find(|c| c & SHIFT != 0).or_else(|| codes.first().copied())
}

/// Qt's keypad flag (ignored for the label)
const KEYPAD: i32 = 0x2000_0000;

/// Qt codes of keys that aren't characters, and their names on a key cap.
const SPECIAL: &[(i32, &str)] = &[
    (0x0100_0001, "Tab"),
    (0x0100_0003, "Backspace"),
    (0x0100_0006, "Insert"),
    (0x0100_0007, "Delete"),
    (0x0100_0008, "Pause"),
    (0x0100_0009, "Print"),
    (0x0100_0010, "Home"),
    (0x0100_0011, "End"),
    (0x0100_0012, "←"),
    (0x0100_0013, "↑"),
    (0x0100_0014, "→"),
    (0x0100_0015, "↓"),
    (0x0100_0016, "Page Up"),
    (0x0100_0017, "Page Down"),
];

fn key_label(key: i32) -> String {
    if let Some((_, name)) = SPECIAL.iter().find(|(k, _)| *k == key) {
        return name.to_string();
    }
    // F1 … F35
    if (0x0100_0030..=0x0100_0052).contains(&key) {
        return format!("F{}", key - 0x0100_0030 + 1);
    }
    if key == 0x20 {
        return "Space".into();
    }
    match char::from_u32(key as u32) {
        Some(c) if !c.is_control() => c.to_uppercase().to_string(),
        _ => format!("key {key:#x}"),
    }
}

/// The Qt code of a key as GTK names it (without modifiers); None for keys a shortcut can't use
/// (modifiers themselves, Esc, Enter …).
pub fn qt_key(keyval: gtk::gdk::Key) -> Option<i32> {
    use gtk::gdk::Key;
    let named: &[(Key, i32)] = &[
        (Key::Tab, 0x0100_0001),
        (Key::BackSpace, 0x0100_0003),
        (Key::Insert, 0x0100_0006),
        (Key::Delete, 0x0100_0007),
        (Key::Pause, 0x0100_0008),
        (Key::Print, 0x0100_0009),
        (Key::Home, 0x0100_0010),
        (Key::End, 0x0100_0011),
        (Key::Left, 0x0100_0012),
        (Key::Up, 0x0100_0013),
        (Key::Right, 0x0100_0014),
        (Key::Down, 0x0100_0015),
        (Key::Page_Up, 0x0100_0016),
        (Key::Page_Down, 0x0100_0017),
    ];
    if let Some((_, code)) = named.iter().find(|(k, _)| *k == keyval) {
        return Some(*code);
    }
    use gtk::glib::translate::IntoGlib;
    let raw = keyval.into_glib();
    if (Key::F1.into_glib()..=Key::F35.into_glib()).contains(&raw) {
        return Some(0x0100_0030 + (raw - Key::F1.into_glib()) as i32);
    }
    let c = keyval.to_unicode()?;
    if c.is_control() {
        return None;
    }
    // Qt keeps letters as capitals
    let c = c.to_uppercase().next().unwrap_or(c);
    Some(c as i32)
}

/// Is this key only a modifier (Shift, Ctrl, Alt, Super …)?
pub fn is_modifier(keyval: gtk::gdk::Key) -> bool {
    use gtk::gdk::Key;
    [
        Key::Shift_L,
        Key::Shift_R,
        Key::Control_L,
        Key::Control_R,
        Key::Alt_L,
        Key::Alt_R,
        Key::Meta_L,
        Key::Meta_R,
        Key::Super_L,
        Key::Super_R,
        Key::Hyper_L,
        Key::Hyper_R,
        Key::ISO_Level3_Shift,
        Key::Caps_Lock,
        Key::Num_Lock,
    ]
    .contains(&keyval)
}

/// The modifiers held, as Qt flags.
pub fn qt_modifiers(state: gtk::gdk::ModifierType) -> i32 {
    use gtk::gdk::ModifierType as M;
    let mut code = 0;
    if state.intersects(M::SUPER_MASK | M::META_MASK) {
        code |= META;
    }
    if state.contains(M::CONTROL_MASK) {
        code |= CTRL;
    }
    if state.contains(M::ALT_MASK) {
        code |= ALT;
    }
    if state.contains(M::SHIFT_MASK) {
        code |= SHIFT;
    }
    code
}

/// The codes KDE should keep for a pressed shortcut. `keyval` is what the key typed with the
/// held modifiers, `plain` what it types without Shift. Like Skyshot's defaults: when Shift
/// changes the symbol, both "Super + Shift + 7" and "Super + /" (KDE drops the Shift there).
pub fn pressed(modifiers: i32, keyval: gtk::gdk::Key, plain: Option<gtk::gdk::Key>) -> Option<Vec<i32>> {
    let typed = qt_key(keyval)?;
    if modifiers & SHIFT != 0
        && let Some(plain) = plain.and_then(qt_key)
        && plain != typed
    {
        return Some(vec![modifiers | plain, (modifiers & !SHIFT) | typed]);
    }
    Some(vec![modifiers | typed])
}

/// A shortcut needs Super, Ctrl or Alt.
pub fn has_main_modifier(code: i32) -> bool {
    code & (META | CTRL | ALT) != 0
}
