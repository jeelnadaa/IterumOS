// SPDX-License-Identifier: GPL-3.0-or-later
//! What a child may use, and how long (SPEC section 4, "People"). Only an administrator changes it.
//!
//! * Time: once a minute `iter people tick` counts whoever uses the PC. When the time is over the screen locks, and the
//!   password opens it again only when there is time. Nothing is closed, so nothing that was made is lost. A session
//!   that doesn't lock, because somebody started another desktop, ends after two minutes.
//! * Websites: names are looked up at a service that knows no sites for adults and no malware. It is a small server on
//!   this PC, and the kernel sends the questions of this person there, whatever program asks.
//! * Programs: the files of a program can't be opened by this person. Every update would give them new files, so it is
//!   done again after each.
//!
//! What it can't do: somebody who brings a program of their own on a stick can run it, and a VPN goes around the filter.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::people::person;
use crate::system::{Done, Root, run};

const FOLDER: &str = "/etc/iterum/limits";
const USED: &str = "/var/lib/iterum/time";
const TIMER: &str = "iterum-limits.timer";
const NAMES: &str = "iterum-family-names.service";
const TABLE: &str = "/etc/iterum/family-names.nft";
/// Where the small server for names listens.
const PORT: u16 = 5354;
/// How long a session may stay open after its time, for one that doesn't lock.
const GRACE: u32 = 2;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    /// Minutes a day, from Monday to Friday.
    pub day: Option<u32>,
    /// On Saturday and Sunday. Without it, as on the other days.
    pub weekend: Option<u32>,
    /// From when to when, as minutes after midnight.
    pub hours: Option<(u32, u32)>,
    /// Only websites that are fit for children.
    pub family: bool,
    /// Programs that can't be opened, by the name of their package or their id at Flathub.
    pub blocked: Vec<String>,
}

/// What was used today.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Used {
    pub date: String,
    pub minutes: u32,
    /// Given for today only.
    pub extra: u32,
    /// Since how many minutes it should have been locked.
    pub over: u32,
}

/// The time in the place where the PC is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Now {
    /// Such as 2027-01-02.
    pub date: String,
    /// 1 is Monday, 7 is Sunday.
    pub weekday: u32,
    pub minute: u32,
}

impl Now {
    pub fn read() -> Done<Self> {
        let t = run("date", &["+%Y-%m-%d %u %H %M"])?;
        let w: Vec<&str> = t.split_whitespace().collect();
        let n = |i: usize| w.get(i).and_then(|x| x.parse::<u32>().ok()).ok_or("The clock can't be read.");
        Ok(Self { date: (*w.first().unwrap_or(&"")).into(), weekday: n(1)?, minute: n(2)? * 60 + n(3)? })
    }
}

/// How long somebody may still use the PC.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Left {
    Free,
    Minutes(u32),
    /// It is used up for today.
    Used,
    /// Not at this hour. From when on it is allowed, as minutes after midnight.
    NotNow(u32),
}

pub fn clock(minute: u32) -> String {
    format!("{}:{:02}", minute / 60, minute % 60)
}

impl Left {
    pub fn is_over(&self) -> bool {
        matches!(self, Self::Used | Self::NotNow(_))
    }

    /// What the person reads.
    pub fn words(&self) -> String {
        match self {
            Self::Free => "No limit.".into(),
            Self::Minutes(m) => format!("{m} minutes left today."),
            Self::Used => "The time for today is used up.".into(),
            Self::NotNow(from) => format!("The PC can be used again from {}", clock(*from)),
        }
    }
}

impl Limits {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn left(&self, used: &Used, now: &Now) -> Left {
        let extra = if used.date == now.date { used.extra } else { 0 };
        let mut left = Left::Free;
        if let Some((from, to)) = self.hours {
            // Extra time may also go past the evening.
            let to = to + extra;
            if now.minute < from || now.minute >= to {
                return Left::NotNow(from);
            }
            left = Left::Minutes(to - now.minute);
        }
        let most = if now.weekday > 5 { self.weekend.or(self.day) } else { self.day };
        if let Some(most) = most {
            let gone = if used.date == now.date { used.minutes } else { 0 };
            let still = (most + extra).saturating_sub(gone);
            if still == 0 {
                return Left::Used;
            }
            left = match left {
                Left::Minutes(m) => Left::Minutes(m.min(still)),
                _ => Left::Minutes(still),
            };
        }
        left
    }
}

