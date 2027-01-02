// SPDX-License-Identifier: GPL-3.0-or-later
//! The CSS of the user beside the settings (SPEC section 5.10): `style.css` for everything, `designs/NAME.css` for one
//! design and `apps/NAME.css` for one program. A theme and a look may bring a `style.css` too, which counts where they do.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use iterum_css::settings::{Settings, Titled, collect};
use iterum_css::{Mistake, Sheet, Situation};
use iterum_schema::Value;

use crate::history::{Entry, FileChange, History};
use crate::{Config, Diagnostic, Error, Origin};

static EVENING: OnceLock<fn() -> bool> = OnceLock::new();

/// How a program finds out whether it is evening, for who wants light colours by day and dark ones at night. Without it
/// the clock is asked each time, which is slower.
pub fn set_evening(f: fn() -> bool) {
    let _ = EVENING.set(f);
}

fn is_evening() -> bool {
    match EVENING.get() {
        Some(f) => f(),
        None => {
            let out = std::process::Command::new("date").arg("+%H").output().ok();
            let hour = out.and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<u32>().ok());
            hour.is_some_and(|h| !(7..19).contains(&h))
        }
    }
}

/// A sheet and where it stands among the layers.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// `Theme`, `Look` or `Css`.
    pub origin: Origin,
    pub sheet: Sheet,
}

/// What was found in the sheets, and where.
#[derive(Clone, Debug, Default)]
pub(crate) struct Css {
    pub layers: Vec<Layer>,
    pub now: Situation,
    /// Rules for windows by their title, and panels with or without glass.
    pub titled: Vec<Titled>,
    pub panels: Vec<(String, bool)>,
    pub moves: Vec<iterum_css::moves::Move>,
    pub places: BTreeMap<(&'static str, &'static str), (Origin, PathBuf, usize)>,
}

pub(crate) fn diagnostic(m: Mistake) -> Diagnostic {
    Diagnostic { file: m.file, line: m.line, column: 1, message: m.message, hint: m.hint }
}

/// Puts the name of a program in front of every rule of its own file.
fn only_for(mut sheet: Sheet, app: &str) -> Sheet {
    let name: String = app.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    for s in sheet.rules.iter_mut().flat_map(|r| &mut r.selectors) {
        *s = match s.strip_prefix("window") {
            _ if s == ":root" => format!("app.{name}"),
            Some(rest) if !rest.starts_with(|c: char| c.is_alphanumeric() || c == '-') => format!("window.{name}{rest}"),
            _ => format!("app.{name} {s}"),
        };
    }
    sheet
}

impl Config {
    /// Reads every sheet that counts now.
    pub(crate) fn read_css(&self, folders: &[(Origin, PathBuf)], design: Option<&str>, on: bool, scheme: &str) -> Css {
        let now = Situation {
            dark: match scheme {
                "light" => false,
                "auto" => is_evening(),
                _ => true,
            },
            ..Situation::default()
        };
        let mut layers: Vec<Layer> =
            folders.iter().filter_map(|(o, f)| Some(Layer { origin: *o, sheet: iterum_css::read(&f.join("style.css"))? })).collect();
        if on {
            let user = &self.paths().user;
            let mut all = iterum_css::read(&user.join("style.css")).unwrap_or_default();
            if let Some(s) = design.and_then(|d| iterum_css::read(&user.join("designs").join(format!("{d}.css")))) {
                all.add(s);
            }
            for a in names(&user.join("apps")) {
                if let Some(s) = iterum_css::read(&user.join("apps").join(format!("{a}.css"))) {
                    all.add(only_for(s, &a));
                }
            }
            if !all.is_empty() {
                layers.push(Layer { origin: Origin::Css, sheet: all });
            }
        }
        Css { layers, now, ..Css::default() }
    }

