//! Skyshot Settings: the only window Skyshot has. Opened from the app launcher ("Skyshot Settings")
//! or with Super + Shift + 1 from anywhere. Categories on the left,
//! the chosen one on the right in grouped cards, × top right.
//!
//! Every change is saved at once (config.rs); the background part reads the settings at each
//! capture, so nothing needs restarting.
//!
//! Pages: General, Screenshots, Recording, Keyboard shortcuts, About.
use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{Align, Box as GtkBox, Button, Label, Orientation, gio, glib};

mod shortcuts_page;

use crate::config::{self, Codec, Config, Naming, ShotFormat, VideoFormat, VideoQuality};

const APP_ID: &str = "io.github.trantlion.Skyshot.Settings";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Category {
    General,
    Screenshots,
    Recording,
    Shortcuts,
    About,
}

impl Category {
    const ALL: [Category; 5] =
        [Category::General, Category::Screenshots, Category::Recording, Category::Shortcuts, Category::About];

    fn title(self) -> &'static str {
        match self {
            Category::General => "General",
            Category::Screenshots => "Screenshots",
            Category::Recording => "Recording",
            Category::Shortcuts => "Keyboard shortcuts",
            Category::About => "About",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Category::General => "general",
            Category::Screenshots => "screenshots",
            Category::Recording => "recording",
            Category::Shortcuts => "shortcuts",
            Category::About => "about",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Category::General => "skyshot-general-symbolic",
            Category::Screenshots => "skyshot-screenshots-symbolic",
            Category::Recording => "skyshot-recording-symbolic",
            Category::Shortcuts => "skyshot-keyboard-symbolic",
            Category::About => "skyshot-about-symbolic",
        }
    }
}

/// Runs Skyshot Settings. A second start (launcher or Super + Shift + 1) only brings the open
/// window to the front.
pub fn run() -> ExitCode {
    let app = gtk::Application::builder().application_id(APP_ID).build();
    app.connect_startup(|_| {
        // GStreamer knows which codecs the graphics card can encode (Recording)
        if let Err(e) = gstreamer::init() {
            eprintln!("Skyshot Settings: GStreamer didn't start ({e}).");
        }
        crate::load_css();
        crate::icons::install();
        gtk::Window::set_default_icon_name("io.github.trantlion.Skyshot");
        // Dark, for anything GTK draws itself (GTK 4.20 and newer; older ones simply skip it)
        if let Some(settings) = gtk::Settings::default()
            && let Some(spec) = settings.find_property("gtk-interface-color-scheme")
            && let Some(choices) = glib::EnumClass::with_type(spec.value_type())
            && let Some(dark) = choices.to_value_by_nick("dark")
        {
            settings.set_property_from_value("gtk-interface-color-scheme", &dark);
        }
    });
    app.connect_activate(|app| {
        if let Some(window) = app.active_window() {
            window.present();
            return;
        }
        build(app).present();
    });
    let _ = app.run_with_args::<&str>(&[]);
    ExitCode::SUCCESS
}

