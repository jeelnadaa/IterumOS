// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding programs, settings, windows and files by typing. Also a calculator.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gio, glib, pango, prelude::*};
use iterum_components::SearchSource;
use iterum_ui::tr;

use crate::panel::{Menu, Place};
use crate::shell;

#[derive(Clone)]
pub struct Hit {
    title: String,
    detail: String,
    /// Shown at the end of the line: what it is.
    kind: String,
    icon: gio::Icon,
    /// Higher is better.
    score: u32,
    open: Rc<dyn Fn()>,
}

/// A sentence can be given to the assistant. It stands first if it knows at once what is meant, or if nothing else was found.
fn for_kuroko(text: &str, best: u32) -> Option<Hit> {
    let text = text.trim().to_string();
    if !crate::kuroko::is_on() || text.split_whitespace().count() < 2 {
        return None;
    }
    let sure = iterum_kuroko::words::understand(&text).is_some();
    Some(Hit {
        title: text.clone(),
        detail: String::new(),
        kind: tr("Ask Kuroko"),
        icon: themed("iterum-kuroko-symbolic"),
        score: if sure && best < 90 { 120 } else { 2 },
        open: Rc::new(move || crate::kuroko::ask(&text)),
    })
}

/// How well a name fits what was typed. 0 is not at all.
pub fn score(name: &str, typed: &str) -> u32 {
    let (name, typed) = (name.to_lowercase(), typed.trim().to_lowercase());
    if typed.is_empty() {
        return 0;
    }
    if name == typed {
        return 100;
    }
    if name.starts_with(&typed) {
        return 90;
    }
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    if words.iter().any(|w| w.starts_with(&typed)) {
        return 75;
    }
    if words.len() > 1 && words.iter().filter_map(|w| w.chars().next()).collect::<String>().starts_with(&typed) {
        return 60;
    }
    if typed.split_whitespace().count() > 1 && typed.split_whitespace().all(|t| words.iter().any(|w| w.starts_with(t))) {
        return 70;
    }
    if name.contains(&typed) {
        return 50;
    }
    // One slip of the finger is forgiven.
    if typed.chars().count() >= 4 && words.iter().any(|w| iterum_schema::closest(&typed, [*w]).is_some()) {
        return 40;
    }
    0
}

/// Works out sums such as `12*(3+4)`, `2^10` and `15% of 80`.
pub fn calculate(text: &str) -> Option<f64> {
    let text = text
        .trim()
        .trim_start_matches('=')
        .to_lowercase()
        .replace(" of ", "*")
        .replace("of", "*")
        .replace(['×', 'x'], "*")
        .replace('÷', "/")
        .replace('−', "-");
    if !text.chars().any(|c| "+-*/^%(".contains(c)) || !text.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut p = Parser { c: text.chars().filter(|c| !c.is_whitespace()).collect(), i: 0, deep: 0 };
    let v = p.sum()?;
    (p.i == p.c.len() && v.is_finite()).then_some(v)
}

struct Parser {
    c: Vec<char>,
    i: usize,
    deep: u32,
}

impl Parser {
    fn eat(&mut self, options: &str) -> Option<char> {
        let c = *self.c.get(self.i).filter(|c| options.contains(**c))?;
        self.i += 1;
        Some(c)
    }

    fn sum(&mut self) -> Option<f64> {
        let mut v = self.product()?;
        while let Some(o) = self.eat("+-") {
            let r = self.product()?;
            v = if o == '+' { v + r } else { v - r };
        }
        Some(v)
    }

    fn product(&mut self) -> Option<f64> {
        let mut v = self.power()?;
        while let Some(o) = self.eat("*/") {
            let r = self.power()?;
            v = if o == '*' { v * r } else { v / r };
        }
        Some(v)
    }

    fn power(&mut self) -> Option<f64> {
        let negative = self.eat("-").is_some();
        let base = self.number()?;
        // 2^3^2 is 2^9, as in mathematics.
        let v = if self.eat("^").is_some() { base.powf(self.power()?) } else { base };
        Some(if negative { -v } else { v })
    }

