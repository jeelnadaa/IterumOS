// SPDX-License-Identifier: GPL-3.0-or-later
//! The files of one folder, as a list, as icons or in columns.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::accessible::Property;
use gtk::{gdk, gio, glib, pango, prelude::*};
use iterum_components::{Clicks, FileManager, FilesView, SortBy};
use iterum_ui::{Live, tr};

use crate::folder::Folder;
use crate::item::{self, info};

/// What the window does for the files in it.
pub trait Host {
    fn open(&self, i: &gio::FileInfo);
    /// Opens the menu for the chosen files, or for the folder if none are chosen.
    fn menu(&self, at: &gtk::Widget, x: f64, y: f64);
    fn dropped(&self, files: Vec<gio::File>, to: gio::File, copy: bool);
    fn chosen(&self);
}

pub struct Pane {
    /// Fewer when the window is narrow.
    columns: Cell<u32>,
    pub widget: gtk::Box,
    live: Live,
    folder: RefCell<gio::File>,
    list: Rc<Folder>,
    found: gio::ListStore,
    filtered: gtk::FilterListModel,
    filter: gtk::CustomFilter,
    pub selection: gtk::MultiSelection,
    sorted: gtk::SortListModel,
    details: gtk::ColumnView,
    icons: gtk::GridView,
    scroll: gtk::ScrolledWindow,
    empty: gtk::Label,
    pub host: RefCell<Option<std::rc::Weak<dyn Host>>>,
    /// Letters typed quickly after another jump to a name.
    typed: RefCell<(String, Option<Instant>)>,
    searching: Cell<u32>,
    pub view: Cell<FilesView>,
    /// Files to choose as soon as they appear, such as a new folder.
    wanted: RefCell<Vec<gio::File>>,
    /// The folders before this one, in the column view.
    trail: gtk::Box,
}

fn compare(by: SortBy, a: &gio::FileInfo, b: &gio::FileInfo) -> std::cmp::Ordering {
    let changed = |i: &gio::FileInfo| (i.attribute_uint64("time::modified"), i.attribute_uint32("time::modified-usec"));
    match by {
        SortBy::Name => names(&a.display_name(), &b.display_name()),
        SortBy::Size => a.size().cmp(&b.size()),
        SortBy::Date => changed(a).cmp(&changed(b)),
        SortBy::Type => item::kind(a).cmp(&item::kind(b)),
    }
}

/// Sorts "file 9" before "file 10", and ignores case.
pub fn names(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, _) => return std::cmp::Ordering::Less,
            (_, None) => return std::cmp::Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let number = |c: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(d) = c.next_if(char::is_ascii_digit) {
                        s.push(d);
                    }
                    let t = s.trim_start_matches('0').to_string();
                    (t.len(), t)
                };
                let order = number(&mut a).cmp(&number(&mut b));
                if order.is_ne() {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                let order = x.to_lowercase().cmp(y.to_lowercase());
                if order.is_ne() {
                    return order;
                }
                a.next();
                b.next();
            }
        }
    }
}