fn build(app: &gtk::Application) -> gtk::ApplicationWindow {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Skyshot Settings")
        .default_width(1000)
        .default_height(680)
        .build();
    window.add_css_class("skyshot-settings");
    // No title bar of KDE's: the window draws its own edge, and × sits top right.
    let no_bar = GtkBox::new(Orientation::Horizontal, 0);
    no_bar.set_visible(false);
    window.set_titlebar(Some(&no_bar));

    let config = Rc::new(RefCell::new(Config::load()));
    // Questions dim the whole window from here; a page can take the keyboard for a while
    let overlay = gtk::Overlay::new();
    let grab: KeyGrab = Rc::new(RefCell::new(None));

    // ----- Categories on the left -----
    let side = GtkBox::new(Orientation::Vertical, 2);
    side.add_css_class("settings-categories");
    side.set_size_request(240, -1);
    let brand = Label::new(Some("Skyshot"));
    brand.add_css_class("dialog-title");
    brand.set_xalign(0.0);
    let brand_handle = gtk::WindowHandle::new();
    brand_handle.set_child(Some(&brand));
    side.append(&brand_handle);

    // ----- The chosen category on the right -----
    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::None);
    stack.set_vexpand(true);
    let title = Label::new(None);
    title.add_css_class("dialog-title");
    title.set_xalign(0.0);
    title.set_hexpand(true);
    title.set_valign(Align::Center);
    let close = Button::from_icon_name("skyshot-close-symbolic");
    close.set_has_frame(false);
    close.add_css_class("icon-button");
    close.set_tooltip_text(Some("Close"));
    close.set_valign(Align::Center);
    {
        let window = window.clone();
        close.connect_clicked(move |_| window.close());
    }
    let header = GtkBox::new(Orientation::Horizontal, 12);
    header.add_css_class("settings-header");
    header.append(&title);
    header.append(&close);
    let header_handle = gtk::WindowHandle::new();
    header_handle.set_child(Some(&header));
    let right = GtkBox::new(Orientation::Vertical, 0);
    right.set_hexpand(true);
    right.append(&header_handle);
    right.append(&stack);

    let mut buttons: Vec<(Category, Button)> = Vec::new();
    for category in Category::ALL {
        if category == Category::Shortcuts {
            let line = GtkBox::new(Orientation::Horizontal, 0);
            line.add_css_class("settings-separator");
            side.append(&line);
        }
        let row = GtkBox::new(Orientation::Horizontal, 10);
        let icon = gtk::Image::from_icon_name(category.icon());
        icon.set_pixel_size(20);
        icon.add_css_class("category-icon");
        let name = Label::new(Some(category.title()));
        name.set_xalign(0.0);
        row.append(&icon);
        row.append(&name);
        let button = Button::builder().child(&row).has_frame(false).build();
        button.add_css_class("menu-item");
        button.add_css_class("page-item");
        button.add_css_class("settings-category");
        side.append(&button);
        buttons.push((category, button));

        let page = page(&stack, category);
        match category {
            Category::General => general(&page, &window, &config),
            Category::Screenshots => screenshots(&page, &config),
            Category::Recording => recording(&page, &config),
            Category::Shortcuts => shortcuts_page::build(&page, &window, &overlay, &grab),
            Category::About => about(&page, &window),
        }
    }
    let buttons = Rc::new(buttons);
    let select = {
        let (buttons, stack, title) = (buttons.clone(), stack.clone(), title.clone());
        move |category: Category| {
            stack.set_visible_child_name(category.id());
            title.set_label(category.title());
            for (c, b) in buttons.iter() {
                if *c == category {
                    b.add_css_class("active");
                } else {
                    b.remove_css_class("active");
                }
            }
        }
    };
    for (category, button) in buttons.iter() {
        let (select, category) = (select.clone(), *category);
        button.connect_clicked(move |_| select(category));
    }
    select(Category::General);

    let body = GtkBox::new(Orientation::Horizontal, 0);
    body.add_css_class("settings-body");
    body.set_overflow(gtk::Overflow::Hidden);
    body.append(&side);
    body.append(&right);
    overlay.set_child(Some(&body));
    window.set_child(Some(&overlay));

    // Keys: first whoever took them (a shortcut being typed, a question), then Esc closes, like
    // every sheet.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    {
        let window = window.clone();
        keys.connect_key_pressed(move |controller, keyval, keycode, state| {
            let taker = grab.borrow().clone();
            if let Some(taker) = taker {
                let group = controller
                    .current_event()
                    .and_then(|e| e.downcast::<gtk::gdk::KeyEvent>().ok())
                    .map(|e| e.layout())
                    .unwrap_or(0);
                if taker(&KeyPress { keyval, keycode, state, group }) {
                    return glib::Propagation::Stop;
                }
            }
            if keyval == gtk::gdk::Key::Escape {
                window.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    window.add_controller(keys);
    window
}

/// A key press, for whoever took the keyboard.
struct KeyPress {
    keyval: gtk::gdk::Key,
    keycode: u32,
    state: gtk::gdk::ModifierType,
    /// The keyboard layout in use
    group: u32,
}

/// Who takes the keys right now (returns true if it used the key).
type KeyGrab = Rc<RefCell<Option<Rc<dyn Fn(&KeyPress) -> bool>>>>;

/// A question: the whole window dims, a card in the middle, Cancel and the answer at the
/// bottom right. Esc or Cancel closes it.
fn ask(overlay: &gtk::Overlay, grab: &KeyGrab, title: &str, text: &str, yes: &str, on_yes: impl Fn() + 'static) {
    let dim = GtkBox::new(Orientation::Vertical, 0);
    dim.add_css_class("question-dim");
    dim.set_hexpand(true);
    dim.set_vexpand(true);
    let card = GtkBox::new(Orientation::Vertical, 10);
    card.add_css_class("question");
    card.set_halign(Align::Center);
    card.set_valign(Align::Center);
    card.set_size_request(420, -1);
    let heading = Label::new(Some(title));
    heading.add_css_class("dialog-title");
    heading.set_xalign(0.0);
    let words = Label::new(Some(text));
    words.add_css_class("question-text");
    words.set_xalign(0.0);
    words.set_wrap(true);
    let cancel = secondary("Cancel");
    let answer = Button::with_label(yes);
    answer.add_css_class("accent-button");
    let buttons = GtkBox::new(Orientation::Horizontal, 10);
    buttons.add_css_class("question-buttons");
    buttons.set_halign(Align::End);
    buttons.append(&cancel);
    buttons.append(&answer);
    card.append(&heading);
    card.append(&words);
    card.append(&buttons);
    dim.append(&card);
    // Clicks on the dimmed part do nothing
    dim.add_controller(gtk::GestureClick::new());
    overlay.add_overlay(&dim);

    let close: Rc<dyn Fn()> = {
        let (overlay, dim, grab) = (overlay.clone(), dim.clone(), grab.clone());
        Rc::new(move || {
            overlay.remove_overlay(&dim);
            grab.replace(None);
        })
    };
    {
        let close = close.clone();
        cancel.connect_clicked(move |_| close());
    }
    {
        let close = close.clone();
        answer.connect_clicked(move |_| {
            close();
            on_yes();
        });
    }
    {
        let close = close.clone();
        grab.replace(Some(Rc::new(move |key: &KeyPress| {
            if key.keyval == gtk::gdk::Key::Escape {
                close();
            }
            true // nothing else while the question is open
        })));
    }
    answer.grab_focus();
}

// ---------- General ----------

fn general(page: &GtkBox, window: &gtk::ApplicationWindow, config: &Rc<RefCell<Config>>) {
    // Notes at the top: the background part isn't running; the chosen folder is missing.
    let not_running = note_box("Skyshot isn’t running, so the shortcuts don’t work right now.");
    let start = Button::with_label("Start Skyshot");
    start.add_css_class("accent-button");
    start.set_valign(Align::Center);
    start.connect_clicked(|b| {
        start_background();
        b.set_sensitive(false);
        let b = b.clone();
        glib::timeout_add_local_once(Duration::from_secs(3), move || b.set_sensitive(true));
    });
    not_running.append(&start);
    not_running.set_visible(false);
    page.append(&not_running);

    let missing = note_box("");
    missing.set_visible(false);
    page.append(&missing);

    // Saving
    let card = group(page, "Saving");
    let folder_name = Label::new(None);
    folder_name.set_xalign(0.0);
    folder_name.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    folder_name.set_max_width_chars(18);
    let folder_icon = gtk::Image::from_icon_name("skyshot-folder-symbolic");
    folder_icon.set_pixel_size(18);
    let folder_field = GtkBox::new(Orientation::Horizontal, 8);
    folder_field.add_css_class("settings-folder");
    folder_field.set_size_request(180, -1);
    folder_field.append(&folder_icon);
    folder_field.append(&folder_name);
    let change = secondary("Change…");
    let save_controls = GtkBox::new(Orientation::Horizontal, 8);
    save_controls.append(&folder_field);
    save_controls.append(&change);
    add(&card, &row("Save to", Some("Where pictures and videos go"), Some(save_controls.upcast_ref())));

    let (naming_button, naming_label, naming_menu) = dropdown();
    let naming_row = row("File names", Some(""), Some(naming_button.upcast_ref()));
    let naming_help = desc_of(&naming_row);
    add(&card, &naming_row);

    // Feedback
    let card = group(page, "Feedback");
    let sound = switch(config.borrow().shutter_sound);
    add(&card, &row("Shutter sound", Some("A soft sound when a picture is taken. Videos are always silent."), Some(sound.upcast_ref())));
    {
        let config = config.clone();
        sound.connect_active_notify(move |s| {
            config.borrow_mut().shutter_sound = s.is_active();
            store(&config.borrow());
        });
    }

    // Starting
    let card = group(page, "Starting");
    let autostart = switch(config::starts_with_computer());
    add(
        &card,
        &row(
            "Start with the computer",
            Some("Skyshot waits in the background from login, so the shortcuts always work."),
            Some(autostart.upcast_ref()),
        ),
    );
    autostart.connect_active_notify(|s| {
        if let Err(e) = config::set_starts_with_computer(s.is_active()) {
            eprintln!("Skyshot Settings: couldn't change Autostart: {e}");
        }
    });

    // Showing the current values, and the notes
    let refresh: Rc<dyn Fn()> = {
        let (config, folder_name, naming_label, naming_help, missing, not_running) = (
            config.clone(),
            folder_name.clone(),
            naming_label.clone(),
            naming_help.clone(),
            missing.clone(),
            not_running.clone(),
        );
        Rc::new(move || {
            let c = config.borrow();
            let folder = c.chosen_folder();
            folder_name.set_label(&folder_label(&folder));
            folder_name.set_tooltip_text(Some(&folder.to_string_lossy()));
            naming_label.set_label(c.naming.title());
            naming_help.set_label(&c.naming.example());
            // The chosen folder is back: the note goes.
            match config::missing() {
                Some((gone, count)) if c.folder.as_ref() == Some(&gone) && !gone.is_dir() => {
                    let files = if count == 1 { "1 file was".to_string() } else { format!("{count} files were") };
                    set_note_text(
                        &missing,
                        &format!("The folder “{}” wasn’t found, so {files} saved to the Desktop instead.", folder_label(&gone)),
                    );
                    missing.set_visible(true);
                }
                Some(_) => {
                    config::clear_missing();
                    missing.set_visible(false);
                }
                None => missing.set_visible(false),
            }
            not_running.set_visible(!background_running());
        })
    };
    refresh();
    {
        let refresh = refresh.clone();
        let page = page.clone();
        glib::timeout_add_local(Duration::from_secs(2), move || {
            if page.root().is_none() {
                return glib::ControlFlow::Break;
            }
            refresh();
            glib::ControlFlow::Continue
        });
    }

    // File names: the menu with the three ways and an example of each
    let list = GtkBox::new(Orientation::Vertical, 2);
    let mut checks = Vec::new();
    for naming in Naming::ALL {
        let words = GtkBox::new(Orientation::Vertical, 2);
        words.set_hexpand(true);
        let name = Label::new(Some(naming.title()));
        name.set_xalign(0.0);
        let example = Label::new(Some(&naming.example()));
        example.add_css_class("menu-hint");
        example.set_xalign(0.0);
        words.append(&name);
        words.append(&example);
        let check = gtk::Image::from_icon_name("skyshot-check-symbolic");
        check.set_pixel_size(16);
        let inside = GtkBox::new(Orientation::Horizontal, 8);
        inside.append(&words);
        inside.append(&check);
        let item = Button::builder().child(&inside).has_frame(false).build();
        item.add_css_class("menu-item");
        item.add_css_class("two-line");
        list.append(&item);
        checks.push((naming, check));
        let (config, refresh, menu) = (config.clone(), refresh.clone(), naming_menu.clone());
        item.connect_clicked(move |_| {
            config.borrow_mut().naming = naming;
            store(&config.borrow());
            menu.popdown();
            refresh();
        });
    }
    naming_menu.set_child(Some(&list));
    {
        let config = config.clone();
        naming_menu.connect_show(move |_| {
            let now = config.borrow().naming;
            for (naming, check) in &checks {
                check.set_opacity(if *naming == now { 1.0 } else { 0.0 });
                // The chosen entry is highlighted too
                if let Some(item) = check.parent().and_then(|inside| inside.parent()) {
                    if *naming == now {
                        item.add_css_class("selected");
                    } else {
                        item.remove_css_class("selected");
                    }
                }
            }
        });
    }

    // Change…: KDE's folder chooser
    {
        let (config, refresh, window) = (config.clone(), refresh.clone(), window.clone());
        change.connect_clicked(move |_| {
            let dialog = gtk::FileDialog::builder().title("Where should pictures and videos go?").modal(true).build();
            dialog.set_initial_folder(Some(&gio::File::for_path(config.borrow().chosen_folder())));
            let (config, refresh) = (config.clone(), refresh.clone());
            dialog.select_folder(Some(&window), gio::Cancellable::NONE, move |result| {
                let Ok(file) = result else { return }; // cancelled
                let Some(path) = file.path() else { return };
                config.borrow_mut().folder = if path == config::desktop() { None } else { Some(path) };
                store(&config.borrow());
                config::clear_missing();
                refresh();
            });
        });
    }
}

// ---------- Screenshots ----------

fn screenshots(page: &GtkBox, config: &Rc<RefCell<Config>>) {
    let card = group(page, "Format");
    let format = {
        let (c1, c2) = (config.clone(), config.clone());
        choice(
            move || ShotFormat::ALL.iter().map(|f| Entry::plain(f.title())).collect(),
            move || ShotFormat::ALL.iter().position(|f| *f == c1.borrow().shot_format).unwrap_or(0),
            move |i| {
                c2.borrow_mut().shot_format = ShotFormat::ALL[i];
                store(&c2.borrow());
            },
        )
    };
    add(
        &card,
        &row("Format", Some("PNG keeps every pixel. JPG and WebP make smaller files."), Some(format.button.upcast_ref())),
    );

    // Quality: 50–100 % in steps of 5; greyed out (still visible) for PNG
    let quality = stepper();
    let quality_row = row("Quality", Some(""), Some(quality.widget.upcast_ref()));
    let quality_help = desc_of(&quality_row);
    add(&card, &quality_row);

    let card = group(page, "In the picture");
    let pointer = switch(config.borrow().shot_pointer);
    add(&card, &row("Show the pointer", Some("Include the mouse pointer in screenshots."), Some(pointer.upcast_ref())));
    {
        let config = config.clone();
        pointer.connect_active_notify(move |s| {
            config.borrow_mut().shot_pointer = s.is_active();
            store(&config.borrow());
        });
    }
    let shadow = switch(config.borrow().window_shadow);
    add(
        &card,
        &row("Window shadow", Some("Window screenshots keep their rounded corners and shadow."), Some(shadow.upcast_ref())),
    );
    {
        let config = config.clone();
        shadow.connect_active_notify(move |s| {
            config.borrow_mut().window_shadow = s.is_active();
            store(&config.borrow());
        });
    }

    let refresh: Rc<dyn Fn()> = {
        let (config, format, quality, quality_row, quality_help) =
            (config.clone(), format.clone(), quality.clone(), quality_row.clone(), quality_help.clone());
        Rc::new(move || {
            let c = config.borrow();
            format.show();
            quality.value.set_label(&format!("{} %", c.shot_quality));
            let lossy = c.shot_format != ShotFormat::Png;
            quality_row.set_sensitive(lossy);
            if lossy {
                quality_row.remove_css_class("off");
            } else {
                quality_row.add_css_class("off");
            }
            quality_help.set_label(if lossy {
                "Higher keeps more detail, lower makes smaller files."
            } else {
                "Only for JPG and WebP."
            });
            quality.less.set_sensitive(c.shot_quality > 50);
            quality.more.set_sensitive(c.shot_quality < 100);
        })
    };
    format.after_pick(refresh.clone());
    for (button, step) in [(&quality.less, -5i32), (&quality.more, 5i32)] {
        let (config, refresh) = (config.clone(), refresh.clone());
        button.connect_clicked(move |_| {
            {
                let mut c = config.borrow_mut();
                c.shot_quality = (c.shot_quality as i32 + step).clamp(50, 100) as u32;
            }
            store(&config.borrow());
            refresh();
        });
    }
    refresh();
}

// ---------- Recording ----------

fn recording(page: &GtkBox, config: &Rc<RefCell<Config>>) {
    // The chosen codec didn't work last time
    let fell_back = note_box("");
    fell_back.set_visible(false);
    page.append(&fell_back);

    let card = group(page, "Format");
    let format = {
        let (c1, c2) = (config.clone(), config.clone());
        choice(
            || {
                VideoFormat::ALL
                    .iter()
                    .map(|f| {
                        if *f == VideoFormat::Webm && !Codec::Av1.available() {
                            Entry::off(f.title(), "only with AV1, not supported here")
                        } else {
                            Entry::plain(f.title())
                        }
                    })
                    .collect()
            },
            move || VideoFormat::ALL.iter().position(|f| *f == c1.borrow().video_format).unwrap_or(0),
            move |i| {
                let mut c = c2.borrow_mut();
                c.video_format = VideoFormat::ALL[i];
                // WebM holds AV1 only
                if c.video_format == VideoFormat::Webm {
                    c.codec = Codec::Av1;
                }
                drop(c);
                store(&c2.borrow());
            },
        )
    };
    add(&card, &row("Format", Some("MP4 plays everywhere. MKV and WebM are open formats."), Some(format.button.upcast_ref())));

    let codec = {
        let (c0, c1, c2) = (config.clone(), config.clone(), config.clone());
        choice(
            move || {
                let webm = c0.borrow().video_format == VideoFormat::Webm;
                Codec::ALL
                    .iter()
                    .map(|c| {
                        if !c.available() {
                            Entry::off(c.title(), "not supported here")
                        } else if webm && *c != Codec::Av1 {
                            Entry::off(c.title(), "not in WebM")
                        } else {
                            Entry::plain(c.title())
                        }
                    })
                    .collect()
            },
            move || Codec::ALL.iter().position(|c| *c == c1.borrow().codec).unwrap_or(0),
            move |i| {
                c2.borrow_mut().codec = Codec::ALL[i];
                store(&c2.borrow());
                config::clear_fallback(); // a codec was picked again: the note goes
            },
        )
    };
    add(
        &card,
        &row(
            "Video codec",
            Some("H.264 works on every device. HEVC and AV1 make smaller files."),
            Some(codec.button.upcast_ref()),
        ),
    );

    const RATES: [u32; 2] = [30, 60];
    let rate = {
        let (c1, c2) = (config.clone(), config.clone());
        choice(
            || RATES.iter().map(|r| Entry::plain(&format!("{r} fps"))).collect(),
            move || RATES.iter().position(|r| *r == c1.borrow().fps).unwrap_or(1),
            move |i| {
                c2.borrow_mut().fps = RATES[i];
                store(&c2.borrow());
            },
        )
    };
    add(&card, &row("Frame rate", Some("60 is smoother, 30 makes smaller files."), Some(rate.button.upcast_ref())));

    let quality = {
        let (c1, c2) = (config.clone(), config.clone());
        choice(
            || VideoQuality::ALL.iter().map(|q| Entry::explained(q.title(), q.meaning())).collect(),
            move || VideoQuality::ALL.iter().position(|q| *q == c1.borrow().video_quality).unwrap_or(1),
            move |i| {
                c2.borrow_mut().video_quality = VideoQuality::ALL[i];
                store(&c2.borrow());
            },
        )
    };
    let quality_row = row("Quality", Some(""), Some(quality.button.upcast_ref()));
    let quality_help = desc_of(&quality_row);
    add(&card, &quality_row);

    let card = group(page, "Sound");
    let sound = switch(config.borrow().video_sound);
    add(&card, &row("Record system sound", Some("What you hear is recorded too. Never the microphone."), Some(sound.upcast_ref())));
    {
        let config = config.clone();
        sound.connect_active_notify(move |s| {
            config.borrow_mut().video_sound = s.is_active();
            store(&config.borrow());
        });
    }

    let card = group(page, "In the video");
    let pointer = switch(config.borrow().video_pointer);
    add(&card, &row("Show the pointer", Some("Include the mouse pointer in videos."), Some(pointer.upcast_ref())));
    {
        let config = config.clone();
        pointer.connect_active_notify(move |s| {
            config.borrow_mut().video_pointer = s.is_active();
            store(&config.borrow());
        });
    }

    let refresh: Rc<dyn Fn()> = {
        let (format, codec, rate, quality, quality_help, fell_back, config) = (
            format.clone(),
            codec.clone(),
            rate.clone(),
            quality.clone(),
            quality_help.clone(),
            fell_back.clone(),
            config.clone(),
        );
        Rc::new(move || {
            format.show();
            codec.show();
            rate.show();
            quality.show();
            // What the chosen quality means, and about how big a minute of the whole screen gets
            let c = config.borrow();
            let mut help = c.video_quality.meaning().to_string();
            if let Some((w, h)) = main_screen_pixels() {
                let bits = w * h * c.fps as f64 * c.codec.bits_per_pixel(c.video_quality);
                let mb_per_minute = (bits.clamp(2_000_000.0, 150_000_000.0) * 60.0 / 8.0 / 1_000_000.0 / 10.0).round() * 10.0;
                help.push_str(&format!(" About {mb_per_minute:.0} MB a minute for the whole screen."));
            }
            quality_help.set_label(&help);
            drop(c);
            match config::fallback() {
                Some(gone) if gone == config.borrow().codec => {
                    set_note_text(
                        &fell_back,
                        &format!(
                            "{} didn’t work on this graphics card, so your last video was recorded with H.264.",
                            gone.title()
                        ),
                    );
                    fell_back.set_visible(true);
                }
                _ => fell_back.set_visible(false),
            }
        })
    };
    for c in [&format, &codec, &rate, &quality] {
        c.after_pick(refresh.clone());
    }
    refresh();
    // A video recorded meanwhile may bring the note
    let page = page.clone();
    glib::timeout_add_local(Duration::from_secs(2), move || {
        if page.root().is_none() {
            return glib::ControlFlow::Break;
        }
        refresh();
        glib::ControlFlow::Continue
    });
}

/// "Desktop" for the Desktop, otherwise the folder's own name.
fn folder_label(folder: &std::path::Path) -> String {
    if folder == config::desktop() {
        return "Desktop".into();
    }
    folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| folder.to_string_lossy().to_string())
}

fn store(config: &Config) {
    if let Err(e) = config.save() {
        eprintln!("Skyshot Settings: couldn't save the settings: {e}");
    }
}

/// The background part owns Skyshot's address on the session bus while it runs.
fn background_running() -> bool {
    let Ok(conn) = zbus::blocking::Connection::session() else { return true };
    conn.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "NameHasOwner",
        &("io.github.trantlion.Skyshot",),
    )
    .ok()
    .and_then(|reply| reply.body().deserialize::<bool>().ok())
    .unwrap_or(true)
}

