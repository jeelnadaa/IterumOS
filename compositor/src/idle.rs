// SPDX-License-Identifier: GPL-3.0-or-later
//! What happens without anyone at the PC: lock, screen off, sleep. Also the
//! power button and the lid.
//!
//! This is here and not in the shell, because locking must work even if the
//! shell has a fault.

use std::process::Command;
use std::time::{Duration, Instant};

use iterum_components::{Action, Power, PowerAction};
use smithay::reexports::calloop::RegistrationToken;
use smithay::utils::IsAlive;
use tracing::{info, warn};

use crate::actions::Doing;
use crate::state::State;

pub struct Idle {
    last: Instant,
    /// How long nothing had happened when we last looked.
    seen: Duration,
    /// A video or a game keeps the PC awake.
    pub held: bool,
    timer: Option<RegistrationToken>,
}

impl Default for Idle {
    fn default() -> Self {
        Self { last: Instant::now(), seen: Duration::ZERO, held: false, timer: None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Lock,
    ScreensOff,
    Sleep,
}

fn steps(set: &Power, on_battery: bool) -> Vec<(Duration, Step)> {
    let sleep = if on_battery { set.sleep_after_battery } else { set.sleep_after };
    [(set.lock_after, Step::Lock), (set.screen_off_after, Step::ScreensOff), (sleep, Step::Sleep)]
        .into_iter()
        .filter(|(m, _)| *m > 0)
        .map(|(m, s)| (Duration::from_secs(60 * u64::from(m)), s))
        .collect()
}

/// What became due between two looks, and how long until the next thing is.
fn due(steps: &[(Duration, Step)], seen: Duration, now: Duration) -> (Vec<Step>, Option<Duration>) {
    let mut ready: Vec<_> = steps.iter().filter(|(t, _)| *t > seen && *t <= now).collect();
    // Never sleep before the lock, also when both come at the same minute.
    ready.sort_by_key(|(t, s)| (*s == Step::Sleep, *t));
    (ready.into_iter().map(|(_, s)| *s).collect(), steps.iter().map(|(t, _)| *t).filter(|t| *t > now).min().map(|t| t - now))
}

fn on_battery() -> bool {
    let read = |p: std::path::PathBuf| std::fs::read_to_string(p).unwrap_or_default().trim().to_string();
    let Ok(all) = std::fs::read_dir("/sys/class/power_supply") else { return false };
    let all: Vec<_> = all.filter_map(|e| Some(e.ok()?.path())).collect();
    let mains = all.iter().filter(|p| read(p.join("type")) != "Battery").any(|p| read(p.join("online")) == "1");
    // A mouse has a battery too, but its scope is "Device".
    let battery = all.iter().any(|p| read(p.join("type")) == "Battery" && read(p.join("scope")) != "Device");
    battery && !mains
}

/// Whether a program asked the system to stay awake, such as a download or "Stay awake".
fn system_is_held() -> bool {
    let manager = ["org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager", "BlockInhibited"];
    let out = Command::new("busctl").args(["--timeout=1", "get-property"]).args(manager).stderr(std::process::Stdio::null()).output();
    out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).split(['"', ':', ' ', '\n']).any(|w| w == "idle"))
}

/// How long the last picture stays while the lock screen starts.
const LAST_PICTURE: Duration = Duration::from_millis(600);

impl State {
    /// Called for every key, movement and touch, so it only notes the time.
    pub fn idle_reset(&mut self) {
        self.idle.last = Instant::now();
        self.idle.seen = Duration::ZERO;
    }

    /// Looks what is due and sets the clock for the next thing.
    pub fn idle_check(&mut self) {
        if let Some(t) = self.idle.timer.take() {
            self.handle.remove(t);
        }
        if self.idle.held {
            self.idle_reset();
        }
        let steps = steps(&self.set.power, on_battery());
        let now = self.idle.last.elapsed();
        let (ready, next) = due(&steps, self.idle.seen, now);
        self.idle.seen = now;
        if !ready.is_empty() && system_is_held() {
            info!("Something keeps the PC awake");
            self.idle_reset();
        } else {
            for s in ready {
                info!("Nothing happened for {} s: {s:?}", now.as_secs());
                match s {
                    Step::Lock => self.start_lock(),
                    Step::ScreensOff => self.screens_off(true),
                    Step::Sleep => self.sleep_now(),
                }
            }
        }
        // The cable can be pulled out meanwhile, which changes what comes next.
        let wait = next.map_or(Duration::from_secs(60), |n| n.min(Duration::from_secs(60))) + Duration::from_millis(20);
        if !steps.is_empty() {
            self.idle.timer = self.after(wait, |s| {
                s.idle.timer = None;
                s.idle_check();
            });
        }
    }