    fn number(&mut self) -> Option<f64> {
        let mut v = if self.eat("(").is_some() {
            self.deep += 1;
            // Nobody types this many. It keeps a pasted text from using up the stack.
            if self.deep > 100 {
                return None;
            }
            let v = self.sum()?;
            self.eat(")")?;
            v
        } else {
            let start = self.i;
            while self.eat("0123456789.,").is_some() {}
            self.c[start..self.i].iter().collect::<String>().replace(',', "").parse().ok()?
        };
        while self.eat("%").is_some() {
            v /= 100.0;
        }
        Some(v)
    }
}

pub fn show_number(v: f64) -> String {
    let rounded = (v * 1e10).round() / 1e10;
    if rounded.abs() < 1e15 { rounded.to_string() } else { format!("{v:e}") }
}

fn themed(name: &str) -> gio::Icon {
    gio::ThemedIcon::new(name).upcast()
}

/// The settings that can be found: title, help, page and key.
type SettingEntry = (String, String, String, String);

pub struct Results {
    pub widget: gtk::ScrolledWindow,
    list: gtk::ListBox,
    hits: RefCell<Vec<Hit>>,
    on_open: RefCell<Option<Box<dyn Fn()>>>,
    round: Cell<u32>,
    text: RefCell<String>,
}

impl Results {
    pub fn new() -> Rc<Self> {
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).activate_on_single_click(true).build();
        list.update_property(&[Property::Label(&tr("Results"))]);
        let widget =
            gtk::ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).build();
        let me = Rc::new(Self {
            widget,
            list,
            hits: RefCell::default(),
            on_open: RefCell::default(),
            round: Cell::new(0),
            text: RefCell::default(),
        });
        let weak = Rc::downgrade(&me);
        me.list.connect_row_activated(move |_, row| {
            if let Some(m) = weak.upgrade() {
                m.open(row.index() as usize);
            }
        });
        me
    }

    pub fn on_open(&self, f: impl Fn() + 'static) {
        *self.on_open.borrow_mut() = Some(Box::new(f));
    }

    fn open(&self, i: usize) {
        let hit = self.hits.borrow().get(i).cloned();
        if let Some(h) = hit {
            if let Some(f) = self.on_open.borrow().as_ref() {
                f();
            }
            (h.open)();
        }
    }

    pub fn open_selected(&self) {
        self.open(self.list.selected_row().map_or(0, |r| r.index() as usize));
    }

    /// The arrow keys move through the results while the text box keeps the keyboard.
    pub fn steer_from(self: &Rc<Self>, entry: &impl IsA<gtk::Widget>) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| {
            use gtk::gdk::Key;
            let Some(m) = weak.upgrade().filter(|m| m.widget.is_mapped()) else { return glib::Propagation::Proceed };
            let by = match key {
                Key::Down => 1,
                Key::Up => -1,
                _ => return glib::Propagation::Proceed,
            };
            let n = m.hits.borrow().len() as i32;
            if n > 0 {
                let now = m.list.selected_row().map_or(-1, |r| r.index());
                let row = m.list.row_at_index((now + by).rem_euclid(n));
                m.list.select_row(row.as_ref());
                if let Some(r) = row {
                    // Keep it in view without taking the keyboard.
                    if let Some(b) = r.compute_bounds(&m.list) {
                        m.widget.vadjustment().clamp_page(f64::from(b.y()), f64::from(b.y() + b.height()));
                    }
                }
            }
            glib::Propagation::Stop
        });
        entry.add_controller(keys);
    }

    /// What the results shown belong to.
    pub fn looked_for(&self) -> String {
        self.text.borrow().clone()
    }

    pub fn look_for(self: &Rc<Self>, text: &str) {
        *self.text.borrow_mut() = text.to_string();
        let round = self.round.get() + 1;
        self.round.set(round);
        let set = shell().live.get::<iterum_components::Search>();
        let mut hits = Vec::new();
        for (i, source) in set.sources.iter().enumerate() {
            // Sources further down the user's list need a better match.
            let weight = |h: Hit| Hit { score: h.score.saturating_sub(i as u32 * 4).max(1), ..h };
            hits.extend(now(*source, text).into_iter().map(weight));
        }
        hits.extend(for_kuroko(text, hits.iter().map(|h| h.score).max().unwrap_or(0)));
        hits.sort_by_key(|h| std::cmp::Reverse(h.score));
        hits.truncate(set.results as usize);
        self.show(hits);
        if set.sources.contains(&SearchSource::Files) && text.trim().chars().count() >= 2 {
            let (me, text, most) = (self.clone(), text.trim().to_string(), set.results as usize);
            glib::spawn_future_local(async move {
                let t = text.clone();
                let Ok(files) = gio::spawn_blocking(move || files(&t, 6)).await else { return };
                // Something else was typed meanwhile.
                if me.round.get() != round || files.is_empty() {
                    return;
                }
                let mut hits = me.hits.borrow().clone();
                hits.extend(files.into_iter().map(|p| {
                    let kind = gio::content_type_guess(Some(&p), None::<&[u8]>).0;
                    let icon = if p.is_dir() { themed("folder") } else { gio::content_type_get_icon(&kind) };
                    let uri = gio::File::for_path(&p).uri();
                    let folder = p.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    Hit {
                        kind: format!("{} {} {folder}", if p.is_dir() { tr("Folder") } else { tr("File") }, tr("in")),
                        title: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                        detail: p
                            .parent()
                            .map(|d| d.to_string_lossy().replace(&*glib::home_dir().to_string_lossy(), "~"))
                            .unwrap_or_default(),
                        icon,
                        score: 1,
                        open: Rc::new(move || {
                            let _ = gio::AppInfo::launch_default_for_uri(&uri, gio::AppLaunchContext::NONE);
                        }),
                    }
                }));
                hits.truncate(most.max(6));
                me.show(hits);
            });
        }
    }

    fn show(&self, hits: Vec<Hit>) {
        self.list.remove_all();
        for h in &hits {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 14);
            line.append(&gtk::Image::builder().gicon(&h.icon).pixel_size(34).build());
            let title = gtk::Label::builder().label(&h.title).xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::End).build();
            title.add_css_class("hit");
            line.append(&title);
            let kind = gtk::Label::builder().label(&h.kind).xalign(1.0).ellipsize(pango::EllipsizeMode::Start).max_width_chars(34).build();
            kind.add_css_class("muted");
            kind.add_css_class("small");
            line.append(&kind);
            let row = gtk::ListBoxRow::builder().child(&line).build();
            row.update_property(&[Property::Label(&format!("{}. {}. {}", h.title, h.kind, h.detail))]);
            self.list.append(&row);
        }
        if hits.is_empty() {
            let l = gtk::Label::builder().label(tr("Nothing found")).margin_top(12).margin_bottom(12).build();
            l.add_css_class("muted");
            self.list.append(&gtk::ListBoxRow::builder().child(&l).selectable(false).activatable(false).build());
        }
        *self.hits.borrow_mut() = hits;
        self.list.select_row(self.list.row_at_index(0).as_ref());
    }
}

