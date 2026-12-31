// SPDX-License-Identifier: GPL-3.0-or-later
//! Keeps the weather for the bar and the clock on the desktop. Does nothing until there is a place.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gtk::{gio, glib};
use iterum_components::{Unit, Weather as Choice};
use iterum_system::weather::{self, Place, Weather};

use crate::shell;

const EVERY: Duration = Duration::from_secs(30 * 60);
/// After a failure, such as without a network.
const SOON: Duration = Duration::from_secs(5 * 60);

type Follower = Box<dyn Fn(Option<&Weather>, bool) -> bool>;

#[derive(Default)]
pub struct Sky {
    now: RefCell<Option<Weather>>,
    place: RefCell<Option<Place>>,
    followers: RefCell<Vec<Follower>>,
    /// Counts the questions, so that the answer to an old one is dropped.
    round: Cell<u64>,
}

fn kept() -> PathBuf {
    glib::user_cache_dir().join("iterum/weather.json")
}

impl Sky {
    pub fn start(self: &Rc<Self>) {
        // What was known last is shown at once, and replaced by the first answer.
        if let Some((p, w)) = std::fs::read(kept()).ok().and_then(|t| serde_json::from_slice::<(Place, Weather)>(&t).ok()) {
            self.place.replace(Some(p));
            self.now.replace(Some(w));
        }
        self.ask();
        let weak = Rc::downgrade(self);
        std::mem::forget(shell().live.on_change(move |c| {
            if let Some(m) = weak.upgrade().filter(|_| c.contains(&"weather")) {
                m.tell();
                m.ask();
            }
        }));
    }

    /// Runs `f` now and whenever it changes, until it returns false. The second value is for Fahrenheit.
    pub fn follow(&self, f: impl Fn(Option<&Weather>, bool) -> bool + 'static) {
        let set: Choice = shell().live.get();
        if f(self.known(&set).as_ref(), set.unit == Unit::Fahrenheit) {
            self.followers.borrow_mut().push(Box::new(f));
        }
    }

    fn known(&self, set: &Choice) -> Option<Weather> {
        let same = self.place.borrow().as_ref().is_some_and(|p| p.asked == set.place);
        self.now.borrow().clone().filter(|_| same && !set.place.trim().is_empty())
    }

    fn tell(&self) {
        let set: Choice = shell().live.get();
        let now = self.known(&set);
        self.followers.borrow_mut().retain(|f| f(now.as_ref(), set.unit == Unit::Fahrenheit));
    }

    fn ask(self: &Rc<Self>) {
        let round = self.round.get() + 1;
        self.round.set(round);
        let asked = shell().live.get::<Choice>().place;
        if asked.trim().is_empty() {
            return;
        }
        let known = self.place.borrow().clone().filter(|p| p.asked == asked);
        let me = self.clone();
        glib::spawn_future_local(async move {
            let answer = gio::spawn_blocking(move || {
                let p = known.map_or_else(|| weather::find(&asked), Ok)?;
                let w = weather::read(&p)?;
                Ok::<_, String>((p, w))
            });
            let answer = answer.await.unwrap_or_else(|_| Err(String::new()));
            if me.round.get() != round {
                return;
            }
            let wait = match answer {
                Ok((p, w)) => {
                    if let Ok(t) = serde_json::to_vec(&(&p, &w)) {
                        let _ = std::fs::create_dir_all(kept().parent().unwrap_or(&kept()));
                        let _ = std::fs::write(kept(), t);
                    }
                    me.place.replace(Some(p));
                    me.now.replace(Some(w));
                    me.tell();
                    EVERY
                }
                Err(e) => {
                    eprintln!("weather: {e}");
                    SOON
                }
            };
            glib::timeout_add_local_once(wait, move || {
                if me.round.get() == round {
                    me.ask();
                }
            });
        });
    }
}
