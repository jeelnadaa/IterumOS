// SPDX-License-Identifier: GPL-3.0-or-later
//! `iterumctl`: everything the desktop can do, as a command.

use std::process::ExitCode;

mod settings;

const HELP: &str = "\
iterumctl: control IterumOS from a terminal or a script

Settings
  list [PART]                 every part, or every setting of one part
  get PART[.SETTING]          show a value and where it comes from
  set PART.SETTING VALUE...   change a value (several values for a list)
  add PART.SETTING VALUE      add to a list, such as a shortcut
  remove PART.SETTING VALUE   take out of a list
  reset PART[.SETTING]        go back to the theme's value
  theme [NAME]                show or change the desktop style
  undo, redo                  take back or repeat the last change
  history                     every change, newest first
  check                       find mistakes in your config files
  help PART[.SETTING]         explain a part or setting

Add --json for output that programs can read.

Examples
  iterumctl set taskbar.position top
  iterumctl set windows.border-active '#F2B01E' '#C27A00' angle=45
  iterumctl add shortcuts.bind '\"Super+T\" action=\"open\" app=\"foot\"'
  iterumctl remove shortcuts.bind Super+T
";

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let json = args.iter().position(|a| a == "--json").map(|i| args.remove(i)).is_some();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        [] | ["--help" | "-h" | "help"] => {
            print!("{HELP}");
            Ok(())
        }
        ["--version" | "-V"] => {
            println!("iterumctl {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        [command, rest @ ..] => {
            settings::run(command, rest, json).unwrap_or_else(|| Err(format!("There is no command \"{command}\". See: iterumctl help")))
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
