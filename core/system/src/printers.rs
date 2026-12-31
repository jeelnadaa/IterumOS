// SPDX-License-Identifier: GPL-3.0-or-later
//! Printers, through CUPS. Those of today need no driver: they are found on the network or the cable by
//! themselves, and every program can print on them at once.

use std::process::{Command, Stdio};

use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    #[default]
    Ready,
    Printing,
    /// Something is wrong, or the user paused it.
    Stopped,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Printer {
    pub id: String,
    pub name: String,
    pub model: String,
    pub state: State,
    /// Found by itself and not kept. It is there as long as it is switched on.
    pub nearby: bool,
    pub standard: bool,
    /// Such as "out of paper", in words.
    pub problem: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Job {
    pub id: String,
    pub printer: String,
    pub who: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Printers {
    pub printers: Vec<Printer>,
    pub jobs: Vec<Job>,
}

pub type Done<T = ()> = Result<T, String>;

fn tool(program: &str, args: &[&str]) -> Done<String> {
    // A printer that is switched off can keep these waiting for a very long time.
    let out = Command::new("timeout")
        .args(["20", program])
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let why = String::from_utf8_lossy(&out.stderr);
    let why = why.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("the printer doesn't answer");
    Err(why.split_once(": ").map_or(why, |(_, w)| w).to_string())
}

/// `printer-info='Laser 9' printer-state=3 …`: values with spaces are in quotes, and `\` protects a sign.
fn options(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut c = text.trim().chars().peekable();
    while c.peek().is_some() {
        let mut key = String::new();
        while let Some(x) = c.next_if(|x| *x != '=' && !x.is_whitespace()) {
            key.push(x);
        }
        let mut value = String::new();
        if c.next_if_eq(&'=').is_some() {
            let quote = c.next_if(|x| matches!(x, '\'' | '"'));
            while let Some(x) = c.next() {
                match x {
                    '\\' => value.extend(c.next()),
                    x if Some(x) == quote => break,
                    x if quote.is_none() && x.is_whitespace() => break,
                    x => value.push(x),
                }
            }
        }
        while c.next_if(|x| x.is_whitespace()).is_some() {}
        if key.is_empty() {
            c.next();
        } else {
            out.push((key, value));
        }
    }
    out
}

/// What a printer says about itself, such as `media-empty-error,toner-low-warning`.
fn problem(reasons: &str) -> String {
    let known = [
        ("media-empty", "No paper"),
        ("media-needed", "No paper"),
        ("media-jam", "Paper is stuck"),
        ("toner-empty", "No toner"),
        ("marker-supply-empty", "No ink"),
        ("toner-low", "Little toner left"),
        ("marker-supply-low", "Little ink left"),
        ("cover-open", "A door is open"),
        ("door-open", "A door is open"),
        ("offline", "Not reachable"),
        ("connecting-to-device", "Not reachable"),
        ("paused", "Paused"),
    ];
    let all: Vec<&str> = known.iter().filter(|(k, _)| reasons.contains(k)).map(|(_, w)| *w).collect();
    let mut one: Vec<&str> = Vec::new();
    for w in all {
        if !one.contains(&w) {
            one.push(w);
        }
    }
    one.join(", ")
}

/// `Office permanent ipp://…` or `Laser_9 network none ipps://…`
fn list(text: &str, standard: &str) -> Vec<Printer> {
    text.lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            let id = w.next()?.to_string();
            let nearby = matches!(w.next(), Some("network" | "temporary"));
            Some(Printer { name: id.replace('_', " "), standard: id == standard, nearby, id, ..Printer::default() })
        })
        .collect()
}

fn fill(p: &mut Printer, text: &str) {
    for (k, v) in options(text) {
        match k.as_str() {
            "printer-info" if !v.trim().is_empty() => p.name = v,
            "printer-make-and-model" => p.model = v,
            "printer-state" => {
                p.state = match v.as_str() {
                    "4" => State::Printing,
                    "5" => State::Stopped,
                    _ => State::Ready,
                }
            }
            "printer-state-reasons" => p.problem = problem(&v),
            _ => {}
        }
    }
}

/// `Office-12  ada  40960  Thu 31 Dec 2026`
fn jobs(text: &str) -> Vec<Job> {
    text.lines()
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            let (printer, number) = w.first()?.rsplit_once('-')?;
            number.parse::<u32>().ok()?;
            Some(Job { id: w[0].into(), printer: printer.into(), who: (*w.get(1)?).into(), bytes: w.get(2)?.parse().unwrap_or(0) })
        })
        .collect()
}

/// The one that is used when nobody says which, or nothing.
fn standard() -> String {
    // "system default destination: Office", or a sentence that there is none.
    let said = tool("lpstat", &["-d"]).unwrap_or_default();
    said.trim().rsplit_once(": ").map_or(String::new(), |(_, n)| n.trim().to_string())
}

pub fn read() -> Done<Printers> {
    let all = tool("lpstat", &["-l", "-e"])?;
    let mut printers = list(&all, &standard());
    for p in &mut printers {
        if let Ok(t) = tool("lpoptions", &["-p", &p.id]) {
            fill(p, &t);
        }
    }
    printers.sort_by_key(|p| (!p.standard, p.nearby, p.name.to_lowercase()));
    // Without any job this is empty, and without any printer an error.
    Ok(Printers { jobs: jobs(&tool("lpstat", &["-o"]).unwrap_or_default()), printers })
}

