// SPDX-License-Identifier: GPL-3.0-or-later
//! Carries steps out on the real desktop, always in the shortest way: a setting is set and a command is given, and only
//! what has neither is pressed on the screen.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gio::prelude::AppInfoExt;
use iterum_components::{Action, AsksFor, Kuroko, KurokoDoes};
use iterum_config::{Config, parse_value};
use iterum_ipc::{Client, Do, Hit, Reply, Request, State, Target};
use iterum_kuroko::brain::World;
use iterum_kuroko::draw::{self, Area, Drawing, Shape};
use iterum_kuroko::engine::{Hands, Stop};
use iterum_kuroko::guard::Place;
use iterum_kuroko::step::Step;
use iterum_kuroko::talk::Event;
use iterum_schema::{Choice, Kind, Value};
use iterum_system::sound::{Sound, Way};

use crate::eyes::{self, Eyes, Thing};

/// How long a drawing stays, and a little longer for each word.
const STAYS: Duration = Duration::from_secs(20);
/// How long a program may take to show its first window.
const OPENS: Duration = Duration::from_secs(12);

/// The thing that a drawing belongs to, if it isn't only a place.
type Anchor = Option<(Thing, eyes::Off)>;

/// A yes to clicking at places counts for the program that was asked about.
#[derive(Default)]
pub struct Trust {
    asked: String,
    yes: Vec<String>,
}

impl Trust {
    pub fn give(&mut self) {
        self.yes.push(self.asked.clone());
    }
}

pub struct Desktop {
    client: Client,
    config: Config,
    set: Kuroko,
    eyes: Option<Eyes>,
    context: glib::MainContext,
    tell: Box<dyn Fn(Event)>,
    /// What is drawn now, and the thing it belongs to, so that it can follow it.
    drawn: Vec<(Drawing, Anchor)>,
    drawn_at: Instant,
    /// What the numbers on the screen stand for.
    numbers: Vec<Thing>,
    /// Programs in which the person said yes to places, until the task is done.
    pub trusted: Rc<RefCell<Trust>>,
    /// How much larger the window is than the last picture of it.
    scale: f64,
}

impl Desktop {
    pub fn connect(context: glib::MainContext, tell: Box<dyn Fn(Event)>) -> Result<Self, String> {
        let client = Client::connect().map_err(|e| format!("The desktop doesn't answer: {e}"))?;
        // Without it everything works that needs no look at the screen.
        let eyes = context.block_on(Eyes::open()).inspect_err(|e| eprintln!("{e}")).ok();
        let config = iterum_components::load();
        let set = config.get();
        Ok(Self {
            client,
            config,
            set,
            eyes,
            context,
            tell,
            drawn: vec![],
            drawn_at: Instant::now(),
            numbers: vec![],
            trusted: Rc::default(),
            scale: 1.0,
        })
    }

    /// A task begins or is over.
    pub fn watch(&self, on: bool) {
        if let Some(e) = &self.eyes {
            e.watch(on);
        }
    }

    fn ask(&mut self, r: &Request) -> Result<Reply, String> {
        match self.client.ask(r) {
            Ok(Reply::Error(e)) => Err(e),
            Ok(r) => Ok(r),
            Err(_) => {
                // The desktop may have started again. Once more is fine, and then it is said.
                self.client = Client::connect().map_err(|e| format!("The desktop doesn't answer: {e}"))?;
                self.client.ask(r).map_err(|e| e.to_string())
            }
        }
    }

    fn state(&mut self) -> Result<State, String> {
        match self.ask(&Request::State)? {
            Reply::State(s) => Ok(s),
            _ => Err("The desktop gave an unexpected answer.".into()),
        }
    }

    /// What the program of a window shows. Without a window, of the one in use.
    fn things(&mut self, window: Option<u64>) -> Option<(Rc<Vec<Thing>>, String)> {
        let s = self.state().ok()?;
        let id = window.or(s.focused)?;
        let w = s.windows.iter().find(|w| w.id == id)?;
        let (pid, app) = (u32::try_from(w.pid?).ok()?, w.app.clone());
        let eyes = self.eyes.clone()?;
        let all = self.context.block_on(eyes.of_process(pid))?;
        Some((all, app))
    }

