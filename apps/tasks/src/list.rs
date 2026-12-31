// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of programs. Processes that belong to one window are shown as one.

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gio_unix::DesktopAppInfo;
use gtk::accessible::Property;
use gtk::{gio, glib, pango, prelude::*};
use iterum_components::TaskManager;
use iterum_ipc::{Client, Reply, Request};
use iterum_system::load::{self, Load, Process, family, size};
use iterum_ui::tr;

use crate::App;

/// One line of the list.
#[derive(Clone, Debug, Default, PartialEq)]
struct Row {
    /// The process to end, and the ones that end with it.
    pid: u32,
    name: String,
    detail: String,
    /// The program a window said it belongs to, to find its icon.
    app: String,
    windows: usize,
    cpu: f64,
    memory: u64,
    disk: u64,
    pids: Vec<u32>,
}

/// Puts processes together: one line for each program with a window, and one for each other program.
fn rows(load: &Load, windows: &[(u32, String, String)], me: u32, all: bool) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    let mut taken: HashSet<u32> = HashSet::new();
    let heads: HashSet<u32> = windows.iter().map(|w| w.0).collect();
    let mut at: HashMap<u32, usize> = HashMap::new();
    for (pid, app, title) in windows {
        if let Some(i) = at.get(pid) {
            out[*i].windows += 1;
            continue;
        }
        // A program started from the terminal has its own line if it has its own window.
        let mut mine: Vec<&Process> = Vec::new();
        let theirs: HashSet<u32> = heads.iter().filter(|h| *h != pid).flat_map(|h| family(&load.processes, *h)).map(|p| p.pid).collect();
        let up: HashSet<u32> = ancestors(&load.processes, *pid);
        for p in family(&load.processes, *pid) {
            let below = theirs.contains(&p.pid) && !heads.iter().any(|h| up.contains(h));
            if (p.pid == *pid || !below) && taken.insert(p.pid) {
                mine.push(p);
            }
        }
        if mine.is_empty() {
            continue;
        }
        at.insert(*pid, out.len());
        out.push(Row { pid: *pid, name: String::new(), detail: title.clone(), app: app.clone(), windows: 1, ..sum(&mine) });
    }
    for p in load.processes.iter().filter(|p| !taken.contains(&p.pid) && (all || p.user == me)) {
        out.push(Row { pid: p.pid, name: p.name.clone(), detail: p.command.clone(), ..sum(&[p]) });
    }
    out
}

fn ancestors(all: &[Process], pid: u32) -> HashSet<u32> {
    let parent: HashMap<u32, u32> = all.iter().map(|p| (p.pid, p.parent)).collect();
    let mut found = HashSet::new();
    let mut at = pid;
    while let Some(p) = parent.get(&at).filter(|p| **p > 1) {
        if !found.insert(*p) {
            break;
        }
        at = *p;
    }
    found
}

fn sum(p: &[&Process]) -> Row {
    Row {
        cpu: p.iter().map(|p| p.cpu).sum(),
        memory: p.iter().map(|p| p.memory).sum(),
        disk: p.iter().map(|p| p.disk).sum(),
        pids: p.iter().map(|p| p.pid).collect(),
        ..Row::default()
    }
}

fn windows() -> Vec<(u32, String, String)> {
    let reply = Client::connect().and_then(|mut c| c.ask(&Request::State));
    match reply {
        Ok(Reply::State(s)) => {
            s.windows.into_iter().filter_map(|w| Some((w.pid.and_then(|p| u32::try_from(p).ok())?, w.app, w.title))).collect()
        }
        // Without our desktop every process is simply listed.
        _ => vec![],
    }
}

fn info(app: &str) -> Option<DesktopAppInfo> {
    if app.is_empty() {
        return None;
    }
    [app.to_string(), app.to_lowercase()].iter().find_map(|n| DesktopAppInfo::new(&format!("{n}.desktop")))
}

#[derive(Clone, Copy, PartialEq)]
enum Column {
    Name,
    Cpu,
    Memory,
    Disk,
}

fn row_of(o: &glib::Object) -> Option<std::cell::Ref<'_, Row>> {
    o.downcast_ref::<glib::BoxedAnyObject>().map(glib::BoxedAnyObject::borrow::<Row>)
}