/// Hits that need no waiting.
fn now(source: SearchSource, text: &str) -> Vec<Hit> {
    let s = shell();
    match source {
        SearchSource::Apps => s
            .apps
            .all()
            .into_iter()
            .filter_map(|a| {
                let mut best = score(&a.name(), text);
                let other =
                    a.generic_name().map_or(0, |g| score(&g, text)).max(a.keywords().iter().map(|k| score(k, text)).max().unwrap_or(0));
                best = best.max(other.saturating_sub(20));
                (best > 0).then(|| {
                    let used = a.id().map_or(0, |i| s.apps.uses(&i)).min(8);
                    Hit {
                        title: a.name().into(),
                        kind: tr("Program"),
                        detail: a.description().map(Into::into).unwrap_or_default(),
                        icon: a.icon().unwrap_or_else(|| themed("application-x-executable")),
                        // What people look for most often is a program.
                        score: best + used + 25,
                        open: Rc::new(move || shell().apps.start(&a)),
                    }
                })
            })
            .collect(),
        SearchSource::Settings => SETTINGS.with(|l| {
            let typed = text.to_lowercase();
            let words: Vec<&str> =
                typed.split_whitespace().filter(|w| !["the", "a", "my", "make", "change", "set", "to", "how"].contains(w)).collect();
            let mut hits: Vec<Hit> = l
                .borrow()
                .iter()
                .filter_map(|(title, help, page, key)| {
                    let own = score(title, text);
                    let all = format!("{title} {help} {key}").to_lowercase();
                    // Two letters are in the help text of almost everything.
                    let fit = words.iter().filter(|w| w.chars().count() > 2 && all.contains(**w)).count();
                    let score = own.saturating_sub(12).max(if !words.is_empty() && fit == words.len() { 45 } else { 0 });
                    let target = if key.is_empty() { page.clone() } else { format!("{page}.{key}") };
                    (score > 0).then(|| Hit {
                        title: title.clone(),
                        kind: tr("Setting"),
                        detail: help.clone(),
                        icon: themed("org.iterum.Settings"),
                        score: score + if key.is_empty() { 6 } else { 0 },
                        open: Rc::new(move || shell().open_settings(&target)),
                    })
                })
                .collect();
            hits.sort_by_key(|h| std::cmp::Reverse(h.score));
            hits.truncate(4);
            hits
        }),
        SearchSource::Calculator => calculate(text)
            .map(|v| {
                let v = show_number(v);
                Hit {
                    title: format!("= {v}"),
                    kind: tr("Press Enter to copy"),
                    detail: tr("Press Enter to copy the result"),
                    icon: themed("accessories-calculator"),
                    score: 120,
                    open: Rc::new(move || crate::clip::copy_text(&v)),
                }
            })
            .into_iter()
            .collect(),
        SearchSource::Windows => s
            .desk
            .state()
            .windows
            .iter()
            .filter_map(|w| {
                let n = score(&w.title, text);
                let id = w.id;
                (n >= 50).then(|| Hit {
                    title: w.title.clone(),
                    kind: tr("Open window"),
                    detail: format!("{} · {}", tr("Open window"), s.apps.name(&w.app)),
                    icon: s.apps.icon(&w.app),
                    score: n.saturating_sub(5),
                    open: Rc::new(move || shell().desk.do_on("focus", id)),
                })
            })
            .collect(),
        SearchSource::Commands => {
            let line = text.trim().to_string();
            let program = line.split_whitespace().next().unwrap_or("").to_string();
            let found = !program.is_empty() && glib::find_program_in_path(&program).is_some();
            found
                .then(|| Hit {
                    title: line.clone(),
                    kind: tr("Command"),
                    detail: tr("Run this command"),
                    icon: themed("utilities-terminal"),
                    score: 30,
                    open: Rc::new(move || crate::small::run_line(&line)),
                })
                .into_iter()
                .collect()
        }
        SearchSource::Files => vec![],
    }
}

