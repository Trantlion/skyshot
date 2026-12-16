//! The recording control: a small glass pill with a breathing red dot, the time recorded so far
//! (Sintony) and a Stop button. It has one fixed place – top centre of the recorded screen, 16 px
//! from the top – for every kind of video, so Stop is always where you expect it.
//! Only for the user: it is left out of the video.
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::prelude::*;
use gtk::{gdk, glib};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

/// 16 px from the top of the screen; 8 of them are the pill's own room for its shadow.
const TOP: i32 = 8;

pub struct Control {
    window: gtk::Window,
    pill: gtk::Box,
    time: gtk::Label,
    stop: gtk::Button,
    /// When the recording really started (None: not yet)
    started: Rc<Cell<Option<Instant>>>,
    ticker: Option<glib::SourceId>,
}

/// Shows the control at the top centre of `monitor`. `on_stop` runs when Stop is clicked.
pub fn show(monitor: &gdk::Monitor, on_stop: impl Fn() + 'static) -> Control {
    let dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    dot.add_css_class("rec-dot");
    dot.set_valign(gtk::Align::Center);
    let time = gtk::Label::new(Some("0:00"));
    time.add_css_class("rec-time");
    let square = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    square.add_css_class("rec-square");
    square.set_halign(gtk::Align::Center);
    square.set_valign(gtk::Align::Center);
    let stop = gtk::Button::new();
    stop.set_child(Some(&square));
    stop.add_css_class("rec-stop");
    stop.set_tooltip_text(Some("Stop recording"));
    stop.set_valign(gtk::Align::Center);
    stop.connect_clicked(move |_| on_stop());

    let pill = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    pill.add_css_class("recording-control");
    pill.append(&dot);
    pill.append(&time);
    pill.append(&stop);

    let window = gtk::Window::new();
    window.init_layer_shell();
    window.set_layer(Layer::Overlay);
    window.set_anchor(Edge::Top, true);
    window.set_margin(Edge::Top, TOP);
    window.set_exclusive_zone(0);
    window.set_keyboard_mode(KeyboardMode::None);
    window.set_monitor(Some(monitor));
    window.set_namespace(Some("skyshot-recording"));
    window.add_css_class("recording-control-window");
    window.set_child(Some(&pill));
    window.present();

    let started: Rc<Cell<Option<Instant>>> = Rc::new(Cell::new(None));
    let ticker = {
        let (time, started) = (time.clone(), started.clone());
        glib::timeout_add_local(Duration::from_millis(250), move || {
            if let Some(start) = started.get() {
                time.set_text(&clock(start.elapsed()));
            }
            glib::ControlFlow::Continue
        })
    };
    Control { window, pill, time, stop, started, ticker: Some(ticker) }
}

impl Control {
    /// The recording runs from now on: the time starts counting.
    pub fn started(&self) {
        self.started.set(Some(Instant::now()));
        self.time.set_text("0:00");
    }

    /// After Stop: "Saving…" until the file is written.
    pub fn saving(&self) {
        self.pill.add_css_class("saving");
        self.time.set_text("Saving…");
        self.stop.set_visible(false);
    }

    /// Takes the control away.
    pub fn close(mut self) {
        if let Some(ticker) = self.ticker.take() {
            ticker.remove();
        }
        self.window.destroy();
    }
}

/// 0:42, 12:05, 1:02:15
fn clock(elapsed: Duration) -> String {
    let s = elapsed.as_secs();
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}
