// SPDX-License-Identifier: GPL-3.0-or-later
//! What the settings on a page are for: everything, one design, or one program (SPEC section 6.2).

use gtk::accessible::Property;
use std::time::{Duration, Instant};

use gtk::prelude::*;
use gtk::{gio, glib};
use iterum_components::Theme;
use iterum_config::Scope;
use iterum_ipc::{Client, Do, Reply, Request};
use iterum_ui::mini::DESIGNS;
use iterum_ui::{Live, controls, tr};

/// The names of designs, as people see them.
fn design(id: &str) -> String {
    DESIGNS.iter().find(|(i, _)| *i == id).map_or_else(|| id.to_string(), |(_, n)| (*n).to_string())
}

/// Everything that can be chosen, with its words. Programs that already have a look of their own come first.
fn all(live: &Live) -> Vec<(Scope, String)> {
    let mut list = vec![(Scope::Everything, tr("Everything"))];
    let base = live.get::<Theme>().base;
    list.push((Scope::Design(base.clone()), format!("{} {}", tr("Only the design"), design(&base))));
    let changed = live.with(iterum_config::Config::apps);
    let mut programs: Vec<(String, String)> = controls::programs()
        .into_iter()
        .filter_map(|a| Some((a.id()?.trim_end_matches(".desktop").to_string(), a.name().to_string())))
        .collect();
    // One that isn't installed any more can still be changed back.
    for c in &changed {
        if !programs.iter().any(|(id, _)| id == c) {
            programs.push((c.clone(), c.clone()));
        }
    }
    if let Scope::App(now) = live.scope()
        && !programs.iter().any(|(id, _)| *id == now)
    {
        programs.push((now.clone(), now));
    }
    programs.sort_by_key(|(id, name)| (!changed.contains(id), name.to_lowercase()));
    list.extend(programs.into_iter().map(|(id, name)| {
        let words = if changed.contains(&id) { format!("{name}  •") } else { name };
        (Scope::App(id), words)
    }));
    list
}

/// The list to choose from. Typing finds a program.
pub fn choice(live: &Live) -> gtk::DropDown {
    let list = all(live);
    let words: Vec<&str> = list.iter().map(|(_, w)| w.as_str()).collect();
    let d = gtk::DropDown::from_strings(&words);
    d.set_valign(gtk::Align::Center);
    d.set_enable_search(true);
    d.set_expression(Some(gtk::PropertyExpression::new(gtk::StringObject::static_type(), gtk::Expression::NONE, "string")));
    d.set_search_match_mode(gtk::StringFilterMatchMode::Substring);
    d.set_selected(list.iter().position(|(s, _)| *s == live.scope()).unwrap_or(0) as u32);
    controls::name_list(&d, &tr("Applies to"));
    d.update_property(&[Property::Description(&tr("Everything, one design, or only one program"))]);
    let live = live.clone();
    d.connect_selected_notify(move |d| {
        if let Some((s, _)) = list.get(d.selected() as usize)
            && *s != live.scope()
        {
            live.set_scope(s.clone());
        }
    });
    d
}

/// The open windows of a program, and the processes they belong to.
fn windows(app: &str) -> Vec<(u64, Option<i32>)> {
    let Ok(Reply::State(s)) = Client::connect().and_then(|mut c| c.ask(&Request::State)) else { return vec![] };
    s.windows.iter().filter(|w| w.app.eq_ignore_ascii_case(app)).map(|w| (w.id, w.pid)).collect()
}

/// Whether a process still runs. One that has ended and waits to be cleared away doesn't.
fn runs(pid: i32) -> bool {
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else { return false };
    // The name is in brackets and can have anything in it, also brackets.
    !stat.rsplit_once(") ").is_some_and(|(_, rest)| rest.starts_with(['Z', 'X']))
}

fn tell(d: Do) -> bool {
    Client::connect().and_then(|mut c| c.ask(&Request::Do(d))).is_ok()
}

fn wait_for(seconds: u64, done: impl Fn() -> bool) -> bool {
    let began = Instant::now();
    while !done() {
        if began.elapsed() > Duration::from_secs(seconds) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

/// Closes a program like the user would, so it can still ask about unsaved work. Tells which windows it had.
fn close(app: &str) -> Vec<(u64, Option<i32>)> {
    let open = windows(app);
    for (id, _) in &open {
        tell(Do { action: "close".into(), window: Some(*id), ..Do::default() });
    }
    open
}

/// Starts a program that has just lost its last window.
fn open_again(app: &str, old: &[(u64, Option<i32>)]) {
    // It still runs for a moment. Started now, the new one would ask the old one to open the window, and wait half a
    // minute for an answer that never comes. Some programs stay for good, and those have to be asked.
    let _ = wait_for(8, || !old.iter().any(|(_, pid)| pid.is_some_and(runs)));
    tell(Do { action: "open".into(), app: app.into(), ..Do::default() });
}

/// Programs of others read a look of their own only when they start. While one is open, this says so.
pub fn start_again(live: &Live) -> Option<gtk::ListBoxRow> {
    let Scope::App(app) = live.scope() else { return None };
    if app.starts_with("org.iterum.") || windows(&app).is_empty() {
        return None;
    }
    let b = gtk::Button::builder().label(tr("Start again")).valign(gtk::Align::Center).build();
    b.connect_clicked(move |b| {
        b.set_sensitive(false);
        let (b, app) = (b.clone(), app.clone());
        glib::spawn_future_local(async move {
            // Waits in a thread until it has no window any more.
            let closed = |app: String, seconds| async move {
                gio::spawn_blocking(move || wait_for(seconds, || windows(&app).is_empty())).await.unwrap_or(false)
            };
            let a = app.clone();
            let old = gio::spawn_blocking(move || close(&a)).await.unwrap_or_default();
            // A slow PC needs a while for this. Longer, and it probably asks whether to save something. Once that is
            // answered it starts again all the same.
            let mut gone = closed(app.clone(), 15).await;
            if !gone {
                b.set_label(&tr("Close its windows first"));
                gone = closed(app.clone(), 120).await;
            }
            if gone {
                let _ = gio::spawn_blocking(move || open_again(&app, &old)).await;
            }
            b.set_label(&tr("Start again"));
            b.set_sensitive(true);
        });
    });
    Some(controls::fact(&tr("This program is open"), &tr("It shows a changed look after it starts again"), &b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_whether_a_program_still_runs() {
        let mut c = std::process::Command::new("sleep").arg("60").spawn().unwrap();
        let pid = c.id() as i32;
        assert!(runs(pid));
        c.kill().unwrap();
        // It has ended, but nobody asked how. That is no longer running.
        for _ in 0..100 {
            if !runs(pid) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!runs(pid));
        c.wait().unwrap();
        assert!(!runs(pid));
    }
}
