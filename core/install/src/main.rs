// SPDX-License-Identifier: GPL-3.0-or-later
//! `iterum-install`: the installer in a terminal. The window runs this too.

use std::io::{IsTerminal, Read, Write};
use std::process::ExitCode;

use iterum_config::parse_value;
use iterum_install::answers::{self, Install, Where};
use iterum_install::disks::{self, Disk};
use iterum_install::plan::{self, Plan};
use iterum_install::run::{self, News};
use iterum_install::size;
use iterum_schema::Component;

const HELP: &str = "\
iterum-install: puts IterumOS on this PC

  iterum-install                      asks everything, step by step
  iterum-install disks                which disks there are, and what is on them
  iterum-install plan [ANSWERS]       shows what would happen. Nothing is changed.
  iterum-install run [ANSWERS] --yes  installs without asking
  iterum-install repair               helps an installed IterumOS that doesn't start any more
  iterum-install repair start|states|back [NUMBER]|start-over|console
                                      the same without questions; the password of the disk is read from the input
  iterum-install help                 every answer that can be given

ANSWERS are NAME=VALUE, or a file with --answers FILE (- reads it from the input).
Add --json for output that programs can read.

Examples
  iterum-install plan where=whole-disk disk=/dev/sda user=ada password=secret
  iterum-install plan where=next-to disk=/dev/nvme0n1 size=200GB user=ada password=secret
  iterum-install run --answers my-pcs.kdl --yes
";

type Done<T = ()> = Result<T, String>;

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut flag = |name: &str| args.iter().position(|a| a == name).map(|i| args.remove(i)).is_some();
    let (json, yes) = (flag("--json"), flag("--yes"));
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        [] => ask_everything(),
        ["--help" | "-h"] => {
            print!("{HELP}");
            Ok(())
        }
        ["help"] => {
            help();
            Ok(())
        }
        ["disks"] => disks::read().and_then(|d| print(&d, json, |d| show_disks(d))),
        ["plan", rest @ ..] => read_answers(rest).and_then(|a| make(&a)).and_then(|p| print(&p, json, show_plan)),
        ["run", rest @ ..] => read_answers(rest).and_then(|a| {
            let p = make(&a)?;
            if !yes {
                show_plan(&p);
                return Err("Add --yes to do this. Nothing was changed.".into());
            }
            install(&p, &a, json)
        }),
        #[cfg(unix)]
        ["repair", rest @ ..] => repair(rest),
        [other, ..] => Err(format!("There is no command \"{other}\".\n\n{HELP}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if json {
                println!("{}", serde_json::to_string(&News::Failed(e.clone())).unwrap_or_default())
            } else {
                eprintln!("{e}")
            }
            ExitCode::FAILURE
        }
    }
}

/// An installed system, from the USB stick.
#[cfg(unix)]
fn repair(words: &[&str]) -> Done {
    use iterum_install::repair::{Open, find};
    let all = find(&disks::read()?);
    let i = match all.as_slice() {
        [] => return Err("There is no installed IterumOS on the disks of this PC.".into()),
        [one] => one,
        many => {
            for (n, i) in many.iter().enumerate() {
                println!("  {}  {} on {} ({})", n + 1, size(i.size), i.on, i.system);
            }
            let n: usize = ask("Which one", "1")?.parse().map_err(|_| "That isn't one of the numbers.")?;
            many.get(n.wrapping_sub(1)).ok_or("That isn't one of the numbers.")?
        }
    };
    println!("IterumOS on {} ({}, {})", i.on, i.system, size(i.size));
    let password = if i.locked { secret("Password of the disk")? } else { String::new() };
    let mut tell = |n: News| {
        if let News::Stage { name, .. } = n {
            println!("{name} …");
        }
    };
    let mut o = Open::new(i, &password, &mut tell)?;
    let what = match words {
        [] => {
            println!(
                "\n  1  Make it start again: new start files and a new start menu\n  2  Go back to an earlier state\n  3  Start over: as on the first day, without the programs installed since then\n  4  A console inside, for those who know what to do\n\nThe files of the people on it stay as they are."
            );
            match ask("What", "1")?.as_str() {
                "1" => vec!["start".to_string()],
                "2" => {
                    println!("{}", o.states()?);
                    vec!["back".into(), ask("Which number", "the newest")?.replace("the newest", "")]
                }
                "3" => vec!["start-over".into()],
                "4" => vec!["console".into()],
                _ => return Err("That isn't one of the numbers. Nothing was changed.".into()),
            }
        }
        w => w.iter().map(ToString::to_string).collect(),
    };
    match what.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["start"] => {
            o.start()?;
            println!("Done. Take the USB stick out and start the PC again.");
        }
        ["states"] => println!("{}", o.states()?),
        ["back", to @ ..] if to.len() < 2 => println!("{}", o.go_back(to.first().copied().unwrap_or_default())?),
        ["start-over"] => println!("{}", o.start_over()?),
        ["console"] => o.console()?,
        _ => return Err(format!("There is no such repair.\n\n{HELP}")),
    }
    Ok(())
}

