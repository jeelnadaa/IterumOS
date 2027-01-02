// SPDX-License-Identifier: GPL-3.0-or-later
//! Cameras: which there are, what can be set, and when a program uses one. The kernel says when somebody opens or
//! closes one, so no program can hide it, and nothing has to look over and over.

use std::collections::BTreeSet;
use std::mem::MaybeUninit;
use std::path::Path;

use rustix::fs::inotify::{self, ReadFlags, WatchFlags};

/// A camera is a file such as `/dev/video0`.
fn is_camera(name: &str) -> bool {
    name.strip_prefix("video").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Every camera that somebody has open now.
fn in_use(folder: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let processes = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    for p in processes.filter(|p| p.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit())) {
        // Of others nothing can be seen, which is why the kernel is asked first.
        for f in std::fs::read_dir(p.path().join("fd")).into_iter().flatten().flatten() {
            if let Ok(to) = std::fs::read_link(f.path())
                && to.parent() == Some(folder)
                && let Some(n) = to.file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| is_camera(n))
            {
                out.insert(n);
            }
        }
    }
    out
}

/// The programs that have a camera open now. Those of other people can't be named.
pub fn who(folder: &Path) -> Vec<String> {
    let mut out = BTreeSet::new();
    for p in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let open = std::fs::read_dir(p.path().join("fd")).into_iter().flatten().flatten().any(|f| {
            std::fs::read_link(f.path())
                .is_ok_and(|to| to.parent() == Some(folder) && to.file_name().is_some_and(|n| is_camera(&n.to_string_lossy())))
        });
        if open && let Ok(name) = std::fs::read_to_string(p.path().join("comm")) {
            out.insert(name.trim().to_string());
        }
    }
    out.into_iter().collect()
}

/// Calls `tell` with whether a camera is in use, each time that changes, until it returns `false`. It blocks,
/// so it belongs in a thread of its own.
pub fn watch(folder: &Path, mut tell: impl FnMut(bool) -> bool) -> std::io::Result<()> {
    let fd = inotify::init(inotify::CreateFlags::CLOEXEC)?;
    inotify::add_watch(&fd, folder, WatchFlags::OPEN | WatchFlags::CLOSE | WatchFlags::CREATE | WatchFlags::DELETE)?;
    let mut shown = false;
    let mut buffer = [MaybeUninit::uninit(); 4096];
    loop {
        let mut reader = inotify::Reader::new(&fd, &mut buffer);
        let mut about_cameras = false;
        loop {
            let e = reader.next()?;
            let name = e.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            about_cameras |= is_camera(&name) && !e.events().contains(ReadFlags::ISDIR);
            if reader.is_buffer_empty() {
                break;
            }
        }
        if !about_cameras {
            continue;
        }
        // The system opens each camera for a moment to ask what it can do. That is no use of it.
        std::thread::sleep(std::time::Duration::from_millis(700));
        let now = !in_use(folder).is_empty();
        if now != shown {
            shown = now;
            if !tell(now) {
                return Ok(());
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Camera {
    pub name: String,
    /// Such as `/dev/video0`.
    pub device: String,
    pub dials: Vec<Dial>,
}

/// Something of a camera that can be turned, such as its brightness.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Dial {
    pub id: String,
    pub min: i32,
    pub max: i32,
    pub step: i32,
    pub usual: i32,
    pub now: i32,
}

/// The dials people know. Cameras have many more, which only their makers understand.
const DIALS: [&str; 5] = ["brightness", "contrast", "saturation", "sharpness", "zoom_absolute"];

fn dials(text: &str) -> Vec<Dial> {
    text.lines()
        .filter_map(|l| {
            let (head, rest) = l.split_once(" : ")?;
            let id = head.split_whitespace().next()?;
            let get = |k: &str| rest.split_whitespace().find_map(|w| w.strip_prefix(k)?.strip_prefix('=')?.parse().ok());
            let usual = get("default")?;
            let d = Dial {
                id: id.into(),
                min: get("min")?,
                max: get("max")?,
                step: get("step").unwrap_or(1).max(1),
                usual,
                now: get("value").unwrap_or(usual),
            };
            (DIALS.contains(&id) && d.max > d.min && !rest.contains("inactive")).then_some(d)
        })
        .collect()
}

pub fn list() -> Vec<Camera> {
    let ask = |args: &[&str]| {
        let out = std::process::Command::new("v4l2-ctl").args(args).env("LC_ALL", "C").output();
        out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    };
    let folder = std::env::var_os("ITERUM_ROOT").map_or_else(|| "/".into(), std::path::PathBuf::from).join("sys/class/video4linux");
    let mut all: Vec<Camera> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| {
            let device = format!("/dev/{}", f.file_name().to_string_lossy());
            // One camera has several files. Only the first has pictures; the others say more about them.
            let first = std::fs::read_to_string(f.path().join("index")).is_ok_and(|i| i.trim() == "0");
            let name = std::fs::read_to_string(f.path().join("name")).ok()?.trim().to_string();
            // Many say their name twice: "Integrated Camera: Integrated C".
            let short = name.split_once(": ").filter(|(a, b)| a.starts_with(b.trim_end_matches('.'))).map_or(name.as_str(), |n| n.0);
            first.then(|| Camera { name: short.into(), dials: dials(&ask(&["--device", &device, "--list-ctrls"])), device })
        })
        .collect();
    all.sort_by(|a, b| a.device.cmp(&b.device));
    all
}

pub fn turn(device: &str, dial: &str, to: i32) -> Result<(), String> {
    if !DIALS.contains(&dial) {
        return Err(format!("There is no \"{dial}\". Possible: {}.", DIALS.join(", ")));
    }
    let out = std::process::Command::new("v4l2-ctl")
        .args(["--device", device, "--set-ctrl", &format!("{dial}={to}")])
        .output()
        .map_err(|_| "v4l2-ctl isn't installed.")?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().into()) }
}

