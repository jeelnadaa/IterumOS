// SPDX-License-Identifier: GPL-3.0-or-later
//! What this PC is, beside the logo. In our terminal `fetch` does the same.

use std::io::IsTerminal;

use iterum_components::Theme;
use iterum_schema::parse_color;
use iterum_system::load::{Sample, size};

/// The logo: a wide bar, a thin bar, a circle, and the amber square.
const LOGO: [&str; 5] = ["████ ██ ▟██▙", "████ ██ ▜██▛", "████ ██     ", "████ ██ ████", "████ ██ ████"];
/// The square is in the rows from here, after this many letters.
const SQUARE: (usize, usize) = (3, 8);

fn first_line(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_default().lines().next().unwrap_or("").trim().to_string()
}

fn system(text: &str) -> String {
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).map(|v| v.trim_matches('"').to_string());
    get("PRETTY_NAME").or_else(|| get("NAME")).unwrap_or_else(|| "Linux".into())
}

/// How long starting took, from what `systemd-analyze time` says.
fn started(text: &str) -> Option<String> {
    let after = text.lines().find(|l| l.contains(" = "))?.rsplit_once(" = ")?.1.trim();
    let mut seconds = 0.0;
    for part in after.split_whitespace() {
        let (n, unit) = part.split_at(part.find(|c: char| c.is_ascii_alphabetic())?);
        seconds += n.parse::<f64>().ok()?
            * match unit {
                "min" => 60.0,
                "s" => 1.0,
                "ms" => 0.001,
                _ => return None,
            };
    }
    Some(format!("in {seconds:.1} s"))
}

fn paint(c: &str, text: &str) -> String {
    let Some(c) = parse_color(c) else { return text.into() };
    let [r, g, b] = [c[0], c[1], c[2]].map(|v| (v * 255.0).round() as u8);
    format!("\x1b[38;2;{r};{g};{b}m{text}\x1b[0m")
}

pub fn run(json: bool) -> Result<(), String> {
    let theme: Theme = iterum_components::load().get();
    let memory = {
        let s = Sample::take();
        s.since(&s).memory
    };
    let user = std::env::var("USER").unwrap_or_else(|_| "you".into());
    let design = match theme.base.as_str() {
        "windows" => "Windows",
        "mac" => "Mac",
        "iterum" => "IterumOS",
        other => other,
    };
    let time = std::process::Command::new("systemd-analyze").arg("time").output().ok();
    let kernel = first_line("/proc/sys/kernel/osrelease");
    let mut facts = vec![
        ("System", system(&std::fs::read_to_string("/etc/os-release").unwrap_or_default())),
        ("Kernel", format!("Linux {}", kernel.split('-').next().unwrap_or(&kernel))),
        ("Design", design.to_string()),
    ];
    if let Some(t) = time.and_then(|t| started(&String::from_utf8_lossy(&t.stdout))) {
        facts.push(("Started", t));
    }
    facts.push(("Memory", format!("{} of {}", size(memory.used), size(memory.total))));
    let title = format!("{user}@{}", first_line("/proc/sys/kernel/hostname"));
    if json {
        let mut all: serde_json::Map<String, serde_json::Value> =
            facts.iter().map(|(k, v)| (k.to_lowercase(), v.as_str().into())).collect();
        all.insert("computer".into(), title.into());
        println!("{}", serde_json::Value::Object(all));
        return Ok(());
    }
    // Colours only for people. A file or another program gets plain text.
    let colors = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    let tint = |c: &str, t: &str| if colors { paint(c, t) } else { t.to_string() };
    // An accent from the wallpaper is known to the terminal, which writes it down for the prompt.
    let from_prompt = || {
        let t = std::fs::read_to_string(std::path::Path::new(&std::env::var_os("XDG_RUNTIME_DIR")?).join("iterum-prompt")).ok()?;
        let n: Vec<u8> = t.split_whitespace().next()?.split(';').skip(2).filter_map(|n| n.parse().ok()).collect();
        (n.len() == 3).then(|| format!("#{:02X}{:02X}{:02X}", n[0], n[1], n[2]))
    };
    let own = parse_color(&theme.accent).map(|_| theme.accent.clone());
    let accent = own.or_else(from_prompt).unwrap_or_else(|| "#F2B01E".into());
    let mut lines = vec![if colors { format!("\x1b[1m{title}\x1b[0m") } else { title }];
    lines.extend(facts.iter().map(|(k, v)| format!("{} {v}", tint(&accent, &format!("{k:<9}")))));
    if colors {
        lines.push(["#FF6B62", "#F2B01E", "#57D9A3", "#4A8DFF", "#A970FF", "#FF4F8B"].map(|c| paint(c, "●")).join(" "));
    }
    if colors {
        println!();
    }
    let top = lines.len().saturating_sub(LOGO.len()) / 2;
    for i in 0..lines.len().max(LOGO.len() + top) {
        let art = match i.checked_sub(top).filter(|n| *n < LOGO.len()) {
            Some(n) => {
                let bars: String = LOGO[n].chars().take(SQUARE.1).collect();
                let rest: String = LOGO[n].chars().skip(SQUARE.1).collect();
                bars + &if n >= SQUARE.0 { tint("#F2B01E", &rest) } else { rest }
            }
            None => " ".repeat(LOGO[0].chars().count()),
        };
        println!("{}", format!(" {art}   {}", lines.get(i).map_or("", String::as_str)).trim_end());
    }
    if colors {
        println!();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_times_are_read() {
        assert_eq!(system("NAME=\"Arch Linux\"\nPRETTY_NAME=\"IterumOS 1.0\"\n"), "IterumOS 1.0");
        assert_eq!(system("NAME=\"Arch Linux\""), "Arch Linux");
        assert_eq!(system(""), "Linux");
        let t = "Startup finished in 1.2s (kernel) + 2.9s (userspace) = 4.123s \ngraphical.target reached after 2.8s in userspace.";
        assert_eq!(started(t).as_deref(), Some("in 4.1 s"));
        assert_eq!(started("Startup finished in 3s + 1min = 1min 2.5s").as_deref(), Some("in 62.5 s"));
        assert_eq!(started("Bootup is not yet finished"), None);
    }

    #[test]
    fn the_logo_is_straight() {
        assert!(LOGO.iter().all(|l| l.chars().count() == 12), "{LOGO:?}");
    }
}
