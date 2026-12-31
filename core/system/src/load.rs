// SPDX-License-Identifier: GPL-3.0-or-later
//! Processor, memory, disks, network and processes, from `/proc`.
//!
//! The kernel counts from the start of the PC, so use is the difference of two
//! [`Sample`]s.

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use serde::Serialize;

/// Everything the kernel says at one moment.
#[derive(Clone, Debug)]
pub struct Sample {
    at: Instant,
    /// Busy and all time of the whole processor, then of each core.
    cores: Vec<(u64, u64)>,
    memory: Memory,
    /// Bytes read and written on real disks.
    disk: (u64, u64),
    /// Bytes received and sent, without the PC talking to itself.
    network: (u64, u64),
    processes: HashMap<u32, Raw>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Memory {
    pub total: u64,
    /// Without what the kernel would give back at once, such as cached files.
    pub used: u64,
    pub cached: u64,
    pub swap_total: u64,
    pub swap_used: u64,
}

#[derive(Clone, Debug, PartialEq)]
struct Raw {
    parent: u32,
    name: String,
    ticks: u64,
    started: u64,
    memory: u64,
    disk: u64,
    user: u32,
    state: char,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Process {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
    pub command: String,
    pub user: u32,
    /// Percent of the whole processor.
    pub cpu: f64,
    /// Bytes that only this process uses, as well as the kernel can tell.
    pub memory: u64,
    /// Bytes read and written each second. Only known for one's own processes.
    pub disk: u64,
    pub stopped: bool,
}

/// How busy the PC was between two samples.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Load {
    pub cpu: f64,
    pub cores: Vec<f64>,
    pub memory: Memory,
    /// Bytes each second.
    pub disk_read: u64,
    pub disk_write: u64,
    pub received: u64,
    pub sent: u64,
    pub processes: Vec<Process>,
}

fn stat_line(line: &str) -> Option<(u64, u64)> {
    let n: Vec<u64> = line.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
    // user nice system idle iowait irq softirq steal. The two after it are part of "user" already.
    let all: u64 = n.iter().take(8).sum();
    let idle = n.get(3)? + n.get(4)?;
    Some((all - idle, all))
}

fn memory(text: &str) -> Memory {
    let get = |name: &str| {
        text.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(':')?.split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0)
            * 1024
    };
    let total = get("MemTotal");
    Memory {
        total,
        used: total.saturating_sub(get("MemAvailable")),
        cached: get("Cached") + get("SReclaimable"),
        swap_total: get("SwapTotal"),
        swap_used: get("SwapTotal").saturating_sub(get("SwapFree")),
    }
}

/// Whole disks only: partitions, and layers such as encryption, would count the same bytes twice.
fn disks(text: &str, is_disk: impl Fn(&str) -> bool) -> (u64, u64) {
    let line = |l: &str| {
        let f: Vec<&str> = l.split_whitespace().collect();
        let name = f.get(2).filter(|n| is_disk(n))?;
        let _ = name;
        Some((f.get(5)?.parse::<u64>().ok()? * 512, f.get(9)?.parse::<u64>().ok()? * 512))
    };
    text.lines().filter_map(line).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
}

fn network(text: &str, is_real: impl Fn(&str) -> bool) -> (u64, u64) {
    let line = |l: &str| {
        let (name, rest) = l.split_once(':')?;
        if !is_real(name.trim()) {
            return None;
        }
        let f: Vec<u64> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        Some((*f.first()?, *f.get(8)?))
    };
    text.lines().filter_map(line).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
}

fn process(stat: &str, page: u64) -> Option<Raw> {
    let (start, rest) = stat.rsplit_once(')')?;
    let name = start.split_once('(')?.1.to_string();
    let f: Vec<&str> = rest.split_whitespace().collect();
    let n = |i: usize| f.get(i).and_then(|x| x.parse::<u64>().ok());
    Some(Raw {
        state: f.first()?.chars().next()?,
        parent: n(1)? as u32,
        name,
        ticks: n(11)? + n(12)?,
        started: n(19)?,
        memory: n(21)? * page,
        disk: 0,
        user: 0,
    })
}

fn page_size() -> u64 {
    #[cfg(unix)]
    return rustix::param::page_size() as u64;
    #[cfg(not(unix))]
    4096
}

/// Clock ticks each second. Linux has used 100 for programs since the beginning.
const TICKS: f64 = 100.0;

impl Sample {
    pub fn take() -> Self {
        Self::take_from(Path::new("/proc"), Path::new("/sys"))
    }