pub fn of(root: &Root, id: &str) -> Limits {
    read(root, &format!("{FOLDER}/{id}.json"))
}

pub fn used(root: &Root, id: &str) -> Used {
    read(root, &format!("{USED}/{id}.json"))
}

/// The name comes from PAM or a command and becomes a part of a path.
fn read<T: Default + for<'a> Deserialize<'a>>(root: &Root, path: &str) -> T {
    if path.contains("..") {
        return T::default();
    }
    root.read(path).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write(root: &Root, path: &str, v: &impl Serialize) -> Done {
    root.write(path, &serde_json::to_string_pretty(v).map_err(|e| e.to_string())?)
}

/// Everybody with limits.
pub fn all(root: &Root) -> Vec<(String, Limits)> {
    let names = std::fs::read_dir(root.at(FOLDER)).into_iter().flatten().flatten();
    let mut all: Vec<_> = names
        .filter_map(|f| f.file_name().to_str()?.strip_suffix(".json").map(String::from))
        .map(|id| (id.clone(), of(root, &id)))
        .filter(|(_, l)| !l.is_empty())
        .collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all
}

/// `90`, `1h30m`, `2h` or `45m`, as minutes.
pub fn span(t: &str) -> Done<u32> {
    let bad = || format!("\"{t}\" is no time such as 90m or 1h30m.");
    let (mut sum, mut number) = (0u32, String::new());
    for c in t.trim().chars() {
        match c {
            '0'..='9' => number.push(c),
            'h' | 'm' => {
                let n: u32 = std::mem::take(&mut number).parse().map_err(|_| bad())?;
                sum += n.min(1440) * if c == 'h' { 60 } else { 1 };
            }
            _ => return Err(bad()),
        }
    }
    if !number.is_empty() {
        sum += number.parse::<u32>().map_err(|_| bad())?.min(1440);
    }
    if t.trim().is_empty() || sum > 1440 { Err(bad()) } else { Ok(sum) }
}

/// `7:00-20:30`, as minutes after midnight.
pub fn hours(t: &str) -> Done<(u32, u32)> {
    let bad = || format!("\"{t}\" isn't written like 7:00-20:30.");
    let one = |t: &str| {
        let (h, m) = t.trim().split_once(':').ok_or_else(bad)?;
        let (h, m): (u32, u32) = (h.parse().map_err(|_| bad())?, m.parse().map_err(|_| bad())?);
        if m < 60 && h * 60 + m <= 1440 { Ok(h * 60 + m) } else { Err(bad()) }
    };
    let (from, to) = t.split_once('-').ok_or_else(bad)?;
    let (from, to) = (one(from)?, one(to)?);
    if from < to { Ok((from, to)) } else { Err(bad()) }
}

/// Reads the words behind `iter people limit NAME` on top of what is there.
pub fn change(mut l: Limits, words: &[&str]) -> Done<Limits> {
    let mut i = 0;
    while i < words.len() {
        let value = || words.get(i + 1).copied().ok_or_else(|| format!("After {} something is missing.", words[i]));
        let none = |v: &str| v == "off";
        match words[i] {
            "day" => l.day = if none(value()?) { None } else { Some(span(value()?)?) },
            "weekend" => l.weekend = if none(value()?) { None } else { Some(span(value()?)?) },
            "hours" => l.hours = if none(value()?) { None } else { Some(hours(value()?)?) },
            "websites" => {
                l.family = match value()? {
                    "family" => true,
                    "all" => false,
                    v => return Err(format!("Websites can be family or all, not \"{v}\".")),
                }
            }
            "block" => {
                let v = value()?.to_string();
                if !l.blocked.contains(&v) {
                    l.blocked.push(v);
                }
            }
            "allow" => {
                let v = value()?;
                l.blocked.retain(|b| b != v);
            }
            w => return Err(format!("\"{w}\" isn't known. There are: day, weekend, hours, websites, block, allow.")),
        }
        i += 2;
    }
    Ok(l)
}

/// Sets the limits of somebody, or takes them away when they are empty. Needs to be root.
pub fn set(root: &Root, id: &str, new: &Limits) -> Done {
    if person(root, id)?.admin && !new.is_empty() {
        return Err("An administrator can change every limit, so none would hold. Take away that right first.".into());
    }
    let old = of(root, id);
    for p in &new.blocked {
        if !p.chars().all(|c| c.is_ascii_alphanumeric() || "-_.+@".contains(c)) || p.starts_with('-') || p.is_empty() {
            return Err(format!("\"{p}\" is no name of a program."));
        }
    }
    let real = root.0 == std::path::Path::new("/");
    // First what can fail. Otherwise a limit that can't hold would be written down, and stand in the way of all others.
    if real {
        let fresh: Vec<&String> = new.blocked.iter().filter(|p| !old.blocked.contains(p)).collect();
        for (i, p) in fresh.iter().enumerate() {
            if let Err(e) = close(p, id, true) {
                for p in &fresh[..i] {
                    let _ = close(p, id, false);
                }
                return Err(e);
            }
        }
    }
    let path = format!("{FOLDER}/{id}.json");
    if new.is_empty() {
        let _ = std::fs::remove_file(root.at(&path));
    } else {
        write(root, &path, new)?;
    }
    if real {
        for p in old.blocked.iter().filter(|p| !new.blocked.contains(p)) {
            close(p, id, false)?;
        }
        if old.family && !new.family {
            names(id, false)?;
        }
        apply(root)?;
    }
    Ok(())
}

/// More time, only for today.
pub fn more(root: &Root, id: &str, minutes: u32, now: &Now) -> Done {
    person(root, id)?;
    let mut u = today(used(root, id), now);
    u.extra = (u.extra + minutes).min(1440);
    write(root, &format!("{USED}/{id}.json"), &u)
}

fn today(u: Used, now: &Now) -> Used {
    if u.date == now.date { u } else { Used { date: now.date.clone(), ..Used::default() } }
}

/// What to do with a session after this minute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Nothing,
    Lock,
    End,
}

