// SPDX-License-Identifier: GPL-3.0-or-later
//! Carries steps out, one after the other: asks where it has to, and stops at once when somebody says so.
//!
//! It knows nothing of windows or models. Those are behind [`Hands`], so that the rules and the speed can be tested without
//! a desktop.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::guard::{self, From, Place, Verdict};
use crate::step::Step;
use crate::talk::Event;

/// What carries a step out.
pub trait Hands {
    /// What is there where the step would land. Asked right before each step: a second ago it may have been another window.
    fn place(&mut self, step: &Step) -> Place;
    /// Does it, and comes back when it is done. `stop` says whether it is still wanted.
    fn carry_out(&mut self, step: &Step, stop: &Stop) -> Result<String, String>;
}

/// A number that goes up with each stop. Whoever began before it has to end.
#[derive(Clone, Debug, Default)]
pub struct Stop {
    now: Arc<AtomicU64>,
    began: u64,
}

impl Stop {
    /// For a new piece of work. Stops from before don't count for it.
    pub fn begin(&self) -> Self {
        Self { now: self.now.clone(), began: self.now.load(Ordering::Acquire) }
    }

    pub fn stop(&self) {
        self.now.fetch_add(1, Ordering::AcqRel);
    }

    pub fn is_stopped(&self) -> bool {
        self.now.load(Ordering::Acquire) != self.began
    }

    /// Waits that long, or until somebody stops it. Tells whether to go on.
    pub fn wait(&self, long: Duration) -> bool {
        let end = std::time::Instant::now() + long;
        while !self.is_stopped() {
            let left = end.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return true;
            }
            std::thread::sleep(left.min(Duration::from_millis(5)));
        }
        false
    }
}

/// How a run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Done,
    Stopped,
    /// A step didn't work or wasn't allowed, so the rest made no sense any more.
    Broken,
}

/// Carries out some steps. `ask` shows a question and waits for the answer, and `tell` says what happens.
pub fn run(
    steps: &[Step],
    from: From,
    hands: &mut dyn Hands,
    stop: &Stop,
    ask: &mut dyn FnMut(&Step, guard::Why, &Stop) -> bool,
    tell: &mut dyn FnMut(Event),
) -> End {
    let end = steps.iter().map(|s| one(s, &|_, _| from, hands, stop, ask, tell)).find_map(Result::err).map_or(End::Done, |(e, _)| e);
    tell(Event::Finished { stopped: end == End::Stopped });
    end
}