    /// Reads the settings of the assistant. Once for each task: reading them for each step would cost more than the step.
    pub fn begin(&mut self) -> Kuroko {
        self.config.reload();
        self.set = self.config.get();
        *self.trusted.borrow_mut() = Trust::default();
        // The numbers stay known: "twelve" is a task of its own.
        self.wipe();
        self.set.clone()
    }

    /// Whether the window in use has something with this name. "Where is Berlin" is a question for a model.
    pub fn knows(&mut self, name: &str) -> bool {
        self.things(None).is_some_and(|(all, _)| eyes::best_of_all(&all, name).is_some())
    }

    /// Takes away what is drawn.
    pub fn wipe(&mut self) {
        if !self.drawn.is_empty() {
            self.drawn.clear();
            (self.tell)(Event::Wiped);
        }
    }

    pub fn has_drawn(&self) -> bool {
        !self.drawn.is_empty()
    }

    /// Moves drawings along with what they belong to, and takes them away after a while.
    pub fn follow(&mut self) {
        let words: usize = self.drawn.iter().map(|(d, _)| d.text.chars().count()).sum();
        if self.drawn_at.elapsed() > STAYS + Duration::from_millis(words as u64 * 60) {
            return self.wipe();
        }
        let Some(eyes) = self.eyes.clone() else { return };
        let mut drawn = std::mem::take(&mut self.drawn);
        for (d, t) in &mut drawn {
            let Some(t) = t else { continue };
            // Gone for a moment while a page is made anew. It comes back, or it goes with the rest.
            let Some(now) = self.context.block_on(eyes.said_area(&t.0)) else { continue };
            let now = Area(now.0 + t.1.0, now.1 + t.1.1, now.2, now.3);
            if now != d.area {
                d.area = now;
                (self.tell)(Event::Draws(d.clone()));
            }
        }
        self.drawn = drawn;
    }

    fn draw(&mut self, d: Drawing, t: Anchor) {
        self.drawn_at = Instant::now();
        (self.tell)(Event::Draws(d.clone()));
        self.drawn.push((d, t));
    }

    /// The window in use, and how large the program's own part of it is.
    fn front(&mut self) -> Result<(u64, f64, f64), String> {
        let s = self.state()?;
        let w = s.windows.iter().find(|w| Some(w.id) == s.focused).ok_or("No window is in use.")?;
        Ok((w.id, f64::from(w.width - 2 * w.content.0), f64::from(w.height - w.content.1 - w.content.0)))
    }

    /// A thing by its name, or `#12` by its number.
    fn find(&self, all: &[Thing], name: &str) -> Option<Thing> {
        match name.strip_prefix('#').and_then(|n| n.parse::<usize>().ok()) {
            Some(n) => self.numbers.get(n.checked_sub(1)?).cloned(),
            None => eyes::best(all, name).cloned(),
        }
    }

    fn point(&mut self, window: u64, x: f64, y: f64, what: Hit) -> Result<String, String> {
        if self.set.companion {
            (self.tell)(Event::Goes { window, x, y });
        }
        self.ask(&Request::Pointer { window, x, y, what })?;
        Ok(String::new())
    }

    #[allow(clippy::too_many_arguments)]
    fn show(
        &mut self,
        shape: Shape,
        name: &str,
        area: Option<Area>,
        points: &[(f64, f64)],
        text: &str,
        color: &str,
    ) -> Result<String, String> {
        let (window, width, height) = self.front()?;
        let k = self.scale;
        let mut thing = None;
        let area = if !name.is_empty() {
            let (all, _) = self.things(Some(window)).ok_or("This window doesn't say what is in it.")?;
            let t = if name.starts_with('#') { self.find(&all, name) } else { eyes::best_of_all(&all, name).cloned() };
            let t = t.ok_or_else(|| format!("There is no \"{name}\" in this window."))?;
            let eyes = self.eyes.clone().ok_or("Programs can't be asked what they show.")?;
            let (a, off) = self.context.block_on(eyes.area(&all, &t)).ok_or_else(|| format!("There is no \"{name}\" in this window."))?;
            thing = Some((t, off));
            a
        } else {
            area.map(|a| Area(a.0 * k, a.1 * k, a.2 * k, a.3 * k)).unwrap_or_default()
        };
        // Nothing is drawn outside of the window it is about, where it could seem to be something else.
        let keep = |v: f64, most: f64| v.clamp(0.0, most.max(0.0));
        let (left, top) = (keep(area.0, width), keep(area.1, height));
        let area = Area(left, top, keep(area.2, width - left), keep(area.3, height - top));
        let points = points.iter().take(64).map(|(x, y)| (keep(x * k, width), keep(y * k, height))).collect();
        let color = if draw::color(color).is_some() { color.trim().to_string() } else { String::new() };
        let text: String = text.chars().take(200).collect();
        static NUMBER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let number = NUMBER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if self.set.companion && shape != Shape::Words {
            let (x, y) = area.middle();
            (self.tell)(Event::Goes { window, x, y });
        }
        self.draw(Drawing { number, window, shape, area, points, text, color }, thing);
        Ok(String::new())
    }