impl Pane {
    pub fn new(live: &Live) -> Rc<Self> {
        let set: FileManager = live.get();
        let list = Folder::new();
        let filter = gtk::CustomFilter::new(|_| true);
        let filtered = gtk::FilterListModel::new(Some(list.store.clone()), Some(filter.clone()));
        let details = gtk::ColumnView::builder().enable_rubberband(true).build();
        details.add_css_class("files");
        details.update_property(&[Property::Label(&tr("Files"))]);
        let folders = {
            let live = live.clone();
            gtk::CustomSorter::new(move |a, b| match (info(a), info(b)) {
                (Some(a), Some(b)) if live.get::<FileManager>().folders_first => item::is_folder(&b).cmp(&item::is_folder(&a)).into(),
                _ => gtk::Ordering::Equal,
            })
        };
        let sorter = gtk::MultiSorter::new();
        sorter.append(folders.clone());
        let sorted = gtk::SortListModel::new(Some(filtered.clone()), Some(sorter.clone()));
        let selection = gtk::MultiSelection::new(Some(sorted.clone()));
        details.set_model(Some(&selection));
        let icons = gtk::GridView::builder().model(&selection).enable_rubberband(true).max_columns(40).min_columns(1).build();
        icons.add_css_class("icons");
        icons.update_property(&[Property::Label(&tr("Files"))]);
        let scroll = gtk::ScrolledWindow::builder().vexpand(true).hexpand(true).build();
        let empty = gtk::Label::builder().halign(gtk::Align::Center).valign(gtk::Align::Center).can_target(false).build();
        empty.add_css_class("muted");
        let over = gtk::Overlay::builder().child(&scroll).hexpand(true).build();
        over.add_overlay(&empty);
        let widget = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let trail = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        widget.append(&trail);
        widget.append(&over);
        let me = Rc::new(Self {
            columns: Cell::new(4),
            widget,
            live: live.clone(),
            folder: RefCell::new(gio::File::for_path(glib::home_dir())),
            list,
            found: gio::ListStore::new::<gio::FileInfo>(),
            filtered,
            filter,
            selection,
            sorted,
            details,
            icons,
            scroll,
            empty,
            host: RefCell::new(None),
            typed: RefCell::default(),
            searching: Cell::new(0),
            view: Cell::new(set.view),
            wanted: RefCell::default(),
            trail,
        });
        me.columns();
        // Without this a screen reader would only read the cells one by one.
        let rows = gtk::SignalListItemFactory::new();
        let l = live.clone();
        rows.connect_bind(move |_, o| {
            if let Some(r) = o.downcast_ref::<gtk::ColumnViewRow>()
                && let Some(i) = r.item().as_ref().and_then(info)
            {
                r.set_accessible_label(&item::name(&i, l.get::<FileManager>().extensions));
                r.set_accessible_description(&format!("{}, {}, {}", item::kind(&i), item::size_of(&i), item::date(&i)));
            }
        });
        me.details.set_row_factory(Some(&rows));
        if let Some(s) = me.details.sorter() {
            sorter.append(s);
        }
        me.icons.set_factory(Some(&me.factory(None)));
        me.wire(&folders);
        me.show_as(set.view);
        me
    }

    fn host(&self) -> Option<Rc<dyn Host>> {
        self.host.borrow().as_ref().and_then(std::rc::Weak::upgrade)
    }

    pub fn folder(&self) -> gio::File {
        self.folder.borrow().clone()
    }

    fn columns(self: &Rc<Self>) {
        let set: FileManager = self.live.get();
        for (by, title, width) in [
            (SortBy::Name, tr("Name"), 0),
            (SortBy::Date, tr("Changed"), 150),
            (SortBy::Type, tr("Type"), 170),
            (SortBy::Size, tr("Size"), 100),
        ] {
            let c = gtk::ColumnViewColumn::new(Some(&title), Some(self.factory(Some(by))));
            c.set_resizable(true);
            c.set_expand(by == SortBy::Name);
            if width > 0 {
                c.set_fixed_width(width);
            }
            c.set_sorter(Some(&gtk::CustomSorter::new(move |a, b| match (info(a), info(b)) {
                // Files with the same date still have an order, so they don't jump around.
                (Some(a), Some(b)) => compare(by, &a, &b).then_with(|| names(&a.display_name(), &b.display_name())).into(),
                _ => gtk::Ordering::Equal,
            })));
            self.details.append_column(&c);
            if set.sort == by {
                let down = matches!(by, SortBy::Date | SortBy::Size);
                self.details.sort_by_column(Some(&c), if down { gtk::SortType::Descending } else { gtk::SortType::Ascending });
            }
        }
    }