/// Starts the background part (the same program, without --settings), on its own.
fn start_background() {
    if let Err(e) = crate::spawn_self(&[]) {
        eprintln!("Skyshot Settings: couldn't start Skyshot: {e}");
    }
}

/// The first screen's size in real pixels.
fn main_screen_pixels() -> Option<(f64, f64)> {
    let display = gtk::gdk::Display::default()?;
    let monitor = display.monitors().item(0).and_downcast::<gtk::gdk::Monitor>()?;
    let g = monitor.geometry();
    Some((g.width() as f64 * monitor.scale(), g.height() as f64 * monitor.scale()))
}

// ---------- About ----------

const SOURCE_CODE: &str = "https://github.com/Trantlion/skyshot";

fn about(page: &GtkBox, window: &gtk::ApplicationWindow) {
    // Who and what
    let identity = GtkBox::new(Orientation::Horizontal, 16);
    identity.add_css_class("settings-card");
    identity.add_css_class("about-identity");
    // The mark: the app icon without its tile
    let icon_tile = gtk::Image::from_icon_name("skyshot-mark");
    icon_tile.set_pixel_size(56);
    icon_tile.set_valign(Align::Center);
    let words = GtkBox::new(Orientation::Vertical, 3);
    words.set_valign(Align::Center);
    let name = Label::new(Some("Skyshot"));
    name.add_css_class("about-name");
    name.set_xalign(0.0);
    let what = Label::new(Some(&format!(
        "Screenshots and recordings for SteamOS · version {}",
        env!("CARGO_PKG_VERSION")
    )));
    what.add_css_class("settings-desc");
    what.set_xalign(0.0);
    words.append(&name);
    words.append(&what);
    identity.append(&icon_tile);
    identity.append(&words);
    page.append(&identity);

    // Status of the background part
    let card = group(page, "Status");
    // Said the way people think of it: do the shortcuts work right now?
    let action = Button::with_label("Restart");
    let status = row("Shortcuts", Some(""), Some(action.upcast_ref()));
    let status_help = desc_of(&status);
    add(&card, &status);

    // Details
    let card = group(page, "Details");
    let version = Label::new(Some(env!("CARGO_PKG_VERSION")));
    version.add_css_class("settings-desc");
    add(&card, &row("Version", None, Some(version.upcast_ref())));
    let licence = Label::new(Some("GPL-3.0"));
    licence.add_css_class("settings-desc");
    add(
        &card,
        &row(
            "Licence",
            Some("Free to use, share and change. Changed versions stay open source too."),
            Some(licence.upcast_ref()),
        ),
    );
    let github = secondary("Open on GitHub");
    add(&card, &row("Source code", Some("github.com/Trantlion/skyshot"), Some(github.upcast_ref())));
    {
        let window = window.clone();
        github.connect_clicked(move |_| {
            gtk::UriLauncher::new(SOURCE_CODE).launch(Some(&window), gio::Cancellable::NONE, |result| {
                if let Err(e) = result {
                    eprintln!("Skyshot Settings: couldn't open the browser ({e}).");
                }
            });
        });
    }

    let copyright = Label::new(Some("Copyright 2026 Trantlion. Made with GTK, GStreamer and Rust."));
    copyright.add_css_class("settings-desc");
    copyright.add_css_class("about-copyright");
    copyright.set_xalign(0.0);
    copyright.set_wrap(true);
    // Right under the details (12 px), not a section of its own
    if let Some(details) = card.parent().and_downcast::<GtkBox>() {
        details.append(&copyright);
    }

    // Restart, or Start Skyshot (the one amber button) when it isn't running
    let refresh: Rc<dyn Fn()> = {
        let (action, status_help) = (action.clone(), status_help.clone());
        Rc::new(move || {
            if background_running() {
                action.set_label("Restart");
                action.remove_css_class("accent-button");
                action.add_css_class("secondary-button");
                status_help.set_label(if config::starts_with_computer() {
                    "Ready. Skyshot starts by itself with Desktop Mode."
                } else {
                    "Ready until you log out. Skyshot doesn’t start by itself (see General)."
                });
            } else {
                action.set_label("Start Skyshot");
                action.remove_css_class("secondary-button");
                action.add_css_class("accent-button");
                status_help.set_label("Not working right now, because Skyshot isn’t running.");
            }
        })
    };
    refresh();
    {
        let refresh = refresh.clone();
        action.connect_clicked(move |b| {
            b.set_sensitive(false);
            if background_running() {
                stop_background();
            }
            start_background();
            let (b, refresh) = (b.clone(), refresh.clone());
            glib::timeout_add_local_once(Duration::from_millis(1500), move || {
                b.set_sensitive(true);
                refresh();
            });
        });
    }
    let page = page.clone();
    glib::timeout_add_local(Duration::from_secs(2), move || {
        if page.root().is_none() {
            return glib::ControlFlow::Break;
        }
        refresh();
        glib::ControlFlow::Continue
    });
}