    fn number_all(&mut self) -> Result<String, String> {
        let (window, width, height) = self.front()?;
        let (all, _) = self.things(Some(window)).ok_or("This window doesn't say what is in it.")?;
        let eyes = self.eyes.clone().ok_or("Programs can't be asked what they show.")?;
        let mut found = self.context.block_on(eyes.pressable(&all));
        // What is scrolled out of the window counts as shown for GTK.
        found.retain(|(_, a)| {
            let (x, y) = a.middle();
            x > 0.0 && y > 0.0 && x < width && y < height
        });
        if found.is_empty() {
            return Err("This window doesn't say what is in it.".into());
        }
        let (things, areas): (Vec<Thing>, Vec<Area>) = found.into_iter().unzip();
        self.numbers = things;
        self.drawn_at = Instant::now();
        (self.tell)(Event::Numbers { window, areas });
        // So that it goes away like everything that is drawn.
        self.drawn.push((Drawing { window, ..Drawing::default() }, None));
        Ok(String::new())
    }

    /// The window in use as a picture.
    fn picture(&mut self) -> Result<(String, u32, u32), String> {
        /// Larger ones cost more and are made smaller by the services anyway.
        const MOST: u32 = 1280;
        let s = self.state()?;
        let w = s.windows.iter().find(|w| Some(w.id) == s.focused).ok_or("No window is in use.")?;
        if s.locked || self.set.leave_out.contains(&w.app) {
            return Err("You may not look into this window.".into());
        }
        let (id, _, _) = self.front()?;
        // A folder that only this person can read, and it is there for a few milliseconds.
        let file = iterum_kuroko::talk::socket().with_file_name(format!("iterum.kuroko.{}.rgba", std::process::id()));
        let path = file.to_string_lossy().into_owned();
        let Reply::Picture { width, height } =
            self.ask(&Request::Capture { target: Target::Window(id), max_width: MOST, max_height: MOST, path })?
        else {
            return Err("The desktop gave an unexpected answer.".into());
        };
        let data = std::fs::read(&file).map_err(|e| e.to_string());
        let _ = std::fs::remove_file(&file);
        let data = data?;
        let (_, real, _) = self.front()?;
        self.scale = real / f64::from(width.max(1));
        let mut out = vec![];
        let mut e = png::Encoder::new(&mut out, width, height);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.set_compression(png::Compression::Fast);
        e.write_header().and_then(|mut w| w.write_image_data(&data)).map_err(|e| e.to_string())?;
        Ok((iterum_kuroko::oauth::base64(&out), width, height))
    }

    fn act(&mut self, action: &str, to: &str, app: &str, window: Option<u64>) -> Result<String, String> {
        self.ask(&Request::Do(Do { action: action.into(), to: to.into(), app: app.into(), window, ..Do::default() }))?;
        Ok(String::new())
    }

    /// Finds the program somebody means, opens it, and waits until it is there.
    fn open(&mut self, said: &str, stop: &Stop) -> Result<String, String> {
        let (id, name) = program(said).ok_or_else(|| format!("There is no program called \"{said}\"."))?;
        let before: Vec<u64> = self.state()?.windows.iter().map(|w| w.id).collect();
        self.act("open", "", &id, None)?;
        let end = Instant::now() + OPENS;
        while Instant::now() < end {
            if !stop.wait(Duration::from_millis(15)) {
                return Err("It was stopped.".into());
            }
            let s = self.state()?;
            // A program that was open already comes to the front instead.
            let front = s.windows.iter().find(|w| Some(w.id) == s.focused).is_some_and(|w| w.app.eq_ignore_ascii_case(&id));
            if front || s.windows.iter().any(|w| !before.contains(&w.id)) {
                return Ok(name);
            }
        }
        Err(format!("{name} shows no window."))
    }

