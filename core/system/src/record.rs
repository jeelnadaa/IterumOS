// SPDX-License-Identifier: GPL-3.0-or-later
//! Records the screen, a window or a part of it as a video, with sound if wanted.
//!
//! `wf-recorder` does the work. What runs now stands in a small file, so that the bar can show it and
//! anything can end it, whoever began.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

pub type Done<T = ()> = Result<T, String>;

/// The device that has the sound of the system and the microphone together.
const BOTH: &str = "iterum-record";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sound {
    /// What is heard from the speakers.
    pub system: bool,
    pub microphone: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wish {
    /// The name of a screen. Empty for the one in use.
    pub screen: String,
    /// Left, top, width, height on the desktop.
    pub area: Option<(i32, i32, i32, i32)>,
    pub sound: Sound,
    pub file: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Running {
    pub pid: u32,
    pub file: PathBuf,
    /// Seconds since 1970.
    pub since: u64,
}

fn note() -> Done<PathBuf> {
    let d = std::env::var_os("XDG_RUNTIME_DIR").ok_or("There is no session.")?;
    Ok(Path::new(&d).join("iterum/recording"))
}

/// Where the file about the running one is, to watch it.
pub fn note_file() -> Option<PathBuf> {
    note().ok()
}

fn alive(pid: u32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|t| !t.rsplit_once(") ").is_some_and(|(_, r)| r.starts_with(['Z', 'X'])))
        && fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|n| n.trim() == "wf-recorder")
}

pub fn running() -> Option<Running> {
    let r: Running = serde_json::from_str(&fs::read_to_string(note().ok()?).ok()?).ok()?;
    alive(r.pid).then_some(r)
}

fn arguments(w: &Wish, sound: Option<&str>) -> Vec<String> {
    let mut a: Vec<String> = ["-y", "-c", "libx264", "-p", "preset=veryfast", "-p", "crf=23", "-x", "yuv420p"].map(Into::into).into();
    // This kind of video needs even numbers.
    a.extend(["-F".into(), "crop=trunc(iw/2)*2:trunc(ih/2)*2".into()]);
    if let Some((x, y, width, height)) = w.area {
        a.extend(["-g".into(), format!("{x},{y} {}x{}", width.max(2), height.max(2))]);
    } else if !w.screen.is_empty() {
        a.extend(["-o".into(), w.screen.clone()]);
    }
    if let Some(s) = sound {
        a.extend([format!("--audio={s}"), "-C".into(), "aac".into()]);
    }
    a.extend(["-f".into(), w.file.to_string_lossy().into_owned()]);
    a
}

fn pactl(args: &[&str]) -> Done<String> {
    let out = Command::new("pactl").args(args).env("LC_ALL", "C").stdin(Stdio::null()).output().map_err(|e| format!("pactl: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err("The sound system isn't running.".into())
    }
}

/// Takes away what a recording with both sounds needed, also after one that was broken off.
fn quiet() {
    if let Ok(all) = pactl(&["list", "short", "modules"]) {
        for l in all.lines().filter(|l| l.contains(BOTH)) {
            let _ = pactl(&["unload-module", l.split_whitespace().next().unwrap_or("")]);
        }
    }
}

fn source(s: Sound) -> Done<Option<String>> {
    let monitor = || pactl(&["get-default-sink"]).map(|n| format!("{n}.monitor"));
    let microphone = || pactl(&["get-default-source"]);
    Ok(match (s.system, s.microphone) {
        (false, false) => None,
        (true, false) => Some(monitor()?),
        (false, true) => Some(microphone()?),
        (true, true) => {
            // Both flow into a device nobody hears, and that is recorded.
            let (m, mic) = (monitor()?, microphone()?);
            pactl(&["load-module", "module-null-sink", &format!("sink_name={BOTH}"), "sink_properties=device.description=Recording"])?;
            for from in [m, mic] {
                pactl(&["load-module", "module-loopback", &format!("source={from}"), &format!("sink={BOTH}"), "latency_msec=30"])?;
            }
            Some(format!("{BOTH}.monitor"))
        }
    })
}

/// A new file in the folder for videos, with the time in its name.
pub fn new_file(videos: &Path) -> PathBuf {
    let time = Command::new("date")
        .arg("+%Y-%m-%d %H%M%S")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    (0..100)
        .map(|n| videos.join(if n == 0 { format!("Recording {time}.mp4") } else { format!("Recording {time} ({n}).mp4") }))
        .find(|p| !p.exists())
        .unwrap_or_else(|| videos.join("Recording.mp4"))
}

/// Records until somebody calls [`stop`], and returns the file.
pub fn record(w: &Wish) -> Done<PathBuf> {
    if running().is_some() {
        return Err("The screen is being recorded already.".into());
    }
    let note = note()?;
    for d in [w.file.parent(), note.parent()].into_iter().flatten() {
        fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    quiet();
    let sound = source(w.sound)?;
    let mut child = Command::new("wf-recorder")
        .args(arguments(w, sound.as_deref()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound { "wf-recorder isn't installed.".to_string() } else { format!("wf-recorder: {e}") }
        })?;
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let r = Running { pid: child.id(), file: w.file.clone(), since };
    let said = serde_json::to_string(&r).map_err(|e| e.to_string())?;
    if let Err(e) = fs::write(&note, said) {
        let _ = child.kill();
        return Err(format!("{}: {e}", note.display()));
    }
    // Its messages are read all the time, else it would wait for somebody to read them.
    let out = child.wait_with_output().map_err(|e| e.to_string());
    let _ = fs::remove_file(&note);
    quiet();
    let out = out?;
    if w.file.metadata().is_ok_and(|m| m.len() > 0) && out.status.success() {
        return Ok(w.file.clone());
    }
    let why = String::from_utf8_lossy(&out.stderr);
    Err(format!("The recording failed: {}", why.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("it gave no reason")))
}

/// Ends it, and waits until the file is complete.
pub fn stop() -> Done<PathBuf> {
    let r = running().ok_or("Nothing is being recorded.")?;
    // The same as Ctrl+C. Then it writes the end of the file, without which nothing could play it.
    let ok = Command::new("kill").args(["-INT", &r.pid.to_string()]).status().is_ok_and(|s| s.success());
    if !ok {
        return Err("The recording can't be ended.".into());
    }
    let began = Instant::now();
    while alive(r.pid) {
        if began.elapsed() > Duration::from_secs(20) {
            return Err("The recording doesn't end.".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(r.file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_to_record() {
        let mut w = Wish { screen: "DP-1".into(), file: "/v/a b.mp4".into(), ..Wish::default() };
        let line = arguments(&w, None).join(" ");
        assert!(line.contains("-o DP-1") && line.ends_with("-f /v/a b.mp4") && !line.contains("audio"));
        w.area = Some((10, -20, 301, 1));
        let line = arguments(&w, Some("speakers.monitor")).join(" ");
        assert!(line.contains("-g 10,-20 301x2") && !line.contains("-o DP-1"), "{line}");
        assert!(line.contains("--audio=speakers.monitor -C aac"));
    }

    #[test]
    fn a_new_file_never_covers_an_old_one() {
        let d = std::env::temp_dir().join(format!("iterum-record-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let a = new_file(&d);
        fs::write(&a, "x").unwrap();
        assert_ne!(new_file(&d), a);
        assert!(a.file_name().unwrap().to_string_lossy().starts_with("Recording "));
        fs::remove_dir_all(&d).unwrap();
    }
}
