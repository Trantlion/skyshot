//! Settings → Keyboard shortcuts.
//!
//! Click a shortcut, press the new keys: the field shows them with a round ✓ (or turns red and
//! says who already uses them). ✓ or Enter saves, Esc or clicking elsewhere keeps the old one.
//! The change goes through KDE's shortcut service, so System Settings → Shortcuts shows it too,
//! and the background part simply receives the action on the new keys.
use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{Align, Box as GtkBox, Button, Label, Orientation, gdk, glib};
use zbus::blocking::Connection;

use super::{KeyGrab, KeyPress, add, ask, desc_of, group, row, secondary};
use crate::keys;
use crate::shortcuts::{self, AREA, EVERYTHING, OPEN_SETTINGS, RECORD_AREA, RECORD_SCREEN};

/// The changeable shortcuts, in the page's groups: (group, [(action, name, help)])
const GROUPS: &[(&str, &[(&str, &str, &str)])] = &[
    (
        "Screenshots",
        &[
            (EVERYTHING, "Everything", "All screens in one picture."),
            (AREA, "Area or window", "Drag an area, or press Space for a window."),
        ],
    ),
    (
        "Videos",
        &[
            (RECORD_SCREEN, "Whole screen", "The same shortcut again stops and saves."),
            (RECORD_AREA, "Area or window", "The same shortcut again stops and saves."),
        ],
    ),
    ("Skyshot", &[(OPEN_SETTINGS, "Open Settings", "From anywhere, whatever app is in front.")]),
];

/// The keys used while choosing an area (for reference; not changeable)
const WHILE_CHOOSING: &[(&str, &str)] = &[
    ("Switch between area and window", "Space"),
    ("Keep the width or height", "Shift"),
    ("Grow from the centre", "Alt"),
    ("Cancel", "Esc"),
];

/// One changeable shortcut on the page.
struct Field {
    action: &'static str,
    help_text: &'static str,
    /// The field with the amber or red outline
    outer: GtkBox,
    /// The key caps (or "Press the new shortcut…"), clickable
    caps: GtkBox,
    /// The round ✓
    confirm: Button,
    help: Label,
}

/// Which field is being changed, and the new keys once they are free.
#[derive(Default)]
struct Editing {
    field: Option<usize>,
    candidate: Option<Vec<i32>>,
}

struct Page {
    conn: Connection,
    fields: Vec<Field>,
    editing: RefCell<Editing>,
    grab: KeyGrab,
}