/// Asks the running background part to stop (like Ctrl + C: it saves a running recording and
/// gives its shortcuts back), and waits up to 3 seconds for it.
fn stop_background() {
    let Ok(conn) = zbus::blocking::Connection::session() else { return };
    let pid = conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetConnectionUnixProcessID",
            &("io.github.trantlion.Skyshot",),
        )
        .ok()
        .and_then(|reply| reply.body().deserialize::<u32>().ok());
    let Some(pid) = pid else { return };
    unsafe {
        libc::kill(pid as libc::pid_t, libc::SIGINT);
    }
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(100));
        if !background_running() {
            return;
        }
    }
    eprintln!("Skyshot Settings: the background part didn't stop in time.");
}

// ---------- Building blocks ----------

/// A category page: a scrolled column.
fn page(stack: &gtk::Stack, category: Category) -> GtkBox {
    let column = GtkBox::new(Orientation::Vertical, 28);
    column.add_css_class("settings-page");
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .child(&column)
        .build();
    stack.add_named(&scroller, Some(category.id()));
    column
}

/// A group: a heading in capitals above a card. Returns the card.
fn group(page: &GtkBox, heading: &str) -> GtkBox {
    let group = GtkBox::new(Orientation::Vertical, 12);
    let label = Label::new(Some(&heading.to_uppercase()));
    label.add_css_class("section-label");
    label.add_css_class("settings-heading");
    label.set_xalign(0.0);
    group.append(&label);
    let card = GtkBox::new(Orientation::Vertical, 0);
    card.add_css_class("settings-card");
    card.set_overflow(gtk::Overflow::Hidden);
    group.append(&card);
    page.append(&group);
    card
}