    fn setting(&mut self, name: &str) -> Result<(&'static str, &'static iterum_schema::Setting), String> {
        self.config.reload();
        let (part, key) = name.split_once('.').ok_or_else(|| format!("\"{name}\" is no setting."))?;
        let (info, s) = self.config.find(part, key).map_err(|e| e.to_string())?;
        Ok((info.name, s))
    }

    fn change(&mut self, name: &str, by: f64) -> Result<String, String> {
        let (part, s) = self.setting(name)?;
        let now = self.config.values(part).and_then(|v| v.get(s.key)).cloned().unwrap_or(Value::None);
        let new = match (now, &s.kind) {
            (Value::Int(i), Kind::Int { min, max, .. }) => Value::Int((i + by as i64).clamp(*min, *max)),
            (Value::Float(f), Kind::Float { min, max, .. }) => Value::Float((f + by).clamp(*min, *max)),
            _ => return Err(format!("\"{name}\" is no number.")),
        };
        self.config.set(part, s.key, Some(new)).map_err(|e| e.to_string())?;
        Ok(String::new())
    }

    fn click(&mut self, name: &str, window: Option<u64>) -> Result<String, String> {
        let (all, _) = self.things(window).ok_or("This window doesn't say what is in it.")?;
        let none = || {
            if name.starts_with('#') {
                "There is no such number on the screen.".to_string()
            } else {
                format!("There is no \"{name}\" in this window.")
            }
        };
        let t = self.find(&all, name).ok_or_else(none)?;
        let eyes = self.eyes.clone().ok_or("Programs can't be asked what they show.")?;
        let window = match window {
            Some(w) => w,
            None => self.state()?.focused.ok_or("No window is in use.")?,
        };
        // The place is asked for before it is pressed: afterwards it may be gone.
        let place = if self.set.companion || t.is_field() { self.context.block_on(eyes.area(&all, &t)).map(|a| a.0) } else { None };
        if let Some((x, y)) = place.map(Area::middle).filter(|_| self.set.companion) {
            (self.tell)(Event::Goes { window, x, y });
        }
        if !self.context.block_on(eyes.press(&t)) {
            let place = place.or_else(|| self.context.block_on(eyes.area(&all, &t)).map(|a| a.0));
            let (x, y) = place.map(Area::middle).ok_or_else(|| format!("\"{}\" can't be pressed.", t.name))?;
            self.ask(&Request::Pointer { window, x, y, what: Hit::Click { button: 1, times: 1 } })?;
        }
        self.numbers.clear();
        Ok(t.name)
    }
}

/// What the installed programs are called, for telling it to a recognizer.
pub fn spoken_programs() -> Vec<String> {
    let usual = [
        "files", "terminal", "browser", "music", "photos", "mail", "store", "settings", "dateien", "musik", "fotos", "laden", "archivos",
        "música", "correo", "tienda",
    ];
    let installed = gio::AppInfo::all().into_iter().filter(AppInfoExt::should_show).map(|a| a.name().to_lowercase());
    let mut all: Vec<String> =
        installed.filter(|n| n.chars().all(|c| c.is_alphabetic() || c == ' ')).chain(usual.map(String::from)).collect();
    all.sort();
    all.dedup();
    all.truncate(120);
    all
}