fn compare(c: Column, a: &Row, b: &Row) -> Ordering {
    match c {
        // Programs with windows first: that is what people look for.
        Column::Name => (b.windows > 0).cmp(&(a.windows > 0)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
        Column::Cpu => a.cpu.total_cmp(&b.cpu),
        Column::Memory => a.memory.cmp(&b.memory),
        Column::Disk => a.disk.cmp(&b.disk),
    }
}

fn text(c: Column, r: &Row) -> (String, f64) {
    match c {
        Column::Name => (r.name.clone(), 0.0),
        Column::Cpu => (format!("{:.1} %", r.cpu), r.cpu / 30.0),
        Column::Memory => (size(r.memory), r.memory as f64 / 2e9),
        Column::Disk => (format!("{}/s", size(r.disk)), r.disk as f64 / 5e7),
    }
}

pub fn page(app: &Rc<App>) -> gtk::Widget {
    let store = gio::ListStore::new::<glib::BoxedAnyObject>();
    let search = gtk::SearchEntry::builder().placeholder_text(tr("Find a program")).hexpand(true).build();
    search.update_property(&[Property::Label(&tr("Find a program"))]);
    let s = search.clone();
    let filter = gtk::CustomFilter::new(move |o| {
        let wanted = s.text().to_lowercase();
        row_of(o).is_some_and(|r| {
            wanted.is_empty()
                || r.name.to_lowercase().contains(&wanted)
                || r.detail.to_lowercase().contains(&wanted)
                || r.pid.to_string() == wanted
        })
    });
    let filtered = gtk::FilterListModel::new(Some(store.clone()), Some(filter.clone()));
    let view = gtk::ColumnView::builder().show_row_separators(false).show_column_separators(false).build();
    view.add_css_class("programs");
    view.update_property(&[Property::Label(&tr("Programs"))]);
    let sorted = gtk::SortListModel::new(Some(filtered), view.sorter());
    let selection = gtk::SingleSelection::builder().model(&sorted).autoselect(false).can_unselect(true).build();
    view.set_model(Some(&selection));
    for (c, title) in
        [(Column::Name, tr("Name")), (Column::Cpu, tr("Processor")), (Column::Memory, tr("Memory")), (Column::Disk, tr("Disk"))]
    {
        let column = gtk::ColumnViewColumn::new(Some(&title), Some(factory(c)));
        column.set_expand(c == Column::Name);
        column.set_resizable(true);
        if c != Column::Name {
            column.set_fixed_width(112);
        }
        column.set_sorter(Some(&gtk::CustomSorter::new(move |a, b| match (row_of(a), row_of(b)) {
            (Some(a), Some(b)) => compare(c, &a, &b).then(a.pid.cmp(&b.pid)).into(),
            _ => gtk::Ordering::Equal,
        })));
        view.append_column(&column);
        if c == Column::Name {
            view.sort_by_column(Some(&column), gtk::SortType::Ascending);
        }
    }

    // Refreshing keeps the chosen program, wherever it moves.
    let chosen: Rc<Cell<Option<u32>>> = Rc::default();
    let refreshing = Rc::new(Cell::new(false));
    let end = gtk::Button::builder().label(tr("End program")).action_name("win.end").build();
    let action = gio::SimpleAction::new("end", None);
    action.set_enabled(false);
    app.window.add_action(&action);
    let (c, r, a) = (chosen.clone(), refreshing.clone(), action.clone());
    selection.connect_selected_item_notify(move |s| {
        if !r.get() {
            c.set(s.selected_item().and_then(|o| row_of(&o).map(|r| r.pid)));
        }
        a.set_enabled(c.get().is_some());
    });
    let (weak, sel) = (Rc::downgrade(app), selection.clone());
    action.connect_activate(move |_, _| {
        let row = sel.selected_item().and_then(|o| row_of(&o).map(|r| r.clone()));
        if let (Some(app), Some(row)) = (weak.upgrade(), row) {
            finish(&app, row);
        }
    });
    let find = gio::SimpleAction::new("find", None);
    let s = search.clone();
    find.connect_activate(move |_, _| {
        s.grab_focus();
    });
    app.window.add_action(&find);

    let known: Known = Rc::default();
    KNOWN.with(|k| k.replace(Some(known.clone())));
    // Whoever owns this process is the one looking at the list.
    let me = std::fs::metadata("/proc/self").map(|m| std::os::unix::fs::MetadataExt::uid(&m)).unwrap_or(0);
    let live = app.live.clone();
    let shown = store.clone();
    app.on_load(move |l| {
        let mut new = rows(l, &windows(), me, live.get::<TaskManager>().all_processes);
        for r in new.iter_mut().filter(|r| !r.app.is_empty()) {
            let mut known = known.borrow_mut();
            let (name, _) = known.entry(r.app.clone()).or_insert_with(|| {
                let i = info(&r.app);
                (i.as_ref().map_or_else(|| r.app.clone(), |i| i.name().into()), i.and_then(|i| i.icon()))
            });
            r.name = if r.windows > 1 { format!("{name} ({})", r.windows) } else { name.clone() };
        }
        refreshing.set(true);
        update(&shown, new);
        // Values changed inside the rows, so the order has to be looked at again.
        if let Some(s) = sorted.sorter() {
            s.changed(gtk::SorterChange::Different);
        }
        let at = chosen
            .get()
            .and_then(|p| (0..selection.n_items()).find(|i| selection.item(*i).is_some_and(|o| row_of(&o).is_some_and(|r| r.pid == p))));
        selection.set_selected(at.unwrap_or(gtk::INVALID_LIST_POSITION));
        if at.is_none() {
            chosen.set(None);
        }
        refreshing.set(false);
        action.set_enabled(at.is_some());
    });
    search.connect_search_changed(move |_| filter.changed(gtk::FilterChange::Different));

    let all = gtk::ToggleButton::builder().label(tr("System programs too")).active(app.live.get::<TaskManager>().all_processes).build();
    let live = app.live.clone();
    all.connect_toggled(move |b| {
        let _ = live.set("task-manager", "all-processes", Some(iterum_ui::Value::Bool(b.is_active())));
    });
    let buttons = iterum_ui::fold::beside(&all, &end, 8, 150);
    let top = iterum_ui::fold::beside(&search, &buttons, 12, 200);
    for (m, n) in [
        (gtk::prelude::WidgetExt::set_margin_top as fn(&gtk::Box, i32), 6),
        (gtk::prelude::WidgetExt::set_margin_bottom, 8),
        (gtk::prelude::WidgetExt::set_margin_start, 14),
        (gtk::prelude::WidgetExt::set_margin_end, 14),
    ] {
        m(&top, n);
    }
    let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    page.append(&top);
    page.append(&gtk::ScrolledWindow::builder().child(&view).vexpand(true).build());
    page.upcast()
}

/// With less room, first the disk and then the memory column make way.
pub fn columns(page: &gtk::Widget, n: u32) {
    let view = page.last_child().and_downcast::<gtk::ScrolledWindow>().and_then(|s| s.child()).and_downcast::<gtk::ColumnView>();
    let Some(all) = view.map(|v| v.columns()) else { return };
    for i in 0..all.n_items() {
        if let Some(c) = all.item(i).and_downcast::<gtk::ColumnViewColumn>() {
            c.set_visible(i < n);
        }
    }
}

type Known = Rc<RefCell<HashMap<String, (String, Option<gio::Icon>)>>>;
thread_local! {
    static KNOWN: RefCell<Option<Known>> = const { RefCell::new(None) };
}

/// Changes only the lines that changed, so scrolling and screen readers aren't disturbed.
fn update(store: &gio::ListStore, new: Vec<Row>) {
    let mut left: HashMap<u32, Row> = new.into_iter().map(|r| (r.pid, r)).collect();
    let mut i = 0;
    while let Some(o) = store.item(i) {
        let pid = row_of(&o).map(|r| r.pid);
        match pid.and_then(|p| left.remove(&p)) {
            Some(r) => {
                let same = row_of(&o).is_some_and(|old| *old == r);
                if !same {
                    store.splice(i, 1, &[glib::BoxedAnyObject::new(r)]);
                }
                i += 1;
            }
            None => store.remove(i),
        }
    }
    let mut more: Vec<Row> = left.into_values().collect();
    more.sort_by_key(|r| r.pid);
    store.extend_from_slice(&more.into_iter().map(glib::BoxedAnyObject::new).collect::<Vec<_>>());
}

fn factory(c: Column) -> gtk::SignalListItemFactory {
    let f = gtk::SignalListItemFactory::new();
    f.connect_setup(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        if c == Column::Name {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            line.append(&gtk::Image::builder().pixel_size(20).build());
            line.append(&gtk::Label::builder().xalign(0.0).ellipsize(pango::EllipsizeMode::End).build());
            item.set_child(Some(&line));
        } else {
            let l = gtk::Label::builder().xalign(1.0).build();
            l.add_css_class("numbers");
            item.set_child(Some(&l));
        }
    });
    f.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let (Some(o), Some(child)) = (item.item(), item.child()) else { return };
        let Some(r) = row_of(&o) else { return };
        let (words, heat) = text(c, &r);
        if c == Column::Name {
            let image = child.first_child().and_downcast::<gtk::Image>();
            let label = child.last_child().and_downcast::<gtk::Label>();
            let icon = KNOWN.with(|k| k.borrow().as_ref().and_then(|k| k.borrow().get(&r.app).and_then(|(_, i)| i.clone())));
            if let Some(i) = image {
                match icon {
                    Some(icon) => i.set_from_gicon(&icon),
                    None => i.set_icon_name(Some("application-x-executable-symbolic")),
                }
            }
            if let Some(l) = label {
                l.set_label(&words);
                l.set_tooltip_text(Some(&format!("{} · {}", r.pid, r.detail)));
            }
        } else if let Some(l) = child.downcast_ref::<gtk::Label>() {
            l.set_label(&words);
            // Shows at a glance who uses the most.
            for (class, on) in [("warm", (0.33..1.0).contains(&heat)), ("hot", heat >= 1.0)] {
                if on { l.add_css_class(class) } else { l.remove_css_class(class) }
            }
        }
    });
    f
}