/// Carries out one step. `from` says where it comes from, once it is known where it would land. Gives the answer, or how it
/// ended and why.
pub fn one(
    s: &Step,
    from: &dyn Fn(&Step, &Place) -> From,
    hands: &mut dyn Hands,
    stop: &Stop,
    ask: &mut dyn FnMut(&Step, guard::Why, &Stop) -> bool,
    tell: &mut dyn FnMut(Event),
) -> Result<String, (End, String)> {
    let fail = |why: &str, tell: &mut dyn FnMut(Event)| {
        tell(Event::Failed { step: s.clone(), why: why.into() });
        Err((End::Broken, why.to_string()))
    };
    let stopped = || Err((End::Stopped, "It was stopped.".to_string()));
    if stop.is_stopped() {
        return stopped();
    }
    let place = hands.place(s);
    let whose = from(s, &place);
    let mut verdict = guard::judge(s, whose, &place);
    if let Verdict::Ask(why) = verdict {
        if !ask(s, why, stop) {
            return if stop.is_stopped() { stopped() } else { fail("You said no.", tell) };
        }
        // While the question was open, something else may have come to the front. Yes was said to what was there.
        let now = hands.place(s);
        let same = (now.locked, now.permission, now.password, &now.app, &now.words)
            == (place.locked, place.permission, place.password, &place.app, &place.words);
        if !same {
            return fail("Something else is on the screen now.", tell);
        }
        // What is never done isn't done after a yes either.
        verdict = match guard::judge(s, whose, &now) {
            Verdict::Never(why) => Verdict::Never(why),
            _ => Verdict::Go,
        };
    }
    if let Verdict::Never(why) = verdict {
        return fail(why, tell);
    }
    tell(Event::Begins(s.clone()));
    match hands.carry_out(s, stop) {
        Ok(answer) => {
            tell(Event::Done { step: s.clone(), answer: answer.clone() });
            Ok(answer)
        }
        Err(_) if stop.is_stopped() => stopped(),
        Err(why) => fail(&why, tell),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::guard::Why;

    /// Hands that only note what they were told, and take as long as a desktop would.
    #[derive(Default)]
    struct Paper {
        did: Vec<Step>,
        takes: Duration,
        places: Vec<Place>,
    }

    impl Hands for Paper {
        fn place(&mut self, _: &Step) -> Place {
            if self.places.len() > 1 { self.places.remove(0) } else { self.places.first().cloned().unwrap_or_default() }
        }
        fn carry_out(&mut self, s: &Step, stop: &Stop) -> Result<String, String> {
            if !stop.wait(self.takes) {
                return Err("stopped".into());
            }
            self.did.push(s.clone());
            Ok(String::new())
        }
    }

    fn click(n: &str) -> Step {
        Step::Click { name: n.into(), window: None }
    }

    #[test]
    fn a_thousand_steps_a_minute_and_much_more() {
        let steps = vec![Step::action("minimize"); 1000];
        let (mut h, began) = (Paper::default(), Instant::now());
        let mut heard = 0;
        assert_eq!(run(&steps, From::Model, &mut h, &Stop::default().begin(), &mut |_, _, _| false, &mut |_| heard += 1), End::Done);
        assert_eq!((h.did.len(), heard), (1000, 2001));
        // Our share of a step may be 5 ms. Here it is the rules, the questions and the news.
        assert!(began.elapsed() < Duration::from_millis(500), "{:?}", began.elapsed());
    }

    #[test]
    fn it_stops_within_fifty_milliseconds() {
        let stop = Stop::default();
        let (mine, other) = (stop.begin(), stop.clone());
        let mut h = Paper { takes: Duration::from_secs(5), ..Paper::default() };
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            let at = Instant::now();
            other.stop();
            at
        });
        let end = run(&[click("Next"), click("Next")], From::Model, &mut h, &mine, &mut |_, _, _| true, &mut |_| {});
        let took = t.join().unwrap().elapsed();
        assert_eq!((end, h.did.len()), (End::Stopped, 0));
        assert!(took < Duration::from_millis(50), "{took:?}");
        // The next piece of work isn't stopped by it.
        h.takes = Duration::ZERO;
        assert_eq!(run(&[click("Next")], From::Model, &mut h, &stop.begin(), &mut |_, _, _| true, &mut |_| {}), End::Done);
    }

    #[test]
    fn it_asks_first_and_a_no_ends_it() {
        let (mut h, mut asked, mut said) = (Paper::default(), vec![], vec![]);
        let steps = [click("Send"), click("Next")];
        let end = run(
            &steps,
            From::Model,
            &mut h,
            &Stop::default().begin(),
            &mut |_, why, _| {
                asked.push(why);
                false
            },
            &mut |e| said.push(e),
        );
        assert_eq!((end, asked.as_slice(), h.did.len()), (End::Broken, &[Why::Sends][..], 0));
        assert!(matches!(&said[0], Event::Failed { .. }));
        assert_eq!(run(&steps, From::Model, &mut h, &Stop::default().begin(), &mut |_, _, _| true, &mut |_| {}), End::Done);
        assert_eq!(h.did.len(), 2);
    }

    #[test]
    fn a_yes_counts_only_for_what_was_there() {
        let place = |app: &str| Place { app: app.into(), ..Place::default() };
        let mut h = Paper { places: vec![place("mail"), place("bank")], ..Paper::default() };
        assert_eq!(run(&[click("Send")], From::Model, &mut h, &Stop::default().begin(), &mut |_, _, _| true, &mut |_| {}), End::Broken);
        assert!(h.did.is_empty(), "the window changed while the question was open");
        let locked = Place { locked: true, ..Place::default() };
        let mut h = Paper { places: vec![locked], ..Paper::default() };
        assert_eq!(run(&[click("Next")], From::Person, &mut h, &Stop::default().begin(), &mut |_, _, _| true, &mut |_| {}), End::Broken);
        assert!(h.did.is_empty());
    }
}