/// The installed programs: their id, and the names people use.
fn program(said: &str) -> Option<(String, String)> {
    let all = gio::AppInfo::all();
    // What everybody calls them, whatever is installed.
    let usual: &[(&[&str], &str)] = &[
        (&["files", "my files", "file manager", "dateien", "dateimanager", "archivos", "carpetas"], "org.iterum.Files"),
        (&["terminal", "console", "konsole", "consola"], "org.iterum.Terminal"),
        (&["store", "app store", "laden", "tienda"], "org.iterum.Store"),
        (&["task manager", "taskmanager", "administrador de tareas"], "org.iterum.TaskManager"),
        (&["guide", "help", "hilfe", "anleitung", "guía", "ayuda"], "org.iterum.Guide"),
        (&["text editor", "editor", "texteditor", "notepad", "editor de texto", "bloc de notas"], "org.gnome.TextEditor"),
    ];
    let of = |i: &gio::AppInfo| Some((i.id()?.trim_end_matches(".desktop").to_string(), i.name().to_string()));
    if let Some((_, id)) = usual.iter().find(|(names, _)| names.contains(&said)) {
        return all.iter().filter_map(&of).find(|(i, _)| i == id).or_else(|| Some(((*id).to_string(), said.to_string())));
    }
    // "browser" is whatever opens pages here.
    let standard = match said {
        "browser" | "web browser" | "internet" | "navegador" => Some("x-scheme-handler/https"),
        "mail" | "email" | "e-mail" | "correo" => Some("x-scheme-handler/mailto"),
        "music" | "musik" | "música" => Some("audio/mpeg"),
        "pictures" | "photos" | "bilder" | "fotos" | "imágenes" => Some("image/jpeg"),
        _ => None,
    };
    if let Some(i) = standard.and_then(|t| gio::AppInfo::default_for_type(t, false)) {
        return of(&i);
    }
    all.iter()
        .filter(|i| i.should_show())
        .filter_map(|i| {
            let (id, name) = of(i)?;
            let short = id.rsplit('.').next().unwrap_or(&id).to_string();
            let how = eyes::fit(&name, said).into_iter().chain(eyes::fit(&short, said)).max()?;
            Some((how, std::cmp::Reverse(name.len()), id, name))
        })
        .max_by_key(|(how, len, ..)| (*how, *len))
        .map(|(_, _, id, name)| (id, name))
        .or_else(|| sounds_like(said, all.iter().filter(|i| i.should_show()).filter_map(of)))
}

/// A name that was heard wrong: "fire fogs" is Firefox. Only if no other one is nearly as like.
fn sounds_like(said: &str, all: impl Iterator<Item = (String, String)>) -> Option<(String, String)> {
    let only = |t: &str| t.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<Vec<_>>();
    let said = only(said);
    if said.len() < 5 {
        return None;
    }
    let like = |n: &str| {
        let n = only(n);
        1.0 - iterum_kuroko::heard::distance(&said, &n, 99) as f64 / said.len().max(n.len()) as f64
    };
    let mut best: Vec<(f64, (String, String))> = all.map(|(id, name)| (like(&name), (id, name))).filter(|(l, _)| *l >= 0.6).collect();
    best.sort_by(|a, b| b.0.total_cmp(&a.0));
    if best.len() > 1 && best[0].0 - best[1].0 < 0.1 {
        return None;
    }
    best.into_iter().next().map(|(_, a)| a)
}

fn set_brightness(percent: u32) -> Result<String, String> {
    let light = std::fs::read_dir("/sys/class/backlight")
        .ok()
        .and_then(|mut d| d.find_map(Result::ok))
        .ok_or("This screen has no brightness to set.")?;
    let max: f64 = std::fs::read_to_string(light.path().join("max_brightness"))
        .ok()
        .and_then(|t| t.trim().parse().ok())
        .ok_or("This screen has no brightness to set.")?;
    // Never quite dark, or nobody could turn it up again.
    let value = (max * f64::from(percent.clamp(1, 100)) / 100.0).round() as u32;
    let name = light.file_name().to_string_lossy().into_owned();
    let bus = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE).map_err(|e| e.to_string())?;
    bus.call_sync(
        Some("org.freedesktop.login1"),
        "/org/freedesktop/login1/session/auto",
        "org.freedesktop.login1.Session",
        "SetBrightness",
        Some(&glib::variant::ToVariant::to_variant(&("backlight", name.as_str(), value))),
        None,
        gio::DBusCallFlags::NONE,
        1000,
        gio::Cancellable::NONE,
    )
    .map_err(|e| e.to_string())?;
    Ok(String::new())
}