    /// The settings that the CSS decides, by layer, and its mistakes.
    pub(crate) fn css_settings(&self, css: &Css) -> (Vec<(Origin, Settings)>, Vec<Diagnostic>) {
        let mut problems = vec![];
        let all: Vec<(Origin, Settings)> = css
            .layers
            .iter()
            .map(|l| {
                let s = collect(&l.sheet, css.now, self.components(), self.app.as_deref());
                let known = |n: &str| iterum_css::names::VARIABLES.iter().any(|(v, _)| *v == n).then(String::new);
                let looks = iterum_css::gtk::write(&l.sheet, css.now, None, &known).mistakes;
                let mut here: Vec<Mistake> = l.sheet.mistakes.iter().chain(&s.mistakes).chain(&looks).cloned().collect();
                here.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
                let mut seen = BTreeSet::new();
                here.retain(|m| seen.insert((m.file.clone(), m.line, m.message.clone())));
                problems.extend(here.into_iter().map(diagnostic));
                (l.origin, s)
            })
            .collect();
        (all, problems)
    }

    /// The mistakes in a sheet that isn't in use.
    pub fn check_css(&self, sheet: &Sheet) -> Vec<Diagnostic> {
        let css = Css { layers: vec![Layer { origin: Origin::Css, sheet: sheet.clone() }], now: self.css.now, ..Css::default() };
        self.css_settings(&css).1
    }

    /// The sheets in use, the one that counts most last.
    pub fn sheets(&self) -> &[Layer] {
        &self.css.layers
    }

    /// What the CSS says about windows with a certain title, as rules for windows.
    pub fn css_window_rules(&self) -> &[Titled] {
        &self.css.titled
    }

    /// Panels that the CSS gives glass, or takes it from.
    pub fn css_panels(&self) -> &[(String, bool)] {
        &self.css.panels
    }

    /// What `@media` was asked with.
    pub fn situation(&self) -> Situation {
        self.css.now
    }

    /// Where the CSS says something about a setting, when it is what counts.
    pub fn css_place(&self, component: &str, key: &str) -> Option<(&Path, usize)> {
        self.css.places.iter().find(|((c, k), _)| *c == component && *k == key).map(|(_, (_, f, l))| (f.as_path(), *l))
    }

    /// For who changes with the time of day: whether the sheets have to be read again.
    pub fn is_late(&self) -> bool {
        let auto = self.values("theme").and_then(|v| v.get("scheme")) == Some(&Value::Text("auto".into()));
        auto && !self.css.layers.is_empty() && is_evening() != self.css.now.dark
    }

    /// The programs that have rules of their own in CSS, by the names they have there.
    pub(crate) fn css_apps(&self) -> BTreeSet<String> {
        let mut all = BTreeSet::new();
        for r in self.css.layers.iter().flat_map(|l| &l.sheet.rules) {
            for s in &r.selectors {
                all.extend(iterum_css::settings::take_program(&mut iterum_css::select::parts(s)).0);
            }
        }
        all
    }

    /// Writes one of the CSS files, as one step in the history.
    pub fn write_css(&mut self, title: &str, file: &Path, text: &str) -> Result<(), Error> {
        if file.extension().is_none_or(|e| e != "css") || !file.starts_with(&self.paths().user) {
            let p = iterum_schema::Problem::new("Only the CSS files in the folder with the settings can be changed here.", "");
            return Err(Error::Problem(p));
        }
        let _lock = self.lock()?;
        let state = self.paths().state.clone();
        let mut history = History::load(&state);
        history.note_hand_edits(&self.paths().user);
        let before = std::fs::read_to_string(file).ok();
        if before.as_deref() == Some(text) {
            return Ok(());
        }
        let change = FileChange { path: file.into(), before, after: Some(text.into()) };
        crate::load::write_all(std::slice::from_ref(&change), false)?;
        history.add(Entry::new(title, vec![change], vec![]));
        history.save(&state).map_err(|e| Error::Io(state.clone(), e))?;
        self.reload();
        Ok(())
    }
}

/// The names of the CSS files in a folder.
pub(crate) fn names(folder: &Path) -> Vec<String> {
    let mut all: Vec<String> = std::fs::read_dir(folder)
        .map(|d| {
            d.filter_map(|e| Some(e.ok()?.path()))
                .filter(|p| p.extension().is_some_and(|e| e == "css"))
                .filter_map(|p| Some(p.file_stem()?.to_string_lossy().into_owned()))
                .filter(|n| !n.starts_with('.'))
                .collect()
        })
        .unwrap_or_default();
    all.sort();
    all
}