/// Adds a row to a card, with a hairline before it when it isn't the first.
fn add(card: &GtkBox, row: &impl IsA<gtk::Widget>) {
    if card.first_child().is_some() {
        let line = GtkBox::new(Orientation::Horizontal, 0);
        line.add_css_class("settings-divider");
        card.append(&line);
    }
    card.append(row);
}

/// One setting: name (and a line of help) on the left, its control on the right. Clicking
/// anywhere on a row with a switch works the switch.
fn row(name: &str, desc: Option<&str>, control: Option<&gtk::Widget>) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 16);
    row.add_css_class("settings-row");
    let words = GtkBox::new(Orientation::Vertical, 3);
    words.set_hexpand(true);
    words.set_valign(Align::Center);
    let name_label = Label::new(Some(name));
    name_label.add_css_class("settings-name");
    name_label.set_xalign(0.0);
    name_label.set_wrap(true);
    words.append(&name_label);
    let desc_label = Label::new(desc);
    desc_label.add_css_class("settings-desc");
    desc_label.set_xalign(0.0);
    desc_label.set_wrap(true);
    desc_label.set_visible(desc.is_some());
    words.append(&desc_label);
    row.append(&words);
    if let Some(control) = control {
        control.set_valign(Align::Center);
        row.append(control);
        if let Some(switch) = control.downcast_ref::<gtk::Switch>() {
            row.add_css_class("clickable");
            let click = gtk::GestureClick::new();
            let (r, switch) = (row.clone(), switch.clone());
            click.connect_released(move |_, _, x, y| {
                if let Some(hit) = r.pick(x, y, gtk::PickFlags::DEFAULT)
                    && (hit == switch.clone().upcast::<gtk::Widget>() || hit.is_ancestor(&switch))
                {
                    return;
                }
                switch.set_active(!switch.is_active());
            });
            row.add_controller(click);
        }
    }
    row
}

