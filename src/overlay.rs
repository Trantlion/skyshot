//! The area overlay (Super + Shift + 4): every screen shows its frozen picture, slightly dimmed.
//! The pointer is a crosshair with a readout; dragging shows the area at full brightness with a
//! warm-white outline and its size. Letting go chooses the area; Esc or a click without dragging
//! cancels. While dragging: Shift keeps the width or the height, Alt grows from the centre,
//! holding Space moves the whole area. Space before dragging switches to window mode: the window
//! under the pointer lights up and a click chooses it; Space again goes back.
//!
//!
//! The same overlay also lets the user pick the screen to record (Super + Shift + 5 with several
//! screens): the other screens go dark, the one under the pointer stays bright with an outline and
//! a label; a click picks it.
//!
//! The overlay windows are created once, when Skyshot starts, and stay there: transparent,
//! click-through and without keyboard. KDE animates windows when they appear; a window that is
//! already there can't be animated, so the screen darkens instantly.
use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{cairo, gdk, glib};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::blur;
use crate::capture::Picture;
use crate::windows::Win;

/// What the user chose.
pub enum Choice {
    Area(Area),
    /// The window (KWin's id and where it is)
    Window(Win),
    /// The screen to record
    Screen(gdk::Monitor),
}

/// A rectangle in the saved picture's pixels.
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    /// The same area in the desktop's layout (logical pixels, as KDE arranges the screens)
    pub logical: Rect,
    /// Pixels of the saved picture per logical pixel
    pub scale: f64,
    /// The screen it is on
    pub monitor: gdk::Monitor,
}

/// x, y, width, height in logical pixels
#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// SKYSHOT_DEBUG=1: every drag and key event is written to the terminal.
fn debug(what: impl FnOnce() -> String) {
    thread_local! {
        static ON: bool = std::env::var_os("SKYSHOT_DEBUG").is_some();
    }
    if ON.with(|on| *on) {
        eprintln!("Skyshot debug: {}", what());
    }
}

/// Smaller drags than this count as a click (= cancel).
const MIN_DRAG: f64 = 4.0;
/// Shift: how far the pointer must move before it is clear which side keeps changing.
const SHIFT_DECIDE: f64 = 3.0;
/// color/capture/dim
const DIM: f64 = 0.30;
/// Readout offset from the pointer
const READOUT_GAP: f64 = 18.0;
/// color/capture/window-tint
const WINDOW_TINT: f64 = 0.10;
/// Corner radius of the window highlight (KDE's Breeze windows)
const WINDOW_RADIUS: f64 = 8.0;
/// color/capture/dim-strong: screens that won't be recorded
const DIM_STRONG: f64 = 0.60;

struct Screen {
    monitor: gdk::Monitor,
    window: gtk::Window,
    stack: gtk::Overlay,
    /// "Click to record this screen" (screen mode)
    label: gtk::Overlay,
    /// The label's frosted-glass background: the frozen screen behind it, blurred
    label_glass: gtk::Picture,
    /// What's on the label (measured to know the label's size while it is still hidden)
    label_content: gtk::Box,
    frozen: gtk::Picture,
    canvas: gtk::DrawingArea,
    fixed: gtk::Fixed,
    readout: gtk::Label,
    /// Position and size in the desktop's layout (logical pixels), from its top-left corner.
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// With Shift held: which side of the area may still change.
#[derive(Clone, Copy, PartialEq)]
enum Keep {
    /// Only the width changes; the height stays.
    Height,
    /// Only the height changes; the width stays.
    Width,
}

#[derive(Clone, Copy)]
struct Drag {
    screen: usize,
    /// Where the drag started (moves along while Space is held)
    anchor: (f64, f64),
    /// Where the pointer is now
    pointer: (f64, f64),
    /// Where the pointer was when Shift was pressed, and what Shift keeps
    shift_from: Option<(f64, f64)>,
    keep: Option<Keep>,
}

#[derive(Default)]
struct State {
    screens: Vec<Screen>,
    active: bool,
    pointer: Option<(usize, f64, f64)>,
    drag: Option<Drag>,
    shift: bool,
    alt: bool,
    space: bool,
    /// Saved-picture pixels per logical pixel
    scale: f64,
    /// Top-left corner of the desktop layout (logical pixels)
    origin: (f64, f64),
    /// Window mode (Space before dragging)
    window_mode: bool,
    /// Choosing the screen to record
    screen_mode: bool,
    /// Windows bottom to top, asked from KWin the first time window mode starts
    windows: Option<Vec<Win>>,
    list_windows: Option<Rc<dyn Fn() -> Vec<Win>>>,
    /// Index into `windows` of the one under the pointer
    hover: Option<usize>,
    done: Option<Done>,
}

type Done = Rc<dyn Fn(Option<Choice>)>;

/// The overlay on every screen, ready to be used.
pub struct Overlays {
    state: Rc<RefCell<State>>,
}

/// Creates the (invisible) overlay on every screen. Call once, after GTK started.
pub fn prepare() -> Overlays {
    let state = Rc::new(RefCell::new(State::default()));
    build(&state);
    // Screens plugged in or out: build the overlays again.
    if let Some(display) = gdk::Display::default() {
        let weak = Rc::downgrade(&state);
        display.monitors().connect_items_changed(move |_, _, _, _| {
            if let Some(state) = weak.upgrade() {
                finish(&state, None);
                let state = state.clone();
                // After GDK has finished updating its list of screens
                glib::idle_add_local_once(move || build(&state));
            }
        });
    }
    Overlays { state }
}

impl Overlays {
    /// True while the user is choosing an area.
    pub fn is_active(&self) -> bool {
        self.state.borrow().active
    }

