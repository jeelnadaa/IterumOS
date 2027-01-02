// SPDX-License-Identifier: GPL-3.0-or-later
//! `iter`: programs, updates, snapshots and your own builds, as commands.

use std::process::ExitCode;

use iter::boot::{self, Started};
use iter::catalog::{self, Section};
use iter::packages::{self, Package, Source};
use iter::system::{Done, Root, as_root, is_root};
use iter::{
    camera, clean, custom, drivers, firewall, firmware, guest, language, limits, people, proxy, read_ahead, secure, share, snapshots,
    splash, start_over, update, usb,
};

const HELP: &str = "\
iter: programs and updates for IterumOS

Programs
  programs [SECTION]        those of the Store: create, work, play, build, tools
  search WORDS              find a program
  install NAME...           install it
  remove NAME...            remove it, and what only it needed
  list                      what you installed
  about NAME                everything about a program

Updates
  check                     look for updates
  update                    install them
  channel [NAME]            how tested updates should be: stable, fast, dev, arch

Going back
  snapshots                 older states of the system
  snapshot [WHY]            keep the state of now
  rollback [NUMBER]         go back to one; without a number, to the newest
  forget NUMBER             delete one
  start-over [--settings]   the system as it was on the first day. Everybody's files stay, programs you
                            installed go; --settings also puts aside how the desktop was set up

Your own version of a program
  edit NAME                 get its recipe, to change it
  build NAME                build it with your changes and install it
  diff NAME                 show your changes
  reset NAME                back to the original

The system
  firewall [on | off]       whether it is on, and what is open
  firewall allow WHAT...    let others in: a port such as 22/tcp, or ssh, web, files, phone, send, steam
  firewall forbid WHAT...   close it again
  drivers                   what is built into this PC, and which driver it uses
  drivers install | remove  NVIDIA's own driver, for games; or back to the one of the kernel
  camera [on|off]           lets no program at all use a camera, or allows it again
  firmware [update]         new firmware for the PC and its devices, where the maker takes part
  usb [on | off]            whether new USB devices wait while the screen is locked
  clean                     removes packages that are installed already, and unused parts of Flathub programs
  share                     folders and printers that other PCs can use
  share add FOLDER [NAME] [--write]
                            with --write others may also change what is in it; also: remove NAME
  share password            what others need to get in, with your login
  share printers on|off     the printers of this PC
  secure-boot [on | off]    the PC starts only what is signed; without a word, whether it does
  boot-animation apply      the one from your settings; instead of apply: default, for the usual one
  language [list | NAME]    the language for everyone, such as de_AT
  proxy [on | off]          the server updates and services go through; on: the one from your settings
  proxy ADDRESS [EXCEPT...] another one, such as proxy.example.org:8080
  people                    who can use this PC
  people add LOGIN NAME...  somebody new; the password is asked for. --admin: may change the system
  people password LOGIN     a new password
  people admin LOGIN on|off whether they may change the system
  people remove LOGIN       their files stay; --files removes them too, for good
  people guest [on | off]   somebody without a password, whose files are gone afterwards
  people limit LOGIN [...]  what a child may use: day 1h30m, weekend 3h, hours 7:00-20:00,
                            websites family | all, block PROGRAM, allow PROGRAM; off for none
  people more LOGIN TIME    more time today, such as 30m

--yes answers every question with yes. --json is for programs that read this.
";

fn main() -> ExitCode {
    // `iter programs | head` closes our output early. That is not an error.
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if info.to_string().contains("failed printing to stdout") {
            std::process::exit(0);
        }
        usual(info);
    }));
    #[cfg(unix)]
    proxy::put_on(&Root::default());
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut flag = |names: &[&str]| args.iter().position(|a| names.contains(&a.as_str())).map(|i| args.remove(i)).is_some();
    let (yes, json) = (flag(&["--yes", "-y", "--noconfirm"]), flag(&["--json"]));
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match go(&words, !yes, json) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// From the terminal without showing it, or from whoever started us.
fn new_password() -> Result<String, String> {
    use std::io::IsTerminal;
    let hide = std::io::stdin().is_terminal();
    let echo = |on: bool| std::process::Command::new("stty").arg(if on { "echo" } else { "-echo" }).status();
    if hide {
        eprint!("New password: ");
        let _ = echo(false);
    }
    let p = people::password_from(std::io::stdin().lock());
    if hide {
        let _ = echo(true);
        eprintln!();
    }
    p
}