impl Hands for Desktop {
    fn place(&mut self, step: &Step) -> Place {
        let Ok(s) = self.state() else { return Place { locked: true, ..Place::default() } };
        let mut p = Place { locked: s.locked, ..Place::default() };
        if let Ok(Reply::Panels(all)) = self.ask(&Request::Panels) {
            p.permission = all.iter().any(|x| x.name == "iterum-menu-permission");
        }
        let window = match step {
            Step::Click { window, .. } | Step::Do { window, .. } => window.or(s.focused),
            _ => s.focused,
        };
        p.app = s.windows.iter().find(|w| Some(w.id) == window).map(|w| w.app.clone()).unwrap_or_default();
        p.left_out = self.set.leave_out.contains(&p.app);
        p.ask_all = self.set.ask == AsksFor::Everything;
        // Only what touches a window needs a look into it.
        p.only_show = self.set.does == KurokoDoes::Show;
        let mut t = self.trusted.borrow_mut();
        p.trusted = t.yes.contains(&p.app);
        t.asked.clone_from(&p.app);
        drop(t);
        if let Step::ClickAt { x, y, .. } | Step::Drag { to_x: x, to_y: y, .. } = step
            && let Some((all, _)) = self.things(window)
            && let Some(eyes) = self.eyes.clone()
        {
            let at = (x * self.scale, y * self.scale);
            p.words = self.context.block_on(eyes.at(&all, at));
            p.password = eyes::focused(&all).is_some_and(eyes::is_password);
        }
        let looks = match step {
            Step::Click { .. } | Step::Type { .. } | Step::Press { .. } => true,
            Step::Do { action, .. } => matches!(Action::parse(action), Some(Action::TypeText | Action::SendKeys)),
            _ => false,
        };
        if looks && let Some((all, _)) = self.things(window) {
            let at = match step {
                Step::Click { name, .. } => self.find(&all, name),
                _ => eyes::focused(&all).cloned(),
            };
            if let Some(t) = &at {
                p.password = eyes::is_password(t) || eyes::focused(&all).is_some_and(eyes::is_password);
                p.words = format!("{} {}", t.name, if matches!(step, Step::Click { .. }) { String::new() } else { eyes::around(&all, t) });
            }
        }
        p
    }

    fn carry_out(&mut self, step: &Step, stop: &Stop) -> Result<String, String> {
        match step {
            Step::Do { action, app, .. } if action == "open" => self.open(app, stop),
            Step::Do { action, to, app, window } => self.act(action, to, app, *window),
            Step::Set { setting, value } => {
                let (part, s) = self.setting(setting)?;
                let v = parse_value(s, &[value]).map_err(|e| e.to_string())?;
                self.config.set(part, s.key, Some(v)).map_err(|e| e.to_string())?;
                Ok(String::new())
            }
            Step::Change { setting, by } => self.change(setting, *by),
            Step::Undo => {
                self.config.reload();
                self.config.undo().map_err(|e| e.to_string())
            }
            Step::Volume { percent } => {
                let s = Sound::read()?;
                let d = s.of(Way::Output).find(|d| d.standard).ok_or("There is no speaker.")?;
                d.set_volume((*percent).min(100))?;
                Ok(String::new())
            }
            Step::Brightness { percent } => set_brightness(*percent),
            Step::Type { text } => self.act("type-text", text, "", None),
            Step::Press { keys } => self.act("send-keys", keys, "", None),
            Step::Click { name, window } => self.click(name, *window),
            Step::Web { address } => {
                gio::AppInfo::launch_default_for_uri(&address.replace(' ', "%20"), gio::AppLaunchContext::NONE)
                    .map_err(|e| e.to_string())?;
                Ok(String::new())
            }
            Step::Show { shape, name, area, points, text, color } => self.show(*shape, name, *area, points, text, color),
            Step::Wipe => {
                self.numbers.clear();
                self.wipe();
                Ok(String::new())
            }
            Step::Numbers => self.number_all(),
            Step::ClickAt { x, y, button, times } => {
                let (window, ..) = self.front()?;
                self.point(window, x * self.scale, y * self.scale, Hit::Click { button: *button, times: *times })
            }
            Step::Drag { x, y, to_x, to_y } => {
                let (window, ..) = self.front()?;
                let k = self.scale;
                let r = self.point(window, x * k, y * k, Hit::Drag { x: to_x * k, y: to_y * k });
                // The desktop moves the mouse in small steps, and the next step of ours has to wait until it let go.
                let end = Instant::now() + Duration::from_secs(3);
                while stop.wait(Duration::from_millis(10)) && Instant::now() < end && self.state().is_ok_and(|s| s.held) {}
                r
            }
            Step::Scroll { down, name } => {
                let (window, width, height) = self.front()?;
                let mut at = (width / 2.0, height / 2.0);
                if !name.is_empty()
                    && let Some((all, _)) = self.things(Some(window))
                    && let Some(t) = eyes::best_of_all(&all, name)
                    && let Some(eyes) = self.eyes.clone()
                    && let Some((a, _)) = self.context.block_on(eyes.area(&all, t))
                {
                    at = a.middle();
                }
                self.point(window, at.0, at.1, Hit::Scroll { down: *down, across: 0.0 })
            }
            Step::Say { text } => Ok(text.clone()),
            Step::Timer { .. } => Err("A timer is kept by the service.".into()),
        }
    }
}