    /// Locks at once. The program with the password field needs a moment to start, on a busy PC several
    /// seconds, and until then nobody may use what is open.
    pub fn start_lock(&mut self) {
        if self.lock.active {
            return;
        }
        self.run("exec iterum-lock");
        self.close_off();
        // If it never comes, it is started again.
        self.after(Duration::from_secs(20), Self::check_lock);
    }

    /// From now on nothing but a lock screen is drawn or gets keys and clicks.
    pub fn close_off(&mut self) {
        if self.lock.active {
            self.redraw_all();
            return;
        }
        self.finish_switch(false);
        self.lock.active = true;
        self.tell_locked();
        self.lock.since = Some(self.now());
        self.pointer.clone().unset_grab(self, smithay::utils::SERIAL_COUNTER.next_serial(), smithay::backend::input::InputTime::now());
        self.update_focus();
        self.point_again();
        self.check_idle();
        self.dirty = true;
        self.redraw_all();
        self.happened(iterum_components::Event::Lock, None);
        self.after(LAST_PICTURE, Self::redraw_all);
    }

    /// Whether what was on the screen may still be seen, though not used.
    /// A lock screen that is there but hasn't drawn anything yet would be a flash of black.
    pub fn shows_last_picture(&self, screen: &str) -> bool {
        let drawn = self.lock.surfaces.get(screen).is_some_and(|l| crate::handlers::has_picture(l.wl_surface()));
        !drawn && self.lock.since.is_some_and(|t| self.now().saturating_sub(t) < LAST_PICTURE)
    }

    pub fn sleep_now(&mut self) {
        self.start_lock();
        self.sleep_when_locked(20);
    }

    /// The lock screen has to be up first, or the desktop would show when the PC wakes.
    fn sleep_when_locked(&mut self, tries: u32) {
        let there = self.lock.surfaces.values().any(|l| crate::handlers::has_picture(l.wl_surface()));
        if (there && self.lock.waiting.is_none()) || tries == 0 {
            // Without the lock screen it is black when the PC wakes, and just as closed.
            self.run("exec systemctl suspend");
        } else {
            self.after(Duration::from_millis(150), move |s| s.sleep_when_locked(tries - 1));
        }
    }

    /// A lock screen that crashed leaves the PC locked with nothing to type into.
    pub fn check_lock(&mut self) {
        let gone = |s: &State| s.lock.active && !s.lock.surfaces.values().any(|l| l.wl_surface().alive());
        if gone(self) {
            // Its last picture would stay on the screen and look as if it took a password.
            self.redraw_all();
        }
        if gone(self) && !self.end_with_shell {
            self.after(Duration::from_millis(700), move |s| {
                if gone(s) {
                    warn!("The lock screen is gone. It starts again.");
                    s.run("exec iterum-lock");
                }
            });
        }
    }

    pub fn power_button(&mut self) {
        self.do_power(self.set.power.button);
    }

    pub fn do_power(&mut self, what: PowerAction) {
        match what {
            PowerAction::None => {}
            PowerAction::Lock => self.start_lock(),
            PowerAction::ScreenOff => self.screens_off(true),
            PowerAction::Sleep => self.sleep_now(),
            // While locked nobody but the owner should end programs with unsaved work.
            PowerAction::ShutDown | PowerAction::Menu if self.lock.active => self.screens_off(true),
            // During an update the menu asks what to do.
            PowerAction::ShutDown => self.run("iterumctl turn off || iterumctl do power-menu"),
            PowerAction::Menu => self.act(&Doing::just(Action::PowerMenu, "")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);

    #[test]
    fn everything_happens_once_and_in_order() {
        let set = Power {
            lock_after: 5,
            screen_off_after: 3,
            sleep_after: 5,
            sleep_after_battery: 2,
            lid: PowerAction::Sleep,
            button: PowerAction::Menu,
        };
        let s = steps(&set, false);
        assert_eq!(due(&s, Duration::ZERO, MIN), (vec![], Some(2 * MIN)));
        assert_eq!(due(&s, 2 * MIN, 3 * MIN), (vec![Step::ScreensOff], Some(2 * MIN)));
        assert_eq!(due(&s, 3 * MIN, 5 * MIN), (vec![Step::Lock, Step::Sleep], None), "locks first");
        assert_eq!(due(&s, 5 * MIN, 9 * MIN), (vec![], None));
        assert_eq!(due(&s, Duration::ZERO, 9 * MIN).0, [Step::ScreensOff, Step::Lock, Step::Sleep], "after a long pause");
        assert_eq!(steps(&set, true).last(), Some(&(2 * MIN, Step::Sleep)));
        assert!(steps(&Power { lock_after: 0, screen_off_after: 0, sleep_after: 0, ..set }, false).is_empty());
    }
}