pub(super) fn build(page: &GtkBox, window: &gtk::ApplicationWindow, overlay: &gtk::Overlay, grab: &KeyGrab) {
    let conn = match Connection::session() {
        Ok(c) => c,
        Err(e) => {
            let label = Label::new(Some(&format!("KDE’s shortcut service can’t be reached ({e}).")));
            label.add_css_class("settings-note");
            label.set_xalign(0.0);
            page.append(&label);
            return;
        }
    };

    let mut fields = Vec::new();
    for (heading, entries) in GROUPS {
        let card = group(page, heading);
        for (action, name, help_text) in *entries {
            let caps = GtkBox::new(Orientation::Horizontal, 4);
            let caps_button = Button::builder().child(&caps).has_frame(false).build();
            caps_button.add_css_class("shortcut-caps");
            caps_button.set_tooltip_text(Some("Change"));
            let confirm = Button::from_icon_name("skyshot-check-symbolic");
            confirm.add_css_class("shortcut-confirm");
            confirm.set_tooltip_text(Some("Save"));
            confirm.set_valign(Align::Center);
            confirm.set_visible(false);
            let outer = GtkBox::new(Orientation::Horizontal, 4);
            outer.add_css_class("shortcut-field");
            outer.append(&caps_button);
            outer.append(&confirm);
            let r = row(name, Some(help_text), Some(outer.upcast_ref()));
            let help = desc_of(&r);
            add(&card, &r);
            fields.push((Field { action, help_text, outer, caps, confirm, help }, caps_button));
        }
    }

    // Reset to defaults, right under the shortcuts
    let reset = secondary("Reset to defaults");
    reset.set_halign(Align::End);
    page.append(&reset);

    let card = group(page, "While choosing");
    for (name, key) in WHILE_CHOOSING {
        let cap = Label::new(Some(key));
        cap.add_css_class("key");
        add(&card, &row(name, None, Some(cap.upcast_ref())));
    }

    let (fields, caps_buttons): (Vec<Field>, Vec<Button>) = fields.into_iter().unzip();
    let me = Rc::new(Page { conn, fields, editing: RefCell::new(Editing::default()), grab: grab.clone() });
    me.show_all();

    for (i, button) in caps_buttons.iter().enumerate() {
        let me = me.clone();
        button.connect_clicked(move |_| me.start(i));
    }
    for field in &me.fields {
        let me2 = me.clone();
        field.confirm.connect_clicked(move |_| me2.save());
    }
    {
        let (me, overlay, grab) = (me.clone(), overlay.clone(), grab.clone());
        reset.connect_clicked(move |_| {
            me.cancel();
            let me = me.clone();
            ask(
                &overlay,
                &grab,
                "Reset all shortcuts?",
                "The five shortcuts go back to Super + Shift + 1, 3, 4, 5 and 6.",
                "Reset",
                move || {
                    for (_, entries) in GROUPS {
                        for (action, _, _) in *entries {
                            if let Err(e) = shortcuts::change(&me.conn, action, &shortcuts::default_keys(action)) {
                                eprintln!("Skyshot Settings: {e}");
                            }
                        }
                    }
                    me.show_all();
                },
            );
        });
    }

    // Clicking anywhere else keeps the old shortcut
    let click = gtk::GestureClick::new();
    click.set_propagation_phase(gtk::PropagationPhase::Capture);
    {
        let (me, window) = (me.clone(), window.clone());
        click.connect_pressed(move |_, _, x, y| {
            let Some(i) = me.editing.borrow().field else { return };
            let outer = &me.fields[i].outer;
            let inside = window.pick(x, y, gtk::PickFlags::DEFAULT).is_some_and(|hit| hit.is_ancestor(outer) || &hit == outer.upcast_ref::<gtk::Widget>());
            if !inside {
                me.cancel();
            }
        });
    }
    window.add_controller(click);

    // Leaving the window (or closing it) keeps the old shortcut too, and lets KDE's shortcuts work again
    {
        let me = me.clone();
        window.connect_is_active_notify(move |w| {
            if !w.is_active() {
                me.cancel();
            }
        });
    }
    {
        let me = me.clone();
        window.connect_close_request(move |_| {
            me.cancel();
            glib::Propagation::Proceed
        });
    }
    // Someone may have changed a shortcut in System Settings meanwhile
    {
        let me = me.clone();
        page.connect_map(move |_| {
            if me.editing.borrow().field.is_none() {
                me.show_all();
            }
        });
    }
}

impl Page {
    /// Every field shows the keys KDE has now.
    fn show_all(&self) {
        for field in &self.fields {
            let now = shortcuts::current(&self.conn, field.action);
            match keys::preferred(&now) {
                Some(code) => show_caps(&field.caps, &keys::caps(code)),
                None => show_text(&field.caps, "Not set"),
            }
        }
    }

    /// The old keys, for "Esc keeps Super + Shift + 4".
    fn old_name(&self, i: usize) -> String {
        keys::preferred(&shortcuts::current(&self.conn, self.fields[i].action))
            .map(keys::name)
            .unwrap_or_else(|| "no shortcut".into())
    }

    /// Click on a shortcut: it waits for keys (amber outline).
    fn start(self: &Rc<Self>, i: usize) {
        self.cancel();
        let field = &self.fields[i];
        self.editing.replace(Editing { field: Some(i), candidate: None });
        shortcuts::block(&self.conn, true);
        field.outer.add_css_class("recording");
        show_text(&field.caps, "Press the new shortcut…");
        field.help.set_label(&format!("Press the keys you want. Esc keeps {}.", self.old_name(i)));
        let me = self.clone();
        self.grab.replace(Some(Rc::new(move |key: &KeyPress| me.key(key))));
    }