/// The help line of a row made by `row`.
fn desc_of(row: &GtkBox) -> Label {
    row.first_child()
        .and_then(|words| words.last_child())
        .and_downcast::<Label>()
        .expect("a settings row has a help line")
}

fn switch(on: bool) -> gtk::Switch {
    let s = gtk::Switch::new();
    s.set_active(on);
    s.set_valign(Align::Center);
    s
}

fn secondary(label: &str) -> Button {
    let b = Button::with_label(label);
    b.add_css_class("secondary-button");
    b
}

/// A dropdown field (current choice and a chevron) and its menu, right-aligned under it.
fn dropdown() -> (gtk::MenuButton, Label, gtk::Popover) {
    let label = Label::new(None);
    label.set_xalign(0.0);
    label.set_hexpand(true);
    let chevron = gtk::Image::from_icon_name("skyshot-chevron-down-symbolic");
    chevron.set_pixel_size(16);
    chevron.add_css_class("chevron");
    let inside = GtkBox::new(Orientation::Horizontal, 8);
    inside.append(&label);
    inside.append(&chevron);
    let menu = gtk::Popover::new();
    menu.set_has_arrow(false);
    menu.set_position(gtk::PositionType::Bottom);
    menu.set_halign(Align::End);
    menu.add_css_class("context-menu");
    menu.add_css_class("dropdown-menu");
    let button = gtk::MenuButton::new();
    button.set_child(Some(&inside));
    button.set_has_frame(false);
    button.set_popover(Some(&menu));
    button.set_always_show_arrow(false);
    button.add_css_class("settings-dropdown");
    button.set_halign(Align::End);
    button.set_hexpand(false);
    button.set_size_request(200, -1);
    button.connect_active_notify(|b| {
        if b.is_active() {
            b.add_css_class("open");
        } else {
            b.remove_css_class("open");
        }
    });
    (button, label, menu)
}

