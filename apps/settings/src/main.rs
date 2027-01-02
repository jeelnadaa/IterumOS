// SPDX-License-Identifier: GPL-3.0-or-later
//! Settings. Every page is made from the schema in `iterum-components`.
//!
//!     iterum-settings [PAGE | PAGE.SETTING]

mod addons;
mod backup;
mod bluetooth;
mod boot;
mod cost;
mod devices;
mod gallery;
mod keys;
mod kuroko;
mod limits;
mod look;
mod move_in;
mod my_looks;
mod pages;
mod pc;
mod people;
mod printers;
mod privacy;
mod scope;
mod screens;
mod sharing;
mod sound;
mod storage;
mod style;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gio, glib, pango, prelude::*};
use iterum_config::Scope;
use iterum_schema::{ComponentInfo, Setting};
use iterum_ui::fold::Room;
use iterum_ui::{Live, controls, theme, tr};
use pages::PAGES;

const APP: &str = "org.iterum.Settings";

struct Window {
    live: Live,
    window: gtk::ApplicationWindow,
    pages: gtk::ListBox,
    search: gtk::SearchEntry,
    title: gtk::Label,
    content: gtk::ScrolledWindow,
    /// The order of the parts, for searching.
    order: Vec<&'static ComponentInfo>,
    message: gtk::Label,
    steps: gtk::Box,
    code: gtk::Label,
    page: Cell<usize>,
    searching: Cell<bool>,
    /// The row is chosen by us, and the page is built right after.
    quiet: Cell<bool>,
}

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder().application_id(APP).flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE).build();
    let open: Rc<RefCell<Option<Rc<Window>>>> = Rc::default();
    let slot = open.clone();
    app.connect_startup(move |app| {
        // How this window looks, and what it changes, are two things: what was chosen for one program
        // or one design is shown here too.
        let own = iterum_ui::start(APP);
        theme::install(&own);
        let live = Live::start();
        let p = gtk::CssProvider::new();
        p.load_from_string(CSS);
        if let Some(d) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(&d, &p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
        }
        *slot.borrow_mut() = Some(Window::new(app, live));
    });
    app.connect_command_line(move |_, line| {
        if let Some(w) = open.borrow().as_ref() {
            let words: Vec<String> = line.arguments().iter().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
            let word = |i: usize| words.get(i).map(String::as_str);
            // `iterum-settings look --app firefox` changes only that program.
            let (page, app) = match (word(0), word(1), word(2)) {
                (Some("--app"), Some(a), page) => (page.or(Some("look")), Some(a)),
                (page, Some("--app"), Some(a)) => (page, Some(a)),
                (page, ..) => (page, None),
            };
            if let Some(a) = app {
                w.live.set_scope(Scope::App(a.into()));
            }
            // `iterum-settings shortcuts Files` shows that one.
            keys::look_for(word(1).filter(|_| page == Some("shortcuts")));
            w.show(page);
        }
        glib::ExitCode::SUCCESS
    });
    app.run()
}