/// Asks the program to end. If it doesn't, offers to end it by force.
fn finish(app: &Rc<App>, row: Row) {
    let app = app.clone();
    glib::spawn_future_local(async move {
        if app.live.get::<TaskManager>().confirm_end {
            let ask = gtk::AlertDialog::builder()
                .modal(true)
                .message(format!("{} {}?", tr("End"), row.name))
                .detail(tr("What isn't saved in it is lost."))
                .buttons([tr("Cancel"), tr("End")])
                .cancel_button(0)
                .default_button(1)
                .build();
            if ask.choose_future(Some(&app.window)).await != Ok(1) {
                return;
            }
        }
        if let Err(e) = load::end(row.pid, false) {
            return app.tell(&tr("This program can't be ended"), &e);
        }
        glib::timeout_future_seconds(4).await;
        let alive = std::fs::read_to_string(format!("/proc/{}/stat", row.pid)).is_ok_and(|s| !s.contains(") Z "));
        if !alive {
            return;
        }
        let ask = gtk::AlertDialog::builder()
            .modal(true)
            .message(format!("{} {}", row.name, tr("doesn't react")))
            .detail(tr("It can be ended by force. It gets no chance to save anything."))
            .buttons([tr("Wait"), tr("End by force")])
            .cancel_button(0)
            .default_button(1)
            .build();
        if ask.choose_future(Some(&app.window)).await == Ok(1) {
            for p in &row.pids {
                let _ = load::end(*p, true);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, parent: u32, name: &str, cpu: f64) -> Process {
        Process { pid, parent, name: name.into(), cpu, memory: 100, user: 1000, ..Process::default() }
    }

    #[test]
    fn a_program_is_one_line_with_everything_it_started() {
        let load = Load {
            processes: vec![
                p(1, 0, "systemd", 0.0),
                p(10, 1, "browser", 1.0),
                p(11, 10, "page", 5.0),
                p(20, 1, "terminal", 1.0),
                p(21, 20, "bash", 0.0),
                p(22, 21, "editor", 2.0),
                p(30, 1, "sync", 0.5),
                Process { user: 0, ..p(40, 1, "root-thing", 0.0) },
            ],
            ..Load::default()
        };
        let windows = [
            (10, "browser".to_string(), "A".to_string()),
            (10, "browser".into(), "B".into()),
            (20, "terminal".into(), "T".into()),
            (22, "editor".into(), "E".into()),
        ];
        let r = rows(&load, &windows, 1000, false);
        let line = |app: &str| r.iter().find(|r| r.app == app).unwrap();
        assert_eq!((line("browser").windows, line("browser").cpu, line("browser").pids.clone()), (2, 6.0, vec![10, 11]));
        assert_eq!(line("terminal").pids, [20, 21], "the editor has a window of its own");
        assert_eq!(line("editor").pids, [22]);
        assert!(r.iter().any(|r| r.name == "sync") && !r.iter().any(|r| r.name == "root-thing"));
        let mut all: Vec<u32> = r.iter().flat_map(|r| r.pids.clone()).collect();
        all.sort_unstable();
        assert_eq!(all, [1, 10, 11, 20, 21, 22, 30], "every process of this user once: {r:?}");
        assert!(rows(&load, &windows, 1000, true).iter().any(|r| r.name == "root-thing"));
    }
}
