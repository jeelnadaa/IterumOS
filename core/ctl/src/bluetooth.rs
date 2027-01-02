// SPDX-License-Identifier: GPL-3.0-or-later
//! Bluetooth, as commands.

type Result = std::result::Result<(), String>;

#[cfg(not(unix))]
pub fn run(_: &[&str], _: bool) -> Option<Result> {
    Some(Err("This only works inside IterumOS.".into()))
}

#[cfg(unix)]
pub fn run(args: &[&str], as_json: bool) -> Option<Result> {
    use gio::glib::MainContext;
    let known = matches!(
        args,
        [] | ["on" | "off"] | ["find"] | ["find", _] | ["connect" | "disconnect" | "forget", _, ..] | ["rename" | "send", _, _, ..]
    );
    known.then(|| MainContext::default().block_on(unix::go(args, as_json)))
}

#[cfg(unix)]
mod unix {
    use std::io::{BufRead, Write};
    use std::time::Duration;

    use gio::glib;
    use iterum_bluetooth::{Bluetooth, Device, Question, State};

    use super::Result;

    fn line(d: &Device) -> String {
        let state = match (d.connected, d.paired) {
            (true, _) => "connected",
            (_, true) => "paired",
            _ => "new",
        };
        let battery = d.battery.map(|b| format!("  {b} %")).unwrap_or_default();
        format!("{:<10} {}  {}{battery}", state, d.address, d.name)
    }

    fn list(s: &State, new: bool) {
        let shown = s.devices.iter().filter(|d| if new { !d.paired && d.named } else { d.paired });
        for d in shown {
            println!("{}", line(d));
        }
    }

    async fn find(b: &Bluetooth, seconds: u32, wanted: Option<&str>) -> std::result::Result<State, String> {
        b.find(true).await?;
        for _ in 0..seconds * 2 {
            glib::timeout_future(Duration::from_millis(500)).await;
            if let Some(w) = wanted
                && let Ok(s) = b.read().await
                && s.device(w).is_ok()
            {
                break;
            }
        }
        let s = b.read().await;
        let _ = b.find(false).await;
        s
    }

    /// Asks in the terminal.
    fn ask(name: String, q: Question, answer: iterum_bluetooth::Answer) {
        let said = |text: String| {
            print!("{text} ");
            let _ = std::io::stdout().flush();
            let mut l = String::new();
            let _ = std::io::stdin().lock().read_line(&mut l);
            l.trim().to_string()
        };
        let yes = |t: String| Some(t).filter(|t| matches!(t.to_lowercase().as_str(), "y" | "yes"));
        match q {
            Question::Same(n) => answer(yes(said(format!("Does {name} show {n:06}? [y/N]")))),
            Question::Allow => answer(yes(said(format!("Pair with {name}? [y/N]")))),
            Question::Code => answer(Some(said(format!("The code of {name}, from its label or manual:"))).filter(|t| !t.is_empty())),
            Question::TypeThere(code) => println!("Type {code} on {name} and press Enter there."),
            Question::Over => {}
        }
    }

    pub async fn go(args: &[&str], as_json: bool) -> Result {
        let b = Bluetooth::connect().await?;
        let mut s = b.read().await?;
        let Some(radio) = s.radio.clone() else { return Err("This PC has no Bluetooth.".into()) };
        match args {
            [] if as_json => crate::system::show(&s),
            [] => {
                println!("{:<10} {}", if radio.on { "on" } else { "off" }, radio.name);
                list(&s, false);
                Ok(())
            }
            [word @ ("on" | "off")] => b.switch(*word == "on").await,
            ["find", rest @ ..] => {
                let seconds = match rest {
                    [n] => n.parse().ok().filter(|n| (1..=120).contains(n)).ok_or("Give the seconds, from 1 to 120.")?,
                    _ => 10,
                };
                s = find(&b, seconds, None).await?;
                if as_json {
                    return crate::system::show(&s.devices);
                }
                list(&s, true);
                Ok(())
            }
            ["connect", name @ ..] => {
                let name = name.join(" ");
                if s.device(&name).is_err() {
                    println!("Looking for {name}…");
                    s = find(&b, 20, Some(&name)).await?;
                }
                let d = s.device(&name)?;
                b.answer_with(ask).await?;
                b.join(d).await?;
                println!("{} is connected.", d.name);
                Ok(())
            }
            ["disconnect", name @ ..] => b.leave(s.device(&name.join(" "))?).await,
            ["forget", name @ ..] => b.forget(s.device(&name.join(" "))?).await,
            ["rename", name, new @ ..] => b.rename(s.device(name)?, &new.join(" ")).await,
            ["send", name, files @ ..] => {
                let d = s.device(name)?;
                let all: Vec<std::path::PathBuf> =
                    files.iter().map(|f| std::path::absolute(f).map_err(|e| format!("{f}: {e}"))).collect::<std::result::Result<_, _>>()?;
                println!("Say yes on {}.", d.name);
                let last = std::cell::Cell::new((usize::MAX, 0));
                iterum_bluetooth::files::send(&d.address, &all, |i, w| {
                    let now = (i, w.sent * 10 / w.size.max(1));
                    if last.replace(now) != now {
                        println!("{}: {} %", files[i], now.1 * 10);
                    }
                    true
                })
                .await?;
                println!("Everything has arrived.");
                Ok(())
            }
            _ => Err("See: iterumctl help".into()),
        }
    }
}
