// SPDX-License-Identifier: GPL-3.0-or-later
//! Carries steps out on the real desktop, always in the shortest way: a setting is set and a command is given, and only
//! what has neither is pressed on the screen.

use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gio::prelude::AppInfoExt;
use iterum_components::{Action, AsksFor, Kuroko};
use iterum_config::{Config, parse_value};
use iterum_ipc::{Client, Do, Reply, Request, State};
use iterum_kuroko::brain::World;
use iterum_kuroko::engine::{Hands, Stop};
use iterum_kuroko::guard::Place;
use iterum_kuroko::step::Step;
use iterum_schema::{Choice, Kind, Value};
use iterum_system::sound::{Sound, Way};

use crate::eyes::{self, Eyes, Thing};

/// How long a program may take to show its first window.
const OPENS: Duration = Duration::from_secs(12);

pub struct Desktop {
    client: Client,
    config: Config,
    set: Kuroko,
    eyes: Option<Eyes>,
    context: glib::MainContext,
}

impl Desktop {
    pub fn connect(context: glib::MainContext) -> Result<Self, String> {
        let client = Client::connect().map_err(|e| format!("The desktop doesn't answer: {e}"))?;
        // Without it everything works that needs no look at the screen.
        let eyes = context.block_on(Eyes::open()).inspect_err(|e| eprintln!("{e}")).ok();
        let config = iterum_components::load();
        let set = config.get();
        Ok(Self { client, config, set, eyes, context })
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
        self.set.clone()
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
        let t = eyes::best(&all, name).cloned().ok_or_else(|| format!("There is no \"{name}\" in this window."))?;
        let eyes = self.eyes.clone().ok_or("Programs can't be asked what they show.")?;
        if let Some((x, y)) = self.context.block_on(eyes.press(&t))? {
            let window = window.or(self.state()?.focused).ok_or("No window is in use.")?;
            self.ask(&Request::Click { window, x, y })?;
        }
        Ok(t.name)
    }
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
        let looks = match step {
            Step::Click { .. } | Step::Type { .. } | Step::Press { .. } => true,
            Step::Do { action, .. } => matches!(Action::parse(action), Some(Action::TypeText | Action::SendKeys)),
            _ => false,
        };
        if looks && let Some((all, _)) = self.things(window) {
            let at = match step {
                Step::Click { name, .. } => eyes::best(&all, name),
                _ => eyes::focused(&all),
            };
            if let Some(t) = at {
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
