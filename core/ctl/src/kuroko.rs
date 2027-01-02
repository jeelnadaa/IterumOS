// SPDX-License-Identifier: GPL-3.0-or-later
//! `iterumctl kuroko`: talks to the assistant.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;

use iterum_kuroko::step::Step;
use iterum_kuroko::talk::{Event, Request, socket};
use iterum_kuroko::{heard, log};

type Result = std::result::Result<(), String>;

pub fn run(args: &[&str], as_json: bool) -> Option<Result> {
    Some(match args {
        ["do", words @ ..] if !words.is_empty() => ask(&Request::Say(words.join(" ")), as_json),
        ["behind", words @ ..] if !words.is_empty() => ask(&Request::SayBehind(words.join(" ")), as_json),
        // One step for each line, as JSON, such as those of a recorded task.
        ["steps", file] => std::fs::read_to_string(file)
            .map_err(|e| format!("{file}: {e}"))
            .and_then(|t| {
                let step = |(i, l): (usize, &str)| serde_json::from_str::<Step>(l).map_err(|e| format!("line {}: {e}", i + 1));
                t.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()).map(step).collect::<std::result::Result<Vec<_>, _>>()
            })
            .and_then(|s| ask(&Request::Steps(s), as_json)),
        // All sentences that are told to a recognizer, and what comes out of two that heard something. For tests.
        ["sentences", language, programs @ ..] => {
            heard::sentences(language, &programs.iter().map(ToString::to_string).collect::<Vec<_>>()).iter().for_each(|s| println!("{s}"));
            Ok(())
        }
        // How its name sounds in the words of a language, as the recognizer is told. For tests.
        ["name", language] => {
            let known = heard::name(language).ok_or_else(|| "It can't wait for its name in this language yet.".to_string());
            known.map(|(names, near)| println!("{}", serde_json::json!({ "names": names, "near": near })))
        }
        ["heard"] => {
            for l in std::io::stdin().lines().map_while(std::result::Result::ok) {
                let (told, open) = l.split_once('|').unwrap_or((&l, ""));
                let steps = heard::meaning(told, open).unwrap_or_default();
                println!("{}", steps.iter().map(Step::in_short).collect::<Vec<_>>().join("; "));
            }
            Ok(())
        }
        ["log"] => {
            for e in log::read(&log::file()).iter().take(200) {
                let step = serde_json::to_string(&e.step).unwrap_or_default();
                // Seconds since 1970, as `date -d @…` takes them.
                println!("{}  {step}{}{}", e.at, if e.not.is_empty() { "" } else { "  " }, e.not);
            }
            Ok(())
        }
        ["log", "forget"] => log::forget(&log::file()).map_err(|e| e.to_string()),
        ["stop"] => one(&Request::Stop),
        ["listen"] => ask(&Request::Listen { hold: false }, as_json),
        ["tools"] => service_with(&["tools"]),
        ["hears"] => service_with(&["hears"]),
        ["hears", language] => service_with(&["hear", language]),
        ["hears", language, "off"] => service_with(&["deaf", language]),
        ["voice"] => service_with(&["voices"]),
        ["voice", language] => service_with(&["voice", language]),
        ["voice", language, "off"] => service_with(&["voiceless", language]),
        // Secrets are read from the input, so that no other program sees them in the list of what runs.
        ["connect", name] => manage("keep", name, "The key, which isn't shown anywhere else: "),
        ["client", name] => manage("keep-client", name, "The client secret: "),
        ["sign-in", name] => manage("sign-in", name, ""),
        ["sign-in", name, "code"] => manage("code", name, ""),
        ["disconnect", name] => manage("forget", name, ""),
        ["models", name] => manage("models", name, ""),
        ["understand", words @ ..] if !words.is_empty() => {
            // What a sentence means, without doing it.
            match iterum_kuroko::words::understand(&words.join(" ")) {
                Some(s) => s.iter().try_for_each(|s| serde_json::to_string(s).map(|t| println!("{t}")).map_err(|e| e.to_string())),
                None => Err("These words aren't known without a model.".into()),
            }
        }
        _ => return None,
    })
}