/// A calm amber note with a warning sign.
fn note_box(text: &str) -> GtkBox {
    let b = GtkBox::new(Orientation::Horizontal, 12);
    b.add_css_class("settings-alert");
    let icon = gtk::Image::from_icon_name("skyshot-warning-symbolic");
    icon.set_pixel_size(18);
    icon.set_valign(Align::Center);
    let label = Label::new(Some(text));
    label.set_xalign(0.0);
    label.set_wrap(true);
    label.set_hexpand(true);
    label.set_valign(Align::Center);
    b.append(&icon);
    b.append(&label);
    b
}

fn set_note_text(note: &GtkBox, text: &str) {
    if let Some(label) = note.first_child().and_then(|i| i.next_sibling()).and_downcast::<Label>() {
        label.set_label(text);
    }
}

/// One entry of a dropdown menu. `off`: shown greyed out with why, can't be chosen.
struct Entry {
    title: String,
    why_not: Option<String>,
    /// A second line that explains the entry (Quality)
    detail: Option<String>,
}

impl Entry {
    fn plain(title: &str) -> Entry {
        Entry { title: title.to_string(), why_not: None, detail: None }
    }

    fn off(title: &str, why: &str) -> Entry {
        Entry { title: title.to_string(), why_not: Some(why.to_string()), detail: None }
    }