    fn take_from(proc: &Path, sys: &Path) -> Self {
        let read = |n: &str| std::fs::read_to_string(proc.join(n)).unwrap_or_default();
        let page = page_size();
        let mut processes = HashMap::new();
        for e in std::fs::read_dir(proc).into_iter().flatten().filter_map(Result::ok) {
            let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
            // It can end between these lines, which is fine.
            let Some(mut p) = std::fs::read_to_string(e.path().join("stat")).ok().and_then(|s| process(&s, page)) else { continue };
            // Threads of the kernel have no memory of their own and nobody can end them.
            if pid == 2 || p.parent == 2 {
                continue;
            }
            // Shared libraries count for everyone who uses them, so take them out. Both numbers
            // come from one file: the one in "stat" is only an estimate and can be too small.
            let pages = std::fs::read_to_string(e.path().join("statm")).ok();
            let pages: Vec<u64> = pages.iter().flat_map(|s| s.split_whitespace()).filter_map(|n| n.parse().ok()).collect();
            if let [_, all, shared, ..] = pages[..] {
                p.memory = all.saturating_sub(shared) * page;
            }
            if let Ok(io) = std::fs::read_to_string(e.path().join("io")) {
                p.disk = io
                    .lines()
                    .filter_map(|l| l.strip_prefix("read_bytes: ").or(l.strip_prefix("write_bytes: "))?.trim().parse::<u64>().ok())
                    .sum();
            }
            #[cfg(unix)]
            if let Ok(m) = e.metadata() {
                p.user = std::os::unix::fs::MetadataExt::uid(&m);
            }
            processes.insert(pid, p);
        }
        Self {
            at: Instant::now(),
            cores: read("stat").lines().filter(|l| l.starts_with("cpu")).filter_map(stat_line).collect(),
            memory: memory(&read("meminfo")),
            disk: disks(&read("diskstats"), |n| sys.join("block").join(n).join("device").exists()),
            network: network(&read("net/dev"), |n| n != "lo" && sys.join("class/net").join(n).join("device").exists()),
            processes,
        }
    }

    /// How busy the PC was since an earlier sample.
    pub fn since(&self, before: &Self) -> Load {
        let time = self.at.duration_since(before.at).as_secs_f64().max(0.001);
        let share = |now: &(u64, u64), old: &(u64, u64)| {
            let all = now.1.saturating_sub(old.1);
            if all == 0 { 0.0 } else { (now.0.saturating_sub(old.0) as f64 / all as f64 * 100.0).min(100.0) }
        };
        let each = |now: u64, old: u64| (now.saturating_sub(old) as f64 / time) as u64;
        let cores: Vec<f64> = self.cores.iter().zip(&before.cores).map(|(n, o)| share(n, o)).collect();
        let count = cores.len().saturating_sub(1).max(1) as f64;
        let processes = self
            .processes
            .iter()
            .map(|(pid, p)| {
                // The same number can belong to a new process.
                let old = before.processes.get(pid).filter(|o| o.started == p.started);
                let ticks = old.map_or(0, |o| p.ticks.saturating_sub(o.ticks));
                Process {
                    pid: *pid,
                    parent: p.parent,
                    name: p.name.clone(),
                    command: command(*pid),
                    user: p.user,
                    cpu: (ticks as f64 / TICKS / time / count * 100.0).min(100.0),
                    memory: p.memory,
                    disk: old.map_or(0, |o| each(p.disk, o.disk)),
                    stopped: p.state == 'T',
                }
            })
            .collect();
        Load {
            cpu: cores.first().copied().unwrap_or(0.0),
            cores: cores.into_iter().skip(1).collect(),
            memory: self.memory,
            disk_read: each(self.disk.0, before.disk.0),
            disk_write: each(self.disk.1, before.disk.1),
            received: each(self.network.0, before.network.0),
            sent: each(self.network.1, before.network.1),
            processes,
        }
    }
}

fn command(pid: u32) -> String {
    std::fs::read(format!("/proc/{pid}/cmdline"))
        .map(|b| String::from_utf8_lossy(&b).replace('\0', " ").trim().to_string())
        .unwrap_or_default()
}

/// Adds up a process with everything it started.
pub fn family(all: &[Process], head: u32) -> Vec<&Process> {
    let mut children: HashMap<u32, Vec<&Process>> = HashMap::new();
    for p in all {
        children.entry(p.parent).or_default().push(p);
    }
    let mut found: Vec<&Process> = all.iter().filter(|p| p.pid == head).collect();
    let mut i = 0;
    while i < found.len() {
        if let Some(more) = children.remove(&found[i].pid) {
            found.extend(more);
        }
        i += 1;
    }
    found
}