    /// Makes rows for one column, or whole items for the icon view.
    fn factory(self: &Rc<Self>, column: Option<SortBy>) -> gtk::SignalListItemFactory {
        let f = gtk::SignalListItemFactory::new();
        let weak = Rc::downgrade(self);
        f.connect_setup(move |_, o| {
            let (Some(item), Some(me)) = (o.downcast_ref::<gtk::ListItem>(), weak.upgrade()) else { return };
            let child: gtk::Widget = match column {
                Some(SortBy::Name) => {
                    let b = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                    b.append(&gtk::Image::new());
                    // The name is what people look for, so it never gets squeezed away.
                    b.append(
                        &gtk::Label::builder().ellipsize(pango::EllipsizeMode::Middle).xalign(0.0).hexpand(true).width_chars(18).build(),
                    );
                    b.upcast()
                }
                None => {
                    let b = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).valign(gtk::Align::Start).build();
                    // Icons are square, but what they show is wide. The room is as wide as that.
                    let room = gtk::Overlay::builder().halign(gtk::Align::Center).margin_bottom(5).build();
                    room.set_child(Some(&gtk::Box::new(gtk::Orientation::Horizontal, 0)));
                    room.add_overlay(&gtk::Image::builder().halign(gtk::Align::Center).valign(gtk::Align::Center).build());
                    b.append(&room);
                    let name = gtk::Label::builder().ellipsize(pango::EllipsizeMode::Middle).width_chars(12).max_width_chars(12).build();
                    name.add_css_class("tile-name");
                    b.append(&name);
                    let below = gtk::Label::builder().ellipsize(pango::EllipsizeMode::End).build();
                    below.add_css_class("muted");
                    below.add_css_class("tile-below");
                    b.append(&below);
                    b.upcast()
                }
                Some(by) => {
                    let l = gtk::Label::builder()
                        .xalign(if by == SortBy::Size { 1.0 } else { 0.0 })
                        .ellipsize(pango::EllipsizeMode::End)
                        .build();
                    l.add_css_class("muted");
                    l.upcast()
                }
            };
            me.row_actions(item, &child);
            item.set_child(Some(&child));
        });
        let live = self.live.clone();
        f.connect_bind(move |_, o| {
            let Some(item) = o.downcast_ref::<gtk::ListItem>() else { return };
            let (Some(i), Some(child)) = (item.item().as_ref().and_then(info), item.child()) else { return };
            let set: FileManager = live.get();
            match column {
                Some(SortBy::Name) | None => {
                    let name = item::name(&i, set.extensions);
                    let first = child.first_child();
                    let (image, label) = match (&first, column) {
                        (Some(room), None) => {
                            if let (Some(space), Some(below)) = (room.first_child(), child.last_child().and_downcast::<gtk::Label>()) {
                                space.set_size_request(set.icon_size as i32, set.icon_size as i32 * 3 / 4);
                                item::show_below(&below, &i);
                            }
                            (room.last_child(), room.next_sibling())
                        }
                        _ => (first.clone(), child.last_child()),
                    };
                    if let Some(image) = image.and_downcast::<gtk::Image>() {
                        item::show_icon(&image, &i, if column.is_some() { 20 } else { set.icon_size as i32 });
                        image.set_opacity(if i.is_hidden() || crate::clip::is_cut(&item::file(&i)) { 0.5 } else { 1.0 });
                    }
                    if let Some(l) = label.and_downcast::<gtk::Label>() {
                        l.set_label(&name);
                    }
                    child.set_tooltip_text(Some(&i.display_name()));
                    item.set_accessible_label(&name);
                    item.set_accessible_description(&format!("{}, {}, {}", item::kind(&i), item::size_of(&i), item::date(&i)));
                }
                Some(by) => {
                    if let Some(l) = child.downcast_ref::<gtk::Label>() {
                        l.set_label(&match by {
                            SortBy::Date => item::date(&i),
                            SortBy::Type => item::kind(&i),
                            _ => item::size_of(&i),
                        });
                    }
                }
            }
        });
        f
    }

    /// Right click, dragging, and dropping onto a folder.
    fn row_actions(self: &Rc<Self>, item: &gtk::ListItem, child: &gtk::Widget) {
        let choose = {
            let (weak, item) = (Rc::downgrade(self), item.downgrade());
            Rc::new(move || {
                let (Some(me), Some(item)) = (weak.upgrade(), item.upgrade()) else { return };
                // Acting on one of several chosen files acts on all of them.
                if !item.is_selected() {
                    me.selection.select_item(item.position(), true);
                }
            })
        };
        let click = gtk::GestureClick::builder().button(3).build();
        let (weak, c) = (Rc::downgrade(self), choose.clone());
        click.connect_pressed(move |g, _, x, y| {
            g.set_state(gtk::EventSequenceState::Claimed);
            c();
            if let (Some(me), Some(w)) = (weak.upgrade(), g.widget())
                && let Some(h) = me.host()
            {
                h.menu(&w, x, y);
            }
        });
        child.add_controller(click);

        let drag = gtk::DragSource::builder().actions(gdk::DragAction::COPY | gdk::DragAction::MOVE).build();
        let (weak, c) = (Rc::downgrade(self), choose);
        drag.connect_prepare(move |_, _, _| {
            c();
            let files: Vec<gio::File> = weak.upgrade()?.chosen().iter().map(item::file).collect();
            Some(gdk::ContentProvider::for_value(&gdk::FileList::from_array(&files).to_value()))
        });
        child.add_controller(drag);

        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY | gdk::DragAction::MOVE);
        let it = item.downgrade();
        let folder = move || it.upgrade()?.item().as_ref().and_then(info).filter(item::is_folder).map(|i| item::file(&i));
        let f = folder.clone();
        // Files that aren't folders let the drop through to the folder they are in.
        drop.connect_accept(move |_, _| f().is_some());
        let weak = Rc::downgrade(self);
        drop.connect_drop(move |t, v, _, _| match (weak.upgrade().and_then(|m| m.host()), folder(), v.get::<gdk::FileList>()) {
            (Some(h), Some(to), Ok(files)) => {
                h.dropped(files.files(), to, copying(t));
                true
            }
            _ => false,
        });
        child.add_controller(drop);
    }

    fn wire(self: &Rc<Self>, folders: &gtk::CustomSorter) {
        let open = |me: &Rc<Self>, n: u32| {
            if let (Some(h), Some(i)) = (me.host(), me.selection.item(n).as_ref().and_then(info)) {
                h.open(&i);
            }
        };
        let weak = Rc::downgrade(self);
        self.details.connect_activate(move |_, n| {
            if let Some(m) = weak.upgrade() {
                open(&m, n);
            }
        });
        let weak = Rc::downgrade(self);
        self.icons.connect_activate(move |_, n| {
            if let Some(m) = weak.upgrade() {
                open(&m, n);
            }
        });
        let weak = Rc::downgrade(self);
        self.selection.connect_selection_changed(move |_, _, _| {
            if let Some(h) = weak.upgrade().and_then(|m| m.host()) {
                h.chosen();
            }
        });
        let weak = Rc::downgrade(self);
        self.sorted.connect_items_changed(move |_, _, _, _| {
            let Some(m) = weak.upgrade() else { return };
            m.look_for_wanted();
            m.say_empty();
            if let Some(h) = m.host() {
                h.chosen();
            }
        });
        let weak = Rc::downgrade(self);
        self.list.on_loaded(move |_| {
            if let Some(m) = weak.upgrade() {
                m.say_empty();
                m.give_focus_back();
            }
        });
        // An empty place: the menu of the folder, and dropping into it.
        let click = gtk::GestureClick::builder().button(3).build();
        let weak = Rc::downgrade(self);
        click.connect_pressed(move |g, _, x, y| {
            if let (Some(m), Some(w)) = (weak.upgrade(), g.widget())
                && let Some(h) = m.host()
            {
                m.selection.unselect_all();
                h.menu(&w, x, y);
            }
        });
        self.scroll.add_controller(click);
        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY | gdk::DragAction::MOVE);
        let weak = Rc::downgrade(self);
        drop.connect_drop(move |t, v, _, _| match (weak.upgrade(), v.get::<gdk::FileList>()) {
            (Some(m), Ok(files)) => {
                if let Some(h) = m.host() {
                    h.dropped(files.files(), m.folder(), copying(t));
                }
                true
            }
            _ => false,
        });
        self.scroll.add_controller(drop);
        // Typing a name jumps to it.
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, held| {
            let plain = !held.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK | gdk::ModifierType::SUPER_MASK);
            match (weak.upgrade(), key.to_unicode()) {
                (Some(m), Some(c)) if plain && !c.is_control() && m.jump(c) => glib::Propagation::Stop,
                _ => glib::Propagation::Proceed,
            }
        });
        self.scroll.add_controller(keys);
        let weak = Rc::downgrade(self);
        self.filter.set_filter_func({
            let live = self.live.clone();
            move |o| {
                info(o).is_some_and(|i| live.get::<FileManager>().hidden || weak.upgrade().is_none() || !(i.is_hidden() || i.is_backup()))
            }
        });
        let (weak, folders) = (Rc::downgrade(self), folders.clone());
        self.live.follow(&self.widget, move |c| {
            if let Some(m) = weak.upgrade().filter(|_| c.contains(&"file-manager")) {
                m.filter.changed(gtk::FilterChange::Different);
                folders.changed(gtk::SorterChange::Different);
                m.redraw();
                m.show_as(m.live.get::<FileManager>().view);
            }
        });
    }

    /// Makes all rows again, after something about their look changed.
    pub fn redraw(self: &Rc<Self>) {
        self.icons.set_factory(Some(&self.factory(None)));
        if let Some(c) = self.details.columns().item(0).and_downcast::<gtk::ColumnViewColumn>() {
            c.set_factory(Some(&self.factory(Some(SortBy::Name))));
        }
    }

    pub fn show_as(self: &Rc<Self>, view: FilesView) {
        self.view.set(view);
        let one = self.live.get::<FileManager>().open_with == Clicks::One;
        self.details.set_single_click_activate(one);
        self.icons.set_single_click_activate(one);
        let w: gtk::Widget = if view == FilesView::Icons { self.icons.clone().upcast() } else { self.details.clone().upcast() };
        if self.scroll.child().as_ref() != Some(&w) {
            self.scroll.set_child(Some(&w));
        }
        // In columns, only the name has room.
        for (n, c) in (0..).map_while(|n| Some((n, self.details.columns().item(n)?))) {
            if let Some(c) = c.downcast_ref::<gtk::ColumnViewColumn>() {
                c.set_visible(n == 0 || view != FilesView::Columns && n < self.columns.get());
            }
        }
        self.fill_trail();
    }

    /// How many columns the details show. The name stays, whatever happens.
    pub fn show_columns(self: &Rc<Self>, n: u32) {
        if self.columns.replace(n) != n {
            self.show_as(self.view.get());
        }
    }

    /// The column view shows the folders above, each with its own list.
    fn fill_trail(self: &Rc<Self>) {
        // The folders above need room beside the names.
        self.trail.set_visible(self.columns.get() >= 4);
        while let Some(c) = self.trail.first_child() {
            self.trail.remove(&c);
        }
        if self.view.get() != FilesView::Columns {
            return;
        }
        let mut above = Vec::new();
        let mut at = self.folder();
        let most = if self.live.get::<FileManager>().preview { 1 } else { 2 };
        // Two are enough to see where you are. More would leave no room for the files.
        while let (Some(p), true) = (at.parent(), above.len() < most) {
            above.push((p.clone(), at.clone()));
            at = p;
        }
        for (folder, inside) in above.into_iter().rev() {
            let list = Folder::new();
            let live = self.live.clone();
            let f = gtk::CustomFilter::new(move |o| info(o).is_some_and(|i| live.get::<FileManager>().hidden || !i.is_hidden()));
            let sorter = gtk::CustomSorter::new(|a, b| match (info(a), info(b)) {
                (Some(a), Some(b)) => {
                    item::is_folder(&b).cmp(&item::is_folder(&a)).then_with(|| names(&a.display_name(), &b.display_name())).into()
                }
                _ => gtk::Ordering::Equal,
            });
            let sorted = gtk::SortListModel::new(Some(gtk::FilterListModel::new(Some(list.store.clone()), Some(f))), Some(sorter));
            let chosen = gtk::SingleSelection::builder().model(&sorted).autoselect(false).can_unselect(true).build();
            let factory = gtk::SignalListItemFactory::new();
            factory.connect_setup(|_, o| {
                if let Some(i) = o.downcast_ref::<gtk::ListItem>() {
                    let b = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                    b.append(&gtk::Image::new());
                    b.append(&gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::End).build());
                    i.set_child(Some(&b));
                }
            });
            let live = self.live.clone();
            factory.connect_bind(move |_, o| {
                let Some(li) = o.downcast_ref::<gtk::ListItem>() else { return };
                let (Some(i), Some(b)) = (li.item().as_ref().and_then(info), li.child()) else { return };
                let name = item::name(&i, live.get::<FileManager>().extensions);
                if let (Some(image), Some(l)) = (b.first_child().and_downcast::<gtk::Image>(), b.last_child().and_downcast::<gtk::Label>())
                {
                    item::show_icon(&image, &i, 18);
                    l.set_label(&name);
                }
                li.set_accessible_label(&name);
            });
            let view = gtk::ListView::builder().model(&chosen).factory(&factory).single_click_activate(true).build();
            view.add_css_class("files");
            view.update_property(&[Property::Label(&crate::ops::name_of(&folder))]);
            let weak = Rc::downgrade(self);
            view.connect_activate(move |v, n| {
                if let (Some(h), Some(i)) =
                    (weak.upgrade().and_then(|m| m.host()), v.model().and_then(|m| m.item(n)).as_ref().and_then(info))
                {
                    h.open(&i);
                }
            });
            // Shows which folder leads to the next column.
            let c = chosen.clone();
            list.on_loaded(move |_| {
                let at = (0..c.n_items()).find(|n| c.item(*n).as_ref().and_then(info).is_some_and(|i| item::file(&i).equal(&inside)));
                c.set_selected(at.unwrap_or(gtk::INVALID_LIST_POSITION));
            });
            list.open(&folder);
            // As long as the column is there, it follows its folder.
            let keep = RefCell::new(Some(list));
            view.connect_destroy(move |_| drop(keep.take()));
            let scroll = gtk::ScrolledWindow::builder().child(&view).width_request(210).hscrollbar_policy(gtk::PolicyType::Never).build();
            self.trail.append(&scroll);
            self.trail.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        }
    }

    fn say_empty(&self) {
        let nothing = self.sorted.n_items() == 0;
        let busy = self.list.is_loading() && self.filtered.model().as_ref() == Some(self.list.store.upcast_ref());
        let text = match self.list.error() {
            Some(e) if self.filtered.model().as_ref() == Some(self.list.store.upcast_ref()) => e.message().to_string(),
            _ if busy || !nothing => String::new(),
            _ if self.is_search() => tr("Nothing found"),
            _ if self.folder().has_uri_scheme("trash") => tr("The trash is empty"),
            _ => tr("This folder is empty"),
        };
        self.empty.set_label(&text);
    }

    /// While a folder loads there is no row that could have the keyboard, and GTK
    /// would give it to the search box. So the empty area holds it until then.
    fn hold_focus(&self) {
        self.scroll.set_focusable(true);
        self.scroll.grab_focus();
    }

    fn give_focus_back(&self) {
        if self.list.is_loading() || !self.scroll.is_focusable() {
            return;
        }
        let (scroll, had) = (self.scroll.clone(), self.scroll.has_focus());
        let is_icons = self.view.get() == FilesView::Icons;
        let (details, icons) = (self.details.clone(), self.icons.clone());
        glib::idle_add_local_once(move || {
            let some = scroll.child().is_some() && details.model().is_some_and(|m| m.n_items() > 0);
            if had && some {
                if is_icons {
                    icons.scroll_to(0, gtk::ListScrollFlags::FOCUS, None);
                    icons.grab_focus();
                } else {
                    details.scroll_to(0, None, gtk::ListScrollFlags::FOCUS, None);
                    details.grab_focus();
                }
            }
            // An empty folder keeps it, so keys such as Ctrl+V still work.
            if some {
                scroll.set_focusable(false);
            }
        });
    }

    pub fn go(self: &Rc<Self>, to: &gio::File) {
        self.stop_search();
        self.folder.replace(to.clone());
        self.wanted.borrow_mut().clear();
        self.selection.unselect_all();
        self.hold_focus();
        self.list.open(to);
        self.scroll.vadjustment().set_value(0.0);
        self.fill_trail();
        self.say_empty();
    }

    pub fn reload(&self) {
        self.hold_focus();
        self.list.open(&self.folder());
    }

    pub fn chosen(&self) -> Vec<gio::FileInfo> {
        let s = self.selection.selection();
        (0..s.size() as u32).filter_map(|n| self.selection.item(s.nth(n)).as_ref().and_then(info)).collect()
    }

    pub fn count(&self) -> u32 {
        self.sorted.n_items()
    }

    /// Chooses these files now, or when they appear.
    pub fn choose(&self, files: Vec<gio::File>) {
        *self.wanted.borrow_mut() = files;
        self.look_for_wanted();
    }

    fn look_for_wanted(&self) {
        let wanted = self.wanted.borrow().clone();
        if wanted.is_empty() {
            return;
        }
        let at: Vec<u32> = (0..self.selection.n_items())
            .filter(|n| self.selection.item(*n).as_ref().and_then(info).is_some_and(|i| wanted.iter().any(|w| w.equal(&item::file(&i)))))
            .collect();
        if at.is_empty() {
            return;
        }
        if at.len() == wanted.len() {
            self.wanted.borrow_mut().clear();
        }
        for (i, n) in at.iter().enumerate() {
            self.selection.select_item(*n, i == 0);
        }
        self.show_item(at[0]);
    }

    fn show_item(&self, n: u32) {
        let (details, icons, is_icons) = (self.details.clone(), self.icons.clone(), self.view.get() == FilesView::Icons);
        // The rows only exist after the next layout.
        glib::idle_add_local_once(move || {
            if is_icons {
                icons.scroll_to(n, gtk::ListScrollFlags::FOCUS, None);
                icons.grab_focus();
            } else {
                details.scroll_to(n, None, gtk::ListScrollFlags::FOCUS, None);
                details.grab_focus();
            }
        });
    }

    pub fn grab_focus(&self) {
        if self.scroll.is_focusable() {
            self.scroll.grab_focus();
        } else if let Some(c) = self.scroll.child() {
            c.grab_focus();
        }
    }

    fn jump(&self, c: char) -> bool {
        let mut typed = self.typed.borrow_mut();
        if typed.1.is_none_or(|t| t.elapsed() > Duration::from_millis(1200)) {
            typed.0.clear();
        }
        // A space at the start is the preview.
        if typed.0.is_empty() && c == ' ' {
            return false;
        }
        typed.0.extend(c.to_lowercase());
        typed.1 = Some(Instant::now());
        let hit = (0..self.selection.n_items()).find(|n| {
            self.selection.item(*n).as_ref().and_then(info).is_some_and(|i| i.display_name().to_lowercase().starts_with(&typed.0))
        });
        if let Some(n) = hit {
            self.selection.select_item(n, true);
            self.show_item(n);
        }
        true
    }

    // -- search

    pub fn is_search(&self) -> bool {
        self.filtered.model().as_ref() == Some(self.found.upcast_ref())
    }

    pub fn stop_search(&self) {
        self.searching.set(self.searching.get() + 1);
        if self.is_search() {
            self.filtered.set_model(Some(&self.list.store));
        }
        self.found.remove_all();
    }

    /// Looks for a name in this folder and everything below it.
    pub fn search(self: &Rc<Self>, text: &str) {
        self.stop_search();
        let words: Vec<String> = text.to_lowercase().split_whitespace().map(Into::into).collect();
        if words.is_empty() {
            return;
        }
        self.filtered.set_model(Some(&self.found));
        self.say_empty();
        let round = self.searching.get();
        let hidden = self.live.get::<FileManager>().hidden;
        let mut folders = std::collections::VecDeque::from([self.folder()]);
        let me = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            // One folder at a time in a thread, so results appear while it goes on.
            while let Some(f) = folders.pop_front() {
                let words = words.clone();
                let looked = gio::spawn_blocking(move || {
                    let (mut hits, mut below) = (Vec::new(), Vec::new());
                    let Ok(all) = f.enumerate_children(
                        "standard::name,standard::display-name,standard::type,standard::is-hidden",
                        gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS,
                        gio::Cancellable::NONE,
                    ) else {
                        return (hits, below);
                    };
                    for i in all.filter_map(Result::ok).filter(|i| hidden || !i.is_hidden()) {
                        let child = f.child(i.name());
                        if item::is_folder(&i) {
                            below.push(child.clone());
                        }
                        let name = i.display_name().to_lowercase();
                        if words.iter().all(|w| name.contains(w)) {
                            hits.push(child);
                        }
                    }
                    (hits, below)
                });
                let Ok((hits, below)) = looked.await else { return };
                let Some(m) = me.upgrade().filter(|m| m.searching.get() == round) else { return };
                for child in hits {
                    let Ok(i) = child.query_info_future(item::LOOK, gio::FileQueryInfoFlags::NONE, glib::Priority::DEFAULT).await else {
                        continue;
                    };
                    if m.searching.get() != round {
                        return;
                    }
                    i.set_attribute_object("standard::file", &child);
                    m.found.append(&i);
                }
                folders.extend(below);
                // Nobody reads more than this, and it would use a lot of memory.
                if m.found.n_items() > 5000 {
                    return;
                }
            }
        });
    }
}

/// Ctrl means copy. Without it the window decides, because that depends on the disks.
fn copying(t: &gtk::DropTarget) -> bool {
    t.current_event_state().contains(gdk::ModifierType::CONTROL_MASK)
}

#[cfg(test)]
mod tests {
    use super::names;

    #[test]
    fn numbers_in_names_count_as_numbers() {
        let mut n = ["file 10", "File 9", "file 9b", "a", "file 09", "Zebra", "file", "10", "9", "file 100"];
        n.sort_by(|a, b| names(a, b));
        assert_eq!(n, ["9", "10", "a", "file", "File 9", "file 09", "file 9b", "file 10", "file 100", "Zebra"]);
        let long = format!("x{}", "9".repeat(60));
        assert!(names(&long, "x10").is_gt(), "numbers too large for a computer word");
    }
}