/// Counts one minute of somebody, whose screen is open or `locked`.
pub fn count(l: &Limits, u: Used, now: &Now, locked: bool) -> (Used, Act) {
    let mut u = today(u, now);
    if !l.left(&u, now).is_over() && !locked {
        u.minutes += 1;
    }
    if !l.left(&u, now).is_over() || locked {
        u.over = 0;
        return (u, Act::Nothing);
    }
    u.over += 1;
    let act = if u.over > GRACE { Act::End } else { Act::Lock };
    (u, act)
}

#[derive(Deserialize)]
struct Session {
    session: String,
    user: String,
}

/// Once a minute, started by the timer. Needs to be root.
pub fn tick(root: &Root) -> Done {
    let limited = all(root);
    let now = Now::read()?;
    let sessions: Vec<Session> =
        serde_json::from_str(&run("loginctl", &["list-sessions", "--json=short"])?).map_err(|e| format!("loginctl: {e}"))?;
    for (id, l) in limited.iter().filter(|(_, l)| l.day.is_some() || l.weekend.is_some() || l.hours.is_some()) {
        let mine: Vec<(String, bool)> = sessions
            .iter()
            .filter(|s| s.user == *id)
            .filter_map(|s| {
                let (person, active, locked) = crate::system::session(&s.session)?;
                (person && active).then(|| (s.session.clone(), locked))
            })
            .collect();
        // Two at the same time are still one person.
        let Some((_, locked)) = mine.iter().min_by_key(|m| m.1) else { continue };
        let (u, act) = count(l, used(root, id), &now, *locked);
        write(root, &format!("{USED}/{id}.json"), &u)?;
        for (s, _) in mine.iter().filter(|m| !m.1) {
            match act {
                Act::Nothing => {}
                Act::Lock => drop(run("loginctl", &["lock-session", s])?),
                Act::End => drop(run("loginctl", &["terminate-session", s])?),
            }
        }
    }
    Ok(())
}

/// The files and folders of a program that have to be closed.
fn files(program: &str) -> Vec<PathBuf> {
    let flat = PathBuf::from("/var/lib/flatpak/app").join(program);
    if program.contains('.') && flat.is_dir() {
        return vec![flat];
    }
    let listed = run("pacman", &["--query", "--list", "--quiet", program]).unwrap_or_default();
    listed
        .lines()
        .filter(|l| ["/usr/bin/", "/usr/local/bin/", "/usr/games/"].iter().any(|d| l.starts_with(d)) && !l.ends_with('/'))
        .filter_map(|l| std::fs::canonicalize(l).ok())
        .collect()
}

