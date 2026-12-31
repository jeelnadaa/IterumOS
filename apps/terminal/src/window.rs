// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows with tabs.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gdk, gio, glib, prelude::*};
use iterum_components as parts;
use iterum_ui::{Live, tr};
use vte::prelude::*;

use crate::{Order, tab};

/// Every key also has an entry in the menu, so nobody has to know them.
const KEYS: [(&str, &[&str]); 19] = [
    ("win.new-tab", &["<Ctrl><Shift>t"]),
    ("win.new-window", &["<Ctrl><Shift>n"]),
    ("win.close-tab", &["<Ctrl><Shift>w"]),
    ("win.copy", &["<Ctrl><Shift>c", "<Ctrl>Insert"]),
    ("win.paste", &["<Ctrl><Shift>v", "<Shift>Insert"]),
    ("win.select-all", &["<Ctrl><Shift>a"]),
    ("win.find", &["<Ctrl><Shift>f"]),
    ("win.bigger", &["<Ctrl>plus", "<Ctrl>equal", "<Ctrl>KP_Add"]),
    ("win.smaller", &["<Ctrl>minus", "<Ctrl>KP_Subtract"]),
    ("win.usual-size", &["<Ctrl>0", "<Ctrl>KP_0"]),
    ("win.next-tab", &["<Ctrl>Tab", "<Ctrl>Page_Down"]),
    ("win.previous-tab", &["<Ctrl><Shift>Tab", "<Ctrl>Page_Up"]),
    ("win.tab(1)", &["<Alt>1"]),
    ("win.tab(2)", &["<Alt>2"]),
    ("win.tab(3)", &["<Alt>3"]),
    ("win.tab(4)", &["<Alt>4"]),
    ("win.tab(5)", &["<Alt>5"]),
    ("win.settings", &["<Ctrl>comma"]),
    ("win.fullscreen", &["F11"]),
];

