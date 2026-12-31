// SPDX-License-Identifier: GPL-3.0-or-later
//! Talks to `iterum-install`, which does all the work. The window itself never
//! runs with administrator rights.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};

use iterum_install::answers::Install;
use iterum_schema::{Component, Value};

fn command(args: &[&str]) -> Command {
    // The live user may do this without a password. On an installed system it asks for one,
    // and the installer isn't there anyway.
    let mut c = Command::new("sudo");
    c.args(["--non-interactive", "iterum-install"]).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    c
}

/// The answers as a file. They go through a pipe, so the password is never in the list of processes.
pub fn write(a: &Install) -> String {
    let mut text = String::from("install {\n");
    for (k, v) in a.values() {
        let v = match v {
            Value::Bool(b) => format!("#{b}"),
            Value::Int(n) => n.to_string(),
            Value::Text(t) => quote(&t),
            _ => continue,
        };
        text += &format!("    {k} {v}\n");
    }
    text + "}\n"
}

fn quote(t: &str) -> String {
    let mut out = String::from("\"");
    for c in t.chars() {
        match c {
            '"' => out += "\\\"",
            '\\' => out += "\\\\",
            '\n' => out += "\\n",
            c if c.is_control() => out += &format!("\\u{{{:x}}}", c as u32),
            c => out.push(c),
        }
    }
    out + "\""
}

fn start(args: &[&str], input: &str) -> Result<Child, String> {
    let mut child = command(args).spawn().map_err(|e| format!("The installer didn't start: {e}"))?;
    if let Some(mut i) = child.stdin.take() {
        i.write_all(input.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(child)
}

/// Runs a command that gives one answer.
pub fn ask(args: &[&str], input: &str) -> Result<String, String> {
    let out = start(args, input)?.wait_with_output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        return Ok(text);
    }
    // With --json the reason is in the output.
    let why = serde_json::from_str::<serde_json::Value>(text.lines().last().unwrap_or(""))
        .ok()
        .and_then(|v| v["failed"].as_str().map(String::from));
    Err(why.unwrap_or_else(|| String::from_utf8_lossy(&out.stderr).trim().to_string()))
}

/// Installs, and gives every message to `tell`. Runs until it is done.
pub fn install(a: &Install, mut tell: impl FnMut(serde_json::Value)) -> Result<(), String> {
    let mut child = start(&["run", "--answers", "-", "--yes", "--json"], &write(a))?;
    let mut last = None;
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) {
                last = Some(v.clone());
                tell(v);
            }
        }
    }
    let ok = child.wait().map_err(|e| e.to_string())?.success();
    match last {
        Some(v) if ok && v == "done" => Ok(()),
        Some(v) if v["failed"].is_string() => Err(v["failed"].as_str().unwrap_or("").into()),
        _ => {
            let mut why = String::new();
            if let Some(mut e) = child.stderr.take() {
                let _ = e.read_to_string(&mut why);
            }
            Err(format!("The installer stopped. {}", why.trim()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_survive_the_way_through_the_pipe() {
        let a = Install {
            full_name: "Zoë \"Z\" \\ Müller".into(),
            user: "zoe".into(),
            password: "a\"b\\c #true {} ü €".into(),
            partition: 3,
            encrypt: false,
            ..Install::default()
        };
        assert_eq!(iterum_install::answers::read(&write(&a)).unwrap(), a);
    }
}