fn manage(what: &str, name: &str, question: &str) -> Result {
    use std::io::IsTerminal;
    if !question.is_empty() && std::io::stdin().is_terminal() {
        eprint!("{question}");
        // What is typed stays invisible, as for a password.
        let echo = |on: bool| std::process::Command::new("stty").arg(if on { "echo" } else { "-echo" }).status();
        let _ = echo(false);
        let r = service(what, name);
        let _ = echo(true);
        eprintln!();
        return r;
    }
    service(what, name)
}

fn service_with(args: &[&str]) -> Result {
    let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("iterum-kuroko"))).filter(|p| p.exists());
    match std::process::Command::new(beside.unwrap_or_else(|| "iterum-kuroko".into())).args(args).status() {
        Ok(s) if s.success() => Ok(()),
        Ok(_) => Err(String::new()),
        Err(e) => Err(format!("iterum-kuroko: {e}")),
    }
}

/// The service looks after the password store, and is also there when the assistant is off.
fn service(what: &str, name: &str) -> Result {
    service_with(&[what, name])
}

fn connect() -> std::result::Result<UnixStream, String> {
    UnixStream::connect(socket()).map_err(|_| "Kuroko isn't switched on.".to_string())
}

fn write(c: &mut UnixStream, r: &Request) -> Result {
    let t = serde_json::to_string(r).map_err(|e| e.to_string())?;
    c.write_all(format!("{t}\n").as_bytes()).map_err(|e| e.to_string())
}

fn one(r: &Request) -> Result {
    let mut c = connect()?;
    write(&mut c, r)?;
    let mut line = String::new();
    BufReader::new(c).read_line(&mut line).map_err(|e| e.to_string())?;
    match serde_json::from_str(&line) {
        Ok(Event::Error(e)) => Err(e),
        _ => Ok(()),
    }
}

/// Gives the work, and says what happens until it is finished.
fn ask(r: &Request, as_json: bool) -> Result {
    let mut c = connect()?;
    write(&mut c, &Request::Follow)?;
    write(&mut c, r)?;
    let mut lines = BufReader::new(c.try_clone().map_err(|e| e.to_string())?).lines();
    let mut wrong = None;
    while let Some(Ok(l)) = lines.next() {
        let Ok(e) = serde_json::from_str::<Event>(&l) else { continue };
        if as_json {
            println!("{l}");
        }
        // Of two things that are done at the same time, only what was asked for here.
        let is_behind = match r {
            Request::SayBehind(_) => true,
            Request::Say(t) => iterum_kuroko::words::behind(t).is_some(),
            _ => false,
        };
        let e = match (e, is_behind) {
            (Event::Behind(e), true) => *e,
            (Event::Behind(_), false) => continue,
            (e @ (Event::Question { .. } | Event::Error(_)), _) | (e, false) => e,
            _ => continue,
        };
        match e {
            Event::Done { answer, .. } if !answer.is_empty() && !as_json => println!("{answer}"),
            Event::Heard { text, done: true } if !as_json && matches!(r, Request::Listen { .. }) => eprintln!("\u{201c}{text}\u{201d}"),
            Event::Says(t) => {
                // A step that didn't work may have been done in another way. What it says at the end counts.
                wrong = None;
                if !as_json {
                    println!("{t}");
                }
            }
            Event::Failed { why, .. } => wrong = Some(why),
            Event::Error(e) => return Err(e),
            Event::Question { number, step, why } => {
                let what = serde_json::to_string(&step).unwrap_or_default();
                eprint!("{} {what}\nDo it? [y/N] ", why.words());
                let mut a = String::new();
                let _ = std::io::stdin().read_line(&mut a);
                let yes = matches!(a.trim().to_lowercase().as_str(), "y" | "yes" | "j" | "ja" | "s" | "sí" | "si");
                write(&mut c, &Request::Answer { question: number, yes })?;
            }
            Event::Finished { stopped } => {
                return match wrong {
                    Some(w) => Err(w),
                    None if stopped => Err("It was stopped.".into()),
                    None => Ok(()),
                };
            }
            _ => {}
        }
    }
    Err("Kuroko isn't there any more.".into())
}