/// Files whose name fits, newest folders first. Stops after a fifth of a second.
fn files(text: &str, most: usize) -> Vec<std::path::PathBuf> {
    let end = std::time::Instant::now() + std::time::Duration::from_millis(200);
    let mut found = Vec::new();
    let mut folders = std::collections::VecDeque::from([(glib::home_dir(), 0)]);
    let wanted = text.to_lowercase();
    while let Some((f, depth)) = folders.pop_front() {
        if std::time::Instant::now() > end {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&f) else { continue };
        for e in entries.filter_map(Result::ok) {
            let name = e.file_name().to_string_lossy().into_owned();
            // Hidden folders and build output hold thousands of files nobody looks for.
            if name.starts_with('.') || ["node_modules", "target", "__pycache__"].contains(&name.as_str()) {
                continue;
            }
            if name.to_lowercase().contains(&wanted) {
                found.push(e.path());
            }
            if depth < 6 && e.file_type().is_ok_and(|t| t.is_dir()) {
                folders.push_back((e.path(), depth + 1));
            }
        }
        if found.len() >= most * 4 {
            break;
        }
    }
    found.sort_by_key(|p| {
        let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        (!n.starts_with(&wanted), n.len())
    });
    found.truncate(most);
    found
}

thread_local! {
    static SETTINGS: RefCell<Vec<SettingEntry>> = RefCell::default();
}

pub struct Search {
    menu: Rc<Menu>,
    entry: gtk::Entry,
}