impl Printers {
    /// By a part of its name.
    pub fn find(&self, name: &str) -> Done<&Printer> {
        let n = name.trim().to_lowercase();
        let same = |p: &&Printer| p.id.to_lowercase() == n || p.name.to_lowercase() == n;
        if let Some(p) = self.printers.iter().find(same) {
            return Ok(p);
        }
        let hits: Vec<&Printer> = self.printers.iter().filter(|p| !n.is_empty() && p.name.to_lowercase().contains(&n)).collect();
        match hits.as_slice() {
            [one] => Ok(one),
            [] => Err(format!("There is no printer \"{name}\". See: iterumctl printers")),
            _ => Err(format!("Several fit: {}", hits.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", "))),
        }
    }
}

pub fn choose(p: &Printer) -> Done {
    tool("lpoptions", &["-d", &p.id]).map(|_| ())
}

pub fn print(p: &Printer, file: &str) -> Done<String> {
    tool("lp", &["-d", &p.id, "--", file]).map(|t| t.split_whitespace().find(|w| w.contains('-')).unwrap_or("").to_string())
}

pub fn test_page(p: &Printer) -> Done<String> {
    print(p, "/usr/share/cups/data/default-testpage.pdf")
}

pub fn cancel(job: &str) -> Done {
    if !job.rsplit_once('-').is_some_and(|(_, n)| n.parse::<u32>().is_ok()) {
        return Err(format!("\"{job}\" isn't a job. See: iterumctl printers"));
    }
    tool("cancel", &[job]).map(|_| ())
}

/// Goes on after a problem was solved.
pub fn resume(p: &Printer) -> Done {
    tool("cupsenable", &[&p.id]).map(|_| ())
}

pub fn remove(p: &Printer) -> Done {
    if p.nearby {
        return Err("It was found by itself and is gone when it is switched off.".into());
    }
    tool("lpadmin", &["-x", &p.id]).map(|_| ())
}

/// For one that isn't found by itself, such as in another part of the network: by its address.
pub fn add(name: &str, address: &str) -> Done {
    let id: String = name.trim().chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).take(100).collect();
    if id.trim_matches(['_', '-']).is_empty() {
        return Err("The printer needs a name.".into());
    }
    let address = address.trim();
    let whole = if address.contains("://") { address.to_string() } else { format!("ipp://{address}/ipp/print") };
    let fine = ["ipp://", "ipps://", "socket://", "lpd://"].iter().any(|k| whole.starts_with(k))
        && !address.is_empty()
        && !whole.contains(char::is_whitespace);
    if !fine {
        return Err(format!("\"{address}\" isn't an address such as 192.168.1.20 or ipp://printer.local/ipp/print."));
    }
    tool("lpadmin", &["-p", &id, "-D", name.trim(), "-E", "-v", &whole, "-m", "everywhere"])?;
    // CUPS leaves it open which one is used always, and then every program chooses for itself.
    if standard().is_empty() {
        tool("lpoptions", &["-d", &id])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answers_of_cups_are_read() {
        let mut p = list(
            "Office permanent ipp://localhost/printers/Office ipp://10.0.0.9/ipp/print\nLaser_9_Hall network none ipps://Laser%209._ipps._tcp.local/\n",
            "Office",
        );
        assert_eq!(
            p.iter().map(|p| (p.name.as_str(), p.nearby, p.standard)).collect::<Vec<_>>(),
            [("Office", false, true), ("Laser 9 Hall", true, false)]
        );
        fill(
            &mut p[0],
            "copies=1 printer-info='Ada\\'s office' printer-make-and-model='Acme Laser 9' printer-state=5 printer-state-reasons=media-empty-error,toner-low-warning printer-type=4",
        );
        assert_eq!((p[0].name.as_str(), p[0].model.as_str(), p[0].state), ("Ada's office", "Acme Laser 9", State::Stopped));
        assert_eq!(p[0].problem, "No paper, Little toner left");
        let j = jobs("Office-12               ada          40960   Thu Dec 31 20:42:19 2026\nLaser_9_Hall-3 bob 1 x\nnonsense\n");
        assert_eq!(
            j.iter().map(|j| (j.id.as_str(), j.printer.as_str(), j.who.as_str(), j.bytes)).collect::<Vec<_>>(),
            [("Office-12", "Office", "ada", 40960), ("Laser_9_Hall-3", "Laser_9_Hall", "bob", 1)]
        );
        assert!(list("", "").is_empty() && jobs("").is_empty());
    }

    #[test]
    fn values_in_every_form() {
        let o = |t: &str| options(t);
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(
            o("a=1 b='x y' c d=\"e'f\" g=h\\ i"),
            [pair("a", "1"), pair("b", "x y"), pair("c", ""), pair("d", "e'f"), pair("g", "h i")]
        );
        assert_eq!(o("a='open"), [pair("a", "open")]);
        assert!(o("").is_empty() && o("  ").is_empty() && o("=x").len() <= 1);
    }

    #[test]
    fn printers_are_found_by_a_part_of_their_name() {
        let named = |n: &str| Printer { id: n.replace(' ', "_"), name: n.into(), ..Default::default() };
        let all = Printers { printers: vec![named("Laser hall"), named("Laser office"), named("Ink")], jobs: vec![] };
        assert_eq!(all.find("ink").unwrap().name, "Ink");
        assert_eq!(all.find("Laser_hall").unwrap().name, "Laser hall");
        assert!(all.find("laser").unwrap_err().contains("Several") && all.find("x").is_err() && all.find("").is_err());
    }

    #[test]
    fn addresses_and_jobs_are_checked_before_anything_runs() {
        for (n, a) in [("", "1.2.3.4"), ("x", ""), ("x", "file:///etc/passwd"), ("x", "a b"), ("--", "1.2.3.4")] {
            assert!(add(n, a).is_err(), "{n:?} {a:?}");
        }
        assert!(cancel("-a").is_err() && cancel("all").is_err() && cancel("Office-x").is_err());
    }
}
