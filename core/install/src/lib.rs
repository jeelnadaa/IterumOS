// SPDX-License-Identifier: GPL-3.0-or-later
//! Installs IterumOS.
//!
//! 1. [`disks`] looks at the disks. It never writes.
//! 2. [`plan`] turns the user's answers into a list of steps. It never writes either.
//! 3. [`run`] carries out exactly that list, after checking that the disks are
//!    still as they were when the plan was made.
//!
//! The window shows the plan and runs `iterum-install` with it, so both do the same.

pub mod answers;
pub mod disks;
pub mod plan;
#[cfg(unix)]
pub mod repair;
pub mod run;

pub const MIB: u64 = 1 << 20;
pub const GIB: u64 = 1 << 30;

/// A size as people write it on boxes: 1 GB is 1000 MB.
pub fn size(bytes: u64) -> String {
    let (v, unit) = match bytes {
        b if b >= 1_000_000_000_000 => (b as f64 / 1e12, "TB"),
        b if b >= 1_000_000_000 => (b as f64 / 1e9, "GB"),
        b => (b as f64 / 1e6, "MB"),
    };
    if v >= 100.0 || v.fract() < 0.05 { format!("{v:.0} {unit}") } else { format!("{v:.1} {unit}") }
}

/// "200GB", "1.5 TB", "50GiB".
pub fn parse_size(text: &str) -> Option<u64> {
    let t = text.trim().to_lowercase().replace(' ', "");
    let split = t.find(|c: char| c.is_alphabetic())?;
    let n: f64 = t[..split].parse().ok().filter(|n| *n > 0.0)?;
    let unit = match &t[split..] {
        "mb" | "m" => 1e6,
        "gb" | "g" => 1e9,
        "tb" | "t" => 1e12,
        "mib" => MIB as f64,
        "gib" => GIB as f64,
        "tib" => GIB as f64 * 1024.0,
        _ => return None,
    };
    Some((n * unit) as u64)
}
