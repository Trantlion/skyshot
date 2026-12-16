//! The recording frame: while a video records, a quiet 1 px hairline (warm white, 40 %) on the edge
//! of what is recorded – a whole screen, an area or a window (it follows the window). Only for the
//! user: it is left out of the video and takes no clicks.
//! Capture / Recording frame (Style=Hairline)
//!
//! One invisible, click-through layer per screen draws its part of the line, so a window that is
//! moved to another screen keeps its line.
use std::cell::Cell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{cairo, gdk};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

/// Warm white (#F5F0F6) at 40 %
const LINE: (f64, f64, f64, f64) = (245.0 / 255.0, 240.0 / 255.0, 246.0 / 255.0, 0.40);

/// What is recorded, in KDE's desktop layout (logical pixels).
#[derive(Clone, Copy)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub struct Frame {
    layers: Vec<(gtk::Window, gtk::DrawingArea)>,
    rect: Rc<Cell<Rect>>,
    shown: Rc<Cell<bool>>,
}

/// Shows the line around `rect` on every screen it touches.
pub fn show(rect: Rect) -> Frame {
    let rect = Rc::new(Cell::new(rect));
    let shown = Rc::new(Cell::new(true));
    let mut layers = Vec::new();
    let Some(display) = gdk::Display::default() else {
        return Frame { layers, rect, shown };
    };
    let model = display.monitors();
    for i in 0..model.n_items() {
        let Some(monitor) = model.item(i).and_downcast::<gdk::Monitor>() else { continue };
        let area = gtk::DrawingArea::new();
        area.set_can_target(false);
        {
            let (rect, shown, monitor) = (rect.clone(), shown.clone(), monitor.clone());
            area.set_draw_func(move |_, cr, _, _| {
                if shown.get() {
                    draw(cr, &monitor, rect.get());
                }
            });
        }
        let window = gtk::Window::new();
        window.init_layer_shell();
        window.set_layer(Layer::Overlay);
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            window.set_anchor(edge, true);
        }
        window.set_exclusive_zone(-1); // over the panel too
        window.set_keyboard_mode(KeyboardMode::None);
        window.set_monitor(Some(&monitor));
        window.set_namespace(Some("skyshot-frame"));
        window.add_css_class("recording-frame-window");
        window.set_can_target(false);
        window.set_child(Some(&area));
        window.present();
        click_through(&window);
        window.connect_map(click_through);
        layers.push((window, area));
    }
    Frame { layers, rect, shown }
}

impl Frame {
    /// The recorded window moved or changed size.
    pub fn move_to(&self, rect: Rect) {
        self.rect.set(rect);
        self.redraw();
    }

    /// Hidden while the recorded window is minimised.
    pub fn set_shown(&self, shown: bool) {
        if self.shown.replace(shown) != shown {
            self.redraw();
        }
    }

    /// Takes the line away.
    pub fn close(self) {
        for (window, _) in self.layers {
            window.destroy();
        }
    }

    fn redraw(&self) {
        for (_, area) in &self.layers {
            area.queue_draw();
        }
    }
}

/// Clicks, scrolling and the pointer go straight through to whatever is below.
fn click_through(window: &gtk::Window) {
    if let Some(surface) = window.surface() {
        surface.set_input_region(Some(&cairo::Region::create()));
    }
}

/// This screen's part of the line: 1 px on the inside of the recorded edge.
fn draw(cr: &cairo::Context, monitor: &gdk::Monitor, r: Rect) {
    let g = monitor.geometry();
    let (x, y) = (r.x - g.x() as f64, r.y - g.y() as f64);
    if r.width < 2.0 || r.height < 2.0 {
        return;
    }
    cr.set_source_rgba(LINE.0, LINE.1, LINE.2, LINE.3);
    cr.set_line_width(1.0);
    cr.rectangle(x.round() + 0.5, y.round() + 0.5, r.width.round() - 1.0, r.height.round() - 1.0);
    let _ = cr.stroke();
}
