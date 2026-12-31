// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs one add-on. It has a memory of its own, a limit for how much it calculates at a time, and one single way
//! to the outside: a question to [`Host`].
//!
//! Texts go in and out as JSON. The add-on gives out memory with `iterum_alloc`, gets an event with
//! `iterum_event`, and asks with `iterum.ask`. Both return where the answer is: the upper half of the number is
//! the place, the lower half the length.

use serde::{Deserialize, Serialize};
use wasmi::errors::MemoryError;
use wasmi::{Caller, Config, Engine, Error, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, TrapCode, TypedFunc};

use crate::Host;

/// How much it may calculate for one event: about a fifth of a second on a slow PC.
const FUEL: u64 = 100_000_000;
const MEMORY: usize = 32 << 20;
/// How often it may ask during one event.
const ASKS: u32 = 64;
const LONGEST: usize = 2 << 20;

/// What happened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Event {
    /// It was switched on. Always the first.
    Start { language: String },
    /// The time it wanted to wait is over.
    Tick,
    /// Something in its menu was chosen. Empty for its sign on the bar.
    Click(String),
}

/// What it shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    /// The name of an icon.
    pub icon: String,
    pub text: String,
    /// What a screen reader says, and what stands there when the pointer rests on it.
    pub tip: String,
    pub menu: Vec<Item>,
    /// Seconds until it wants to be asked again. 0 for never.
    pub next: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: String,
    pub icon: String,
    pub text: String,
    /// A second line, smaller.
    pub about: String,
    pub on: bool,
}

impl View {
    /// Nothing an add-on shows may push the rest of the bar away.
    fn cut(mut self) -> Self {
        let short = |t: &mut String, n: usize| *t = t.chars().filter(|c| !c.is_control()).take(n).collect();
        short(&mut self.text, 40);
        short(&mut self.tip, 200);
        short(&mut self.icon, 80);
        self.menu.truncate(30);
        for i in &mut self.menu {
            short(&mut i.text, 80);
            short(&mut i.about, 120);
            short(&mut i.icon, 80);
        }
        self
    }
}

struct Inside {
    host: Host,
    limits: StoreLimits,
    asks: u32,
}

pub struct Addon {
    store: Store<Inside>,
    memory: Memory,
    alloc: TypedFunc<u32, u32>,
    event: TypedFunc<(u32, u32), u64>,
}

fn place(at: u64) -> (usize, usize) {
    ((at >> 32) as usize, (at & 0xffff_ffff) as usize)
}

fn say(e: &Error) -> String {
    match e.as_trap_code() {
        Some(TrapCode::OutOfFuel) => "it calculated for too long".into(),
        Some(TrapCode::GrowthOperationLimited) => "it needed too much memory".into(),
        Some(TrapCode::UnreachableCodeReached) => "it gave up".into(),
        _ => e.to_string(),
    }
}

/// `iterum.ask`: a question of the add-on.
fn ask(mut c: Caller<'_, Inside>, at: u32, length: u32) -> Result<u64, Error> {
    let bad = |e: MemoryError| Error::new(e.to_string());
    c.data_mut().asks += 1;
    if c.data().asks > ASKS {
        return Err(Error::new("it asked too many questions at once"));
    }
    let memory = c.get_export("memory").and_then(|e| e.into_memory()).ok_or_else(|| Error::new("it has no memory"))?;
    let alloc = c.get_export("iterum_alloc").and_then(|e| e.into_func()).ok_or_else(|| Error::new("it has no iterum_alloc"))?;
    let alloc = alloc.typed::<u32, u32>(&c)?;
    if length as usize > LONGEST {
        return Err(Error::new("its question was too long"));
    }
    let mut question = vec![0; length as usize];
    memory.read(&c, at as usize, &mut question).map_err(bad)?;
    let answer = c.data_mut().host.answer(&String::from_utf8_lossy(&question));
    let to = alloc.call(&mut c, answer.len() as u32)?;
    memory.write(&mut c, to as usize, answer.as_bytes()).map_err(bad)?;
    Ok(u64::from(to) << 32 | answer.len() as u64)
}

