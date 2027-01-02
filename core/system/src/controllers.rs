// SPDX-License-Identifier: GPL-3.0-or-later
//! Controllers for games: which there are, what is pressed on them, and buttons that become others.
//!
//! Games read controllers themselves, past the desktop. To turn one button into another, we take the controller for
//! ourselves and show games a second one, which has the changes. Rumble goes back to the real one.

use std::collections::HashMap;
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::time::Duration;

use evdev::uinput::VirtualDevice;
use evdev::{
    AbsoluteAxisCode, BusType, Device, EventSummary, EventType, FFEffect, InputEvent, InputId, KeyCode, UInputCode, UinputAbsSetup,
};
use rustix::event::{PollFd, PollFlags, poll};
use serde::Serialize;

/// How we know those we made ourselves, so that we never take one of our own. "IT" as a number.
const OURS: u16 = 0x4954;

fn is_ours(d: &Device) -> bool {
    d.input_id().bus_type() == BusType::BUS_VIRTUAL && d.input_id().version() == OURS
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Controller {
    pub name: String,
    pub path: PathBuf,
    /// Maker and product, as in `045e:028e`.
    pub id: String,
    pub rumble: bool,
    /// How many buttons.
    pub buttons: usize,
    /// Names of its sticks and levers.
    pub axes: Vec<String>,
}

fn is_controller(d: &Device) -> bool {
    // A joystick or a gamepad. Some keyboards and mice claim to have one of these buttons, but no stick.
    d.supported_absolute_axes().is_some_and(|a| a.contains(AbsoluteAxisCode::ABS_X) || a.contains(AbsoluteAxisCode::ABS_HAT0X))
        && d.supported_keys().is_some_and(|k| k.iter().any(|k| (0x120..0x140).contains(&k.0)))
}

fn devices() -> Vec<(PathBuf, Device)> {
    let mut all: Vec<_> = evdev::enumerate().filter(|(_, d)| is_controller(d) && !is_ours(d)).collect();
    all.sort_by(|a, b| a.0.as_os_str().len().cmp(&b.0.as_os_str().len()).then_with(|| a.0.cmp(&b.0)));
    all
}

fn about(path: PathBuf, d: &Device) -> Controller {
    Controller {
        name: d.name().unwrap_or("").trim().into(),
        id: format!("{:04x}:{:04x}", d.input_id().vendor(), d.input_id().product()),
        rumble: d.supported_ff().is_some_and(|f| f.contains(evdev::FFEffectCode::FF_RUMBLE)),
        buttons: d.supported_keys().map_or(0, |k| k.iter().count()),
        axes: d.supported_absolute_axes().map_or_else(Vec::new, |a| a.iter().map(axis).collect()),
        path,
    }
}

pub fn all() -> Vec<Controller> {
    devices().into_iter().map(|(p, d)| about(p, &d)).collect()
}

fn axis(a: AbsoluteAxisCode) -> String {
    match a {
        AbsoluteAxisCode::ABS_X => "Left stick, across",
        AbsoluteAxisCode::ABS_Y => "Left stick, down",
        AbsoluteAxisCode::ABS_RX => "Right stick, across",
        AbsoluteAxisCode::ABS_RY => "Right stick, down",
        AbsoluteAxisCode::ABS_Z => "Left trigger",
        AbsoluteAxisCode::ABS_RZ => "Right trigger",
        AbsoluteAxisCode::ABS_HAT0X => "Cross, across",
        AbsoluteAxisCode::ABS_HAT0Y => "Cross, down",
        a => return format!("Axis {}", a.0),
    }
    .into()
}

/// Something that happened on a controller.
#[derive(Clone, Debug, PartialEq)]
pub enum Told {
    /// The number of a button, and whether it is down.
    Button(u32, bool),
    /// The name of an axis, and where it stands: -1 to 1, or from 0 for a trigger.
    Axis(String, f64),
    /// It was pulled out.
    Gone,
}

/// Tells everything that happens on one controller until `tell` says no. Takes the thread for itself.
pub fn watch(path: &std::path::Path, tell: impl Fn(Told) -> bool) {
    let Ok(mut d) = Device::open(path) else {
        tell(Told::Gone);
        return;
    };
    if d.set_nonblocking(true).is_err() {
        return;
    }
    let ends: HashMap<u16, (i32, i32)> =
        d.get_absinfo().map(|all| all.map(|(a, i)| (a.0, (i.minimum(), i.maximum()))).collect()).unwrap_or_default();
    let place = |a: AbsoluteAxisCode, v: i32| {
        let (from, to) = ends.get(&a.0).copied().unwrap_or((-1, 1));
        let part = f64::from(v - from) / f64::from((to - from).max(1));
        Told::Axis(
            axis(a),
            if from < 0 || !matches!(a, AbsoluteAxisCode::ABS_Z | AbsoluteAxisCode::ABS_RZ) { part * 2.0 - 1.0 } else { part },
        )
    };
    // Where everything stands now. Sticks often rest a little beside the middle.
    for (a, i) in d.get_absinfo().into_iter().flatten().map(|(a, i)| (a, i.value())).collect::<Vec<_>>() {
        if !tell(place(a, i)) {
            return;
        }
    }
    loop {
        if !ready(&[&d], Duration::from_millis(500)) {
            // Nothing happens. Is somebody still there?
            if !tell(Told::Axis(String::new(), 0.0)) {
                return;
            }
            continue;
        }
        let events: Vec<InputEvent> = match d.fetch_events() {
            Ok(e) => e.collect(),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(_) => {
                tell(Told::Gone);
                return;
            }
        };
        for e in events {
            let what = match e.destructure() {
                EventSummary::Key(_, k, v) if v < 2 => Told::Button(u32::from(k.0), v == 1),
                EventSummary::AbsoluteAxis(_, a, v) => place(a, v),
                _ => continue,
            };
            if !tell(what) {
                return;
            }
        }
    }
}

/// Whether one of them has something to read before the time is over.
fn ready(all: &[&dyn AsFd], wait: Duration) -> bool {
    let mut fds: Vec<PollFd<'_>> = all.iter().map(|d| PollFd::from_borrowed_fd(d.as_fd(), PollFlags::IN)).collect();
    let time = rustix::time::Timespec { tv_sec: wait.as_secs() as i64, tv_nsec: i64::from(wait.subsec_nanos()) };
    poll(&mut fds, Some(&time)).is_ok_and(|n| n > 0)
}

/// What the buttons of a controller with this name become, or nothing when they stay.
pub type Changes = dyn Fn(&str) -> Vec<(u32, Option<u32>)>;

/// Takes one controller and shows games another one with the changed buttons. Ends when it is pulled out, or when
/// `stay` says no.
fn hold(mut real: Device, change: &[(u32, Option<u32>)], stay: &dyn Fn() -> bool) -> std::io::Result<()> {
    // The kernel has room for 79 letters.
    let name: String = real.name().unwrap_or("Controller").chars().take(39).collect();
    let mut keys = evdev::AttributeSet::<KeyCode>::new();
    for k in real.supported_keys().into_iter().flat_map(|k| k.iter()) {
        keys.insert(k);
    }
    for to in change.iter().filter_map(|c| c.1) {
        keys.insert(KeyCode(to as u16));
    }
    // Without the number of a maker, games go by the names of the buttons, which are right here. With it they would use
    // a list of their own for this maker, and count the real one, which is quiet now, as the first controller.
    let id = InputId::new(BusType::BUS_VIRTUAL, 0, 0, OURS);
    let mut b = VirtualDevice::builder()?.name(&name).input_id(id).with_keys(&keys)?;
    let axes: Vec<_> = real.get_absinfo()?.collect();
    for (a, i) in axes {
        b = b.with_absolute_axis(&UinputAbsSetup::new(a, i))?;
    }
    if let Some(f) = real.supported_ff().filter(|_| real.max_ff_effects() > 0) {
        b = b.with_ff(f)?.with_ff_effects_max(real.max_ff_effects() as u32);
    }
    let mut shown = b.build()?;
    // Whoever presses a button now still lets it go on the real one.
    let free = std::time::Instant::now();
    while real.get_key_state()?.iter().next().is_some() && free.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    real.grab()?;
    real.set_nonblocking(true)?;
    rustix::fs::fcntl_setfl(&shown, rustix::fs::fcntl_getfl(&shown)? | rustix::fs::OFlags::NONBLOCK)?;
    let mut effects: HashMap<i16, FFEffect> = HashMap::new();
    while stay() {
        if !ready(&[&real, &shown], Duration::from_millis(500)) {
            continue;
        }
        let mut out = Vec::new();
        match real.fetch_events() {
            Ok(all) => {
                for e in all.filter(|e| e.event_type() != EventType::SYNCHRONIZATION && e.event_type() != EventType::FORCEFEEDBACK) {
                    let to = match e.destructure() {
                        EventSummary::Key(_, k, _) => change.iter().find(|c| c.0 == u32::from(k.0)).map(|c| c.1),
                        _ => None,
                    };
                    match to {
                        None => out.push(e),
                        Some(Some(c)) => out.push(InputEvent::new(EventType::KEY.0, c as u16, e.value())),
                        Some(None) => {}
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(_) => return Ok(()),
        }
        if !out.is_empty() {
            shown.emit(&out)?;
        }
        let asked: Vec<InputEvent> = match shown.fetch_events() {
            Ok(e) => e.collect(),
            Err(_) => continue,
        };
        for e in asked {
            match e.destructure() {
                EventSummary::UInput(e, UInputCode::UI_FF_UPLOAD, ..) => {
                    let mut up = shown.process_ff_upload(e)?;
                    match effects.get_mut(&up.effect_id()) {
                        Some(old) => up.set_retval(if old.update(up.effect()).is_ok() { 0 } else { -1 }),
                        None => match real.upload_ff_effect(up.effect()) {
                            Ok(f) => {
                                effects.insert(up.effect_id(), f);
                                up.set_retval(0);
                            }
                            Err(_) => up.set_retval(-1),
                        },
                    }
                }
                EventSummary::UInput(e, UInputCode::UI_FF_ERASE, ..) => {
                    let gone = shown.process_ff_erase(e)?;
                    effects.remove(&(gone.effect_id() as i16));
                }
                EventSummary::ForceFeedback(_, id, times) => {
                    if let Some(f) = effects.get_mut(&(id.0 as i16)) {
                        let _ = if times > 0 { f.play(times) } else { f.stop() };
                    } else {
                        // How strong all of them are.
                        let _ = real.send_events(&[e]);
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// Takes every controller that has changes, also those that are plugged in later. Ends when `stay` says no.
pub fn hold_all(change: &Changes, stay: impl Fn() -> bool + Send + Sync + Clone + 'static) {
    let mut held: HashMap<PathBuf, std::thread::JoinHandle<()>> = HashMap::new();
    while stay() {
        held.retain(|_, t| !t.is_finished());
        for (path, d) in devices() {
            let wanted = change(d.name().unwrap_or("").trim());
            if wanted.is_empty() || held.contains_key(&path) {
                continue;
            }
            let (stay, name) = (stay.clone(), d.name().unwrap_or("").to_string());
            held.insert(
                path,
                std::thread::spawn(move || {
                    if let Err(e) = hold(d, &wanted, &stay) {
                        eprintln!("{name} keeps its buttons: {e}");
                        // Not again and again.
                        for _ in 0..80 {
                            if stay() {
                                std::thread::sleep(Duration::from_millis(250));
                            }
                        }
                    }
                }),
            );
        }
        for _ in 0..8 {
            if stay() {
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    }
    for (_, t) in held {
        let _ = t.join();
    }
}