/// Starts itself again as root, for commands that change the whole system.
fn again(words: &[&str], ask: bool) -> Done {
    let mut all = words.to_vec();
    if !ask {
        all.push("--yes");
    }
    as_root("iter", &all)
}

fn show<T: serde::Serialize>(v: &T) -> Done {
    println!("{}", serde_json::to_string_pretty(v).map_err(|e| e.to_string())?);
    Ok(())
}

fn go(words: &[&str], ask: bool, json: bool) -> Done {
    let root = Root::default();
    match words {
        [] | ["help" | "--help" | "-h"] => {
            print!("{HELP}");
            Ok(())
        }
        ["programs", section @ ..] if section.len() < 2 => {
            let wanted =
                match section {
                    [name] => Some(Section::find(name).ok_or_else(|| {
                        format!("There is no section \"{name}\". There are: {}", Section::ALL.map(Section::name).join(", "))
                    })?),
                    _ => None,
                };
            let lang = std::env::var("LC_ALL").or_else(|_| std::env::var("LANG")).unwrap_or_default();
            let all: Vec<_> = catalog::read(&lang).into_iter().filter(|p| wanted.is_none_or(|s| Section::of(p) == s)).collect();
            if all.is_empty() {
                return Err("The list of programs isn't there yet. Get it with: iter check".into());
            }
            if json {
                return show(&all);
            }
            for p in &all {
                println!("{:<34} {}  {}", p.install, p.name, p.summary);
            }
            Ok(())
        }
        ["search", what @ ..] if !what.is_empty() => {
            let all = packages::search(what);
            if json {
                return show(&all);
            }
            if all.is_empty() {
                return Err("Nothing found.".into());
            }
            all.iter().take(40).for_each(line);
            Ok(())
        }
        ["install" | "add", names @ ..] if !names.is_empty() => packages::install(names, ask),
        ["remove", names @ ..] if !names.is_empty() => packages::remove(names, ask),
        ["list"] => {
            let all = packages::installed();
            if json {
                return show(&all);
            }
            all.iter().for_each(line);
            Ok(())
        }
        ["about", name] => {
            let facts = packages::about(name)?;
            if json {
                return show(&facts);
            }
            facts.iter().for_each(|(k, v)| println!("{k:<18} {v}"));
            for r in packages::rights(name) {
                println!("{:<18} {r}", "Right");
            }
            Ok(())
        }
        ["check"] if is_root() => news(&update::check(&root)?, json),
        ["check"] => {
            again(words, ask)?;
            Ok(())
        }
        ["known"] => news(&update::known(&root), json),
        ["update"] if is_root() => {
            let restart = update::update(&root, ask)?;
            println!("{}", if restart { "Done. Restart when it suits you, to use all of it." } else { "Done." });
            Ok(())
        }
        ["firewall"] => {
            let (on, open) = (firewall::is_on(), firewall::open(&root));
            if json {
                return show(&serde_json::json!({ "on": on, "open": open.iter().map(ToString::to_string).collect::<Vec<_>>() }));
            }
            println!(
                "{}",
                if on {
                    "On. Nothing from outside gets in, except:"
                } else {
                    "Off. Everything can come in. When it is on, this stays open:"
                }
            );
            for d in &open {
                println!("  {d}");
            }
            if open.is_empty() {
                println!("  nothing");
            }
            Ok(())
        }
        ["drivers"] => {
            let all = drivers::all(&Root::to_read());
            if json {
                return show(&all);
            }
            for d in &all {
                let what = match d.advice {
                    drivers::Advice::Fine => String::new(),
                    drivers::Advice::Better => "  NVIDIA's own driver is faster. Get it with: iter drivers install".into(),
                    drivers::Advice::Older => "  NVIDIA's last driver for it is faster. Get it with: iter drivers install".into(),
                    drivers::Advice::Old => "  NVIDIA doesn't make drivers for it any more.".into(),
                    drivers::Advice::Missing => "  Nothing drives it. An update may help.".into(),
                };
                println!("{:<14} {}{what}", if d.driver.is_empty() { "no driver" } else { &d.driver }, d.name);
            }
            Ok(())
        }
        ["camera"] => {
            println!("{}", if camera::is_off(&root) { "off" } else { "on" });
            Ok(())
        }
        ["camera", on @ ("on" | "off")] if is_root() => camera::set(&root, *on == "on"),
        ["firmware"] => {
            let all = firmware::check()?;
            if json {
                return show(&all);
            }
            for n in &all {
                println!("{}  {} → {}  {}", n.device, n.now, n.new, n.about);
            }
            println!("{}", if all.is_empty() { "There is no newer firmware for this PC." } else { "Get it with: iter firmware update" });
            Ok(())
        }
        ["firmware", "update"] if is_root() => {
            firmware::update(ask)?;
            println!("Done. Some of it is written when the PC starts the next time. Keep it plugged in then.");
            Ok(())
        }
        // For a test, and for whoever wants to look at them first.
        ["drivers", "older-packages"] => {
            for f in drivers::older_packages()? {
                println!("{}", f.display());
            }
            Ok(())
        }
        ["drivers", what @ ("install" | "remove")] if is_root() => {
            // The state from before is kept by the same hook as with every change of packages.
            if *what == "install" {
                drivers::install(&root, ask)?
            } else {
                drivers::remove(&root, ask)?
            }
            if !boot::can_start(&root) {
                return Err("The file the PC starts from is damaged. Go back with: iter rollback".into());
            }
            // With Secure Boot the start file has a copy of what was just made.
            if secure::is_signed(&root) {
                boot::write_menu(&root, &snapshots::list(&root), false)?;
            }
            println!("Done. Restart to use it. If the PC doesn't start with it, it goes back by itself.");
            Ok(())
        }
        ["secure-boot"] => {
            let s = secure::state(&Root::to_read());
            if json {
                return show(&s);
            }
            println!(
                "{}",
                match (s.possible, s.on, s.signed) {
                    (false, ..) => "This PC starts without Secure Boot.",
                    (_, true, true) => "On. The PC starts only what is signed.",
                    (_, true, false) => "On in the firmware.",
                    (_, false, true) => "Everything is signed, but the firmware doesn't check it yet. See: iter secure-boot on",
                    _ => "Off. Turn it on with: iter secure-boot on",
                }
            );
            Ok(())
        }
        ["secure-boot", "on"] if is_root() => {
            if ask {
                println!(
                    "If Windows is on this PC too, it asks for its BitLocker recovery key once after this. Have it ready: https://aka.ms/myrecoverykey"
                );
                print!("Go on? [y/N] ");
                let _ = std::io::Write::flush(&mut std::io::stdout());
                let mut line = String::new();
                let _ = std::io::stdin().read_line(&mut line);
                if !line.trim().eq_ignore_ascii_case("y") {
                    return Err("Nothing was changed.".into());
                }
            }
            println!("{}", secure::turn_on(&root, ask)?);
            Ok(())
        }
        ["secure-boot", "off"] if is_root() => {
            secure::turn_off(&root)?;
            println!("Off.");
            Ok(())
        }
        ["clean"] if is_root() => {
            let free = clean::packages(&root)?;
            // Only some have it, and without the network it still did its main work.
            let _ = iter::system::show("flatpak", &["uninstall", "--unused", "--noninteractive"]);
            println!("{} are free again.", iterum_system::load::size(free));
            Ok(())
        }
        ["firewall", "load"] if is_root() => firewall::load(&root),
        ["firewall", on @ ("on" | "off")] if is_root() => firewall::switch(*on == "on"),
        ["firewall", "allow", what @ ..] if is_root() && !what.is_empty() => firewall::allow(&root, what),
        ["firewall", "forbid", what @ ..] if is_root() && !what.is_empty() => firewall::forbid(&root, what),
        ["boot-animation", "set", what @ ..] if is_root() => {
            let set = splash::from_words(what)?;
            let snapshots = root.at("/.snapshots").is_dir();
            if snapshots {
                boot::before_change(&root, "boot animation")?;
            }
            splash::put(&root, &set, || {
                iter::system::show("mkinitcpio", &["--preset", "linux"])?;
                if boot::can_start(&root) { Ok(()) } else { Err("The file the PC starts from is damaged.".into()) }
            })?;
            if snapshots {
                boot::write_menu(&root, &snapshots::list(&root), true)?;
            }
            println!("Done. You see it when the PC starts the next time.");
            Ok(())
        }
        ["boot-animation", how @ ("apply" | "default")] => {
            let set: iterum_components::BootAnimation = if *how == "apply" { iterum_components::load().get() } else { Default::default() };
            let words = splash::words(&set);
            let all: Vec<&str> = ["boot-animation", "set"].into_iter().chain(words.iter().map(String::as_str)).collect();
            again(&all, ask)
        }
        ["people"] => {
            let all = people::all(&root);
            if json {
                return show(&all);
            }
            for p in all {
                println!("{:<14} {}{}", p.id, p.name, if p.admin { "  (administrator)" } else { "" });
            }
            Ok(())
        }
        ["people", "add", id, name @ ..] if is_root() => {
            let (admin, name): (Vec<&str>, Vec<&str>) = name.iter().partition(|w| **w == "--admin");
            let name = if name.is_empty() { (*id).to_string() } else { name.join(" ") };
            people::add(&root, id, &name, !admin.is_empty(), &new_password()?)
        }
        ["people", "password", id] if is_root() => people::set_password(&root, id, &new_password()?),
        ["people", "admin", id, on @ ("on" | "off")] if is_root() => people::set_admin(&root, id, *on == "on"),
        ["people", "guest"] => {
            println!("{}", if guest::is_on(&root) { "on" } else { "off" });
            Ok(())
        }
        ["people", "guest", on @ ("on" | "off")] if is_root() => guest::set(&root, *on == "on"),
        ["people", "guest", "fresh"] if is_root() => guest::fresh(&root),
        ["people", "guest", "gone"] if is_root() => guest::gone(),
        ["people", "limit", id] => {
            people::person(&root, id)?;
            let (l, u, now) = (limits::of(&root, id), limits::used(&root, id), limits::Now::read()?);
            let left = l.left(&u, &now);
            if json {
                return show(&serde_json::json!({ "limits": l, "used": if u.date == now.date { u.minutes } else { 0 }, "left": left }));
            }
            let time = |m: u32| format!("{}h{:02}m", m / 60, m % 60);
            let mut all = vec![];
            all.extend(l.day.map(|m| format!("day {}", time(m))));
            all.extend(l.weekend.map(|m| format!("weekend {}", time(m))));
            all.extend(l.hours.map(|(a, b)| format!("hours {}-{}", limits::clock(a), limits::clock(b))));
            all.extend(l.family.then(|| "websites family".to_string()));
            all.extend(l.blocked.iter().map(|b| format!("block {b}")));
            println!("{}", if all.is_empty() { "no limits".into() } else { format!("{}\n{}", all.join("\n"), left.words()) });
            Ok(())
        }
        ["people", "limit", id, "off"] if is_root() => limits::set(&root, id, &limits::Limits::default()),
        ["people", "limit", id, rest @ ..] if is_root() => limits::set(&root, id, &limits::change(limits::of(&root, id), rest)?),
        ["people", "more", id, time] if is_root() => limits::more(&root, id, limits::span(time)?, &limits::Now::read()?),
        // The next ones are for PAM, systemd and pacman.
        ["people", "may-enter"] => {
            let id = std::env::var("PAM_USER").unwrap_or_default();
            let l = limits::of(&root, &id);
            // Whoever has no limits must never be locked out because something here doesn't work.
            let Ok(now) = limits::Now::read() else { return Ok(()) };
            let left = l.left(&limits::used(&root, &id), &now);
            if left.is_over() {
                // PAM shows what is printed here, and nothing else.
                println!("{}", left.words());
                std::process::exit(1);
            }
            Ok(())
        }
        ["people", "tick"] if is_root() => limits::tick(&root),
        ["people", "apply"] if is_root() => limits::apply(&root),
        ["people", "apply-names"] if is_root() => limits::apply_names(&root),
        ["people", "remove", id, files @ ..] if is_root() && matches!(files, [] | ["--files"]) => {
            people::remove(&root, id, !files.is_empty())
        }
        ["share"] => {
            let s = share::now(&root);
            if json {
                return show(&s);
            }
            for f in &s.folders {
                println!("{:<20} {}  {}{}", f.name, f.folder.display(), f.who, if f.write { ", others may change it" } else { "" });
            }
            println!("printers {}", if s.printers { "on" } else { "off" });
            Ok(())
        }
        // For tests and for the curious: what Samba gets.
        ["share", "config"] => {
            print!("{}", share::config(&share::now(&Root::to_read())));
            Ok(())
        }
        ["share", "add", folder, rest @ ..] => {
            let write = rest.contains(&"--write");
            let mine = rest.iter().find_map(|w| w.strip_prefix("--for="));
            let path = std::fs::canonicalize(folder).map_err(|e| format!("{folder}: {e}"))?;
            if !path.is_dir() {
                return Err("Only folders can be shared.".into());
            }
            let name = rest
                .iter()
                .find(|w| !w.starts_with("--"))
                .map_or_else(|| path.file_name().unwrap_or_default().to_string_lossy().into_owned(), ToString::to_string);
            if !is_root() {
                // Who it is, before it becomes root.
                let who = format!("--for={}", std::env::var("USER").unwrap_or_default());
                let path = path.to_string_lossy();
                let mut all = vec!["share", "add", &path, &name, &who];
                all.extend(write.then_some("--write"));
                return again(&all, ask);
            }
            let sudo = std::env::var("SUDO_USER").ok();
            let who = mine.map(String::from).or(sudo).ok_or("Say whose folder it is: --for=LOGIN")?;
            share::add(&root, share::Share { name, folder: path, write, who })
        }
        ["share", "remove", name @ ..] if is_root() && !name.is_empty() => share::remove(&root, &name.join(" ")),
        ["share", "printers", on @ ("on" | "off")] if is_root() => share::printers(&root, *on == "on"),
        ["share", "password"] if !is_root() => again(&["share", "password", &std::env::var("USER").unwrap_or_default()], ask),
        ["share", "password", id] if is_root() => share::set_password(&root, id, &new_password()?),
        ["language"] => {
            let now = language::now(&root);
            if json {
                return show(&now);
            }
            let all = language::all(&root);
            println!("{now}  {}", all.iter().find(|l| l.id == now).map_or("", |l| l.name.as_str()));
            Ok(())
        }
        ["language", "list"] => {
            let all = language::all(&root);
            if json {
                return show(&all);
            }
            for l in all {
                println!("{:<14} {}", l.id, l.name);
            }
            Ok(())
        }
        ["language", id] if is_root() => {
            language::choose(&root, id)?;
            println!("Done. It counts from the next login on.");
            Ok(())
        }
        ["proxy"] => {
            let now = proxy::now(&root);
            if json {
                return show(&now);
            }
            match now {
                Some(k) => println!("{}\nwithout it: {}", k.address, k.except.join(" ")),
                None => println!("off"),
            }
            Ok(())
        }
        // Before it asks for the password: then it would be the settings of root.
        ["proxy", "on"] => {
            let mine: iterum_components::Proxy = iterum_components::load().get();
            if mine.address.is_empty() {
                return Err("Your settings have none yet. Say which: iter proxy proxy.example.org:8080".into());
            }
            let mut all = vec!["proxy", mine.address.as_str()];
            all.extend(mine.except.iter().map(String::as_str));
            go(&all, ask, json)
        }
        ["proxy", "off"] if is_root() => proxy::set(&root, None),
        ["proxy", address, except @ ..] if is_root() => {
            let except = except.iter().map(ToString::to_string).collect();
            proxy::set(&root, Some(&proxy::Kept { address: address.to_string(), except }))
        }
        ["channel"] => {
            let now = update::settings(&root).channel;
            for (n, help) in update::CHANNELS {
                println!("{} {n:<8} {help}", if n == now { "*" } else { " " });
            }
            Ok(())
        }
        ["channel", name] if is_root() => update::choose_channel(&root, name),
        ["snapshots"] => {
            let all = snapshots::list(&root);
            if json {
                return show(&all);
            }
            let now = boot::started(&root.read("/proc/cmdline").unwrap_or_default());
            for s in all.iter().rev() {
                println!(
                    "{:>5}  {}  {}{}",
                    s.number,
                    s.when_text(),
                    s.why,
                    if now == Started::Snapshot(s.number) { "  (in use now)" } else { "" }
                );
            }
            Ok(())
        }
        ["snapshot", why @ ..] if is_root() => {
            let why = if why.is_empty() { "made by hand".into() } else { why.join(" ") };
            println!("Kept as number {}.", boot::before_change(&root, &why)?);
            Ok(())
        }
        ["rollback", number @ ..] if is_root() && number.len() < 2 => {
            let now = boot::started(&root.read("/proc/cmdline").unwrap_or_default());
            let n = match (number, now) {
                ([n], _) => n.parse().map_err(|_| "Give the number of a snapshot. See: iter snapshots")?,
                // Started from an older state: make exactly that one permanent.
                (_, Started::Snapshot(n)) => n,
                _ => snapshots::list(&root).last().ok_or("There is no snapshot yet.")?.number,
            };
            snapshots::go_back(&root, n)?;
            println!("Restart to go back to number {n}. Your own files stay as they are.");
            Ok(())
        }
        ["usb"] => {
            println!("{}", if usb::is_on(&root) { "on: new USB devices wait while the screen is locked" } else { "off" });
            Ok(())
        }
        ["usb", on @ ("on" | "off")] if is_root() => usb::set(&root, *on == "on"),
        ["usb", "arrived", name] if is_root() => usb::arrived(&root, name),
        ["start-files", "remember"] if is_root() => read_ahead::remember(&root).map(|n| println!("{n} files")),
        ["start-files", "read"] if is_root() => read_ahead::read(&root).map(|n| println!("{} MB", n >> 20)),
        ["snapshot-first-day"] if is_root() => snapshots::keep_first_day(&root),
        ["start-over", rest @ ..] if is_root() && matches!(rest, [] | ["--settings"]) => {
            if ask {
                println!(
                    "The system becomes as it was on the first day. The files of everybody stay. Programs that were installed since then, and\nchanges to the system, go. The state of now is kept as an older state.\n\nWrite yes to do it:"
                );
                let mut answer = String::new();
                std::io::stdin().read_line(&mut answer).map_err(|e| e.to_string())?;
                if answer.trim() != "yes" {
                    return Err("Nothing was changed.".into());
                }
            }
            start_over::start_over(&root)?;
            if rest == ["--settings"] {
                let day = iter::system::run("date", &["+%Y-%m-%d"])?;
                start_over::put_settings_aside(&people::homes(&root), day.trim())?;
            }
            println!("Restart to begin again. Then look for updates with: iter update");
            Ok(())
        }
        ["forget", n] if is_root() => {
            snapshots::delete(&root, n.parse().map_err(|_| "Give the number of a snapshot.")?)?;
            boot::write_menu(&root, &snapshots::list(&root), false)
        }
        ["edit", name] => {
            let f = custom::edit(name)?;
            println!("The recipe is in {}\nChange PKGBUILD or add patches there, then: iter build {name}", f.display());
            Ok(())
        }
        ["build", name] => custom::build(name, ask),
        ["diff", name] => {
            print!("{}", custom::diff(name)?);
            Ok(())
        }
        ["reset", name] => custom::reset(name, ask),
        ["own"] => show(&custom::all(&root)),

        // -- used by iter itself, by pacman and by the system
        ["add-own", own, files @ ..] if is_root() => custom::add(&root, own, files, ask),
        ["drop-own", name] if is_root() => custom::drop_own(&root, name, ask),
        ["carry-over", name, version] => custom::carry_and_build(name, version),
        ["hook", "before"] if is_root() => {
            // In the image and while installing there is nothing to keep yet.
            if !root.at("/.snapshots").is_dir() || !boot::can_start(&root) {
                return Ok(());
            }
            boot::before_change(&root, "before a change of programs").map(drop)
        }
        ["hook", "after"] if is_root() => {
            if !root.at("/.snapshots").is_dir() || !boot::can_start(&root) {
                return Ok(());
            }
            boot::write_menu(&root, &snapshots::list(&root), true)
        }
        ["started"] => {
            match boot::started(&root.read("/proc/cmdline").unwrap_or_default()) {
                Started::System => println!("system"),
                Started::Snapshot(n) => println!("snapshot {n}{}", if boot::failed(&root) { " because the newer one failed" } else { "" }),
            }
            Ok(())
        }
        [
            "update" | "language" | "share" | "proxy" | "people" | "firewall" | "clean" | "drivers" | "camera" | "firmware" | "secure-boot"
            | "channel" | "usb" | "snapshot" | "rollback" | "forget" | "start-over" | "add-own" | "drop-own" | "hook",
            ..,
        ] if !is_root() => again(words, ask),
        [other, ..] => Err(format!("iter doesn't know \"{other}\" with these words. See: iter help")),
    }
}

fn line(p: &Package) {
    let from = match p.source {
        Some(Source::Flathub) => "sandboxed",
        Some(Source::Own) => "your own",
        _ => "",
    };
    println!(
        "{}{} {}{}",
        p.id,
        if p.installed { " *" } else { "" },
        p.version,
        if from.is_empty() { String::new() } else { format!("  ({from})") }
    );
    if !p.about.is_empty() {
        println!("    {}", p.about);
    }
}

fn news(n: &update::News, json: bool) -> Done {
    if json {
        return show(n);
    }
    if n.packages.is_empty() && n.flatpaks.is_empty() {
        println!("Everything is up to date.");
        return Ok(());
    }
    for (name, old, new) in &n.packages {
        println!("{name}  {old} → {new}");
    }
    for f in &n.flatpaks {
        println!("{f}");
    }
    if !n.notes.is_empty() {
        println!("\n{}", n.notes);
    }
    println!("\nInstall them with: iter update");
    Ok(())
}