impl Search {
    pub fn new(app: &gtk::Application) -> Rc<Self> {
        let sheet = gtk::Box::new(gtk::Orientation::Vertical, 6);
        sheet.add_css_class("sheet");
        sheet.add_css_class("search-sheet");
        let entry = gtk::Entry::builder().placeholder_text(tr("Search")).primary_icon_name("system-search-symbolic").hexpand(true).build();
        entry.update_property(&[Property::Label(&tr("Search"))]);
        let results = Results::new();
        results.widget.set_max_content_height(520);
        results.widget.set_visible(false);
        sheet.append(&entry);
        sheet.append(&results.widget);
        let menu = Menu::new(app, "search", Place::Upper, &sheet);
        menu.window.update_property(&[Property::Label(&tr("Search"))]);
        let me = Rc::new(Self { menu, entry });
        let r = results.clone();
        me.entry.connect_changed(move |e| {
            let text = e.text();
            r.widget.set_visible(!text.trim().is_empty());
            if !text.trim().is_empty() {
                r.look_for(&text);
            }
        });
        results.steer_from(&me.entry);
        me.menu.search_with(&me.entry);
        let (r, weak) = (results.clone(), Rc::downgrade(&me));
        me.entry.connect_activate(move |e| {
            if e.text().trim().is_empty() {
                return;
            }
            if let Some(m) = weak.upgrade() {
                m.menu.close();
            }
            r.open_selected();
        });
        let weak = Rc::downgrade(&me);
        results.on_open(move || {
            if let Some(m) = weak.upgrade() {
                m.menu.close();
            }
        });
        let weak = Rc::downgrade(&me);
        me.menu.on_open(move || {
            if let Some(m) = weak.upgrade() {
                sheet.set_size_request(shell().live.get::<iterum_components::Search>().width as i32, -1);
                m.entry.set_text("");
                m.entry.grab_focus();
            }
        });
        me
    }

    pub fn warm_up(&self) {
        let list = iterum_components::all().into_iter().flat_map(|i| {
            let page = (tr(i.title), tr(i.help), i.name.to_string(), String::new());
            let own = i
                .settings
                .iter()
                .map(move |s| (format!("{}: {}", tr(i.title), tr(s.title)), tr(s.help), i.name.to_string(), s.key.to_string()));
            std::iter::once(page).chain(own)
        });
        SETTINGS.with(|l| *l.borrow_mut() = list.collect());
    }

    pub fn is_open(&self) -> bool {
        self.menu.is_open()
    }

    pub fn toggle(&self) {
        self.menu.toggle();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn better_matches_come_first() {
        let order = ["Files", "File Roller", "Profile Editor", "Firefox"];
        let scores: Vec<u32> = order.iter().map(|n| score(n, "file")).collect();
        assert!(scores[0] >= scores[1] && scores[1] > scores[2] && scores[2] > scores[3], "{scores:?}");
        assert_eq!(score("Firefox", "firefox"), 100);
        assert!(score("Visual Studio Code", "vsc") > 0);
        assert!(score("Terminal", "termnal") > 0, "a typing mistake");
        assert!(score("LibreOffice Writer", "office wri") == 0 || score("LibreOffice Writer", "writer") > 0);
        assert_eq!(score("Terminal", "zzz"), 0);
        assert_eq!(score("Terminal", ""), 0);
    }

    #[test]
    fn sums() {
        for (t, want) in [
            ("1+1", 2.0),
            ("12*(3+4)", 84.0),
            ("2^10", 1024.0),
            ("2^3^2", 512.0),
            ("-5+3", -2.0),
            ("10/4", 2.5),
            ("15% of 80", 12.0),
            ("1,000 * 2", 2000.0),
            ("=3x4", 12.0),
            ("-2^2", -4.0),
            ("50%*200", 100.0),
        ] {
            assert_eq!(calculate(t), Some(want), "{t}");
        }
        for t in ["", "hello", "42", "1+", "1/0", "(1+2", "1+2)", "a+b", "+", "file-1", "2024-", "((((", "x"] {
            assert_eq!(calculate(t), None, "{t}");
        }
        assert_eq!(calculate(&format!("{}1", "(".repeat(100_000))), None);
        assert_eq!(show_number(0.1 + 0.2), "0.3");
    }
}
