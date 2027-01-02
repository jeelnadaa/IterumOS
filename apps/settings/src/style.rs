// SPDX-License-Identifier: GPL-3.0-or-later
//! The editor for the user's own CSS (SPEC section 5.10). The desktop changes while one types.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gdk, glib, pango, prelude::*};
use iterum_config::Scope;
use iterum_css::{names, settings};
use iterum_schema::Value;
use iterum_ui::{Live, controls, tr};

/// How long after the last key the file is saved. Shorter than this, every letter would be half a word.
const PAUSE_MS: u64 = 350;

/// What a new file begins with. Everything in it is a comment, so it changes nothing.
const BEGIN: &str = "/* Your own CSS. What is written here counts the moment it is saved.
   Names and variables are listed below the editor.

:root { --accent: #ff7a59; --radius: 14px; }

.taskbar {
    background: linear-gradient(to right, #1b1f3b, #3b1b3a);
    --height: 52px;
}
.taskbar .app:hover { transform: scale(1.1); }

window.focused { border: 2px solid var(--accent); }

*/
";

/// The file for what is chosen above: everything, one design or one program.
fn file(live: &Live) -> PathBuf {
    let user = live.with(|c| c.paths().user.clone());
    let plain = |n: &str| n.replace(['/', '\\'], "-").trim_start_matches('.').to_string();
    match live.scope() {
        Scope::Everything => user.join("style.css"),
        Scope::Design(d) => user.join("designs").join(format!("{}.css", plain(&d))),
        Scope::App(a) => user.join("apps").join(format!("{}.css", plain(&a))),
    }
}

/// One word to offer, with what it means.
struct Offer {
    word: String,
    help: String,
}

struct Editor {
    live: Live,
    file: PathBuf,
    text: gtk::TextBuffer,
    view: gtk::TextView,
    saved: RefCell<String>,
    waits: RefCell<Option<glib::SourceId>>,
    problems: gtk::Box,
    offers: gtk::Popover,
    offered: gtk::ListBox,
    words: RefCell<Vec<String>>,
    /// The buffer is filled by us and not by the user.
    quiet: Cell<bool>,
}

pub fn page(live: &Live) -> gtk::Widget {
    let all = gtk::Box::new(gtk::Orientation::Vertical, 12);
    all.append(&top(live));
    let editor = Editor::new(live);
    all.append(&editor.shown());
    all.append(&editor.copies());
    all.append(&editor.reference());
    all.upcast()
}

/// The switch for all of it.
fn top(live: &Live) -> gtk::Widget {
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    list.add_css_class("card");
    let info = live.with(|c| c.components().iter().copied().find(|i| i.name == "theme"));
    if let Some((info, s)) = info.and_then(|i| Some((i, i.setting("css")?))) {
        list.append(&controls::row(live, info, s));
    }
    list.upcast()
}

impl Editor {
    fn new(live: &Live) -> Rc<Self> {
        let file = file(live);
        let text = gtk::TextBuffer::new(None);
        let tag = |name: &str| gtk::TextTag::builder().name(name);
        for t in [
            tag("comment").style(pango::Style::Italic).build(),
            tag("name").weight(700).build(),
            tag("variable").weight(600).build(),
            tag("wrong").underline(pango::Underline::Error).build(),
        ] {
            text.tag_table().add(&t);
        }
        let view = gtk::TextView::builder()
            .buffer(&text)
            .monospace(true)
            .top_margin(12)
            .bottom_margin(12)
            .left_margin(14)
            .right_margin(14)
            .accepts_tab(false)
            .build();
        view.update_property(&[Property::Label(&tr("Your CSS"))]);
        let offered = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).build();
        offered.add_css_class("css-offers");
        let offers = gtk::Popover::builder()
            .autohide(false)
            .has_arrow(false)
            .can_focus(false)
            .position(gtk::PositionType::Bottom)
            .halign(gtk::Align::Start)
            .child(
                &gtk::ScrolledWindow::builder()
                    .child(&offered)
                    .propagate_natural_height(true)
                    .propagate_natural_width(true)
                    .max_content_height(220)
                    .hscrollbar_policy(gtk::PolicyType::Never)
                    .build(),
            )
            .build();
        offers.set_parent(&view);
        let me = Rc::new(Self {
            live: live.clone(),
            file,
            text,
            view,
            saved: RefCell::default(),
            waits: RefCell::default(),
            problems: gtk::Box::new(gtk::Orientation::Vertical, 2),
            offers,
            offered,
            words: RefCell::default(),
            quiet: Cell::new(false),
        });
        me.read();
        me.connect();
        me
    }

    /// Takes the file as it is on the disk, unless it is what was written from here.
    fn read(&self) {
        let now = std::fs::read_to_string(&self.file).unwrap_or_default();
        if now == *self.saved.borrow() && self.text.char_count() > 0 {
            return;
        }
        let begin = now.is_empty() && self.live.scope() == Scope::Everything;
        self.quiet.set(true);
        self.text.set_text(if begin { BEGIN } else { &now });
        self.quiet.set(false);
        self.saved.replace(if begin { BEGIN.into() } else { now });
        self.paint();
    }

    fn all(&self) -> String {
        self.text.text(&self.text.start_iter(), &self.text.end_iter(), true).into()
    }

    fn connect(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.text.connect_changed(move |_| {
            let Some(me) = weak.upgrade().filter(|m| !m.quiet.get()) else { return };
            me.paint();
            me.offer();
            if let Some(old) = me.waits.take() {
                old.remove();
            }
            let weak = Rc::downgrade(&me);
            let id = glib::timeout_add_local_once(std::time::Duration::from_millis(PAUSE_MS), move || {
                if let Some(me) = weak.upgrade() {
                    me.waits.replace(None);
                    me.save();
                }
            });
            me.waits.replace(Some(id));
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, held| {
            let Some(me) = weak.upgrade() else { return glib::Propagation::Proceed };
            if key == gdk::Key::space && held.contains(gdk::ModifierType::CONTROL_MASK) {
                me.offer();
                return glib::Propagation::Stop;
            }
            if !me.offers.is_visible() {
                return glib::Propagation::Proceed;
            }
            let step = |by: i32| {
                let at = me.offered.selected_row().map_or(-1, |r| r.index()) + by;
                let n = me.words.borrow().len() as i32;
                if let Some(r) = me.offered.row_at_index(at.rem_euclid(n.max(1))) {
                    me.offered.select_row(Some(&r));
                }
            };
            match key {
                gdk::Key::Down => step(1),
                gdk::Key::Up => step(-1),
                gdk::Key::Tab | gdk::Key::Return if me.offered.selected_row().is_some() => {
                    me.take(me.offered.selected_row().map_or(0, |r| r.index()) as usize);
                }
                gdk::Key::Escape => me.offers.popdown(),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        self.view.add_controller(keys);
        let weak = Rc::downgrade(self);
        self.offered.connect_row_activated(move |_, r| {
            if let Some(me) = weak.upgrade() {
                me.take(r.index() as usize);
            }
        });
        // Leaving the page saves what was typed last, and takes the list away with the editor.
        let weak = Rc::downgrade(self);
        self.view.connect_unmap(move |_| {
            if let Some(me) = weak.upgrade() {
                me.offers.popdown();
                if let Some(w) = me.waits.take() {
                    w.remove();
                    me.save();
                }
            }
        });
        let offers = self.offers.clone();
        self.view.connect_destroy(move |_| offers.unparent());
        let me = self.clone();
        self.live.follow(&self.view, move |_| {
            if me.waits.borrow().is_none() {
                me.read();
            }
            me.problems();
        });
        self.problems();
    }

    fn save(&self) {
        let text = self.all();
        if text == *self.saved.borrow() {
            return;
        }
        self.saved.replace(text.clone());
        let file = self.file.clone();
        if let Err(e) = self.live.change(|c| c.write_css("Your CSS", &file, &text)) {
            self.say(&[(0, e.to_string())]);
        }
    }

    /// Comments, names and variables look different, so that a mistake is seen before it is read.
    fn paint(&self) {
        let t = &self.text;
        t.remove_all_tags(&t.start_iter(), &t.end_iter());
        let text: Vec<char> = self.all().chars().collect();
        let tag = |name: &str, from: usize, to: usize| {
            t.apply_tag_by_name(name, &t.iter_at_offset(from as i32), &t.iter_at_offset(to as i32));
        };
        let (mut i, mut start) = (0, 0);
        while i < text.len() {
            match text[i] {
                '/' if text.get(i + 1) == Some(&'*') => {
                    let end = (i + 2..text.len()).find(|n| text[*n] == '*' && text.get(n + 1) == Some(&'/')).map_or(text.len(), |n| n + 2);
                    tag("comment", i, end);
                    i = end;
                    start = i;
                    continue;
                }
                '{' => {
                    tag("name", start, i);
                    start = i + 1;
                }
                ';' | '}' => start = i + 1,
                '-' if text.get(i + 1) == Some(&'-') => {
                    let end = (i..text.len()).find(|n| !(text[*n].is_alphanumeric() || text[*n] == '-')).unwrap_or(text.len());
                    tag("variable", i, end);
                    i = end;
                    continue;
                }
                _ => {}
            }
            i += 1;
        }
    }

    /// What is wrong in this file, each with a click to its line.
    fn problems(&self) {
        let all: Vec<(usize, String)> = self.live.with(|c| {
            let mine = c.problems().iter().filter(|p| p.file == self.file);
            mine.map(|p| (p.line, format!("{} {}", p.message, p.hint).trim().to_string())).collect()
        });
        self.say(&all);
    }

    fn say(&self, all: &[(usize, String)]) {
        while let Some(c) = self.problems.first_child() {
            self.problems.remove(&c);
        }
        let t = &self.text;
        t.remove_tag_by_name("wrong", &t.start_iter(), &t.end_iter());
        for (line, words) in all {
            let text = if *line > 0 { format!("{} {line}: {words}", tr("Line")) } else { words.clone() };
            let l = gtk::Label::builder().label(&text).xalign(0.0).wrap(true).build();
            l.add_css_class("bad");
            let b = gtk::Button::builder().child(&l).build();
            b.add_css_class("flat");
            b.update_property(&[Property::Label(&text)]);
            if let Some(at) = t.iter_at_line(*line as i32 - 1) {
                let mut from = at;
                while from.char().is_whitespace() && !from.ends_line() && from.forward_char() {}
                let mut to = from;
                to.forward_to_line_end();
                t.apply_tag_by_name("wrong", &from, &to);
                let (view, line) = (self.view.clone(), *line as i32 - 1);
                b.connect_clicked(move |_| {
                    let b = view.buffer();
                    if let Some(mut at) = b.iter_at_line(line) {
                        b.place_cursor(&at);
                        view.scroll_to_iter(&mut at, 0.1, false, 0.0, 0.0);
                        view.grab_focus();
                    }
                });
            }
            self.problems.append(&b);
        }
        self.problems.set_visible(!all.is_empty());
    }

    // -- what could come next

    /// The word before the cursor, where it begins, and the part whose braces it is in.
    fn here(&self) -> (String, i32, Option<String>, bool) {
        let at = self.text.iter_at_mark(&self.text.get_insert());
        let before: Vec<char> = self.text.text(&self.text.start_iter(), &at, true).chars().collect();
        let begin = before.iter().rposition(|c| !(c.is_alphanumeric() || "-_.".contains(*c))).map_or(0, |i| i + 1);
        let word: String = before[begin..].iter().collect();
        // The rule around it: what stands before the last open brace.
        let (mut depth, mut open) = (0, None);
        for (i, c) in before.iter().enumerate().rev() {
            match c {
                '}' => depth += 1,
                '{' if depth > 0 => depth -= 1,
                '{' => {
                    open = Some(i);
                    break;
                }
                _ => {}
            }
        }
        let around = open.map(|i| {
            let from = before[..i].iter().rposition(|c| "{};/".contains(*c)).map_or(0, |n| n + 1);
            before[from..i].iter().collect::<String>().trim().to_string()
        });
        // After a colon comes a value.
        let value = before[..begin].iter().rposition(|c| !c.is_whitespace()).is_some_and(|i| ":,(".contains(before[i]));
        (word, begin as i32, around, value)
    }

    fn suggestions(&self, word: &str, around: Option<&str>, value: bool) -> Vec<Offer> {
        let part = around.and_then(|a| a.split([' ', ',', ':']).next()).map(ToString::to_string);
        let mut all: Vec<Offer> = vec![];
        if value {
            for (n, h) in names::VARIABLES {
                all.push(Offer { word: format!("var(--{n})"), help: tr(h) });
            }
            return all.into_iter().filter(|o| o.word.contains(word.trim_start_matches("var")) && !word.is_empty()).collect();
        }
        if let Some(p) = &part {
            let component = names::all().find(|n| n.name == p).map(|n| n.settings).unwrap_or_default();
            let component = match p.as_str() {
                "window" => "windows",
                ":root" => "theme",
                _ if component.is_empty() => p.trim_start_matches('.'),
                _ => component,
            };
            self.live.with(|c| {
                for i in c.components().iter().filter(|i| i.name == component) {
                    for s in i.settings.iter().filter(|s| settings::is_open(i, s)) {
                        all.push(Offer { word: format!("--{}: ", s.key), help: tr(s.help) });
                    }
                }
            });
            all.extend(
                names::all().filter(|n| n.inside.split(' ').any(|i| i == p)).map(|n| Offer { word: n.name.into(), help: tr(n.help) }),
            );
            all.extend(iterum_css::gtk::properties().map(|n| Offer { word: format!("{n}: "), help: String::new() }));
        } else {
            all.extend(names::all().filter(|n| n.inside.is_empty()).map(|n| Offer { word: n.name.into(), help: tr(n.help) }));
            all.extend(
                ["window", "app.", ":root", "@media (prefers-color-scheme: dark)"].map(|w| Offer { word: w.into(), help: String::new() }),
            );
        }
        all.retain(|o| o.word.starts_with(word) && o.word.trim_end_matches([':', ' ']) != word);
        all
    }

    /// Shows what could come next, below the cursor.
    fn offer(&self) {
        let (word, _, around, value) = self.here();
        let list = if word.is_empty() { vec![] } else { self.suggestions(&word, around.as_deref(), value) };
        while let Some(c) = self.offered.first_child() {
            self.offered.remove(&c);
        }
        if list.is_empty() || !self.view.has_focus() {
            self.words.take();
            self.offers.popdown();
            return;
        }
        for o in list.iter().take(40) {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 14);
            line.append(&gtk::Label::builder().label(o.word.trim_end()).xalign(0.0).build());
            let help = gtk::Label::builder()
                .label(&o.help)
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(pango::EllipsizeMode::End)
                .max_width_chars(44)
                .build();
            help.add_css_class("muted");
            help.add_css_class("small");
            line.append(&help);
            self.offered.append(&line);
        }
        self.words.replace(list.into_iter().take(40).map(|o| o.word).collect());
        self.offered.select_row(self.offered.row_at_index(0).as_ref());
        let at = self.text.iter_at_mark(&self.text.get_insert());
        let r = self.view.iter_location(&at);
        let (x, y) = self.view.buffer_to_window_coords(gtk::TextWindowType::Widget, r.x(), r.y());
        self.offers.set_pointing_to(Some(&gdk::Rectangle::new(x, y, 1, r.height())));
        self.offers.popup();
    }

    /// Puts an offered word in place of what was typed of it.
    fn take(&self, n: usize) {
        let Some(new) = self.words.borrow().get(n).cloned() else { return };
        let (_, begin, ..) = self.here();
        let (mut from, mut to) = (self.text.iter_at_offset(begin), self.text.iter_at_mark(&self.text.get_insert()));
        self.text.begin_user_action();
        self.text.delete(&mut from, &mut to);
        self.text.insert(&mut from, &new);
        self.text.end_user_action();
        self.offers.popdown();
        self.view.grab_focus();
    }

    /// Writes something at the end, and goes there.
    fn add(&self, what: &str) {
        let mut end = self.text.end_iter();
        let gap = if self.all().trim().is_empty() {
            ""
        } else if self.all().ends_with('\n') {
            "\n"
        } else {
            "\n\n"
        };
        self.text.insert(&mut end, &format!("{gap}{what}"));
        let mut end = self.text.end_iter();
        self.text.place_cursor(&end);
        self.view.scroll_to_iter(&mut end, 0.0, false, 0.0, 0.0);
        self.view.grab_focus();
    }

    // -- what is on the page

    fn shown(self: &Rc<Self>) -> gtk::Widget {
        let all = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let scroll = gtk::ScrolledWindow::builder()
            .child(&self.view)
            .min_content_height(240)
            .max_content_height(520)
            .propagate_natural_height(true)
            .build();
        let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
        frame.add_css_class("well");
        frame.add_css_class("css-editor");
        frame.append(&scroll);
        all.append(&frame);
        all.append(&self.problems);
        all.append(&iterum_ui::readable::note(&self.live));
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let home = glib::home_dir();
        let shown = self.file.strip_prefix(&home).map_or_else(|_| self.file.display().to_string(), |f| format!("~/{}", f.display()));
        let where_ =
            gtk::Label::builder().label(&shown).xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::Start).selectable(true).build();
        where_.add_css_class("muted");
        where_.add_css_class("small");
        line.append(&where_);
        let other = gtk::Button::with_label(&tr("Open in another editor"));
        other.add_css_class("flat");
        let weak = Rc::downgrade(self);
        other.connect_clicked(move |b| {
            let Some(me) = weak.upgrade() else { return };
            // There has to be a file to open.
            if !me.file.exists() {
                me.saved.replace(String::new());
                me.save();
            }
            open(&me.file, b.root().and_downcast::<gtk::Window>().as_ref());
        });
        line.append(&other);
        all.append(&line);
        all.upcast()
    }

    /// Brings a part over as it is now, to change it from there.
    fn copies(self: &Rc<Self>) -> gtk::Widget {
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
        list.add_css_class("card");
        let parts: Vec<(&'static str, &'static str)> = self.live.with(|c| {
            let open = |i: &&&'static iterum_schema::ComponentInfo| i.settings.iter().any(|s| settings::is_open(i, s));
            c.components().iter().filter(open).map(|i| (i.name, i.title)).collect()
        });
        let titles: Vec<String> = parts.iter().map(|(_, t)| tr(t)).collect();
        let choose = gtk::DropDown::from_strings(&titles.iter().map(String::as_str).collect::<Vec<_>>());
        choose.set_valign(gtk::Align::Center);
        controls::name_list(&choose, &tr("Part"));
        let put = gtk::Button::builder().label(tr("Add")).valign(gtk::Align::Center).build();
        let both = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        both.append(&choose);
        both.append(&put);
        let weak = Rc::downgrade(self);
        put.connect_clicked(move |_| {
            let Some(me) = weak.upgrade() else { return };
            let Some((name, _)) = parts.get(choose.selected() as usize) else { return };
            if let Some(t) = as_css(&me.live, name) {
                me.add(&t);
            }
        });
        list.append(&controls::fact(
            &tr("A part as it is now"),
            &tr("Writes all its settings into the editor, to change them from there"),
            &both,
        ));
        list.upcast()
    }

    /// Every name and variable. A click writes it.
    fn reference(self: &Rc<Self>) -> gtk::Widget {
        let all = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let groups: Vec<(String, Vec<Offer>)> = vec![
            (
                tr("Names of the desktop"),
                names::PARTS.iter().map(|n| Offer { word: format!("{} {{\n    \n}}\n", n.name), help: n.help.into() }).collect(),
            ),
            (
                tr("Names in every program"),
                names::all()
                    .filter(|n| n.inside.is_empty() && !names::is_part(n))
                    .map(|n| Offer { word: format!("{} {{\n    \n}}\n", n.name), help: n.help.into() })
                    .collect(),
            ),
            (
                tr("Inside of parts"),
                names::all()
                    .filter(|n| !n.inside.is_empty())
                    .map(|n| Offer {
                        word: format!("{} {} {{\n    \n}}\n", n.inside.split(' ').next().unwrap_or_default(), n.name),
                        help: n.help.into(),
                    })
                    .collect(),
            ),
            (
                tr("Variables of the theme"),
                names::VARIABLES.iter().map(|(n, h)| Offer { word: format!("var(--{n})"), help: (*h).into() }).collect(),
            ),
        ];
        for (title, offers) in groups {
            let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
            list.add_css_class("card");
            for o in &offers {
                let line = gtk::Box::new(gtk::Orientation::Horizontal, 14);
                let name = gtk::Label::builder().label(o.word.split(" {").next().unwrap_or_default()).xalign(0.0).width_chars(24).build();
                name.add_css_class("mono");
                line.append(&name);
                line.append(&gtk::Label::builder().label(tr(&o.help)).xalign(0.0).wrap(true).hexpand(true).build());
                let row = gtk::ListBoxRow::builder().child(&line).build();
                list.append(&row);
            }
            let weak = Rc::downgrade(self);
            list.connect_row_activated(move |_, r| {
                let (Some(me), Some(o)) = (weak.upgrade(), offers.get(r.index() as usize)) else { return };
                if o.word.starts_with("var(") {
                    me.text.insert_at_cursor(&o.word);
                    me.view.grab_focus();
                } else {
                    me.add(&o.word);
                    // Between the braces.
                    let mut at = me.text.end_iter();
                    at.backward_chars(3);
                    me.text.place_cursor(&at);
                }
            });
            let e = gtk::Expander::builder().label(&title).child(&list).build();
            all.append(&e);
        }
        all.upcast()
    }
}

/// How a part is now, with everything it can be told.
pub fn as_css(live: &Live, component: &str) -> Option<String> {
    live.with(|c| {
        let info = c.components().iter().copied().find(|i| i.name == component)?;
        let name = match component {
            "windows" => "window".to_string(),
            "theme" => ":root".to_string(),
            n => names::of_settings(n).map_or_else(|| format!(".{n}"), |n| n.name.into()),
        };
        let values = c.values(component)?;
        let line = |s: &iterum_schema::Setting| {
            Some(format!("    --{}: {};\n", s.key, settings::text(s, values.get(s.key).unwrap_or(&Value::None))?))
        };
        let lines: String = info.settings.iter().filter(|s| settings::is_open(info, s)).filter_map(line).collect();
        Some(format!("{name} {{\n{lines}}}\n"))
    })
}

fn open(file: &Path, window: Option<&gtk::Window>) {
    gtk::FileLauncher::new(Some(&gtk::gio::File::for_path(file))).launch(window, gtk::gio::Cancellable::NONE, |r| {
        if let Err(e) = r {
            eprintln!("No editor could be opened: {e}");
        }
    });
}
