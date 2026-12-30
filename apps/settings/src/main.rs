// SPDX-License-Identifier: GPL-3.0-or-later
//! Settings. Every page is made from the schema in `iterum-components`.
//!
//!     iterum-settings [PAGE | PAGE.SETTING]

use std::cell::RefCell;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gio, glib, pango, prelude::*};
use iterum_schema::{ComponentInfo, Setting};
use iterum_ui::{Live, controls, theme, tr};

const APP: &str = "org.iterum.Settings";

struct Window {
    live: Live,
    window: gtk::ApplicationWindow,
    pages: gtk::ListBox,
    search: gtk::SearchEntry,
    content: gtk::ScrolledWindow,
    order: Vec<&'static ComponentInfo>,
    message: gtk::Label,
}

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder().application_id(APP).flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE).build();
    let open: Rc<RefCell<Option<Rc<Window>>>> = Rc::default();
    let slot = open.clone();
    app.connect_startup(move |app| {
        let live = iterum_ui::start(APP);
        theme::install(&live);
        *slot.borrow_mut() = Some(Window::new(app, live));
    });
    app.connect_command_line(move |_, line| {
        if let Some(w) = open.borrow().as_ref() {
            let wanted = line.arguments().get(1).map(|a| a.to_string_lossy().into_owned());
            w.show(wanted.as_deref());
        }
        glib::ExitCode::SUCCESS
    });
    app.run()
}

/// Settings sorted by their group, in the order the groups first appear.
fn order(live: &Live) -> Vec<&'static ComponentInfo> {
    let all: Vec<&'static ComponentInfo> = live.with(|c| c.components().to_vec());
    let mut groups: Vec<&str> = Vec::new();
    for i in &all {
        if !groups.contains(&i.group) {
            groups.push(i.group);
        }
    }
    let mut sorted = all;
    sorted.sort_by_key(|i| groups.iter().position(|g| *g == i.group));
    sorted
}

impl Window {
    fn new(app: &gtk::Application, live: Live) -> Rc<Self> {
        let order = order(&live);
        let pages = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).build();
        pages.add_css_class("sidebar");
        pages.update_property(&[Property::Label(&tr("Pages"))]);
        for info in &order {
            let label = gtk::Label::builder().label(tr(info.title)).xalign(0.0).build();
            pages.append(&label);
        }
        {
            let order = order.clone();
            pages.set_header_func(move |row, before| {
                let group = |r: &gtk::ListBoxRow| order[r.index() as usize].group;
                if before.is_none_or(|b| group(b) != group(row)) {
                    let h =
                        gtk::Label::builder().label(tr(group(row))).xalign(0.0).margin_top(12).margin_bottom(4).margin_start(10).build();
                    h.add_css_class("muted");
                    h.add_css_class("small");
                    h.add_css_class("heading");
                    row.set_header(Some(&h));
                } else {
                    row.set_header(gtk::Widget::NONE);
                }
            });
        }
        let search =
            gtk::SearchEntry::builder().placeholder_text(tr("Find a setting")).margin_start(8).margin_end(8).margin_top(10).build();
        search.update_property(&[Property::Label(&tr("Find a setting"))]);
        let undo = gtk::Button::builder().label(tr("Undo")).tooltip_text(tr("Take back the last change (Ctrl+Z)")).hexpand(true).build();
        let redo = gtk::Button::builder().label(tr("Redo")).tooltip_text(tr("Make it again (Ctrl+Shift+Z)")).hexpand(true).build();
        let steps = gtk::Box::builder().spacing(6).margin_start(8).margin_end(8).margin_bottom(4).build();
        steps.set_hexpand(false);
        steps.append(&undo);
        steps.append(&redo);
        let message = gtk::Label::builder().xalign(0.0).wrap(true).margin_start(10).margin_end(10).margin_bottom(8).build();
        message.add_css_class("small");
        message.add_css_class("muted");
        message.set_accessible_role(gtk::AccessibleRole::Status);

