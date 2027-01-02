// SPDX-License-Identifier: GPL-3.0-or-later
//! Starts fcitx while the user types a language that needs it, with our languages and our look. Who has set it up
//! themselves keeps their own files.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::process::{Child, Stdio};

use gtk::glib;
use iterum_components::{Keyboard, Script, Typing};
use iterum_ui::{theme, tr};

use crate::dress::write_mine;
use crate::shell;

thread_local! {
    static RUNS: RefCell<Option<Child>> = const { RefCell::new(None) };
    static AS: RefCell<String> = const { RefCell::new(String::new()) };
    static ASKED: Cell<bool> = const { Cell::new(false) };
}

fn has(s: Script) -> bool {
    Path::new("/usr/share/fcitx5/inputmethod").join(format!("{}.conf", s.engine().0)).exists()
}

pub fn start() {
    look();
    std::mem::forget(shell().live.on_change(|_| look()));
}

fn end() {
    if let Some(mut c) = RUNS.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
}

fn look() {
    let set: Typing = shell().live.get();
    if set.languages.is_empty() {
        AS.take();
        return end();
    }
    let missing: Vec<Script> = set.languages.iter().copied().filter(|l| !has(*l)).collect();
    if !missing.is_empty() && !ASKED.replace(true) {
        install(&missing);
    }
    let keyboard: Keyboard = shell().live.get();
    let (profile, style) = (set.profile(&keyboard.layout), style(&theme::look(&shell().live)));
    if AS.with_borrow(|a| *a == format!("{profile}{style}")) {
        return;
    }
    let config = glib::user_config_dir().join("fcitx5");
    let done = || -> std::io::Result<()> {
        write_mine(&config.join("profile"), &profile)?;
        write_mine(
            &config.join("conf/classicui.conf"),
            "Theme=iterum\nDarkTheme=iterum\nVertical Candidate List=True\nPerScreenDPI=True\n",
        )?;
        let to = glib::user_data_dir().join("fcitx5/themes/iterum/theme.conf");
        write_mine(&to, &style).map(drop)
    };
    if let Err(e) = done() {
        eprintln!("fcitx: {e}");
    }
    AS.replace(format!("{profile}{style}"));
    if set.languages.iter().all(|l| !has(*l)) {
        return;
    }
    // It reads its list only at the start, and writes its own over it at the end when it isn't ended hard.
    end();
    let mut c = iterum_ui::alone::command("fcitx5");
    c.arg("--replace").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    match c.spawn() {
        Ok(c) => drop(RUNS.replace(Some(c))),
        Err(e) => eprintln!("fcitx5: {e}"),
    }
}

/// Asks once in a session, and starts again when it is there.
fn install(missing: &[Script]) {
    let mut packages: Vec<&'static str> = vec!["fcitx5", "fcitx5-gtk", "fcitx5-qt"];
    packages.extend(missing.iter().map(|m| m.engine().1));
    packages.dedup();
    let buttons = [("go", tr("Install"))];
    let text = tr("The parts for the languages you chose aren't on this PC yet.");
    shell().notes.say("input-keyboard", &tr("Typing needs something more"), &text, &buttons, move |b| {
        if b != "go" {
            return;
        }
        let packages = packages.clone();
        glib::spawn_future_local(async move {
            let done = gtk::gio::spawn_blocking(move || {
                iterum_ui::alone::command("pkexec").args(["/usr/bin/iter", "--yes", "install"]).args(packages).stdin(Stdio::null()).output()
            });
            match done.await {
                Ok(Ok(o)) if o.status.success() => {
                    AS.take();
                    look();
                    shell().notes.say(
                        "input-keyboard",
                        &tr("You can type now"),
                        &tr("Ctrl+Space goes from one language to the next."),
                        &[],
                        |_| {},
                    );
                }
                Ok(Ok(o)) if o.status.code() == Some(126) => ASKED.set(false),
                Ok(Ok(o)) => {
                    let why = String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("").to_string();
                    shell().notes.say("input-keyboard", &tr("It couldn't be installed"), &why, &[], |_| {});
                }
                _ => {}
            }
        });
    });
}

/// The window with the suggestions, in the colours of the design.
fn style(look: &theme::Look) -> String {
    let all = theme::colors(look);
    let get = |n: &str| all.iter().find(|(k, _)| *k == n).map_or("#808080", |(_, v)| v.as_str()).to_string();
    let (text, back, line, accent, on) = (get("text"), get("raised"), get("line"), get("accent"), get("on_accent"));
    let around = |name: &str, n: i32| format!("[{name}]\nLeft={n}\nRight={n}\nTop={n}\nBottom={n}\n\n");
    format!(
        "[Metadata]\nName=IterumOS\nVersion=1\nAuthor=IterumOS\nDescription=The design of the desktop\n\n\
         [InputPanel]\nFont={} {}\nNormalColor={text}\nHighlightCandidateColor={on}\nHighlightColor={text}\nHighlightBackgroundColor={back}\nSpacing=6\n\n\
         [InputPanel/Background]\nColor={back}\nBorderColor={line}\nBorderWidth=1\n\n{}\
         [InputPanel/Highlight]\nColor={accent}\n\n{}{}{}\
         [Menu]\nFont={} {}\nNormalColor={text}\nHighlightCandidateColor={on}\n\n\
         [Menu/Background]\nColor={back}\nBorderColor={line}\nBorderWidth=1\n\n[Menu/Highlight]\nColor={accent}\n\n[Menu/Separator]\nColor={line}\n\n{}",
        look.theme.font,
        look.theme.font_size,
        around("InputPanel/Background/Margin", 2),
        around("InputPanel/Highlight/Margin", 5),
        around("InputPanel/ContentMargin", 4),
        around("InputPanel/TextMargin", 6),
        look.theme.font,
        look.theme.font_size,
        around("Menu/TextMargin", 6),
    )
}