/// A window with what the camera sees, until it is closed.
pub fn picture(device: &str) -> std::process::Command {
    let mut c = std::process::Command::new("gst-launch-1.0");
    let line =
        ["-q", "v4l2src", &format!("device={device}"), "!", "decodebin3", "!", "videoconvert", "!", "gtk4paintablesink"].map(String::from);
    c.args(line).env("GST_GTK4_WINDOW", "1");
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dials_people_know() {
        let all = dials(
            "\nUser Controls\n\n   brightness 0x00980900 (int)    : min=-64 max=64 step=1 default=0 value=12\n   \
             white_balance_automatic 0x0098090c (bool)   : default=1 value=1\n   power_line_frequency 0x00980918 (menu)   : min=0 max=2 default=1 value=1\n   \
             zoom_absolute 0x009a090d (int)    : min=100 max=400 step=10 default=100 value=100\n   sharpness 0x0098091b (int)    : min=0 max=0 step=1 default=0 value=0",
        );
        assert_eq!(
            all.iter().map(|d| (d.id.as_str(), d.min, d.max, d.now)).collect::<Vec<_>>(),
            [("brightness", -64, 64, 12), ("zoom_absolute", 100, 400, 100)]
        );
    }

    #[test]
    fn what_is_a_camera() {
        assert!(is_camera("video0") && is_camera("video12"));
        assert!(!is_camera("video") && !is_camera("v4l-subdev0") && !is_camera("videox"));
    }

    #[test]
    fn tells_when_one_is_used_and_when_it_ends() {
        let d = std::env::temp_dir().join(format!("iterum-camera-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("video0"), "").unwrap();
        std::fs::write(d.join("other"), "").unwrap();
        let (send, got) = std::sync::mpsc::channel();
        let folder = d.clone();
        std::thread::spawn(move || watch(&folder, |on| send.send(on).is_ok() && on));
        std::thread::sleep(std::time::Duration::from_millis(200));
        let wait = std::time::Duration::from_secs(4);
        drop(std::fs::File::open(d.join("video0")).unwrap());
        let _other = std::fs::File::open(d.join("other")).unwrap();
        assert!(got.recv_timeout(std::time::Duration::from_millis(1500)).is_err(), "a short look isn't using it");
        let open = std::fs::File::open(d.join("video0")).unwrap();
        assert_eq!(got.recv_timeout(wait), Ok(true));
        drop(open);
        assert_eq!(got.recv_timeout(wait), Ok(false));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