/// Closes a program for one person, or opens it again.
fn close(program: &str, id: &str, on: bool) -> Done {
    for f in files(program) {
        let path = f.to_string_lossy();
        let who = if on { format!("u:{id}:---") } else { format!("u:{id}") };
        run("setfacl", &[if on { "--modify" } else { "--remove" }, &who, &path]).map_err(|e| {
            if e.ends_with("Operation not supported") {
                "Programs can't be closed for somebody on a system that runs from a USB stick. On an installed one they can.".into()
            } else {
                e
            }
        })?;
    }
    Ok(())
}

/// The rule for the kernel: what these people ask for by name goes to our small server.
fn table(ids: &[u32]) -> String {
    let who = ids.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
    let rule = if ids.is_empty() {
        String::new()
    } else {
        // DNS over TLS would go past it. Programs then take the usual way.
        format!(
            "    chain names {{\n        type nat hook output priority -110;\n        meta skuid {{ {who} }} udp dport 53 redirect to :{PORT}\n        meta skuid {{ {who} }} tcp dport 53 redirect to :{PORT}\n    }}\n    chain others {{\n        type filter hook output priority 0;\n        meta skuid {{ {who} }} tcp dport 853 reject\n    }}\n"
        )
    };
    format!("table inet iterum_family\ndelete table inet iterum_family\ntable inet iterum_family {{\n{rule}}}\n")
}

/// The system's own server for names answers for everybody. Who is closed out of it asks by themselves, and that question
/// the kernel can send elsewhere.
pub fn apply_names(root: &Root) -> Done {
    all(root).iter().filter(|(_, l)| l.family).try_for_each(|(id, _)| names(id, true))
}

fn names(id: &str, closed: bool) -> Done {
    let socket = "/run/systemd/resolve/io.systemd.Resolve";
    if !std::path::Path::new(socket).exists() {
        return Ok(());
    }
    let who = if closed { format!("u:{id}:---") } else { format!("u:{id}") };
    run("setfacl", &[if closed { "--modify" } else { "--remove" }, &who, socket]).map(drop)
}