impl Addon {
    pub fn load(program: &[u8], host: Host) -> Result<Self, String> {
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, program).map_err(|e| format!("its program can't be used: {e}"))?;
        let limits = StoreLimitsBuilder::new()
            .memory_size(MEMORY)
            .instances(1)
            .memories(1)
            .tables(4)
            .table_elements(20_000)
            .trap_on_grow_failure(true)
            .build();
        let mut store = Store::new(&engine, Inside { host, limits, asks: 0 });
        store.limiter(|i| &mut i.limits);
        store.set_fuel(FUEL).map_err(|e| e.to_string())?;
        let mut linker = <Linker<Inside>>::new(&engine);
        linker.func_wrap("iterum", "ask", ask).map_err(|e| e.to_string())?;
        // Anything else it wants to use isn't there, and it doesn't start.
        let instance = linker.instantiate_and_start(&mut store, &module).map_err(|e| say(&e))?;
        let memory = instance.get_memory(&store, "memory").ok_or("it has no memory")?;
        let alloc = instance.get_typed_func(&store, "iterum_alloc").map_err(|_| "it has no iterum_alloc")?;
        let event = instance.get_typed_func(&store, "iterum_event").map_err(|_| "it has no iterum_event")?;
        Ok(Self { store, memory, alloc, event })
    }

    /// Tells it what happened and gets what it shows from now on. After an error it must not be used again: what
    /// is in its memory may be half done.
    pub fn send(&mut self, e: &Event) -> Result<View, String> {
        let text = serde_json::to_string(e).map_err(|e| e.to_string())?;
        self.store.data_mut().asks = 0;
        self.store.set_fuel(FUEL).map_err(|e| e.to_string())?;
        let at = self.alloc.call(&mut self.store, text.len() as u32).map_err(|e| say(&e))?;
        self.memory.write(&mut self.store, at as usize, text.as_bytes()).map_err(|_| "it gave out memory that isn't its own")?;
        let (at, length) = place(self.event.call(&mut self.store, (at, text.len() as u32)).map_err(|e| say(&e))?);
        if length > LONGEST {
            return Err("its answer was too long".into());
        }
        let mut answer = vec![0; length];
        self.memory.read(&self.store, at, &mut answer).map_err(|_| "its answer isn't in its memory")?;
        serde_json::from_slice::<View>(&answer).map(View::cut).map_err(|e| format!("its answer can't be read: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Right;

    /// A tiny add-on, written by hand. `body` is what it does with an event.
    fn addon(body: &str, data: &str, rights: &[Right]) -> Result<Addon, String> {
        let length = data.replace("\\\"", "\"").len();
        let wat = format!(
            r#"(module (import "iterum" "ask" (func $ask (param i32 i32) (result i64))) (memory (export "memory") 2)
               (data (i32.const 16) "{data}")
               (func (export "iterum_alloc") (param i32) (result i32) (i32.const 65536))
               (func (export "iterum_event") (param i32 i32) (result i64) {}))"#,
            body.replace("LENGTH", &length.to_string())
        );
        let program = wat::parse_str(&wat).map_err(|e| e.to_string())?;
        let d = std::env::temp_dir();
        Addon::load(&program, Host::new("test", rights.to_vec(), d.clone(), &d, |_, _| {}))
    }

    /// Answers with the data.
    const SHOW: &str = "(i64.or (i64.shl (i64.const 16) (i64.const 32)) (i64.const LENGTH))";
    /// Asks what stands in the data, and answers with the answer.
    const ASK: &str = "(call $ask (i32.const 16) (i32.const LENGTH))";

    fn start() -> Event {
        Event::Start { language: "en".into() }
    }

    #[test]
    fn shows_what_it_says() {
        let v = addon(SHOW, r#"{\"text\":\"12:30\",\"next\":60}"#, &[]).unwrap().send(&start()).unwrap();
        assert_eq!((v.text.as_str(), v.next), ("12:30", 60));
    }

    #[test]
    fn long_texts_are_cut() {
        let v = View { text: "x".repeat(500), menu: vec![Item::default(); 100], ..View::default() }.cut();
        assert_eq!((v.text.len(), v.menu.len()), (40, 30));
    }

    #[test]
    fn one_that_never_ends_is_stopped() {
        let begun = std::time::Instant::now();
        let e = addon("(loop $l (br $l)) (i64.const 0)", "", &[]).unwrap().send(&start()).unwrap_err();
        assert_eq!(e, "it calculated for too long");
        assert!(begun.elapsed().as_secs() < 5, "{:?}", begun.elapsed());
    }

    #[test]
    fn one_that_wants_all_memory_is_stopped() {
        let e = addon("(loop $l (drop (memory.grow (i32.const 16))) (br $l)) (i64.const 0)", "", &[]).unwrap().send(&start()).unwrap_err();
        assert_eq!(e, "it needed too much memory");
    }

    #[test]
    fn asking_forever_is_stopped_too() {
        let e = addon(&format!("(loop $l (drop {ASK}) (br $l)) (i64.const 0)"), r#"{\"kept\":{\"key\":\"x\"}}"#, &[])
            .unwrap()
            .send(&start())
            .unwrap_err();
        assert!(e.contains("too many questions"), "{e}");
    }

    #[test]
    fn nothing_else_leads_out() {
        for import in [
            r#"(import "wasi_snapshot_preview1" "fd_write" (func (param i32 i32 i32 i32) (result i32)))"#,
            r#"(import "env" "system" (func (param i32)))"#,
        ] {
            let program = wat::parse_str(format!("(module {import} (memory (export \"memory\") 1))")).unwrap();
            let d = std::env::temp_dir();
            assert!(Addon::load(&program, Host::new("x", vec![], d.clone(), &d, |_, _| {})).is_err());
        }
    }

    #[test]
    fn wrong_places_are_no_way_into_the_desktop() {
        for body in [
            "(i64.const -1)",
            "(i64.const 0x7fffffff00000010)",
            "(call $ask (i32.const -8) (i32.const 64))",
            "(call $ask (i32.const 0) (i32.const -1))",
        ] {
            assert!(addon(body, "", &[]).unwrap().send(&start()).is_err(), "{body}");
        }
    }

    #[test]
    fn a_question_that_isnt_allowed_gets_a_no() {
        // Its answer is no view, but it is read as one without anything known in it.
        let v = addon(ASK, r#"{\"read\":{\"path\":\"~/x\"}}"#, &[]).unwrap().send(&start()).unwrap();
        assert_eq!(v, View::default());
    }
}