    /// Freezes all screens with `picture` and lets the user drag an area or (Space) click a
    /// window. `list_windows` is asked the first time window mode starts. `done` gets the
    /// choice, or None when cancelled. Returns false if there is no screen to show it on.
    pub fn choose(
        &self,
        picture: &Picture,
        list_windows: impl Fn() -> Vec<Win> + 'static,
        done: impl Fn(Option<Choice>) + 'static,
    ) -> bool {
        let list_windows: Rc<dyn Fn() -> Vec<Win>> = Rc::new(list_windows);
        self.activate(picture, false, Some(list_windows), Rc::new(done))
    }

    /// Freezes all screens with `picture` and lets the user click the screen to record.
    /// `done` gets `Choice::Screen`, or None when cancelled.
    pub fn choose_screen(&self, picture: &Picture, done: impl Fn(Option<Choice>) + 'static) -> bool {
        self.activate(picture, true, None, Rc::new(done))
    }

    fn activate(
        &self,
        picture: &Picture,
        screen_mode: bool,
        list_windows: Option<Rc<dyn Fn() -> Vec<Win>>>,
        done: Done,
    ) -> bool {
        let mut st = self.state.borrow_mut();
        if st.active || st.screens.is_empty() {
            return false;
        }
        // The picture covers all screens as KDE arranges them, starting at their top-left corner.
        let geos: Vec<gdk::Rectangle> = st.screens.iter().map(|s| s.monitor.geometry()).collect();
        let left = geos.iter().map(|g| g.x()).min().unwrap_or(0);
        let top = geos.iter().map(|g| g.y()).min().unwrap_or(0);
        let right = geos.iter().map(|g| g.x() + g.width()).max().unwrap_or(1);
        let scale = picture.width as f64 / (right - left).max(1) as f64;

        for (screen, g) in st.screens.iter_mut().zip(&geos) {
            screen.x = (g.x() - left) as f64;
            screen.y = (g.y() - top) as f64;
            screen.width = g.width() as f64;
            screen.height = g.height() as f64;
            let part = picture.crop(
                (screen.x * scale).round() as u32,
                (screen.y * scale).round() as u32,
                (screen.width * scale).round() as u32,
                (screen.height * scale).round() as u32,
            );
            if screen_mode {
                frost_label(screen, &part);
            }
            let stride = (part.width * 4) as usize;
            let texture = gdk::MemoryTexture::new(
                part.width as i32,
                part.height as i32,
                gdk::MemoryFormat::R8g8b8a8,
                &glib::Bytes::from_owned(part.rgba),
                stride,
            );
            screen.frozen.set_paintable(Some(&texture));
            set_active(screen, true);
            // Screen mode: the normal pointer; otherwise our own crosshair or focus frame
            screen.stack.set_cursor_from_name(Some(if screen_mode { "default" } else { "none" }));
        }
        st.scale = scale;
        st.origin = (left as f64, top as f64);
        st.window_mode = false;
        st.screen_mode = screen_mode;
        st.windows = None;
        st.hover = None;
        st.list_windows = list_windows;
        st.active = true;
        st.pointer = None;
        st.drag = None;
        st.shift = false;
        st.alt = false;
        st.space = false;
        st.done = Some(done);
        for screen in &st.screens {
            screen.canvas.queue_draw();
            screen.label.set_visible(false);
        }
        true
    }
}

/// Makes the overlays for the screens there are now (and removes old ones).
fn build(state: &Rc<RefCell<State>>) {
    let old = std::mem::take(&mut state.borrow_mut().screens);
    for screen in old {
        screen.window.destroy();
    }
    let Some(display) = gdk::Display::default() else { return };
    let model = display.monitors();
    let monitors: Vec<gdk::Monitor> =
        (0..model.n_items()).filter_map(|i| model.item(i).and_downcast::<gdk::Monitor>()).collect();
    for (i, monitor) in monitors.into_iter().enumerate() {
        let screen = make_screen(state, i, monitor);
        screen.window.present();
        set_active(&screen, false);
        state.borrow_mut().screens.push(screen);
    }
}

fn make_screen(state: &Rc<RefCell<State>>, i: usize, monitor: gdk::Monitor) -> Screen {
    let frozen = gtk::Picture::new();
    frozen.set_content_fit(gtk::ContentFit::Fill);
    frozen.set_can_shrink(true);

    let canvas = gtk::DrawingArea::new();
    canvas.set_can_target(false);
    let readout = gtk::Label::new(None);
    readout.add_css_class("readout");
    readout.set_visible(false);
    let fixed = gtk::Fixed::new();
    fixed.set_can_target(false);
    fixed.put(&readout, 0.0, 0.0);

    let (label, label_glass, label_content) = screen_label(i, &monitor);
    label.set_visible(false);

    let stack = gtk::Overlay::new();
    stack.set_child(Some(&frozen));
    stack.add_overlay(&canvas);
    stack.add_overlay(&fixed);
    stack.add_overlay(&label);
    stack.set_cursor_from_name(Some("none"));

    let window = gtk::Window::new();
    window.init_layer_shell();
    window.set_layer(Layer::Overlay);
    for edge in [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom] {
        window.set_anchor(edge, true);
    }
    window.set_exclusive_zone(-1);
    window.set_keyboard_mode(KeyboardMode::None);
    window.set_monitor(Some(&monitor));
    window.set_namespace(Some("skyshot"));
    window.add_css_class("skyshot-overlay");
    window.set_child(Some(&stack));

    {
        let state = state.clone();
        canvas.set_draw_func(move |_, cr, w, h| draw(&state.borrow(), i, cr, w as f64, h as f64));
    }

    // Pointer
    let motion = gtk::EventControllerMotion::new();
    {
        let state = state.clone();
        motion.connect_motion(move |_, px, py| {
            let mut st = state.borrow_mut();
            if st.active && st.drag.is_none() {
                st.pointer = Some((i, px, py));
                let hover = window_at(&st, i, px, py);
                st.hover = hover;
                drop(st);
                refresh(&state);
            }
        });
    }
    {
        let state = state.clone();
        motion.connect_leave(move |_| {
            let mut st = state.borrow_mut();
            if st.drag.is_none() && st.pointer.is_some_and(|p| p.0 == i) {
                st.pointer = None;
                drop(st);
                refresh(&state);
            }
        });
    }
    {
        // The pointer is already over this screen when the overlay appears
        let state = state.clone();
        motion.connect_enter(move |_, px, py| {
            let mut st = state.borrow_mut();
            if st.active && st.drag.is_none() {
                st.pointer = Some((i, px, py));
                let hover = window_at(&st, i, px, py);
                st.hover = hover;
                drop(st);
                refresh(&state);
            }
        });
    }
    stack.add_controller(motion);

    // Dragging an area
    let gesture = gtk::GestureDrag::new();
    {
        let state = state.clone();
        gesture.connect_drag_begin(move |_, px, py| {
            let mut st = state.borrow_mut();
            if !st.active || st.window_mode || st.screen_mode {
                return;
            }
            // Shift still held from Super + Shift + 4 doesn't count: only a new press during the drag.
            st.drag = Some(Drag { screen: i, anchor: (px, py), pointer: (px, py), shift_from: None, keep: None });
            debug(|| format!("drag begins on screen {i} at {px:.0}, {py:.0} (shift {}, alt {})", st.shift, st.alt));
            st.pointer = Some((i, px, py));
            drop(st);
            refresh(&state);
        });
    }
    {
        let state = state.clone();
        gesture.connect_drag_update(move |g, dx, dy| {
            let Some((sx, sy)) = g.start_point() else { return };
            let mut st = state.borrow_mut();
            let (Some(mut d), Some(screen)) = (st.drag, st.screens.get(i)) else { return };
            // The area stays on the screen where it started.
            let (w, h) = (screen.width, screen.height);
            let p = ((sx + dx).clamp(0.0, w), (sy + dy).clamp(0.0, h));
            if st.space {
                // Space held: the whole area follows the pointer.
                d.anchor = ((d.anchor.0 + p.0 - d.pointer.0).clamp(0.0, w), (d.anchor.1 + p.1 - d.pointer.1).clamp(0.0, h));
                if let Some(from) = d.shift_from.as_mut() {
                    *from = (from.0 + p.0 - d.pointer.0, from.1 + p.1 - d.pointer.1);
                }
            }
            d.pointer = p;
            st.drag = Some(d);
            st.pointer = Some((i, p.0, p.1));
            // The pointer event knows Shift and Alt too (in case the keyboard's news comes late).
            let mods = g.current_event_state();
            apply_modifiers(&mut st, mods.contains(gdk::ModifierType::SHIFT_MASK), mods.contains(gdk::ModifierType::ALT_MASK));
            drop(st);
            refresh(&state);
        });
    }
    {
        let state = state.clone();
        gesture.connect_drag_end(move |_, _, _| {
            let chosen_screen = {
                let st = state.borrow();
                if st.screen_mode { st.screens.get(i).map(|s| s.monitor.clone()) } else { None }
            };
            if let Some(monitor) = chosen_screen {
                debug(|| format!("screen chosen: {i}"));
                finish(&state, Some(Choice::Screen(monitor)));
                return;
            }
            let chosen_window = {
                let st = state.borrow();
                if st.window_mode {
                    // A click in window mode: the window under the pointer (none: keep choosing)
                    match st.hover.and_then(|h| st.windows.as_ref()?.get(h)) {
                        Some(w) => Some(w.clone()),
                        None => return,
                    }
                } else {
                    None
                }
            };
            if let Some(win) = chosen_window {
                debug(|| format!("window chosen: {}", win.id));
                finish(&state, Some(Choice::Window(win)));
                return;
            }
            let area = {
                let st = state.borrow();
                match (st.drag, st.screens.get(i)) {
                    (Some(d), Some(screen)) => {
                        let (rx, ry, rw, rh) = area_of(&d, st.alt, screen.width, screen.height);
                        debug(|| format!("drag ends: area {rx:.0}, {ry:.0}, {rw:.0} × {rh:.0} (shift {}, alt {}, space {})", st.shift, st.alt, st.space));
                        if (rw < MIN_DRAG && rh < MIN_DRAG) || rw < 1.0 || rh < 1.0 {
                            None // a click, not a drag
                        } else {
                            let s = st.scale;
                            Some(Area {
                                x: ((screen.x + rx) * s).round() as u32,
                                y: ((screen.y + ry) * s).round() as u32,
                                width: (rw * s).round().max(1.0) as u32,
                                height: (rh * s).round().max(1.0) as u32,
                                logical: Rect {
                                    x: st.origin.0 + screen.x + rx,
                                    y: st.origin.1 + screen.y + ry,
                                    width: rw,
                                    height: rh,
                                },
                                scale: s,
                                monitor: screen.monitor.clone(),
                            })
                        }
                    }
                    _ => {
                        debug(|| "drag ends without a drag".to_string());
                        None
                    }
                }
            };
            finish(&state, area.map(Choice::Area));
        });
    }
    stack.add_controller(gesture);

    // Keys: Esc cancels; Shift, Alt and Space change the area while dragging.
    let keys = gtk::EventControllerKey::new();
    {
        let state = state.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if !state.borrow().active {
                return glib::Propagation::Proceed;
            }
            debug(|| format!("key pressed on screen {i}: {}", key.name().map(|n| n.to_string()).unwrap_or_default()));
            if key == gdk::Key::Escape {
                finish(&state, None);
                return glib::Propagation::Stop;
            }
            if key == gdk::Key::space && state.borrow().screen_mode {
                return glib::Propagation::Stop; // no window mode when choosing a screen
            }
            if key == gdk::Key::space {
                let dragging = state.borrow().drag.is_some();
                if dragging {
                    state.borrow_mut().space = true; // held while dragging: move the area
                } else if !state.borrow().space {
                    state.borrow_mut().space = true;
                    toggle_window_mode(&state); // pressed before dragging: window mode on/off
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    {
        let state = state.clone();
        keys.connect_key_released(move |_, key, _, _| {
            if key == gdk::Key::space {
                state.borrow_mut().space = false;
                debug(|| "space released".to_string());
            }
        });
    }
    {
        let state = state.clone();
        keys.connect_modifiers(move |_, mods| {
            let mut st = state.borrow_mut();
            let (shift, alt) = (mods.contains(gdk::ModifierType::SHIFT_MASK), mods.contains(gdk::ModifierType::ALT_MASK));
            debug(|| format!("modifiers on screen {i}: shift {shift}, alt {alt}"));
            apply_modifiers(&mut st, shift, alt);
            drop(st);
            refresh(&state);
            glib::Propagation::Proceed
        });
    }
    window.add_controller(keys);

    Screen { monitor, window, stack, label, label_glass, label_content, frozen, canvas, fixed, readout, x: 0.0, y: 0.0, width: 0.0, height: 0.0 }
}

/// Space before dragging: window mode on or off. The window list is asked from KWin the first time.
fn toggle_window_mode(state: &Rc<RefCell<State>>) {
    let need_list = {
        let mut st = state.borrow_mut();
        st.window_mode = !st.window_mode;
        st.window_mode && st.windows.is_none()
    };
    if need_list {
        let ask = state.borrow().list_windows.clone();
        let list = ask.map(|ask| ask()).unwrap_or_default();
        debug(|| format!("window mode: {} windows", list.len()));
        for w in &list {
            debug(|| format!("  window {} at {:.0}, {:.0}, {:.0} × {:.0}", w.app, w.x, w.y, w.width, w.height));
        }
        state.borrow_mut().windows = Some(list);
    }
    let mut st = state.borrow_mut();
    let hover = st.pointer.and_then(|(i, px, py)| window_at(&st, i, px, py));
    st.hover = hover;
    drop(st);
    refresh(state);
}

/// The topmost window under a point of screen `i` (in window mode).
fn window_at(st: &State, i: usize, px: f64, py: f64) -> Option<usize> {
    if !st.window_mode {
        return None;
    }
    let screen = st.screens.get(i)?;
    let (gx, gy) = (st.origin.0 + screen.x + px, st.origin.1 + screen.y + py);
    let windows = st.windows.as_ref()?;
    windows.iter().rposition(|w| gx >= w.x && gx < w.x + w.width && gy >= w.y && gy < w.y + w.height)
}

/// New Shift/Alt state. Shift counts from the moment it is pressed during a drag.
fn apply_modifiers(st: &mut State, shift: bool, alt: bool) {
    let pressed_now = shift && !st.shift;
    st.shift = shift;
    st.alt = alt;
    if let Some(mut d) = st.drag {
        if !shift {
            d.shift_from = None;
            d.keep = None;
        } else if pressed_now {
            d.shift_from = Some(d.pointer);
            d.keep = None;
        }
        decide_keep(&mut d);
        st.drag = Some(d);
    }
}

/// Shift: after the pointer moves a little, the side it moves along keeps changing; the other
/// one stays as it was when Shift was pressed. Without Shift, both change.
fn decide_keep(d: &mut Drag) {
    if d.keep.is_none()
        && let Some((fx, fy)) = d.shift_from
    {
        let (dx, dy) = ((d.pointer.0 - fx).abs(), (d.pointer.1 - fy).abs());
        if dx.max(dy) >= SHIFT_DECIDE {
            d.keep = Some(if dx >= dy { Keep::Height } else { Keep::Width });
        }
    }
}

/// The chosen area (x, y, width, height) on its screen, with Shift and Alt applied.
fn area_of(d: &Drag, alt: bool, w: f64, h: f64) -> (f64, f64, f64, f64) {
    let (ax, ay) = d.anchor;
    let (mut px, mut py) = d.pointer;
    match (d.keep, d.shift_from) {
        (Some(Keep::Height), Some((_, fy))) => py = fy,
        (Some(Keep::Width), Some((fx, _))) => px = fx,
        _ => {}
    }
    let (x0, y0) = if alt { (2.0 * ax - px, 2.0 * ay - py) } else { (ax, ay) };
    let (x0, y0) = (x0.clamp(0.0, w), y0.clamp(0.0, h));
    let (x1, y1) = (px.clamp(0.0, w), py.clamp(0.0, h));
    (x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs())
}

/// Active: shows the frozen picture, takes the pointer and the keyboard.
/// Not active: transparent, clicks go through to the windows below, no keyboard.
fn set_active(screen: &Screen, active: bool) {
    screen.window.set_keyboard_mode(if active { KeyboardMode::Exclusive } else { KeyboardMode::None });
    if !active {
        screen.frozen.set_paintable(None::<&gdk::Paintable>);
        screen.readout.set_visible(false);
        screen.label.set_visible(false);
    }
    screen.frozen.set_visible(active);
    if let Some(surface) = screen.window.surface() {
        if active {
            surface.set_input_region(None); // the whole screen takes the pointer
        } else {
            surface.set_input_region(Some(&cairo::Region::create())); // nothing: clicks go through
        }
    }
    screen.canvas.queue_draw();
}

/// Redraws every screen and moves the readout.
fn refresh(state: &Rc<RefCell<State>>) {
    let st = state.borrow();
    if !st.active {
        return;
    }
    for (i, screen) in st.screens.iter().enumerate() {
        screen.canvas.queue_draw();
        screen.label.set_visible(st.screen_mode && st.pointer.is_some_and(|p| p.0 == i));
        let Some((_, px, py)) = st.pointer.filter(|p| p.0 == i && !st.window_mode && !st.screen_mode) else {
            screen.readout.set_visible(false);
            continue;
        };
        let text = match st.drag.filter(|d| d.screen == i) {
            Some(d) => {
                let (_, _, w, h) = area_of(&d, st.alt, screen.width, screen.height);
                format!("{} × {}", (w * st.scale).round(), (h * st.scale).round())
            }
            None => format!("{}, {}", (px * st.scale).round(), (py * st.scale).round()),
        };
        screen.readout.set_text(&text);
        screen.readout.set_visible(true);
        // Below right of the pointer; flipped near the screen's right or bottom edge.
        let (_, label_w, _, _) = screen.readout.measure(gtk::Orientation::Horizontal, -1);
        let (_, label_h, _, _) = screen.readout.measure(gtk::Orientation::Vertical, -1);
        let (label_w, label_h) = (label_w as f64, label_h as f64);
        let mut lx = px + READOUT_GAP;
        let mut ly = py + READOUT_GAP;
        if lx + label_w > screen.width - 8.0 {
            lx = px - READOUT_GAP - label_w;
        }
        if ly + label_h > screen.height - 8.0 {
            ly = py - READOUT_GAP - label_h;
        }
        screen.fixed.move_(&screen.readout, lx, ly);
    }
}

/// Makes the overlays invisible again, then reports the result.
fn finish(state: &Rc<RefCell<State>>, result: Option<Choice>) {
    let done = {
        let mut st = state.borrow_mut();
        if !st.active {
            return;
        }
        st.active = false;
        st.pointer = None;
        st.drag = None;
        st.window_mode = false;
        st.screen_mode = false;
        st.hover = None;
        st.list_windows = None;
        for screen in &st.screens {
            set_active(screen, false);
        }
        st.done.take()
    };
    if let Some(done) = done {
        // After the current event has been handled.
        glib::idle_add_local_once(move || done(result));
    }
}

fn draw(st: &State, i: usize, cr: &cairo::Context, w: f64, h: f64) {
    if !st.active {
        return; // invisible: nothing drawn
    }
    if st.window_mode {
        draw_window_mode(st, i, cr, w, h);
        return;
    }
    if st.screen_mode {
        draw_screen_mode(st, i, cr, w, h);
        return;
    }
    // Dim everything except the chosen area (color/capture/dim)
    let area = st
        .drag
        .filter(|d| d.screen == i)
        .map(|d| area_of(&d, st.alt, w, h))
        .filter(|r| r.2 >= 1.0 && r.3 >= 1.0);
    cr.set_source_rgba(0.0, 0.0, 0.0, DIM);
    cr.rectangle(0.0, 0.0, w, h);
    if let Some((rx, ry, rw, rh)) = area {
        cr.rectangle(rx, ry, rw, rh);
        cr.set_fill_rule(cairo::FillRule::EvenOdd);
    }
    let _ = cr.fill();

    // 1 px warm-white outline just inside the area (color/capture/outline), so it stays visible
    // even when the area reaches the edge of the screen
    if let Some((rx, ry, rw, rh)) = area {
        cr.set_source_rgba(245.0 / 255.0, 240.0 / 255.0, 246.0 / 255.0, 0.9);
        cr.set_line_width(1.0);
        cr.rectangle(rx.round() + 0.5, ry.round() + 0.5, (rw.round() - 1.0).max(0.0), (rh.round() - 1.0).max(0.0));
        let _ = cr.stroke();
    }

    // Crosshair: warm white with a thin dark halo, so it reads on light and dark screens
    if let Some((_, px, py)) = st.pointer.filter(|p| p.0 == i) {
        let (x, y) = (px.round() + 0.5, py.round() + 0.5);
        let arms = [(0.0, -16.0, 0.0, -4.0), (0.0, 4.0, 0.0, 16.0), (-16.0, 0.0, -4.0, 0.0), (4.0, 0.0, 16.0, 0.0)];
        for (width, (r, g, b, a)) in [(3.0, (0.0, 0.0, 0.0, 0.55)), (1.5, (245.0 / 255.0, 240.0 / 255.0, 246.0 / 255.0, 1.0))] {
            cr.set_line_width(width);
            cr.set_source_rgba(r, g, b, a);
            for (ax, ay, bx, by) in arms {
                cr.move_to(x + ax, y + ay);
                cr.line_to(x + bx, y + by);
            }
            let _ = cr.stroke();
        }
        cr.arc(x, y, 1.0, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();
    }
}

/// Window mode: everything dimmed except the window under the pointer, which gets a warm-white
/// tint and a 2 px outline inside its whole shape; the pointer
/// is the focus frame.
fn draw_window_mode(st: &State, i: usize, cr: &cairo::Context, w: f64, h: f64) {
    let Some(screen) = st.screens.get(i) else { return };
    let hovered = st.hover.and_then(|k| st.windows.as_ref()?.get(k)).map(|win| {
        // The window on this screen's own coordinates (it may reach onto other screens)
        (win.x - st.origin.0 - screen.x, win.y - st.origin.1 - screen.y, win.width, win.height)
    });
    cr.set_source_rgba(0.0, 0.0, 0.0, DIM);
    cr.rectangle(0.0, 0.0, w, h);
    if let Some((x, y, ww, wh)) = hovered {
        rounded(cr, x, y, ww, wh, WINDOW_RADIUS);
        cr.set_fill_rule(cairo::FillRule::EvenOdd);
    }
    let _ = cr.fill();
    cr.set_fill_rule(cairo::FillRule::Winding);
    if let Some((x, y, ww, wh)) = hovered {
        rounded(cr, x, y, ww, wh, WINDOW_RADIUS);
        cr.set_source_rgba(245.0 / 255.0, 240.0 / 255.0, 246.0 / 255.0, WINDOW_TINT);
        let _ = cr.fill();
        // 2 px outline inside the window's edge, so it stays visible at screen edges
        rounded(cr, x + 1.0, y + 1.0, ww - 2.0, wh - 2.0, WINDOW_RADIUS - 1.0);
        cr.set_source_rgba(245.0 / 255.0, 240.0 / 255.0, 246.0 / 255.0, 0.9);
        cr.set_line_width(2.0);
        let _ = cr.stroke();
    }
    if let Some((_, px, py)) = st.pointer.filter(|p| p.0 == i) {
        focus_pointer(cr, px, py);
    }
}

fn rounded(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    use std::f64::consts::{FRAC_PI_2, PI};
    let r = r.min(w / 2.0).min(h / 2.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, FRAC_PI_2, PI);
    cr.arc(x + r, y + r, r, PI, 3.0 * FRAC_PI_2);
    cr.close_path();
}

/// The window-mode pointer: four rounded corner
/// brackets and a dot, warm white with a thin dark halo like the crosshair. Centred on the pointer.
fn focus_pointer(cr: &cairo::Context, px: f64, py: f64) {
    let (x, y) = (px - 14.0, py - 14.0);
    // One bracket: 6 × 6, rounded corner (radius 3); (sx, sy) = which way it opens
    let bracket = |cx: f64, cy: f64, sx: f64, sy: f64| {
        cr.move_to(x + cx, y + cy + 6.0 * sy);
        cr.line_to(x + cx, y + cy + 3.0 * sy);
        cr.curve_to(
            x + cx,
            y + cy + 1.34 * sy,
            x + cx + 1.34 * sx,
            y + cy,
            x + cx + 3.0 * sx,
            y + cy,
        );
        cr.line_to(x + cx + 6.0 * sx, y + cy);
    };
    let brackets = || {
        cr.new_path();
        bracket(3.0, 3.0, 1.0, 1.0);
        bracket(25.0, 3.0, -1.0, 1.0);
        bracket(25.0, 25.0, -1.0, -1.0);
        bracket(3.0, 25.0, 1.0, -1.0);
    };
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    brackets();
    cr.set_source_rgba(14.0 / 255.0, 14.0 / 255.0, 18.0 / 255.0, 1.0);
    cr.set_line_width(4.0);
    let _ = cr.stroke();
    brackets();
    cr.set_source_rgba(245.0 / 255.0, 240.0 / 255.0, 246.0 / 255.0, 1.0);
    cr.set_line_width(2.0);
    let _ = cr.stroke();
    // The dot
    cr.arc(px, py, 3.0, 0.0, std::f64::consts::TAU);
    cr.set_source_rgba(14.0 / 255.0, 14.0 / 255.0, 18.0 / 255.0, 1.0);
    let _ = cr.fill();
    cr.arc(px, py, 2.0, 0.0, std::f64::consts::TAU);
    cr.set_source_rgba(245.0 / 255.0, 240.0 / 255.0, 246.0 / 255.0, 1.0);
    let _ = cr.fill();
}

/// Screen mode: the screen under the pointer stays bright with a 3 px warm-white outline inside
/// its edge; the others go dark (color/capture/dim-strong).
fn draw_screen_mode(st: &State, i: usize, cr: &cairo::Context, w: f64, h: f64) {
    if st.pointer.is_some_and(|p| p.0 == i) {
        cr.set_source_rgba(245.0 / 255.0, 240.0 / 255.0, 246.0 / 255.0, 0.9);
        cr.set_line_width(3.0);
        cr.rectangle(1.5, 1.5, w - 3.0, h - 3.0);
        let _ = cr.stroke();
    } else {
        cr.set_source_rgba(0.0, 0.0, 0.0, DIM_STRONG);
        cr.rectangle(0.0, 0.0, w, h);
        let _ = cr.fill();
    }
}

/// Gives the label its frosted glass: the part of this screen's frozen picture behind it, blurred.
/// `part` is the screen's frozen picture.
fn frost_label(screen: &Screen, part: &Picture) {
    const SHRINK: u32 = 8;
    const RADIUS: usize = 4;
    let frost = blur::frosted(part, SHRINK, RADIUS);
    // Where the label will sit: centred, at its natural size (logical pixels). Measured on its
    // content: GTK reports 0 for the label itself while it is hidden.
    let (_, lw, _, _) = screen.label_content.measure(gtk::Orientation::Horizontal, -1);
    let (_, lh, _, _) = screen.label_content.measure(gtk::Orientation::Vertical, lw);
    let (lw, lh) = (lw.max(320) as f64, lh.max(100) as f64);
    let (x, y) = (((screen.width - lw) / 2.0).max(0.0), ((screen.height - lh) / 2.0).max(0.0));
    let f = frost.width as f64 / screen.width.max(1.0);
    let piece = frost.crop(
        (x * f) as u32,
        (y * f) as u32,
        ((lw * f).ceil() as u32).max(1),
        ((lh * f).ceil() as u32).max(1),
    );
    if piece.width == 0 || piece.height == 0 {
        return;
    }
    let stride = (piece.width * 4) as usize;
    let texture = gdk::MemoryTexture::new(
        piece.width as i32,
        piece.height as i32,
        gdk::MemoryFormat::R8g8b8a8,
        &glib::Bytes::from_owned(piece.rgba),
        stride,
    );
    screen.label_glass.set_paintable(Some(&texture));
}

/// "Click to record this screen", which screen and its size, and how to cancel
/// Centred on its screen, on frosted glass.
fn screen_label(i: usize, monitor: &gdk::Monitor) -> (gtk::Overlay, gtk::Picture, gtk::Box) {
    let icon = gtk::DrawingArea::new();
    icon.set_content_width(20);
    icon.set_content_height(20);
    icon.set_draw_func(|_, cr, _, _| {
        // A screen on a stand, in the settings icons' line style
        cr.set_source_rgba(244.0 / 255.0, 244.0 / 255.0, 247.0 / 255.0, 1.0);
        cr.set_line_width(1.6);
        cr.set_line_cap(cairo::LineCap::Round);
        rounded(cr, 2.5, 3.5, 15.0, 10.0, 2.0);
        let _ = cr.stroke();
        cr.move_to(7.5, 16.5);
        cr.line_to(12.5, 16.5);
        cr.move_to(10.0, 13.5);
        cr.line_to(10.0, 16.5);
        let _ = cr.stroke();
    });
    let title = gtk::Label::new(Some("Click to record this screen"));
    title.add_css_class("screen-label-title");
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    top.set_halign(gtk::Align::Center);
    top.append(&icon);
    top.append(&title);

    let g = monitor.geometry();
    let scale = monitor.scale();
    let size = format!(
        "Screen {} · {} × {}",
        i + 1,
        (g.width() as f64 * scale).round(),
        (g.height() as f64 * scale).round()
    );
    let which = gtk::Label::new(Some(&size));
    which.add_css_class("screen-label-which");

    let key = gtk::Label::new(Some("Esc"));
    key.add_css_class("key");
    let cancel = gtk::Label::new(Some("to cancel"));
    cancel.add_css_class("screen-label-hint");
    let hint = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    hint.set_halign(gtk::Align::Center);
    hint.append(&key);
    hint.append(&cancel);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 10);
    content.add_css_class("screen-label-content");
    content.append(&top);
    content.append(&which);
    content.append(&hint);

    // The blurred screen fills the label; the content (with a light dark tint) lies on top.
    let glass = gtk::Picture::new();
    glass.set_content_fit(gtk::ContentFit::Fill);
    glass.set_can_shrink(true);
    let label = gtk::Overlay::new();
    label.add_css_class("screen-label");
    label.set_child(Some(&glass));
    label.add_overlay(&content);
    label.set_measure_overlay(&content, true);
    label.set_overflow(gtk::Overflow::Hidden);
    label.set_halign(gtk::Align::Center);
    label.set_valign(gtk::Align::Center);
    label.set_can_target(false);
    (label, glass, content)
}