/// Puts everything in place as the files say. Needs to be root.
pub fn apply(root: &Root) -> Done {
    let all = all(root);
    let passwd = root.read("/etc/passwd").unwrap_or_default();
    let number = |id: &str| passwd.lines().find(|l| l.split(':').next() == Some(id))?.split(':').nth(2)?.parse::<u32>().ok();
    let family: Vec<u32> = all.iter().filter(|(_, l)| l.family).filter_map(|(id, _)| number(id)).collect();
    root.write(TABLE, &table(&family))?;
    let switch = |unit: &str, on: bool| run("systemctl", &[if on { "enable" } else { "disable" }, "--now", unit]).map(drop);
    apply_names(root)?;
    switch(NAMES, !family.is_empty())?;
    run("nft", &["--file", TABLE])?;
    for (id, l) in &all {
        for p in &l.blocked {
            close(p, id, true)?;
        }
    }
    switch(TIMER, all.iter().any(|(_, l)| l.day.is_some() || l.weekend.is_some() || l.hours.is_some()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(weekday: u32, time: &str) -> Now {
        let (h, m) = time.split_once(':').unwrap();
        Now { date: format!("2027-01-0{weekday}"), weekday, minute: h.parse::<u32>().unwrap() * 60 + m.parse::<u32>().unwrap() }
    }

    fn limits(words: &str) -> Limits {
        change(Limits::default(), &words.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>()).unwrap()
    }

    #[test]
    fn words_become_limits() {
        let l = limits("day 1h30m weekend 180 hours 7:00-20:30 websites family block steam block steam block org.x.Game");
        assert_eq!((l.day, l.weekend, l.hours, l.family), (Some(90), Some(180), Some((420, 1230)), true));
        assert_eq!(l.blocked, ["steam", "org.x.Game"]);
        let l = change(l, &["day", "off", "allow", "steam", "websites", "all"]).unwrap();
        assert_eq!((l.day, l.family, l.blocked.len()), (None, false, 1));
        for bad in ["day", "day soon", "day 25h", "hours 20:00-7:00", "hours 7-20", "websites some", "what 1"] {
            assert!(change(Limits::default(), &bad.split(' ').collect::<Vec<_>>()).is_err(), "{bad}");
        }
        assert_eq!((span("2h").unwrap(), span("45m").unwrap(), span("0").unwrap()), (120, 45, 0));
    }

    #[test]
    fn time_runs_out() {
        let l = limits("day 60 weekend 120 hours 7:00-20:00");
        let none = Used::default();
        assert_eq!(l.left(&none, &at(1, "12:00")), Left::Minutes(60));
        assert_eq!(l.left(&none, &at(6, "12:00")), Left::Minutes(120));
        assert_eq!(l.left(&none, &at(1, "19:45")), Left::Minutes(15), "the evening comes first");
        assert_eq!((l.left(&none, &at(1, "6:59")), l.left(&none, &at(1, "20:00"))), (Left::NotNow(420), Left::NotNow(420)));
        let u = Used { date: "2027-01-01".into(), minutes: 60, ..none };
        assert_eq!(l.left(&u, &at(1, "12:00")), Left::Used);
        assert_eq!(l.left(&u, &at(2, "12:00")), Left::Minutes(60), "a new day");
        let u = Used { extra: 30, ..u };
        assert_eq!((l.left(&u, &at(1, "12:00")), l.left(&u, &at(1, "20:10"))), (Left::Minutes(30), Left::Minutes(20)));
        assert_eq!(limits("websites family").left(&u, &at(1, "3:00")), Left::Free);
    }

    #[test]
    fn a_minute_is_counted_and_then_it_locks() {
        let l = limits("day 2");
        let now = at(1, "12:00");
        let (u, a) = count(&l, Used::default(), &now, false);
        assert_eq!((u.minutes, a), (1, Act::Nothing));
        assert_eq!(count(&l, u.clone(), &now, true).0.minutes, 1, "a locked screen costs nothing");
        let (u, a) = count(&l, u, &now, false);
        assert_eq!((u.minutes, a), (2, Act::Lock), "the last minute is over");
        let (v, a) = count(&l, u.clone(), &now, true);
        assert_eq!((v.over, a), (0, Act::Nothing), "it did lock");
        let (u, a) = count(&l, u, &now, false);
        assert_eq!(a, Act::Lock);
        let (_, a) = count(&l, u, &now, false);
        assert_eq!(a, Act::End, "it doesn't lock, so it ends");
    }

    #[test]
    fn only_who_has_them_and_never_an_administrator() {
        let r = Root(std::env::temp_dir().join(format!("iter-limits-{}", std::process::id())));
        r.write("/etc/passwd", "ada:x:1000:1000:Ada:/home/ada:/usr/bin/bash\nkim:x:1001:1001:Kim:/home/kim:/usr/bin/bash\n").unwrap();
        r.write("/etc/group", "wheel:x:998:ada\n").unwrap();
        let l = limits("day 60 block steam");
        assert!(set(&r, "ada", &l).unwrap_err().contains("administrator"));
        assert!(set(&r, "bob", &l).is_err() && set(&r, "../kim", &l).is_err());
        assert!(set(&r, "kim", &Limits { blocked: vec!["--remove-all".into()], ..l.clone() }).is_err());
        set(&r, "kim", &l).unwrap();
        assert_eq!(all(&r), [("kim".to_string(), l.clone())]);
        let now = at(1, "12:00");
        more(&r, "kim", 15, &now).unwrap();
        more(&r, "kim", 15, &now).unwrap();
        assert_eq!(l.left(&used(&r, "kim"), &now), Left::Minutes(90));
        set(&r, "kim", &Limits::default()).unwrap();
        assert!(all(&r).is_empty());
        assert!(of(&r, "../../etc/passwd").is_empty());
        std::fs::remove_dir_all(r.0).unwrap();
    }

    #[test]
    fn the_rule_names_only_them() {
        let t = table(&[1001, 1003]);
        assert!(t.contains("meta skuid { 1001, 1003 } udp dport 53 redirect to :5354"), "{t}");
        assert!(!table(&[]).contains("skuid"));
    }
}