    /// A key while a shortcut is being changed.
    fn key(&self, key: &KeyPress) -> bool {
        let Some(i) = self.editing.borrow().field else { return false };
        let field = &self.fields[i];
        let old = self.old_name(i);
        match key.keyval {
            gdk::Key::Escape => {
                self.cancel();
                return true;
            }
            gdk::Key::Return | gdk::Key::KP_Enter => {
                if self.editing.borrow().candidate.is_some() {
                    self.save();
                }
                return true;
            }
            _ => {}
        }
        // Only modifiers so far: show them as they are pressed
        if keys::is_modifier(key.keyval) {
            let held = keys::qt_modifiers(key.state) | modifier_of(key.keyval);
            if held != 0 {
                show_caps(&field.caps, &keys::caps(held));
            }
            return true;
        }
        let modifiers = keys::qt_modifiers(key.state);
        let plain = gdk::Display::default()
            .and_then(|d| d.translate_key(key.keycode, gdk::ModifierType::empty(), key.group as i32))
            .map(|(k, _, _, _)| k);
        let Some(codes) = keys::pressed(modifiers, key.keyval, plain) else {
            field.help.set_label(&format!("This key can’t be part of a shortcut. Esc keeps {old}."));
            return true;
        };
        let shown = codes[0];
        show_caps(&field.caps, &keys::caps(shown));
        field.outer.remove_css_class("conflict");
        field.outer.remove_css_class("confirm");
        field.outer.add_css_class("recording");
        field.confirm.set_visible(false);
        self.editing.borrow_mut().candidate = None;

        if !keys::has_main_modifier(shown) {
            field.help.set_label(&format!("A shortcut needs Super, Ctrl or Alt plus one more key. Esc keeps {old}."));
            return true;
        }
        let now = shortcuts::current(&self.conn, field.action);
        if codes.iter().any(|c| now.contains(c)) {
            // The same keys as before: nothing to change
            self.cancel();
            return true;
        }
        if let Some(who) = shortcuts::used_by(&self.conn, field.action, &codes) {
            field.outer.remove_css_class("recording");
            field.outer.add_css_class("conflict");
            field.help.set_label(&format!("Already used by {who}. Choose another, or press Esc to keep {old}."));
            return true;
        }
        field.outer.remove_css_class("recording");
        field.outer.add_css_class("confirm");
        field.confirm.set_visible(true);
        field.help.set_label(&format!("{} is free. ✓ or Enter saves it; Esc keeps {old}.", keys::name(shown)));
        self.editing.borrow_mut().candidate = Some(codes);
        true
    }

    /// ✓ or Enter: the new keys count.
    fn save(&self) {
        let (field, candidate) = {
            let e = self.editing.borrow();
            (e.field, e.candidate.clone())
        };
        if let (Some(i), Some(codes)) = (field, candidate)
            && let Err(e) = shortcuts::change(&self.conn, self.fields[i].action, &codes)
        {
            eprintln!("Skyshot Settings: {e}");
        }
        self.cancel();
    }

    /// Back to normal: the field shows the keys KDE has.
    fn cancel(&self) {
        let Some(i) = self.editing.borrow().field else { return };
        self.editing.replace(Editing::default());
        self.grab.replace(None);
        shortcuts::block(&self.conn, false);
        let field = &self.fields[i];
        for class in ["recording", "confirm", "conflict"] {
            field.outer.remove_css_class(class);
        }
        field.confirm.set_visible(false);
        field.help.set_label(field.help_text);
        self.show_all();
    }
}

/// The modifier a modifier key adds (it isn't in the state yet while it is being pressed).
fn modifier_of(keyval: gdk::Key) -> i32 {
    use gdk::Key;
    match keyval {
        Key::Shift_L | Key::Shift_R => keys::SHIFT,
        Key::Control_L | Key::Control_R => keys::CTRL,
        Key::Alt_L | Key::Alt_R => keys::ALT,
        Key::Super_L | Key::Super_R | Key::Meta_L | Key::Meta_R => keys::META,
        _ => 0,
    }
}

fn clear(caps: &GtkBox) {
    while let Some(child) = caps.first_child() {
        caps.remove(&child);
    }
}

/// Key caps.
fn show_caps(caps: &GtkBox, names: &[String]) {
    clear(caps);
    for name in names {
        let cap = Label::new(Some(name));
        cap.add_css_class("key");
        caps.append(&cap);
    }
}

/// Words instead of keys ("Press the new shortcut…").
fn show_text(caps: &GtkBox, text: &str) {
    clear(caps);
    let label = Label::new(Some(text));
    label.add_css_class("shortcut-prompt");
    caps.append(&label);
}