/// Asks a process to end, or ends it without asking.
#[cfg(unix)]
pub fn end(pid: u32, by_force: bool) -> Result<(), String> {
    use rustix::process::{Pid, Signal, kill_process};
    // 1 is the system itself, and rustix has no 0, which would mean "everything I started".
    let id = i32::try_from(pid).ok().filter(|p| *p > 1).and_then(Pid::from_raw).ok_or_else(|| format!("{pid} can't be ended."))?;
    kill_process(id, if by_force { Signal::KILL } else { Signal::TERM }).map_err(|e| match e {
        rustix::io::Errno::PERM => "It belongs to someone else or to the system.".to_string(),
        rustix::io::Errno::SRCH => "It has ended already.".to_string(),
        e => e.to_string(),
    })
}

/// A size the way people read it.
pub fn size(bytes: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1000.0 && u < units.len() - 1 {
        v /= 1000.0;
        u += 1;
    }
    if u == 0 || v >= 100.0 { format!("{v:.0} {}", units[u]) } else { format!("{v:.1} {}", units[u]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_kernel_writes() {
        assert_eq!(stat_line("cpu  100 0 50 800 50 0 0 0 0 0"), Some((150, 1000)));
        let m = memory(
            "MemTotal: 1000 kB\nMemFree: 100 kB\nMemAvailable: 600 kB\nCached: 300 kB\nSReclaimable: 20 kB\nSwapTotal: 50 kB\nSwapFree: 40 kB\n",
        );
        assert_eq!((m.total, m.used, m.cached, m.swap_used), (1_024_000, 409_600, 327_680, 10_240));
        let d = "   8  0 sda 10 0 100 5 20 0 200 6 0 0 0\n   8  1 sda1 9 0 90 5 19 0 190 6 0 0 0\n 254 0 dm-0 1 0 90 1 1 0 190 1 0 0 0\n";
        assert_eq!(disks(d, |n| n == "sda"), (51_200, 102_400));
        let n = "Inter-| Receive\n face |bytes\n    lo: 999 1 0 0 0 0 0 0 999 1 0 0 0 0 0 0\n  eth0: 500 1 0 0 0 0 0 0 70 1 0 0 0 0 0 0\n";
        assert_eq!(network(n, |n| n == "eth0"), (500, 70));
        let p = process("77 (a (b) c) S 5 77 77 0 -1 4194560 1 0 0 0 30 12 0 0 20 0 1 0 9000 1000000 250 184467", 4096).unwrap();
        assert_eq!((p.name.as_str(), p.parent, p.ticks, p.started, p.memory), ("a (b) c", 5, 42, 9000, 1_024_000));
        assert_eq!(process("broken", 4096), None);
    }

    #[test]
    fn a_family_is_a_program_with_all_it_started() {
        let p = |pid, parent| Process { pid, parent, ..Process::default() };
        let all = [p(1, 0), p(10, 1), p(11, 10), p(12, 11), p(20, 1)];
        let mut f: Vec<u32> = family(&all, 10).iter().map(|p| p.pid).collect();
        f.sort_unstable();
        assert_eq!(f, [10, 11, 12]);
        assert!(family(&all, 99).is_empty());
    }

    #[test]
    fn sizes() {
        for (n, want) in [(0, "0 B"), (999, "999 B"), (1500, "1.5 KB"), (123_456_789, "123 MB"), (9_990_000_000, "10.0 GB")] {
            assert_eq!(size(n), want);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn measures_this_pc() {
        let a = Sample::take();
        // Something to measure: this keeps one core busy.
        let end = Instant::now() + std::time::Duration::from_millis(400);
        let mut x = 1u64;
        while Instant::now() < end {
            x = std::hint::black_box(x.wrapping_mul(31));
        }
        let l = Sample::take().since(&a);
        let me = l.processes.iter().find(|p| p.pid == std::process::id()).expect("this test runs");
        let one_core = 100.0 / l.cores.len() as f64;
        assert!(me.cpu > one_core * 0.5 && me.cpu < one_core * 3.0, "{} of {one_core}", me.cpu);
        assert!(l.cpu > 0.0 && l.cpu <= 100.0 && l.memory.total > l.memory.used && l.memory.used > 0);
        assert!(me.memory > 0 && !me.command.is_empty());
        assert!(l.processes.iter().all(|p| p.pid != 2 && p.parent != 2));
    }

    #[cfg(unix)]
    #[test]
    fn ends_a_process_but_never_the_system() {
        use std::os::unix::process::ExitStatusExt;
        let mut c = std::process::Command::new("sleep").arg("60").spawn().unwrap();
        end(c.id(), false).unwrap();
        assert_eq!(c.wait().unwrap().signal(), Some(15));
        assert!(end(c.id(), false).is_err());
        assert!(end(0, true).is_err() && end(1, true).is_err() && end(u32::MAX, true).is_err());
    }
}