fn print<T: serde::Serialize>(v: &T, json: bool, in_words: impl Fn(&T)) -> Done {
    if !json {
        in_words(v);
        return Ok(());
    }
    println!("{}", serde_json::to_string_pretty(v).map_err(|e| e.to_string())?);
    Ok(())
}

fn help() {
    for s in &Install::info().settings {
        println!("{:<18} {}", s.key, s.help);
        if let iterum_schema::Kind::Choice(options) = &s.kind {
            for o in *options {
                println!("{:<18}   {:<12} {}", "", o.value, o.help);
            }
        }
    }
}

fn read_answers(words: &[&str]) -> Done<Install> {
    let mut a = Install::default();
    let mut rest = words.iter();
    while let Some(w) = rest.next() {
        if *w == "--answers" {
            let file = rest.next().ok_or("--answers needs a file.")?;
            let mut text = String::new();
            if *file == "-" {
                std::io::stdin().read_to_string(&mut text).map(drop)
            } else {
                std::fs::read_to_string(file).map(|t| text = t)
            }
            .map_err(|e| format!("{file}: {e}"))?;
            a = answers::read(&text).map_err(|p| p.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n"))?;
            continue;
        }
        let (name, value) = w.split_once('=').ok_or_else(|| format!("\"{w}\" isn't NAME=VALUE. See: iterum-install help"))?;
        let setting =
            Install::info().setting(name).ok_or_else(|| format!("There is no answer called \"{name}\". See: iterum-install help"))?;
        let v = parse_value(setting, &[value]).map_err(|p| p.to_string())?;
        let mut all = a.values();
        all.insert(setting.key, v);
        a = Install::from_values(&all);
    }
    Ok(a)
}

fn make(a: &Install) -> Done<Plan> {
    plan::make(a, &disks::read()?, disks::firmware(), &run::limit)
}

fn show_disks(all: &[Disk]) {
    for d in all {
        println!("{}  {}  {}{}", d.path, d.name, size(d.size), if d.live { "  (this system runs from it)" } else { "" });
        for p in &d.parts {
            println!(
                "  {:>3}  {:>9}  {:<10} {}",
                p.number,
                size(p.size),
                p.fs,
                if p.label.is_empty() { format!("{:?}", p.kind) } else { format!("{} ({:?})", p.label, p.kind) }
            );
        }
        for g in d.gaps() {
            println!("       {:>9}  free", size(g.size));
        }
    }
}

/// A line of blocks, as wide as the pieces are large.
fn bar(pieces: &[plan::Piece]) -> String {
    let all: u64 = pieces.iter().map(|p| p.size).sum::<u64>().max(1);
    let width = |p: &plan::Piece| ((p.size as f64 / all as f64 * 60.0).round() as usize).max(1);
    let one = |p: &plan::Piece| {
        if p.new {
            "█"
        } else if p.free {
            "·"
        } else {
            "▒"
        }
        .repeat(width(p))
    };
    pieces.iter().map(one).collect::<Vec<_>>().join("│")
}

fn show_plan(p: &Plan) {
    println!("{}  {}\n", p.disk, p.disk_name);
    println!("Now    │{}│", bar(&p.before));
    println!("Then   │{}│   █ IterumOS\n", bar(&p.after));
    for (i, w) in p.words.iter().enumerate() {
        println!("{}. {w}", i + 1);
    }
    if p.erases.is_empty() {
        println!("\nNo files are lost.");
    } else {
        println!("\nLost for good: {}", p.erases.join("; "));
    }
    for w in &p.warnings {
        println!("Note: {w}");
    }
}

fn install(p: &Plan, a: &Install, json: bool) -> Done {
    let fancy = std::io::stdout().is_terminal();
    let mut stage = "";
    run::install(p, a, &mut |n| {
        if json {
            println!("{}", serde_json::to_string(&n).unwrap_or_default());
            let _ = std::io::stdout().flush();
            return;
        }
        match n {
            News::Stage { name, percent } => {
                stage = name;
                if fancy { print!("\r\x1b[K{percent:>3} %  {name}") } else { println!("{percent:>3} %  {name}") }
            }
            News::Percent(n) if fancy => print!("\r\x1b[K{n:>3} %  {stage}"),
            News::Percent(_) | News::Failed(_) => {}
            News::RecoveryKey(k) => println!("\r\x1b[K\nWrite this down. It opens the disk if you forget the password:\n\n    {k}\n"),
            News::Done => println!("{}100 %  Done. Restart, and take out the USB stick.", if fancy { "\r\x1b[K" } else { "" }),
        }
        let _ = std::io::stdout().flush();
    })
}

// -- asking step by step

fn ask(question: &str, usual: &str) -> Done<String> {
    let hint = if usual.is_empty() { String::new() } else { format!(" [{usual}]") };
    print!("{question}{hint}: ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    if std::io::stdin().read_line(&mut line).map_err(|e| e.to_string())? == 0 {
        return Err("Stopped. Nothing was changed.".into());
    }
    let line = line.trim();
    Ok(if line.is_empty() { usual.into() } else { line.into() })
}

/// Reads a password without showing it.
fn secret(question: &str) -> Done<String> {
    #[cfg(unix)]
    {
        use rustix::termios::{LocalModes, OptionalActions, tcgetattr, tcsetattr};
        let input = rustix::stdio::stdin();
        if let Ok(old) = tcgetattr(input) {
            let mut quiet = old.clone();
            quiet.local_modes.remove(LocalModes::ECHO);
            let _ = tcsetattr(input, OptionalActions::Now, &quiet);
            let answer = ask(question, "");
            let _ = tcsetattr(input, OptionalActions::Now, &old);
            println!();
            return answer;
        }
    }
    ask(question, "")
}

/// Asks until the answer is good.
fn until<T>(mut f: impl FnMut() -> Done<Result<T, String>>) -> Done<T> {
    loop {
        match f()? {
            Ok(v) => return Ok(v),
            Err(e) => println!("  {e}"),
        }
    }
}

fn ask_everything() -> Done {
    println!("IterumOS installer. Nothing is changed until the end, and Ctrl+C stops it at any time.\n");
    let mut a = Install { language: "en_US".into(), ..Install::default() };
    let disks: Vec<Disk> = disks::read()?.into_iter().filter(|d| !d.live).collect();
    if disks.is_empty() {
        return Err("No disk was found to install on.".into());
    }
    show_disks(&disks);
    println!(
        "\n  1  Next to the system that is there (dual boot)\n  2  A whole disk; everything on it is erased\n  3  One partition; only that is erased\n"
    );
    a.place = until(|| {
        Ok(match ask("Where should it go", "1")?.as_str() {
            "1" => Ok(Where::NextTo),
            "2" => Ok(Where::WholeDisk),
            "3" => Ok(Where::Partition),
            _ => Err("Type 1, 2 or 3.".to_string()),
        })
    })?;
    a.disk = if let [one] = disks.as_slice() {
        one.path.clone()
    } else {
        until(|| {
            let d = ask("Which disk", &disks[0].path)?;
            Ok(if disks.iter().any(|x| x.path == d) { Ok(d) } else { Err(format!("There is no disk {d}.")) })
        })?
    };
    if a.place == Where::Partition {
        a.partition =
            until(|| Ok(ask("Which partition (its number)", "")?.parse::<u32>().map_err(|_| "Type a number from the list.".to_string())))?;
    }
    if a.place == Where::NextTo {
        a.size = until(|| {
            let s = ask("How much space for IterumOS, such as 200GB (empty: half of what is free)", "")?;
            Ok(if s.is_empty() || iterum_install::parse_size(&s).is_some() { Ok(s) } else { Err("Write it like 200GB.".to_string()) })
        })?;
    }
    // Better to hear now that it won't work than after ten more questions.
    let first = make(&a)?;
    println!();
    show_plan(&first);
    println!();
    a.full_name = ask("Your name", "")?;
    let usual = answers::suggest_user(&a.full_name);
    a.user = until(|| {
        let u = ask("Name to log in", &usual)?;
        Ok(answers::bad_user(&u).map_or(Ok(u), |e| Err(e.to_string())))
    })?;
    a.password = until(|| {
        let p = secret("Password")?;
        if p.is_empty() {
            return Ok(Err("A password is needed.".into()));
        }
        Ok(if secret("The same again")? == p { Ok(p) } else { Err("They were different.".to_string()) })
    })?;
    a.pc_name = until(|| {
        let n = ask("Name of this PC", "iterum")?;
        Ok(answers::bad_pc_name(&n).map_or(Ok(n), |e| Err(e.to_string())))
    })?;
    a.encrypt = ask("Encrypt the disk? It then asks for your password at every start", "yes")?.to_lowercase().starts_with('y');
    a.keyboard = ask("Keyboard layout", "us")?;
    a.language = ask("Language", "en_US")?;
    a.time_zone = until(|| {
        let z = ask("Time zone, such as Europe/Berlin", "UTC")?;
        Ok(if std::path::Path::new("/usr/share/zoneinfo").join(&z).is_file() {
            Ok(z)
        } else {
            Err("There is no such time zone.".to_string())
        })
    })?;
    let problems = a.problems();
    if !problems.is_empty() {
        return Err(problems.join(" "));
    }
    let p = make(&a)?;
    println!();
    show_plan(&p);
    println!();
    if ask("Type \"install\" to start", "")? != "install" {
        return Err("Stopped. Nothing was changed.".into());
    }
    install(&p, &a, false)
}