const CSS: &str = "
.page { padding: 2px 16px 18px; }
.page > .title { font-size: 16px; font-weight: 600; margin: 8px 2px 0; }
.what { font-weight: 500; }
.help { font-size: 12px; }
.style { padding: 7px; background: @it_lift; font-weight: 400; }
.style:hover { background: @it_lift2; }
.style:checked { background: @it_lift; box-shadow: inset 0 0 0 2px @it_accent; }
.swatches button { padding: 0; min-width: 34px; min-height: 34px; background: none; border: none; box-shadow: none; border-radius: 99px; transition: transform 350ms cubic-bezier(0.2, 1.3, 0.4, 1); }
.swatches button:hover { transform: scale(1.16); }
.swatches colorbutton { min-width: 0; }
.swatches colorbutton > button { min-width: 24px; min-height: 24px; margin: 5px 0 5px 8px; border-radius: 99px; }
.swatches colorswatch { border-radius: 99px; min-width: 20px; min-height: 20px; }
.section { background: @it_lift; }
.section > button { background: none; padding: 12px 16px; font-weight: 400; }
.section > button:hover { background: @it_lift; }
.section .arrow { transition: transform 200ms; }
.section.open .arrow { transform: rotate(90deg); }
.section .card { background: none; }
.coded { margin: 10px 14px 14px; padding: 18px; background: #0D1116; color: #CFD8DF; border-radius: 13px; }
.coded .code-text { font-size: 12.5px; }
.looks { padding: 12px 16px; }
.css-editor textview, .css-editor textview text { background: none; }
.css-editor { border-radius: 13px; }
.css-offers row { padding: 5px 10px; border-radius: 8px; }
.pill { font-size: 13px; }
.pill:checked { background: @it_accent; color: @it_on_accent; }
";

/// Opens or closes everything that is for few people, and leaves the page as it is.
fn unfold(w: &gtk::Widget, open: bool) {
    if let Some(e) = w.downcast_ref::<gtk::Expander>().filter(|e| e.has_css_class("advanced")) {
        e.set_expanded(open);
    }
    let mut next = w.first_child();
    while let Some(c) = next {
        next = c.next_sibling();
        unfold(&c, open);
    }
}

impl Window {
    fn new(app: &gtk::Application, live: Live) -> Rc<Self> {
        let order: Vec<_> = {
            let all = live.with(|c| c.components().to_vec());
            (0..PAGES.len()).flat_map(|n| pages::parts(n, &all)).collect()
        };
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).build();
        list.add_css_class("sidebar");
        list.update_property(&[Property::Label(&tr("Pages"))]);
        for p in &PAGES {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 11);
            line.append(&gtk::Image::builder().icon_name(p.icon).pixel_size(18).build());
            // Never shortened: a wide page would take the room from here. In a narrow window only the signs are left.
            line.append(&gtk::Label::builder().label(tr(p.title)).xalign(0.0).build());
            let row = gtk::ListBoxRow::builder().child(&line).build();
            row.update_property(&[Property::Label(&tr(p.title))]);
            list.append(&row);
        }
        list.set_header_func(|row, before| {
            let group = |r: &gtk::ListBoxRow| PAGES.get(r.index() as usize).map_or("", |p| p.group);
            if !group(row).is_empty() && before.is_none_or(|b| group(b) != group(row)) {
                let h = gtk::Label::builder().label(tr(group(row))).xalign(0.0).margin_top(14).margin_bottom(5).margin_start(10).build();
                h.add_css_class("muted");
                h.add_css_class("small");
                h.add_css_class("heading");
                row.set_header(Some(&h));
            } else {
                row.set_header(gtk::Widget::NONE);
            }
        });
        let search = gtk::SearchEntry::builder()
            .placeholder_text(tr("Find a setting"))
            .width_chars(6)
            .max_width_chars(17)
            .valign(gtk::Align::Center)
            .build();
        search.update_property(&[Property::Label(&tr("Find a setting"))]);
        let undo = controls::icon_button("edit-undo-symbolic", &tr("Undo"));
        undo.set_tooltip_text(Some(&tr("Take back the last change (Ctrl+Z)")));
        let redo = controls::icon_button("edit-redo-symbolic", &tr("Redo"));
        redo.set_tooltip_text(Some(&tr("Make it again (Ctrl+Shift+Z)")));
        // They come up with the first change.
        let steps = gtk::Box::builder().spacing(2).margin_start(10).margin_end(10).margin_bottom(8).visible(false).build();
        for b in [&undo, &redo] {
            b.add_css_class("flat");
            steps.append(b);
        }
        let message = gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::End).margin_start(6).build();
        message.add_css_class("small");
        message.add_css_class("muted");
        message.set_accessible_role(gtk::AccessibleRole::Status);
        steps.append(&message);

        let side = gtk::Box::new(gtk::Orientation::Vertical, 0);
        side.set_hexpand(false);
        side.add_css_class("side");
        side.append(&iterum_ui::head::side_top());
        side.append(
            &gtk::ScrolledWindow::builder()
                .child(&list)
                .vexpand(true)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .vscrollbar_policy(gtk::PolicyType::External)
                .build(),
        );
        side.append(&steps);
        // One switch for everybody who wants to see all there is. What is searched is found with and without it.
        let everything = gtk::CheckButton::builder()
            .label(tr("Show everything"))
            .active(live.get::<iterum_components::SettingsWindow>().everything)
            .margin_start(12)
            .margin_bottom(8)
            .build();
        everything.set_tooltip_text(Some(&tr("Also what few people need")));
        side.append(&everything);
        let content = gtk::ScrolledWindow::builder().hexpand(true).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
        let both = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        both.append(&side);
        let title = iterum_ui::head::title(&tr("Settings"));
        let right = gtk::Box::new(gtk::Orientation::Vertical, 0);
        right.add_css_class("main");
        let top = gtk::Box::builder().spacing(12).build();
        top.append(&title);
        top.append(&search);
        // With little room the box makes way for its sign, and the title makes way for the box.
        let find = controls::icon_button("system-search-symbolic", &tr("Find a setting"));
        find.add_css_class("flat");
        find.set_visible(false);
        top.append(&find);
        let little = Rc::new(Cell::new(false));
        let (s, t, f) = (search.clone(), title.clone(), find.clone());
        find.connect_clicked(move |_| {
            t.set_visible(false);
            f.set_visible(false);
            s.set_visible(true);
            s.set_hexpand(true);
            s.grab_focus();
        });
        let (t, f, l) = (title.clone(), find.clone(), little.clone());
        search.connect_stop_search(move |s| {
            s.set_text("");
            if l.get() {
                s.set_visible(false);
                t.set_visible(true);
                f.set_visible(true);
            }
        });
        let words = gtk::Box::builder().spacing(7).build();
        words.append(&gtk::Image::builder().icon_name("iterum-code-symbolic").pixel_size(15).build());
        words.append(&gtk::Label::new(Some(&tr("Show code"))));
        let show = gtk::ToggleButton::builder().child(&words).valign(gtk::Align::Center).build();
        show.add_css_class("pill");
        show.update_property(&[Property::Label(&tr("Show code"))]);
        top.append(&show);
        right.append(&iterum_ui::head::row(&top));
        // The same settings as lines in a file, beside the controls.
        let code = gtk::Label::builder().xalign(0.0).yalign(0.0).selectable(true).build();
        code.add_css_class("code-text");
        code.add_css_class("mono");
        let coded = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).width_request(270).build();
        coded.add_css_class("coded");
        coded.append(&gtk::ScrolledWindow::builder().child(&code).vexpand(true).build());
        let panel = gtk::Revealer::builder()
            .child(&coded)
            .transition_type(gtk::RevealerTransitionType::SlideLeft)
            .transition_duration(260)
            .halign(gtk::Align::End)
            .build();
        let under = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        under.append(&content);
        under.append(&panel);
        right.append(&under);
        both.append(&right);
        let p = panel.clone();
        show.connect_toggled(move |b| {
            p.set_reveal_child(b.is_active());
            controls::show_code(b.is_active());
        });
        let (width, height) = iterum_ui::head::size(&live.get(), 900, 580);
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title(tr("Settings"))
            .default_width(width)
            .default_height(height)
            .child(&{
                let (list, show, panel, search, title, everything) =
                    (list.clone(), show.clone(), panel.clone(), search.clone(), title.clone(), everything.clone());
                iterum_ui::fold::Fold::new(&both, move |room| {
                    iterum_ui::fold::only_signs(&list, room < Room::Plenty);
                    everything.set_visible(room == Room::Plenty);
                    // Its panel only has room beside the page in a wide window.
                    show.set_visible(room == Room::Plenty);
                    let small = room == Room::Little;
                    if little.replace(small) != small {
                        search.set_visible(!small || !search.text().is_empty());
                        search.set_hexpand(false);
                        title.set_visible(true);
                        find.set_visible(small);
                    }
                    panel.set_visible(room == Room::Plenty);
                })
            })
            .build();
        let pages = list;

        let me = Rc::new(Self {
            live,
            window,
            pages,
            search,
            title,
            content,
            order,
            message,
            steps,
            code,
            page: Cell::new(0),
            searching: Cell::new(false),
            quiet: Cell::new(false),
        });
        me.connect(&undo, &redo);
        let weak = Rc::downgrade(&me);
        everything.connect_toggled(move |b| {
            let Some(me) = weak.upgrade() else { return };
            if let Err(e) = me.live.set("settings-window", "everything", Some(iterum_ui::Value::Bool(b.is_active()))) {
                eprintln!("{e}");
            }
            if let Some(page) = me.content.child() {
                unfold(&page, b.is_active());
            }
        });
        let weak = Rc::downgrade(&me);
        me.live.follow(&me.window, move |changed| {
            if let Some(m) = weak.upgrade() {
                if !changed.is_empty() {
                    m.steps.set_visible(true);
                }
                m.write_code();
            }
        });
        me
    }

    fn connect(self: &Rc<Self>, undo: &gtk::Button, redo: &gtk::Button) {
        let me = self.clone();
        self.pages.connect_row_selected(move |_, row| {
            // The list says it again when it gets the focus. That must not close what was opened.
            if me.quiet.get() {
                return;
            }
            if let Some(r) = row.filter(|r| me.page.get() != r.index() as usize || me.content.child().is_none()) {
                me.page(r.index() as usize, None, None);
            }
        });
        let me = self.clone();
        self.search.connect_search_changed(move |s| {
            let wanted = s.text().trim().to_lowercase();
            if wanted.is_empty() {
                // Emptying a box that was empty is no reason to build the page again.
                if !me.searching.replace(false) {
                    return;
                }
                if let Some(r) = me.pages.selected_row() {
                    me.page(r.index() as usize, None, None);
                }
            } else {
                me.searching.set(true);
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
                if me.search.is_visible() {
                    me.search.grab_focus();
                } else if let Some(b) = me.search.next_sibling().and_downcast::<gtk::Button>() {
                    b.emit_clicked();
                }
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
        let (part, setting) = wanted.map_or(("look", None), |w| w.split_once('.').map_or((w, None), |(p, s)| (p, Some(s))));
        if wanted.is_some() || self.pages.selected_row().is_none() {
            let i = pages::find(part).unwrap_or(PAGES.len() - 1);
            self.searching.set(false);
            self.search.set_text("");
            self.quiet.set(true);
            self.pages.select_row(self.pages.row_at_index(i as i32).as_ref());
            self.quiet.set(false);
            // A part of a page opens its section there.
            self.page(i, self.order.iter().any(|i| i.name == part).then_some(part), setting);
        }
        self.window.present();
    }

    fn column() -> gtk::Box {
        let b = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).build();
        b.add_css_class("page");
        b
    }

    /// Shows a page. `part` opens its section, and `focus` goes to one setting in it.
    fn page(&self, n: usize, part: Option<&str>, focus: Option<&str>) {
        let page = &PAGES[n];
        self.page.set(n);
        // A bar or a shortcut belongs to no program, so there the choice is for everything again.
        if !page.per_app && matches!(self.live.scope(), Scope::App(_)) {
            self.live.set_scope(Scope::Everything);
        }
        let column = Self::column();
        self.title.set_label(&tr(page.title));
        if page.per_app {
            let to = controls::fact(&tr("Applies to"), &tr("Everything, one design, or only one program"), &scope::choice(&self.live));
            column.append(&look::card([to].into_iter().chain(scope::start_again(&self.live))));
        }
        match page.id {
            "look" => look::top(&self.live).iter().for_each(|w| column.append(w)),
            "wallpaper" => column.append(&my_looks::six(&self.live)),
            "css" => column.append(&style::page(&self.live)),
            "shortcuts" => column.append(&keys::page(&self.live)),
            "screens" => column.append(&screens::page(&self.live)),
            "sound" => column.append(&sound::page(&self.live)),
            "programs" => column.append(&pc::standard()),
            "network" => {
                column.append(&pc::network());
                column.append(&pc::proxy(&self.live));
            }
            "camera" => column.append(&pc::camera()),
            "addons" => column.append(&addons::page(&self.live)),
            "gallery" => column.append(&gallery::page(&self.live)),
            "backup" => column.append(&backup::page(&self.live)),
            "sharing" => column.append(&sharing::page(&self.live)),
            "kuroko" => column.append(&kuroko::page(&self.live)),
            "storage" => column.append(&storage::page()),
            "printers" => column.append(&printers::page()),
            "bluetooth" => column.append(&bluetooth::page()),
            "boot" => column.append(&boot::page(&self.live)),
            "people" => column.append(&people::page()),
            "time" => {
                column.append(&pc::time());
                column.append(&pc::places(&self.live));
            }
            "language" => column.append(&pc::language()),
            "input" => column.append(&devices::page(&self.live)),
            "power" => column.append(&pc::power()),
            "privacy" => column.append(&privacy::page()),
            "security" => column.append(&pc::security()),
            "move-in" => column.append(&move_in::page(&self.live)),
            "drivers" => {
                column.append(&pc::drivers());
                column.append(&pc::firmware());
            }
            "about" => column.append(&pc::about()),
            _ => {}
        }
        let all = pages::parts(n, &self.order);
        let mut target = None;
        for list in page.top {
            let l = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
            l.add_css_class("card");
            for s in *list {
                let found = s.split_once('.').and_then(|(part, key)| {
                    let info = *all.iter().find(|i| i.name == part)?;
                    Some(controls::row(&self.live, info, info.settings.iter().find(|s| s.key == key)?))
                });
                if let Some(r) = found {
                    l.append(&r);
                }
            }
            column.append(&l);
        }
        // A page with one part and nothing above it shows it at once.
        let single = all.len() == 1 && page.top.is_empty() && !["network", "sharing", "kuroko"].contains(&page.id);
        for info in &all {
            self.problems(&column, info);
            // The page above has all of it already.
            if info.name == "shortcuts" {
                continue;
            }
            let open = single || part == Some(info.name);
            self.section(&column, info, single, open, focus, &mut target);
        }
        self.content.set_child(Some(&column));
        self.content.vadjustment().set_value(0.0);
        self.write_code();
        if let Some(row) = target {
            glib::idle_add_local_once(move || {
                row.child_focus(gtk::DirectionType::TabForward);
            });
        }
    }

    /// Everything one part has. It is only made when it is opened, so a page is there at once.
    fn section(
        &self,
        column: &gtk::Box,
        info: &'static ComponentInfo,
        bare: bool,
        open: bool,
        focus: Option<&str>,
        target: &mut Option<gtk::ListBoxRow>,
    ) {
        let (simple, advanced): (Vec<&'static Setting>, Vec<_>) = info.settings.iter().partition(|s| !s.advanced);
        let fill = |to: &gtk::Box, live: &Live, focus: Option<&str>, target: &mut Option<gtk::ListBoxRow>| {
            if !simple.is_empty() {
                to.append(&card(live, info, &simple, focus, target));
            }
            if !advanced.is_empty() {
                let e = gtk::Expander::builder()
                    .label(tr("Advanced"))
                    .css_classes(["advanced"])
                    .margin_top(6)
                    .margin_start(16)
                    .margin_bottom(12)
                    .build();
                e.set_child(Some(&card(live, info, &advanced, focus, target)));
                e.set_expanded(
                    live.get::<iterum_components::SettingsWindow>().everything
                        || focus.is_some_and(|f| advanced.iter().any(|s| s.key == f)),
                );
                to.append(&e);
            }
        };
        if bare {
            let to = gtk::Box::new(gtk::Orientation::Vertical, 6);
            fill(&to, &self.live, focus, target);
            column.append(&to);
            return;
        }
        let all = gtk::Box::new(gtk::Orientation::Vertical, 0);
        all.add_css_class("card");
        all.add_css_class("section");
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).build();
        let name = if info.name == "theme" { tr("Fonts, icons and more") } else { tr(info.title) };
        for (t, class) in [(name.clone(), "what"), (tr(info.help), "help")] {
            let l = gtk::Label::builder().label(controls::with_code(&t)).use_markup(true).xalign(0.0).wrap(true).build();
            l.add_css_class(class);
            words.append(&l);
        }
        if let Some(l) = words.last_child() {
            l.add_css_class("muted");
        }
        line.append(&words);
        let arrow = gtk::Image::builder().icon_name("go-next-symbolic").pixel_size(16).build();
        arrow.add_css_class("arrow");
        line.append(&arrow);
        let head = gtk::ToggleButton::builder().child(&line).build();
        head.update_property(&[Property::Label(&name)]);
        all.append(&head);
        let inside = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let slide = gtk::Revealer::builder().child(&inside).transition_duration(200).build();
        all.append(&slide);
        if open {
            fill(&inside, &self.live, focus, target);
            slide.set_reveal_child(true);
            head.set_active(true);
            all.add_css_class("open");
        }
        let (simple, advanced, live) = (simple.clone(), advanced.clone(), self.live.clone());
        let whole = all.downgrade();
        head.connect_toggled(move |b| {
            if b.is_active() && inside.first_child().is_none() {
                if !simple.is_empty() {
                    inside.append(&card(&live, info, &simple, None, &mut None));
                }
                if !advanced.is_empty() {
                    let e = gtk::Expander::builder()
                        .label(tr("Advanced"))
                        .css_classes(["advanced"])
                        .margin_top(6)
                        .margin_start(16)
                        .margin_bottom(12)
                        .build();
                    e.set_child(Some(&card(&live, info, &advanced, None, &mut None)));
                    e.set_expanded(live.get::<iterum_components::SettingsWindow>().everything);
                    inside.append(&e);
                }
            }
            slide.set_reveal_child(b.is_active());
            if let Some(w) = whole.upgrade() {
                if b.is_active() { w.add_css_class("open") } else { w.remove_css_class("open") }
            }
        });
        column.append(&all);
        if open && focus.is_none() && !PAGES[self.page.get()].parts.first().is_some_and(|p| *p == info.name) {
            // Far down on the page, so it is brought into view.
            let view = self.content.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(60), move || {
                if let (Some(p), Some(b)) = (view.child(), view.child().and_then(|c| all.compute_bounds(&c))) {
                    let _ = p;
                    view.vadjustment().set_value(f64::from(b.y()) - 8.0);
                }
            });
        }
    }

    /// The settings of the page as they stand in the files.
    fn write_code(&self) {
        let dye = |c: &str, t: &str| format!("<span foreground=\"{c}\">{}</span>", glib::markup_escape_text(t));
        let mut out = String::new();
        for info in pages::parts(self.page.get(), &self.order) {
            // What you set yourself, or the main settings while there is nothing yet.
            let own: Vec<_> =
                info.settings.iter().filter(|s| self.live.with(|c| c.origin(info.name, s.key)) >= iterum_config::Origin::User).collect();
            let first = PAGES[self.page.get()].parts.first() == Some(&info.name);
            let list = if own.is_empty() && first { info.settings.iter().filter(|s| !s.advanced).take(9).collect() } else { own };
            if list.is_empty() {
                continue;
            }
            out.push_str(&dye("#74818B", &format!("// {}.kdl\n", info.file)));
            let bare = ComponentInfo { bare: true, ..info.clone() };
            if !info.bare {
                out.push_str(&format!("{} {{\n", dye("#FF9E64", info.name)));
            }
            for s in list {
                for l in iterum_config::snippet(&bare, s, &self.live.value(info.name, s.key)).trim_end().lines() {
                    let indent = if info.bare { "" } else { "    " };
                    let (key, rest) = l.split_once(' ').unwrap_or((l, ""));
                    let tint = if rest.starts_with('"') { "#A8E08F" } else { "#F2B01E" };
                    out.push_str(&format!("{indent}{} {}\n", dye("#8ECBFF", key), dye(tint, rest)));
                }
            }
            out.push_str(if info.bare { "\n" } else { "}\n\n" });
        }
        if out.is_empty() {
            out = dye("#74818B", &tr("// Nothing on this page is in a file."));
        }
        self.code.set_markup(out.trim_end());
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
        self.title.set_label(&format!("{} “{wanted}”", tr("Settings for")));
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
            column.append(&card(&self.live, info, &[s], None, &mut None));
        }
        self.content.set_child(Some(&column));
    }
}

fn card(
    live: &Live,
    info: &'static ComponentInfo,
    settings: &[&'static Setting],
    focus: Option<&str>,
    target: &mut Option<gtk::ListBoxRow>,
) -> gtk::ListBox {
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    list.add_css_class("card");
    for s in settings {
        let row = controls::row(live, info, s);
        if focus == Some(s.key) {
            *target = Some(row.clone());
        }
        list.append(&row);
    }
    list
}