        let side = gtk::Box::new(gtk::Orientation::Vertical, 6);
        side.set_width_request(230);
        side.set_hexpand(false);
        side.append(&search);
        let scroll = gtk::ScrolledWindow::builder().child(&pages).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
        side.append(&scroll);
        side.append(&steps);
        side.append(&message);
        let content = gtk::ScrolledWindow::builder().hexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
        let both = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        both.append(&side);
        both.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        both.append(&content);
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title(tr("Settings"))
            .default_width(980)
            .default_height(680)
            .child(&both)
            .build();

        let me = Rc::new(Self { live, window, pages, search, content, order, message });
        me.connect(&undo, &redo);
        me
    }

    fn connect(self: &Rc<Self>, undo: &gtk::Button, redo: &gtk::Button) {
        let me = self.clone();
        self.pages.connect_row_selected(move |_, row| {
            if let Some(r) = row {
                me.page(me.order[r.index() as usize], None);
            }
        });
        let me = self.clone();
        self.search.connect_search_changed(move |s| {
            let wanted = s.text().trim().to_lowercase();
            if wanted.is_empty() {
                if let Some(r) = me.pages.selected_row() {
                    me.page(me.order[r.index() as usize], None);
                }
            } else {
                me.found(&wanted);
            }
        });
        let me = self.clone();
        undo.connect_clicked(move |_| me.step(true));
        let me = self.clone();
        redo.connect_clicked(move |_| me.step(false));
        let keys = gtk::ShortcutController::new();
        keys.set_scope(gtk::ShortcutScope::Global);
        for (trigger, back) in [("<Control>z", true), ("<Control><Shift>z", false), ("<Control>y", false)] {
            let me = self.clone();
            keys.add_shortcut(gtk::Shortcut::new(
                gtk::ShortcutTrigger::parse_string(trigger),
                Some(gtk::CallbackAction::new(move |_, _| {
                    // In a text box these undo typing.
                    if gtk::prelude::GtkWindowExt::focus(&me.window).is_some_and(|f| f.is::<gtk::Text>()) {
                        return glib::Propagation::Proceed;
                    }
                    me.step(back);
                    glib::Propagation::Stop
                })),
            ));
        }
        let me = self.clone();
        keys.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string("<Control>f"),
            Some(gtk::CallbackAction::new(move |_, _| {
                me.search.grab_focus();
                glib::Propagation::Stop
            })),
        ));
        self.window.add_controller(keys);
    }

    fn step(&self, back: bool) {
        let result = if back { self.live.undo() } else { self.live.redo() };
        let text = match result {
            Ok(title) if back => format!("{} {title}", tr("Undone:")),
            Ok(title) => format!("{} {title}", tr("Done again:")),
            Err(e) => e.to_string(),
        };
        self.message.set_label(&text);
    }

    fn show(self: &Rc<Self>, wanted: Option<&str>) {
        let (page, setting) = wanted.map_or(("theme", None), |w| w.split_once('.').map_or((w, None), |(p, s)| (p, Some(s))));
        if wanted.is_some() || self.pages.selected_row().is_none() {
            let i = self.order.iter().position(|i| i.name == page).unwrap_or(0);
            self.search.set_text("");
            self.pages.select_row(self.pages.row_at_index(i as i32).as_ref());
            if setting.is_some() {
                self.page(self.order[i], setting);
            }
        }
        self.window.present();
    }

    fn column() -> gtk::Box {
        gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(22)
            .margin_bottom(28)
            .margin_start(28)
            .margin_end(28)
            .build()
    }

    fn page(&self, info: &'static ComponentInfo, focus: Option<&str>) {
        let column = Self::column();
        let title = gtk::Label::builder().label(tr(info.title)).xalign(0.0).build();
        title.add_css_class("title");
        title.set_accessible_role(gtk::AccessibleRole::Heading);
        column.append(&title);
        let help = gtk::Label::builder().label(tr(info.help)).xalign(0.0).wrap(true).build();
        help.add_css_class("muted");
        column.append(&help);
        self.problems(&column, info);
        let (simple, advanced): (Vec<_>, Vec<_>) = info.settings.iter().partition(|s| !s.advanced);
        let mut target = None;
        if !simple.is_empty() {
            column.append(&self.card(info, &simple, focus, &mut target));
        }
        if !advanced.is_empty() {
            let e = gtk::Expander::builder().label(tr("Advanced")).margin_top(6).build();
            let card = self.card(info, &advanced, focus, &mut target);
            card.set_margin_top(10);
            e.set_child(Some(&card));
            e.set_expanded(focus.is_some_and(|f| advanced.iter().any(|s| s.key == f)));
            column.append(&e);
        }
        self.content.set_child(Some(&column));
        self.content.vadjustment().set_value(0.0);
        if let Some(row) = target {
            glib::idle_add_local_once(move || {
                row.child_focus(gtk::DirectionType::TabForward);
            });
        }
    }

    fn card(
        &self,
        info: &'static ComponentInfo,
        settings: &[&'static Setting],
        focus: Option<&str>,
        target: &mut Option<gtk::ListBoxRow>,
    ) -> gtk::ListBox {
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
        list.add_css_class("card");
        for s in settings {
            let row = controls::row(&self.live, info, s);
            if focus == Some(s.key) {
                *target = Some(row.clone());
            }
            list.append(&row);
        }
        list
    }

    /// Mistakes in the files, on the page they belong to.
    fn problems(&self, column: &gtk::Box, info: &'static ComponentInfo) {
        let place = gtk::Box::new(gtk::Orientation::Vertical, 6);
        column.append(&place);
        let live = self.live.clone();
        let fill = {
            let place = place.clone();
            move || {
                while let Some(c) = place.first_child() {
                    place.remove(&c);
                }
                let name = format!("{}.kdl", info.file);
                for p in live.with(|c| {
                    c.problems().iter().filter(|p| p.file.file_name().is_some_and(|f| f == name.as_str())).cloned().collect::<Vec<_>>()
                }) {
                    let line = gtk::Label::builder().xalign(0.0).wrap(true).wrap_mode(pango::WrapMode::WordChar).selectable(true).build();
                    line.set_label(&format!("{name}, {} {}: {} {}", tr("line"), p.line, p.message, p.hint));
                    line.add_css_class("bad");
                    place.append(&line);
                }
            }
        };
        fill();
        self.live.follow(&place, move |_| fill());
    }

    /// Every setting whose words match, from all pages.
    fn found(&self, wanted: &str) {
        let column = Self::column();
        let title = gtk::Label::builder().label(format!("{} “{wanted}”", tr("Settings for"))).xalign(0.0).build();
        title.add_css_class("title");
        column.append(&title);
        let words: Vec<&str> =
            wanted.split_whitespace().filter(|w| !["the", "a", "my", "make", "change", "set", "to"].contains(w)).collect();
        let mut hits: Vec<(usize, &'static ComponentInfo, &'static Setting)> = Vec::new();
        for info in &self.order {
            for s in &info.settings {
                let (title, all) =
                    (tr(s.title).to_lowercase(), format!("{} {} {} {}", tr(info.title), tr(s.title), tr(s.help), s.key).to_lowercase());
                let score: usize = words.iter().map(|w| if title.contains(w) { 3 } else { usize::from(all.contains(w)) }).sum();
                let need = words.iter().filter(|w| all.contains(**w)).count();
                if score > 0 && need * 2 >= words.len() {
                    hits.push((score + 4 * need, info, s));
                }
            }
        }
        hits.sort_by_key(|(score, ..)| std::cmp::Reverse(*score));
        hits.truncate(12);
        if hits.is_empty() {
            column.append(&gtk::Label::builder().label(tr("Nothing found. Try another word.")).xalign(0.0).build());
        }
        for (_, info, s) in hits {
            let place = gtk::Label::builder().label(tr(info.title)).xalign(0.0).build();
            place.add_css_class("muted");
            place.add_css_class("small");
            column.append(&place);
            column.append(&self.card(info, &[s], None, &mut None));
        }
        self.content.set_child(Some(&column));
    }
}
