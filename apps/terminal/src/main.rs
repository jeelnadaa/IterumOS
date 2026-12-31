// SPDX-License-Identifier: GPL-3.0-or-later
//! The terminal. VTE does the terminal itself; this adds tabs, settings and menus.
//!
//!     iterum-terminal [--directory FOLDER] [--title TITLE] [-- COMMAND...]
//!
//! All windows share one process, so another window opens at once.

mod tab;
mod window;

use std::path::PathBuf;
use std::rc::Rc;

use gtk::{gio, glib, prelude::*};
use iterum_ui::Live;

pub const APP: &str = "org.iterum.Terminal";
const HELP: &str = "\
iterum-terminal: a window for typing commands

  iterum-terminal [OPTIONS] [-- COMMAND...]

  --directory FOLDER   start in this folder
  --title TITLE        a fixed title for the window
  --tab                a tab in the current window, not a new window
  -- COMMAND...        run this instead of the usual shell
";

/// What to open.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Order {
    pub folder: Option<PathBuf>,
    pub title: Option<String>,
    pub command: Vec<String>,
    pub tab: bool,
}

fn read(args: &[String], here: Option<PathBuf>) -> Result<Order, String> {
    let mut order = Order { folder: here.clone(), ..Order::default() };
    let mut rest = args.iter();
    while let Some(a) = rest.next() {
        let mut value = |name: &str| rest.next().cloned().ok_or(format!("{name} needs a value"));
        match a.as_str() {
            "--directory" | "--working-directory" | "-d" => {
                let f = PathBuf::from(value(a)?);
                order.folder = Some(if f.is_relative() { here.clone().unwrap_or_default().join(f) } else { f });
            }
            "--title" | "-T" => order.title = Some(value(a)?),
            "--tab" => order.tab = true,
            // Many programs start a terminal with -e, as xterm does.
            "--" | "-e" | "-x" => {
                order.command = rest.by_ref().cloned().collect();
                // `-e "a command with words"` is one line for the shell.
                if a == "-e" && order.command.len() == 1 && order.command[0].contains(' ') {
                    order.command = vec!["sh".into(), "-c".into(), order.command[0].clone()];
                }
            }
            "--help" | "-h" => return Err(HELP.into()),
            other => return Err(format!("Unknown option: {other}\n\n{HELP}")),
        }
    }
    Ok(order)
}

fn main() -> glib::ExitCode {
    // Checked here, because later it may be another process that reads this.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(text) = read(&args, None) {
        if text == HELP {
            print!("{text}");
            return glib::ExitCode::SUCCESS;
        }
        eprint!("{text}");
        return 2.into();
    }
    let app = gtk::Application::builder().application_id(APP).flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE).build();
    let live: Rc<std::cell::OnceCell<Live>> = Rc::default();
    let l = live.clone();
    app.connect_startup(move |app| {
        let started = iterum_ui::start(APP);
        iterum_ui::theme::install(&started);
        window::prepare(app);
        let _ = l.set(started);
    });
    app.connect_command_line(move |app, line| {
        let args: Vec<String> = line.arguments().iter().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
        if let (Ok(order), Some(live)) = (read(&args, line.cwd()), live.get()) {
            window::open(app, live, &order);
        }
        glib::ExitCode::SUCCESS
    });
    app.run()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(args: &[&str]) -> Result<Order, String> {
        read(&args.iter().map(ToString::to_string).collect::<Vec<_>>(), Some("/home/ada".into()))
    }

    #[test]
    fn command_lines() {
        assert_eq!(order(&[]).unwrap(), Order { folder: Some("/home/ada".into()), ..Order::default() });
        let o = order(&["--directory", "Music", "--title", "T", "--", "ls", "--title"]).unwrap();
        assert_eq!(
            (o.folder, o.title.as_deref(), o.command),
            (Some("/home/ada/Music".into()), Some("T"), vec!["ls".to_string(), "--title".into()])
        );
        assert_eq!(order(&["-e", "htop -d 5"]).unwrap().command, ["sh", "-c", "htop -d 5"]);
        assert_eq!(order(&["-e", "htop", "-d", "5"]).unwrap().command, ["htop", "-d", "5"]);
        assert!(order(&["--nonsense"]).unwrap_err().contains("--nonsense"));
        assert!(order(&["--title"]).is_err());
    }
}
