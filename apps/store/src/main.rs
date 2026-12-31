// SPDX-License-Identifier: GPL-3.0-or-later
//! The Store. Everything here is also in `iter`: `programs`, `search`, `about`, `install`, `remove`,
//! `check`, `known` and `update`.

mod cards;
mod pages;
mod pictures;
mod work;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gio, glib, prelude::*};
use iter::catalog::{self, Program, Section};
use iterum_ui::fold::{Fold, Room};
use iterum_ui::{Live, tr};

use work::{End, Job, Work};

pub const APP: &str = "org.iterum.Store";

const CSS: &str = "
.banner { background: #A32B3C; color: white; border-radius: 16px; padding: 24px 26px; }
.banner .what { color: alpha(white, 0.75); font-size: 12.5px; }
.banner .title { font-size: 25px; font-weight: 700; letter-spacing: -0.02em; }
.banner .words { color: alpha(white, 0.85); }
.banner button.cta { background: white; color: #15181C; font-weight: 600; border-radius: 10px; padding: 9px 18px; }
.banner button.cta:hover { background: #F4E9EA; }
.programs { background: none; }
.programs > flowboxchild { padding: 0; background: none; border-radius: 12px; }
.program { background: @it_lift; border-radius: 12px; padding: 12px; transition: background 200ms; }
.program:hover { background: @it_lift2; }
.program .name { font-weight: 600; }
.program .about, .fact .about { font-size: 12.5px; color: @it_muted; }
.trust { font-size: 11.5px; color: @it_good; }
.trust.open { color: @it_muted; }
.trust image { -gtk-icon-size: 13px; }
button.get { min-width: 40px; min-height: 18px; padding: 7px 14px; border-radius: 16px; background: @it_lift2; font-weight: 600; }
button.get:hover { background: @it_accent; color: @it_on_accent; }
button.get.done { background: @it_accent; color: @it_on_accent; }
.sidebar .count { background: @it_accent; color: @it_on_accent; border-radius: 9px; padding: 1px 7px; font-size: 11.5px; font-weight: 700; }
.part { font-size: 16px; font-weight: 600; margin: 8px 2px 0; }
.shop-name { font-size: 25px; font-weight: 700; letter-spacing: -0.02em; }
";

/// What the window shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Discover,
    Section(Section),
    Theme,
    Installed,
    Updates,
    Search(String),
    Program(Box<Program>),
}

pub struct App {
    pub window: gtk::ApplicationWindow,
    pub work: Rc<Work>,
    pub all: RefCell<Rc<Vec<Program>>>,
    page: gtk::ScrolledWindow,
    title: gtk::Label,
    back: gtk::Button,
    find: gtk::SearchEntry,
    side: gtk::ListBox,
    count: gtk::Label,
    /// Opens the search box where there is no room for it.
    look: gtk::Button,
    little: Cell<bool>,
    place: RefCell<Place>,
    before: RefCell<Vec<Place>>,
    pub ready: Cell<bool>,
    /// Whether there is place for more than words.
    pub wide: Cell<bool>,
    _live: Live,
}

fn sections() -> [(Place, &'static str, &'static str); 8] {
    [
        (Place::Discover, "Discover", "starred-symbolic"),
        (Place::Section(Section::Create), "Create", "image-x-generic-symbolic"),
        (Place::Section(Section::Work), "Work", "text-x-generic-symbolic"),
        (Place::Section(Section::Play), "Play", "media-playback-start-symbolic"),
        (Place::Section(Section::Build), "Build", "utilities-terminal-symbolic"),
        (Place::Section(Section::Tools), "Tools", "preferences-system-symbolic"),
        (Place::Installed, "Installed", "folder-download-symbolic"),
        (Place::Updates, "Updates", "go-up-symbolic"),
    ]
}

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder().application_id(APP).flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE).build();
    app.connect_startup(|app| {
        app.set_accels_for_action("window.close", &["<Ctrl>w"]);
        app.set_accels_for_action("win.find", &["<Ctrl>f"]);
        app.set_accels_for_action("win.back", &["<Alt>Left"]);
    });
    let open: RefCell<Option<Rc<App>>> = RefCell::default();
    app.connect_command_line(move |app, line| {
        let mut now = open.borrow_mut();
        let me = now.get_or_insert_with(|| {
            let live = iterum_ui::start(APP);
            iterum_ui::theme::install(&live);
            let p = gtk::CssProvider::new();
            p.load_from_string(CSS);
            if let Some(d) = gtk::gdk::Display::default() {
                gtk::style_context_add_provider_for_display(&d, &p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
            }
            App::new(app, live)
        });
        // `iterum-store updates`, or the name of a section or a program.
        let words: Vec<String> = line.arguments().iter().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
        me.window.present();
        match words.as_slice() {
            [flag, file, ..] if flag == "--windows-program" => me.windows_program(file),
            [word, ..] => me.open_named(word),
            [] => {}
        }
        glib::ExitCode::SUCCESS
    });
    app.run()
}

/// "npp.8.6.Installer.x64" and "vlc-3.0.20-win64" as a person would search for them.
fn plain_name(file: &str) -> String {
    let noise = [
        "setup",
        "installer",
        "install",
        "win",
        "win32",
        "win64",
        "windows",
        "x64",
        "x86",
        "amd64",
        "arm64",
        "portable",
        "latest",
        "full",
        "en",
        "us",
    ];
    let words = file.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
    let good: Vec<&str> =
        words.filter(|w| !noise.contains(&w.to_lowercase().as_str()) && !w.starts_with(|c: char| c.is_ascii_digit())).collect();
    // "FirefoxSetup" is one word to them.
    let text = good.first().copied().unwrap_or(file);
    let low = text.to_lowercase();
    let end = ["setup", "installer"].iter().filter_map(|n| low.strip_suffix(n)).map(str::len).find(|n| *n > 1).unwrap_or(text.len());
    text.get(..end).unwrap_or(text).to_string()
}

impl App {
    fn new(app: &gtk::Application, live: Live) -> Rc<Self> {
        let (width, height) = iterum_ui::head::size(&live.get(), 880, 580);
        let window =
            gtk::ApplicationWindow::builder().application(app).title(tr("Store")).default_width(width).default_height(height).build();
        let back = iterum_ui::controls::icon_button("go-previous-symbolic", &tr("Back"));
        back.set_visible(false);
        let look = iterum_ui::controls::icon_button("system-search-symbolic", &tr("Search programs"));
        look.set_visible(false);
        look.set_valign(gtk::Align::Center);
        let find = gtk::SearchEntry::builder().placeholder_text(tr("Search programs")).valign(gtk::Align::Center).build();
        find.update_property(&[Property::Label(&tr("Search programs"))]);
        let side = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).build();
        side.add_css_class("sidebar");
        side.update_property(&[Property::Label(&tr("Pages"))]);
        let count = gtk::Label::builder().visible(false).halign(gtk::Align::End).hexpand(true).valign(gtk::Align::Center).build();
        count.add_css_class("count");
        for (place, name, icon) in sections() {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 11);
            line.append(&gtk::Image::builder().icon_name(icon).pixel_size(18).build());
            line.append(&gtk::Label::builder().label(tr(name)).xalign(0.0).build());
            if place == Place::Updates {
                line.append(&count);
            }
            let r = gtk::ListBoxRow::builder().child(&line).build();
            r.update_property(&[Property::Label(&tr(name))]);
            if place == Place::Installed {
                r.set_margin_top(14);
            }
            side.append(&r);
        }
        let page = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
        let me = Rc::new(Self {
            window,
            work: Rc::default(),
            all: RefCell::default(),
            page,
            title: iterum_ui::head::title(&tr("Discover")),
            back,
            find,
            side,
            count,
            look,
            little: Cell::new(false),
            place: RefCell::new(Place::Discover),
            before: RefCell::default(),
            ready: Cell::new(false),
            wide: Cell::new(true),
            _live: live,
        });
        me.build();
        me.load();
        me
    }

    fn build(self: &Rc<Self>) {
        let left = gtk::Box::new(gtk::Orientation::Vertical, 0);
        left.add_css_class("side");
        left.append(&iterum_ui::head::side_top());
        left.append(&self.side);
        let right = gtk::Box::new(gtk::Orientation::Vertical, 0);
        right.add_css_class("main");
        let top = gtk::Box::builder().spacing(12).build();
        top.append(&self.back);
        top.append(&self.title);
        top.append(&self.look);
        top.append(&self.find);
        right.append(&iterum_ui::head::row(&top));
        right.append(&self.page);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        row.append(&left);
        row.append(&right);
        let me = Rc::downgrade(self);
        self.window.set_child(Some(&Fold::new(&row, move |room| {
            let Some(me) = me.upgrade() else { return };
            iterum_ui::fold::only_signs(&me.side, room < Room::Plenty);
            let wide = room == Room::Plenty;
            me.find.set_placeholder_text(Some(&if wide { tr("Search programs") } else { tr("Search") }));
            // In the smallest window a button takes the place of the search box, until it is needed.
            let small = room == Room::Little;
            me.look.set_visible(small && !me.find.is_visible());
            if small != me.little.replace(small) {
                me.find.set_visible(!small || !me.find.text().is_empty());
                me.look.set_visible(!me.find.is_visible());
                me.title.set_visible(true);
            }
            if me.wide.replace(wide) != wide {
                me.refresh();
            }
        })));

        let me = self.clone();
        self.side.connect_row_activated(move |_, r| me.go(sections()[r.index() as usize].0.clone()));
        let me = self.clone();
        // With the arrow keys too.
        self.side.connect_row_selected(move |_, r| {
            if let Some(p) = r.and_then(|r| sections().into_iter().nth(r.index() as usize)).map(|s| s.0)
                && *me.place.borrow() != p
            {
                me.go(p);
            }
        });
        let me = self.clone();
        self.look.connect_clicked(move |_| me.start_search());
        let me = self.clone();
        self.back.connect_clicked(move |_| me.go_back());
        let me = self.clone();
        self.find.connect_search_changed(move |e| {
            let words = e.text().trim().to_string();
            let searching = matches!(*me.place.borrow(), Place::Search(_));
            if !words.is_empty() {
                me.show(Place::Search(words), !searching);
            } else if searching {
                me.go_back();
            }
        });
        let me = self.clone();
        self.find.connect_stop_search(move |e| {
            e.set_text("");
            if me.little.get() {
                e.set_visible(false);
                me.look.set_visible(true);
                me.title.set_visible(true);
            }
        });
        for (name, f) in [("find", Self::start_search as fn(&Rc<Self>)), ("back", Self::go_back)] {
            let (a, me) = (gio::SimpleAction::new(name, None), self.clone());
            a.connect_activate(move |_, _| f(&me));
            self.window.add_action(&a);
        }
        let me = self.clone();
        self.work.listen(move |job, end| me.changed(job, end));
    }

    fn start_search(self: &Rc<Self>) {
        if self.little.get() {
            self.find.set_visible(true);
            self.look.set_visible(false);
            self.title.set_visible(false);
        }
        self.find.grab_focus();
    }

    /// Reading the lists takes a moment, which the window doesn't wait for.
    fn load(self: &Rc<Self>) {
        self.show(Place::Discover, false);
        let me = self.clone();
        self.work.look(move || {
            glib::spawn_future_local(async move {
                let lang = glib::language_names().first().map(ToString::to_string).unwrap_or_default();
                let all = gio::spawn_blocking(move || catalog::read(&lang)).await.unwrap_or_default();
                me.all.replace(Rc::new(all));
                me.ready.set(true);
                me.count_updates();
                me.refresh();
            });
        });
    }

    /// Somebody opened a program made for Windows. It says honestly what can be done with it.
    fn windows_program(self: &Rc<Self>, file: &str) {
        const BOTTLES: &str = "com.usebottles.bottles";
        let path = std::path::PathBuf::from(file);
        let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let helper = gio_unix::DesktopAppInfo::new(&format!("{BOTTLES}.desktop"));
        let how = if helper.is_some() { tr("Open with Bottles") } else { tr("Get Bottles") };
        let q = gtk::AlertDialog::builder()
            .message(format!("{} {}", path.file_name().unwrap_or_default().to_string_lossy(), tr("is made for Windows")))
            .detail(tr("Many such programs run with Bottles, which keeps each in a space of its own. Not all do, and games with cheat protection usually don't. If the same program exists for Linux, that is the better choice."))
            .buttons([tr("Cancel"), tr("Look for it here"), how])
            .cancel_button(0)
            .default_button(1)
            .modal(true)
            .build();
        let me = self.clone();
        q.choose(Some(&self.window), gio::Cancellable::NONE, move |r| match (r, &helper) {
            (Ok(1), _) => me.open_named(&plain_name(&name)),
            (Ok(2), Some(app)) => {
                if let Err(e) = app.launch(&[gio::File::for_path(&path)], gio::AppLaunchContext::NONE) {
                    eprintln!("Bottles doesn't start: {e}");
                }
            }
            (Ok(2), None) => me.open_named(BOTTLES),
            _ => {}
        });
    }

    fn open_named(self: &Rc<Self>, word: &str) {
        let place = sections().into_iter().find(|(_, n, _)| n.eq_ignore_ascii_case(word)).map(|s| s.0);
        if let Some(p) = place {
            self.go(p);
            return;
        }
        // The lists may still be on their way.
        let (me, word) = (self.clone(), word.to_string());
        glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
            if !me.ready.get() {
                return glib::ControlFlow::Continue;
            }
            let hit = me.all.borrow().iter().find(|p| p.install == word || p.id == word).cloned();
            match hit {
                Some(p) => me.go(Place::Program(Box::new(p))),
                None => me.find.set_text(&word),
            }
            glib::ControlFlow::Break
        });
    }

    pub fn go(self: &Rc<Self>, place: Place) {
        if *self.place.borrow() != place {
            self.show(place, true);
        }
    }

    fn go_back(self: &Rc<Self>) {
        let last = self.before.borrow_mut().pop();
        self.show(last.unwrap_or(Place::Discover), false);
    }

    fn show(self: &Rc<Self>, place: Place, remember: bool) {
        let old = self.place.replace(place.clone());
        if remember {
            self.before.borrow_mut().push(old);
        }
        let main = sections().iter().position(|s| s.0 == place);
        if main.is_some() {
            // A page from the list at the side is a new start.
            self.before.borrow_mut().clear();
        }
        self.back.set_visible(main.is_none() && !matches!(place, Place::Search(_)));
        if !matches!(place, Place::Search(_) | Place::Program(_)) && !self.find.text().is_empty() {
            self.find.set_text("");
        }
        self.side.select_row(main.and_then(|i| self.side.row_at_index(i as i32)).as_ref());
        self.title.set_label(&match &place {
            Place::Theme => tr("This week"),
            Place::Search(_) => tr("Search"),
            Place::Program(p) => p.name.clone(),
            _ => main.map(|i| tr(sections()[i].1)).unwrap_or_default(),
        });
        self.page.set_child(Some(&pages::make(self, &place)));
        self.page.vadjustment().set_value(0.0);
    }

    /// The same page again, because what it shows has changed.
    pub fn refresh(self: &Rc<Self>) {
        let at = self.page.vadjustment().value();
        let place = self.place.borrow().clone();
        self.page.set_child(Some(&pages::make(self, &place)));
        let v = self.page.vadjustment();
        glib::idle_add_local_once(move || v.set_value(at));
    }

    pub fn count_updates(&self) {
        let n = pages::news().map_or(0, |n| n.packages.len() + n.flatpaks.len());
        self.count.set_label(&n.to_string());
        self.count.set_visible(n > 0);
    }

    fn changed(self: &Rc<Self>, job: &Job, end: Option<&End>) {
        if let Some(End::Failed(why)) = end {
            let message = match job {
                Job::Install(_) => tr("This program couldn't be installed"),
                Job::Remove(_) => tr("This program couldn't be removed"),
                Job::Update => tr("The updates couldn't be installed"),
                Job::Check => tr("The server can't be reached"),
            };
            gtk::AlertDialog::builder().modal(true).message(message).detail(why).build().show(Some(&self.window));
        }
        if matches!(job, Job::Update | Job::Check) {
            self.count_updates();
        }
        // Buttons of single programs change by themselves.
        if matches!(*self.place.borrow(), Place::Updates | Place::Installed | Place::Program(_)) {
            self.refresh();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_of_installers() {
        for (file, want) in [
            ("vlc-3.0.20-win64", "vlc"),
            ("Firefox Setup 146.0", "Firefox"),
            ("FirefoxSetup", "Firefox"),
            ("7z2409-x64", "7z2409-x64"),
            ("GIMP_installer", "GIMP"),
            ("setup", "setup"),
        ] {
            assert_eq!(super::plain_name(file), want);
        }
    }
}