const CSS: &str = "
notebook.term > stack, notebook.term vte-terminal { background: transparent; }
notebook.term > header { background: none; padding-top: 0; padding-bottom: 0; border: none; box-shadow: none; color: #E6EDF2; }
notebook.term > header > tabs > tab { padding: 0 8px 0 14px; min-width: 0; min-height: 30px; border-radius: 8px; color: alpha(#E6EDF2, 0.66); font-size: 13px; background: transparent; border: none; box-shadow: none; }
notebook.term > header > tabs > tab:hover { background: alpha(white, 0.05); }
notebook.term > header > tabs > tab:checked { background: alpha(white, 0.09); color: white; }
notebook.term > header button, button.add { min-width: 20px; min-height: 20px; padding: 0; border: none; border-radius: 6px; background: transparent; color: inherit; }
button.add { min-width: 32px; min-height: 30px; border-radius: 8px; color: #E6EDF2; }
notebook.term > header button:hover, button.add:hover { background: alpha(white, 0.12); }
.findbar { background: @it_surface; border: 1px solid @it_line; border-radius: 8px; padding: 6px; margin: 8px; }
window.see-through { background: transparent; }
";

pub fn prepare(app: &gtk::Application) {
    let p = gtk::CssProvider::new();
    p.load_from_string(CSS);
    if let Some(d) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&d, &p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
    }
    for (action, keys) in KEYS {
        app.set_accels_for_action(action, keys);
    }
}

thread_local! {
    /// The colour behind the text. It depends on the settings, so it can't be in the style sheet above.
    static GROUND: gtk::CssProvider = {
        let p = gtk::CssProvider::new();
        if let Some(d) = gdk::Display::default() {
            gtk::style_context_add_provider_for_display(&d, &p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
        }
        p
    };
}

struct Window {
    window: gtk::ApplicationWindow,
    tabs: gtk::Notebook,
    live: Live,
    fixed_title: Option<String>,
    zoom: Cell<f64>,
    find: gtk::Revealer,
    find_text: gtk::SearchEntry,
    /// Closing was confirmed, so don't ask again.
    sure: Cell<bool>,
}

thread_local! {
    static OPEN: RefCell<Vec<std::rc::Weak<Window>>> = RefCell::default();
}

pub fn open(app: &gtk::Application, live: &Live, order: &Order) {
    let current = app.active_window();
    if order.tab
        && let Some(w) =
            OPEN.with(|o| o.borrow().iter().filter_map(std::rc::Weak::upgrade).find(|w| Some(w.window.upcast_ref()) == current.as_ref()))
    {
        w.add(order);
        w.window.present();
        return;
    }
    let w = Window::new(app, live, order.title.clone());
    w.add(order);
    w.window.present();
}

fn menu() -> gio::Menu {
    let m = gio::Menu::new();
    for part in [
        &[("New tab", "new-tab"), ("New window", "new-window")][..],
        &[("Copy", "copy"), ("Paste", "paste"), ("Select all", "select-all"), ("Find…", "find")],
        &[("Larger text", "bigger"), ("Smaller text", "smaller"), ("Normal text size", "usual-size"), ("Fullscreen", "fullscreen")],
        &[("Close tab", "close-tab"), ("Settings", "settings")],
    ] {
        let s = gio::Menu::new();
        for (name, action) in part {
            s.append(Some(&tr(name)), Some(&format!("win.{action}")));
        }
        m.append_section(None, &s);
    }
    m
}

/// The empty part of the row with the tabs moves the window, for designs without a title bar.
fn drag_by_tabs(tabs: &gtk::Notebook) {
    let free = |t: &gtk::Notebook, x: f64, y: f64| {
        // The first child of a notebook is the row with the tabs.
        let hit = t.pick(x, y, gtk::PickFlags::DEFAULT);
        let row = t.first_child();
        row.as_ref().is_some_and(|r| r.compute_bounds(t).is_some_and(|b| y < f64::from(b.y() + b.height())))
            && hit.is_none_or(|h| {
                h.ancestor(gtk::Button::static_type()).is_none()
                    && h.css_name() != "tab"
                    && h.parent().is_none_or(|p| p.css_name() != "tab")
                    && !h.is::<gtk::Label>()
            })
    };
    let drag = gtk::GestureDrag::new();
    drag.set_propagation_phase(gtk::PropagationPhase::Capture);
    let t = tabs.downgrade();
    drag.connect_drag_update(move |g, dx, dy| {
        let (Some(t), Some((x, y)), Some(device), Some(event)) = (t.upgrade(), g.start_point(), g.device(), g.last_event(None)) else {
            return;
        };
        if dx.hypot(dy) < 6.0 || !free(&t, x, y) {
            return;
        }
        if let Some(top) = t.root().and_downcast::<gtk::Window>().and_then(|w| w.surface()).and_downcast::<gtk::gdk::Toplevel>() {
            g.set_state(gtk::EventSequenceState::Claimed);
            top.begin_move(&device, g.current_button() as i32, x, y, event.time());
        }
    });
    tabs.add_controller(drag);
}

impl Window {
    fn new(app: &gtk::Application, live: &Live, fixed_title: Option<String>) -> Rc<Self> {
        let tabs = gtk::Notebook::builder().scrollable(true).show_border(false).build();
        tabs.add_css_class("term");
        // Its tabs are the top row, so they leave room for the buttons of the window.
        tabs.add_css_class("top-row");
        let new = iterum_ui::controls::icon_button("list-add-symbolic", &tr("New tab"));
        new.set_action_name(Some("win.new-tab"));
        new.add_css_class("add");
        drag_by_tabs(&tabs);

        let find_text = gtk::SearchEntry::builder().placeholder_text(tr("Find")).width_chars(24).build();
        find_text.update_property(&[Property::Label(&tr("Find in the terminal"))]);
        let bar = gtk::Box::builder().spacing(6).halign(gtk::Align::End).valign(gtk::Align::Start).build();
        bar.add_css_class("findbar");
        bar.append(&find_text);
        let (up, down) = (
            iterum_ui::controls::icon_button("go-up-symbolic", &tr("Previous")),
            iterum_ui::controls::icon_button("go-down-symbolic", &tr("Next")),
        );
        bar.append(&up);
        bar.append(&down);
        let find = gtk::Revealer::builder().child(&bar).halign(gtk::Align::End).valign(gtk::Align::Start).margin_top(38).build();
        // Hidden, it would still take the clicks meant for the text below.
        find.set_visible(false);
        let over = gtk::Overlay::builder().child(&tabs).build();
        over.add_overlay(&find);
        // The button for a new tab follows the last one.
        over.add_overlay(&new);
        let (book, plus) = (tabs.clone(), new.clone());
        over.connect_get_child_position(move |o, w| {
            if *w != plus {
                return None;
            }
            let last = book.nth_page(Some(book.n_pages().checked_sub(1)?)).and_then(|p| book.tab_label(&p))?.parent()?;
            let b = last.compute_bounds(o)?;
            let x = (b.x() + b.width()) as i32 + 4;
            // Many tabs scroll below it. The buttons of the window have their own room.
            let most = o.width() - 32 - o.width().min(130);
            Some(gdk::Rectangle::new(x.min(most.max(0)), b.y() as i32 + (b.height() as i32 - 30) / 2, 32, 30))
        });
        let (width, height) = iterum_ui::head::size(&live.get(), 640, 400);
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title(tr("Terminal"))
            .default_width(width)
            .default_height(height)
            .child(&over)
            .build();

        let me =
            Rc::new(Self { window, tabs, live: live.clone(), fixed_title, zoom: Cell::new(1.0), find, find_text, sure: Cell::new(false) });
        me.look();
        me.actions();
        let weak = Rc::downgrade(&me);
        live.follow(&me.window, move |c| {
            if let Some(m) = weak.upgrade().filter(|_| c.contains(&"terminal") || c.contains(&"theme")) {
                m.look();
            }
        });
        let weak = Rc::downgrade(&me);
        me.tabs.connect_switch_page(move |_, _, n| {
            if let Some(m) = weak.upgrade() {
                m.title(Some(n));
                m.close_find();
                // The page only becomes the current one after this. Typing should go to it at once.
                let m = m.clone();
                glib::idle_add_local_once(move || {
                    if let Some(t) = m.current() {
                        t.grab_focus();
                    }
                });
            }
        });
        let weak = Rc::downgrade(&me);
        let count = move |t: &gtk::Notebook, _: &gtk::Widget, _: u32| {
            if let Some(m) = weak.upgrade().filter(|_| t.n_pages() == 0) {
                m.sure.set(true);
                m.window.close();
            }
        };
        me.tabs.connect_page_removed(count);
        let weak = Rc::downgrade(&me);
        me.window.connect_close_request(move |_| match weak.upgrade() {
            Some(m) if !m.sure.get() => m.ask_to_close(None),
            _ => glib::Propagation::Proceed,
        });
        for (b, back) in [(up, true), (down, false)] {
            let weak = Rc::downgrade(&me);
            b.connect_clicked(move |_| {
                if let Some(m) = weak.upgrade() {
                    m.find_next(back);
                }
            });
        }
        let weak = Rc::downgrade(&me);
        me.find_text.connect_search_changed(move |_| {
            if let Some(m) = weak.upgrade() {
                m.find_next(true);
            }
        });
        let weak = Rc::downgrade(&me);
        me.find_text.connect_activate(move |_| {
            if let Some(m) = weak.upgrade() {
                m.find_next(true);
            }
        });
        let weak = Rc::downgrade(&me);
        me.find_text.connect_stop_search(move |_| {
            if let Some(m) = weak.upgrade() {
                m.close_find();
            }
        });
        OPEN.with(|o| {
            o.borrow_mut().retain(|w| w.strong_count() > 0);
            o.borrow_mut().push(Rc::downgrade(&me));
        });
        // The window keeps this alive, and lets go when it is destroyed.
        let keep = RefCell::new(Some(me.clone()));
        me.window.connect_destroy(move |_| drop(keep.borrow_mut().take()));
        me
    }

    fn all(&self) -> Vec<vte::Terminal> {
        (0..self.tabs.n_pages())
            .filter_map(|i| self.tabs.nth_page(Some(i)))
            .filter_map(|p| p.downcast::<gtk::ScrolledWindow>().ok()?.child().and_downcast())
            .collect()
    }

    fn current(&self) -> Option<vte::Terminal> {
        self.all().into_iter().nth(self.tabs.current_page()? as usize)
    }

    fn look(&self) {
        let set: parts::Terminal = self.live.get();
        if set.opacity < 1.0 {
            self.window.add_css_class("see-through")
        } else {
            self.window.remove_css_class("see-through")
        }
        tab::tell_prompt(&self.live);
        GROUND.with(|g| g.load_from_string(&format!("notebook.term {{ background: {}; }}", tab::ground(&self.live))));
        for t in self.all() {
            tab::style(&t, &self.live, self.zoom.get());
        }
    }

    fn add(self: &Rc<Self>, order: &Order) {
        let t = tab::new(&self.live);
        t.set_font_scale(self.zoom.get());
        t.update_property(&[Property::Label(&tr("Terminal"))]);
        let scroll = gtk::ScrolledWindow::builder().child(&t).hscrollbar_policy(gtk::PolicyType::Never).build();
        let label = gtk::Label::builder().label(tr("Terminal")).build();
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        head.append(&label);
        let close = iterum_ui::controls::icon_button("window-close-symbolic", &tr("Close tab"));
        head.append(&close);
        let n = self.tabs.append_page(&scroll, Some(&head));
        self.tabs.set_tab_reorderable(&scroll, true);
        self.tabs.set_current_page(Some(n));

        let (weak, page) = (Rc::downgrade(self), scroll.downgrade());
        let shut = Rc::new(move || {
            if let (Some(m), Some(p)) = (weak.upgrade(), page.upgrade()) {
                m.close_tab(&p);
            }
        });
        close.connect_clicked(move |_| shut());
        let (weak, l) = (Rc::downgrade(self), label);
        t.connect_window_title_changed(move |t| {
            let title = t.window_title().filter(|t| !t.is_empty()).map_or_else(|| tr("Terminal"), Into::into);
            // As wide as the name, and never wider than a few words.
            let name = tab::place(&title).unwrap_or(&title);
            let short: String = name.chars().take(24).collect();
            l.set_label(&if short == name { short } else { format!("{short}…") });
            l.set_tooltip_text(Some(&title));
            if let Some(m) = weak.upgrade() {
                m.title(None);
            }
        });
        let (weak, page) = (Rc::downgrade(self), scroll.downgrade());
        t.connect_child_exited(move |_, _| {
            if let (Some(m), Some(p)) = (weak.upgrade(), page.upgrade()) {
                m.tabs.remove_page(m.tabs.page_num(&p));
            }
        });
        self.clicks(&t);
        tab::run(&t, &self.live, order.folder.as_deref(), &order.command);
        t.grab_focus();
    }

    fn clicks(self: &Rc<Self>, t: &vte::Terminal) {
        let click = gtk::GestureClick::builder().button(0).propagation_phase(gtk::PropagationPhase::Capture).build();
        click.connect_pressed(move |g, _, x, y| {
            let Some(t) = g.widget().and_downcast::<vte::Terminal>() else { return };
            let held = g.current_event_state();
            match g.current_button() {
                // Only with Ctrl, because a plain click selects text.
                1 if held.contains(gdk::ModifierType::CONTROL_MASK) => {
                    if let Some(l) = tab::link_at(&t, x, y) {
                        g.set_state(gtk::EventSequenceState::Claimed);
                        let _ = gio::AppInfo::launch_default_for_uri(&l, gio::AppLaunchContext::NONE);
                    }
                }
                3 => {
                    g.set_state(gtk::EventSequenceState::Claimed);
                    let m = menu();
                    if let Some(l) = tab::link_at(&t, x, y) {
                        let s = gio::Menu::new();
                        let item = gio::MenuItem::new(Some(&tr("Open link")), None);
                        item.set_action_and_target_value(Some("win.open-link"), Some(&l.to_variant()));
                        s.append_item(&item);
                        let item = gio::MenuItem::new(Some(&tr("Copy link")), None);
                        item.set_action_and_target_value(Some("win.copy-link"), Some(&l.to_variant()));
                        s.append_item(&item);
                        m.prepend_section(None, &s);
                    }
                    let p = gtk::PopoverMenu::from_model(Some(&m));
                    p.set_parent(&t);
                    p.set_has_arrow(false);
                    p.set_halign(gtk::Align::Start);
                    p.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
                    p.connect_closed(|p| {
                        let p = p.clone();
                        glib::idle_add_local_once(move || p.unparent());
                    });
                    p.popup();
                }
                _ => {}
            }
        });
        t.add_controller(click);
        // Dropping files types their names, ready for a command.
        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        let weak = t.downgrade();
        drop.connect_drop(move |_, v, _, _| {
            let (Some(t), Ok(files)) = (weak.upgrade(), v.get::<gdk::FileList>()) else { return false };
            let names: Vec<String> =
                files.files().iter().filter_map(gio::File::path).map(|p| glib::shell_quote(p).to_string_lossy().into_owned()).collect();
            t.paste_text(&(names.join(" ") + " "));
            true
        });
        t.add_controller(drop);
    }

    fn title(&self, page: Option<u32>) {
        let at = page.or(self.tabs.current_page()).unwrap_or(0) as usize;
        let own = self.all().get(at).and_then(vte::Terminal::window_title).filter(|t| !t.is_empty());
        let title =
            self.fixed_title.clone().or(own.map(String::from).filter(|t| tab::place(t).is_none())).unwrap_or_else(|| tr("Terminal"));
        self.window.set_title(Some(&title));
    }

    fn close_tab(self: &Rc<Self>, page: &gtk::ScrolledWindow) {
        if self.ask_to_close(Some(page.clone())) == glib::Propagation::Proceed {
            self.tabs.remove_page(self.tabs.page_num(page));
        }
    }

    /// Closing ends what runs inside, so it asks first. For one tab, or for all.
    fn ask_to_close(self: &Rc<Self>, page: Option<gtk::ScrolledWindow>) -> glib::Propagation {
        let concerned = match &page {
            Some(p) => p.child().and_downcast().into_iter().collect(),
            None => self.all(),
        };
        let running: Vec<String> = concerned.iter().filter_map(tab::busy).collect();
        if running.is_empty() || !self.live.get::<parts::Terminal>().confirm_close {
            return glib::Propagation::Proceed;
        }
        let ask = gtk::AlertDialog::builder()
            .modal(true)
            .message(tr("Close and end what is running?"))
            .detail(running.join(", "))
            .buttons([tr("Cancel"), tr("Close")])
            .cancel_button(0)
            .default_button(1)
            .build();
        let me = self.clone();
        glib::spawn_future_local(async move {
            if ask.choose_future(Some(&me.window)).await == Ok(1) {
                match page {
                    Some(p) => me.tabs.remove_page(me.tabs.page_num(&p)),
                    None => {
                        me.sure.set(true);
                        me.window.close();
                    }
                }
            }
        });
        glib::Propagation::Stop
    }

    fn close_find(&self) {
        if self.find.is_visible() {
            self.find.set_reveal_child(false);
            self.find.set_visible(false);
            if let Some(t) = self.current() {
                t.search_set_regex(None, 0);
                t.unselect_all();
                t.grab_focus();
            }
        }
    }

    fn find_next(&self, back: bool) {
        let Some(t) = self.current() else { return };
        let text = self.find_text.text();
        if text.is_empty() {
            t.search_set_regex(None, 0);
            return;
        }
        // Multiline and without case, and the text means itself.
        let r = vte::Regex::for_search(&glib::Regex::escape_string(&text), 0x0000_0400 | 0x0000_0008);
        t.search_set_regex(r.ok().as_ref(), 0);
        t.search_set_wrap_around(true);
        let found = if back { t.search_find_previous() } else { t.search_find_next() };
        if found { self.find_text.remove_css_class("error") } else { self.find_text.add_css_class("error") }
    }

    fn zoom_to(&self, z: f64) {
        self.zoom.set(z.clamp(0.4, 5.0));
        for t in self.all() {
            t.set_font_scale(self.zoom.get());
        }
    }

    fn actions(self: &Rc<Self>) {
        let add = |name: &str, f: fn(&Rc<Window>)| {
            let a = gio::SimpleAction::new(name, None);
            let weak = Rc::downgrade(self);
            a.connect_activate(move |_, _| {
                if let Some(m) = weak.upgrade() {
                    f(&m);
                }
            });
            self.window.add_action(&a);
        };
        add("new-tab", |m| m.add(&Order { folder: m.current().and_then(|t| tab::folder(&t)), ..Order::default() }));
        add("new-window", |m| {
            if let Some(app) = m.window.application() {
                open(&app, &m.live, &Order { folder: m.current().and_then(|t| tab::folder(&t)), ..Order::default() });
            }
        });
        add("close-tab", |m| {
            if let Some(p) = m.tabs.nth_page(m.tabs.current_page()).and_downcast() {
                m.close_tab(&p);
            }
        });
        add("copy", |m| {
            if let Some(t) = m.current().filter(TerminalExt::has_selection) {
                t.copy_clipboard_format(vte::Format::Text);
            }
        });
        add("paste", |m| m.current().iter().for_each(TerminalExt::paste_clipboard));
        add("select-all", |m| m.current().iter().for_each(TerminalExt::select_all));
        add("find", |m| {
            m.find.set_visible(true);
            m.find.set_reveal_child(true);
            m.find_text.grab_focus();
        });
        add("bigger", |m| m.zoom_to(m.zoom.get() * 1.1));
        add("smaller", |m| m.zoom_to(m.zoom.get() / 1.1));
        add("usual-size", |m| m.zoom_to(1.0));
        add("next-tab", |m| m.tabs.set_current_page(Some((m.tabs.current_page().unwrap_or(0) + 1) % m.tabs.n_pages().max(1))));
        add("previous-tab", |m| {
            let n = m.tabs.n_pages().max(1);
            m.tabs.set_current_page(Some((m.tabs.current_page().unwrap_or(0) + n - 1) % n));
        });
        add("fullscreen", |m| m.window.set_fullscreened(!m.window.is_fullscreen()));
        add("settings", |_| {
            let _ = std::process::Command::new("iterum-settings").arg("terminal").spawn();
        });
        let with = |name: &str, kind: &glib::VariantTy, f: fn(&Rc<Window>, &glib::Variant)| {
            let a = gio::SimpleAction::new(name, Some(kind));
            let weak = Rc::downgrade(self);
            a.connect_activate(move |_, v| {
                if let (Some(m), Some(v)) = (weak.upgrade(), v) {
                    f(&m, v);
                }
            });
            self.window.add_action(&a);
        };
        with("tab", glib::VariantTy::INT32, |m, v| {
            let n = v.get::<i32>().unwrap_or(1) - 1;
            if n >= 0 && (n as u32) < m.tabs.n_pages() {
                m.tabs.set_current_page(Some(n as u32));
            }
        });
        with("open-link", glib::VariantTy::STRING, |_, v| {
            let _ = gio::AppInfo::launch_default_for_uri(v.str().unwrap_or(""), gio::AppLaunchContext::NONE);
        });
        with("copy-link", glib::VariantTy::STRING, |m, v| m.window.clipboard().set_text(v.str().unwrap_or("")));
    }
}