/// What a setting can be, in words that a model understands.
fn can_be(k: &Kind) -> String {
    let names = |c: &[iterum_schema::ChoiceInfo]| c.iter().map(|c| c.value).collect::<Vec<_>>().join(", ");
    match k {
        Kind::Bool => "true or false".into(),
        Kind::Int { min, max, unit, .. } => format!("{min} to {max} {unit}").trim_end().into(),
        Kind::Float { min, max, unit, .. } => format!("{min} to {max} {unit}").trim_end().into(),
        Kind::Choice(c) => format!("one of {}", names(c)),
        Kind::Text { suggest, .. } if !suggest.is_empty() => format!("text, such as {}", suggest.replace('|', ", ")),
        Kind::Text { .. } => "text".into(),
        Kind::Gradient => "a colour such as #3366ff, or up to four".into(),
        Kind::List { .. } | Kind::Records { .. } => "a list, changed only in Settings".into(),
    }
}

impl World for Desktop {
    fn programs(&mut self) -> Vec<String> {
        let out = self.set.leave_out.clone();
        let mut all: Vec<String> = self.state().map(|s| s.windows.into_iter().map(|w| w.app).collect()).unwrap_or_default();
        all.retain(|a| !a.is_empty() && !out.contains(a));
        all.sort();
        all.dedup();
        all
    }

    fn look(&mut self) -> String {
        let out = self.set.leave_out.clone();
        let Ok(s) = self.state() else { return "The desktop doesn't answer.".into() };
        let Some(w) = s.windows.iter().find(|w| Some(w.id) == s.focused) else { return "No window is in use.".into() };
        if s.locked || out.contains(&w.app) {
            return "You may not look into this window.".into();
        }
        let (app, title) = (w.app.clone(), w.title.clone());
        match self.things(None) {
            Some((all, _)) => format!("{app}: {title}\n{}", eyes::tell(&all)),
            None => format!("{app}: {title}\nThis window doesn't say what is in it."),
        }
    }

    fn see(&mut self) -> Result<(String, u32, u32), String> {
        self.picture()
    }

    fn windows(&mut self) -> String {
        let out = self.set.leave_out.clone();
        let Ok(s) = self.state() else { return "The desktop doesn't answer.".into() };
        let line = |w: &iterum_ipc::Window| {
            let used = if Some(w.id) == s.focused { ", in use" } else { "" };
            format!("{}: {} \"{}\", desktop {}{used}", w.id, w.app, w.title, w.desktop)
        };
        s.windows.iter().filter(|w| !out.contains(&w.app)).map(line).collect::<Vec<_>>().join("\n")
    }

    fn settings(&mut self, words: &str) -> String {
        self.config.reload();
        let words: Vec<String> =
            words.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).map(String::from).collect();
        let mut found = vec![];
        for info in iterum_components::all() {
            if info.name == "kuroko" {
                continue;
            }
            let now = self.config.values(info.name);
            for s in &info.settings {
                let text = format!("{} {} {} {}", info.name, s.key, info.help, s.help).to_lowercase().replace('-', " ");
                let n = words.iter().filter(|w| text.contains(w.trim_end_matches('s'))).count() * 2
                    + words.iter().filter(|w| s.key.contains(w.trim_end_matches('s'))).count() * 3;
                if n > 0 {
                    let value = now.and_then(|v| v.get(s.key)).and_then(|v| iterum_config::node_text(s, v)).unwrap_or_default();
                    found.push((n, format!("{}.{} ({}; now: {value}): {}", info.name, s.key, can_be(&s.kind), s.help)));
                }
            }
        }
        found.sort_by_key(|f| std::cmp::Reverse(f.0));
        found.truncate(12);
        if found.is_empty() { "There is no such setting.".into() } else { found.into_iter().map(|f| f.1).collect::<Vec<_>>().join("\n") }
    }
}

/// Whether this PC has what the desktop needs to be worked. For a clear word at the start.
pub fn is_desktop() -> bool {
    std::env::var_os("ITERUM_SOCKET").is_some_and(|p| Path::new(&p).exists())
}