    fn explained(title: &str, detail: &str) -> Entry {
        Entry { title: title.to_string(), why_not: None, detail: Some(detail.to_string()) }
    }
}

/// A dropdown field with its menu. The menu is built fresh each time it opens, so greyed-out
/// entries follow the other settings (codecs in WebM).
#[derive(Clone)]
struct Choice {
    button: gtk::MenuButton,
    label: Label,
    entries: Rc<dyn Fn() -> Vec<Entry>>,
    current: Rc<dyn Fn() -> usize>,
    after: Rc<RefCell<Option<Rc<dyn Fn()>>>>,
}

impl Choice {
    /// Shows the current choice in the field.
    fn show(&self) {
        let entries = (self.entries)();
        if let Some(e) = entries.get((self.current)()) {
            self.label.set_label(&e.title);
        }
    }

    /// Runs after something was picked (to refresh the page).
    fn after_pick(&self, f: Rc<dyn Fn()>) {
        self.after.replace(Some(f));
    }
}

fn choice(
    entries: impl Fn() -> Vec<Entry> + 'static,
    current: impl Fn() -> usize + 'static,
    pick: impl Fn(usize) + 'static,
) -> Choice {
    let (button, label, menu) = dropdown();
    let entries: Rc<dyn Fn() -> Vec<Entry>> = Rc::new(entries);
    let current: Rc<dyn Fn() -> usize> = Rc::new(current);
    let pick: Rc<dyn Fn(usize)> = Rc::new(pick);
    let after: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    {
        let (entries, current, pick, after) = (entries.clone(), current.clone(), pick.clone(), after.clone());
        let menu_for_items = menu.clone();
        menu.connect_show(move |menu| {
            let list = GtkBox::new(Orientation::Vertical, 2);
            let now = current();
            for (i, entry) in entries().into_iter().enumerate() {
                let inside = GtkBox::new(Orientation::Horizontal, 8);
                let title = Label::new(Some(&entry.title));
                title.set_xalign(0.0);
                if let Some(detail) = &entry.detail {
                    let words = GtkBox::new(Orientation::Vertical, 2);
                    let second = Label::new(Some(detail));
                    second.add_css_class("menu-hint");
                    second.set_xalign(0.0);
                    second.set_wrap(true);
                    second.set_max_width_chars(36);
                    words.append(&title);
                    words.append(&second);
                    inside.append(&words);
                } else {
                    inside.append(&title);
                }
                if let Some(why) = &entry.why_not {
                    let hint = Label::new(Some(&format!("— {why}")));
                    hint.add_css_class("menu-hint");
                    inside.append(&hint);
                }
                let gap = GtkBox::new(Orientation::Horizontal, 0);
                gap.set_hexpand(true);
                inside.append(&gap);
                let check = gtk::Image::from_icon_name("skyshot-check-symbolic");
                check.set_pixel_size(16);
                check.set_opacity(if i == now { 1.0 } else { 0.0 });
                inside.append(&check);
                let item = Button::builder().child(&inside).has_frame(false).build();
                item.add_css_class("menu-item");
                if i == now {
                    item.add_css_class("selected");
                }
                if entry.detail.is_some() {
                    item.add_css_class("two-line");
                }
                item.set_sensitive(entry.why_not.is_none());
                let (pick, after, menu) = (pick.clone(), after.clone(), menu_for_items.clone());
                item.connect_clicked(move |_| {
                    pick(i);
                    menu.popdown();
                    if let Some(f) = after.borrow().as_ref() {
                        f();
                    }
                });
                list.append(&item);
            }
            menu.set_child(Some(&list));
        });
    }
    let c = Choice { button, label, entries, current, after };
    c.show();
    c
}

/// − value +; the value never changes width.
#[derive(Clone)]
struct Stepper {
    widget: GtkBox,
    less: Button,
    value: Label,
    more: Button,
}

fn stepper() -> Stepper {
    let widget = GtkBox::new(Orientation::Horizontal, 0);
    widget.add_css_class("settings-stepper");
    widget.set_overflow(gtk::Overflow::Hidden);
    let less = Button::from_icon_name("skyshot-minus-symbolic");
    less.set_tooltip_text(Some("Less"));
    let value = Label::new(None);
    value.add_css_class("stepper-value");
    let more = Button::from_icon_name("skyshot-plus-symbolic");
    more.set_tooltip_text(Some("More"));
    for b in [&less, &more] {
        b.set_has_frame(false);
        b.add_css_class("stepper-button");
    }
    widget.append(&less);
    widget.append(&value);
    widget.append(&more);
    Stepper { widget, less, value, more }
}
