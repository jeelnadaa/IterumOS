// SPDX-License-Identifier: GPL-3.0-or-later
//! Layers: built-in defaults, then the theme, then a look, then the user's files.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use iterum_schema::{Component, ComponentInfo, Kind, Problem, Record, Setting, Value, Values, closest, unknown};
use kdl::KdlDocument;

use crate::history::{Entry, FileChange, History, SettingChange};
use crate::read::{self, Source};
use crate::{Diagnostic, Error, css, edit};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    /// Folders with one folder per theme. Later ones win.
    pub themes: Vec<PathBuf>,
    /// The user's own files.
    pub user: PathBuf,
    /// History and the last working versions.
    pub state: PathBuf,
}

impl Paths {
    /// The folder with the user's own files, also in safe mode, where they aren't read.
    pub fn own() -> PathBuf {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/".into()));
        let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
        config.unwrap_or_else(|| home.join(".config")).join("iterum")
    }

    /// The normal places, following the XDG rules.
    pub fn standard() -> Self {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/".into()));
        let dir = |var: &str, fallback: &str| {
            std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(fallback))
        };
        let system = std::env::var("XDG_DATA_DIRS").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        let mut themes: Vec<PathBuf> = system.split(':').rev().map(|d| Path::new(d).join("iterum/themes")).collect();
        themes.push(dir("XDG_DATA_HOME", ".local/share").join("iterum/themes"));
        if is_safe() {
            // Something in the user's files may break the desktop. What is changed now lasts until the end of the
            // session, and those files stay as they are.
            let to = dir("XDG_RUNTIME_DIR", ".cache").join("iterum-safe");
            return Self { themes, user: to.join("config"), state: to.join("state") };
        }
        Self { themes, user: Self::own(), state: dir("XDG_STATE_HOME", ".local/state").join("iterum") }
    }
}

/// Whether the desktop runs without the user's settings, because it didn't start with them or because the user
/// wanted it (SPEC section 5.5).
pub fn is_safe() -> bool {
    std::env::var_os("ITERUM_SAFE").is_some_and(|v| !v.is_empty())
}

/// Where a value comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    Default,
    Theme,
    Look,
    /// Chosen by the user, for everything.
    User,
    /// Chosen by the user, for the desktop style in use.
    Design,
    /// Chosen by the user, for one program.
    App,
    /// Written by the user in CSS.
    Css,
    /// Only shown for a moment, to see it before choosing it.
    Preview,
}

/// What a change applies to (SPEC section 6.2). The narrowest choice wins.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Everything,
    /// One desktop style, such as `mac`.
    Design(String),
    /// One program, by the name of its window, such as `org.iterum.Files`.
    App(String),
}

impl Scope {
    fn origin(&self) -> Origin {
        match self {
            Self::Everything => Origin::User,
            Self::Design(_) => Origin::Design,
            Self::App(_) => Origin::App,
        }
    }

    /// The file with what was chosen for it. `None` for everything, which has a file for each part.
    fn file(&self) -> Option<PathBuf> {
        let safe = |n: &str| !n.is_empty() && !n.starts_with('.') && !n.contains(['/', '\\', '\0']);
        match self {
            Self::Design(n) if safe(n) => Some(Path::new("designs").join(format!("{n}.kdl"))),
            Self::App(n) if safe(n) => Some(Path::new("apps").join(format!("{n}.kdl"))),
            _ => None,
        }
    }
}

/// One setting to change. No value means "back to the theme's value".
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub component: String,
    pub key: String,
    pub value: Option<Value>,
}

#[derive(Clone, Debug)]
struct Loaded {
    /// What is on the disk, if it parses.
    current: Option<Source>,
    /// The last version without mistakes, used to fill the holes.
    good: Option<Source>,
    problems: Vec<Diagnostic>,
}

type Resolved = BTreeMap<&'static str, (Values, BTreeMap<&'static str, Origin>)>;

pub struct Config {
    paths: Paths,
    all: Vec<&'static ComponentInfo>,
    layers: Vec<(Origin, Vec<Loaded>)>,
    /// The theme whose shortcuts are used instead of those of the chosen theme.
    keys: Option<Vec<Loaded>>,
    resolved: Resolved,
    problems: Vec<Diagnostic>,
    changed: std::collections::BTreeSet<&'static str>,
    /// The program whose own choices count too.
    pub(crate) app: Option<String>,
    /// What changes are for.
    scope: Scope,
    pub(crate) css: css::Css,
}

/// The component and settings that say which theme and look are in use, and whose shortcuts.
const THEME: (&str, &str, &str, &str) = ("theme", "base", "look", "shortcuts");

/// What belongs to the shortcuts people know. The rest of a theme stays with the theme.
fn is_shortcut(component: &str, key: &str) -> bool {
    component == "shortcuts" || (component, key) == ("keyboard", "cmd-key")
}

impl Config {
    /// Never fails: whatever can't be read is reported and replaced by something that works.
    /// For a program that stays open: with a watcher that was there before the files were read, so that no
    /// change gets lost between the two.
    #[cfg(target_os = "linux")]
    pub fn load_watched(paths: Paths, all: Vec<&'static ComponentInfo>, app: Option<&str>) -> (Self, std::io::Result<crate::Watcher>) {
        let watcher = crate::Watcher::new(&paths);
        (Self::load_for(paths, all, app), watcher)
    }

    pub fn load(paths: Paths, all: Vec<&'static ComponentInfo>) -> Self {
        Self::load_for(paths, all, None)
    }

    /// The same with what the user chose for one program.
    pub fn load_for(paths: Paths, all: Vec<&'static ComponentInfo>, app: Option<&str>) -> Self {
        let mut config = Self {
            paths,
            all,
            layers: vec![],
            keys: None,
            resolved: Resolved::new(),
            problems: vec![],
            changed: Default::default(),
            app: app.map(Into::into),
            scope: Scope::Everything,
            css: css::Css::default(),
        };
        config.reload();
        config.changed.clear();
        config
    }

    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    /// From now on values are those of this scope, and changes are made for it.
    pub fn set_scope(&mut self, scope: Scope) {
        self.app = match &scope {
            Scope::App(a) => Some(a.clone()),
            _ => None,
        };
        self.scope = scope;
        self.reload();
    }

    /// The programs with a look of their own.
    pub fn apps(&self) -> Vec<String> {
        let mut all: Vec<String> = fs::read_dir(self.paths.user.join("apps"))
            .map(|d| {
                d.filter_map(|e| Some(e.ok()?.path()))
                    .filter(|p| p.extension().is_some_and(|e| e == "kdl") && !hidden(p))
                    .filter_map(|p| Some(p.file_stem()?.to_string_lossy().into_owned()))
                    .collect()
            })
            .unwrap_or_default();
        // `app.firefox` in CSS is the same program as `org.mozilla.firefox.kdl`.
        for name in self.css_apps() {
            if !all.iter().any(|a| iterum_css::settings::is_program(&name, a)) {
                all.push(name);
            }
        }
        all.sort();
        all
    }

    pub fn components(&self) -> &[&'static ComponentInfo] {
        &self.all
    }

    pub fn problems(&self) -> &[Diagnostic] {
        &self.problems
    }

    pub fn get<C: Component>(&self) -> C {
        self.resolved.get(C::info().name).map_or_else(C::default, |(v, _)| C::from_values(v))
    }

    pub fn values(&self, component: &str) -> Option<&Values> {
        self.resolved.get(component).map(|(v, _)| v)
    }

    /// What an installed theme says about a setting, without anything of the user. `None` when there is no such theme.
    pub fn of_theme(&self, name: &str, component: &str, key: &str) -> Option<Value> {
        let safe = !name.is_empty() && !name.contains(['/', '\\']) && !name.starts_with('.');
        let folder = self.paths.themes.iter().rev().map(|t| t.join(name)).find(|f| safe && f.is_dir())?;
        let (info, setting) = self.find(component, key).ok()?;
        let found = layer_values(info, &self.read_folder(&folder, &[], false), &mut vec![]).remove(setting.key);
        Some(match (&setting.kind, found) {
            (Kind::Records { settings, merge: true }, Some(Value::Records(new))) => Value::Records(merge(settings, vec![], new)),
            (_, found) => found.unwrap_or_else(|| setting.default.clone()),
        })
    }

    /// What the user's own files say about a setting, for everything and not for one design or program.
    pub fn chosen(&self, component: &str, key: &str) -> Option<Value> {
        let (info, s) = self.find(component, key).ok()?;
        let files = self.layers.iter().find(|(o, _)| *o == Origin::User).map_or(&[][..], |(_, l)| l);
        layer_values(info, files, &mut vec![]).remove(s.key)
    }

    pub fn origin(&self, component: &str, key: &str) -> Origin {
        self.resolved.get(component).and_then(|(_, o)| o.get(key).copied()).unwrap_or(Origin::Default)
    }

    pub fn find(&self, component: &str, key: &str) -> Result<(&'static ComponentInfo, &'static Setting), Problem> {
        let info = self.all.iter().find(|i| i.name == component).ok_or_else(|| {
            let hint = closest(component, self.all.iter().map(|i| i.name));
            Problem::new(
                format!("There is no part called \"{component}\"."),
                hint.map_or_else(String::new, |k| format!("Did you mean \"{k}\"?")),
            )
        })?;
        let setting = info.setting(key).ok_or_else(|| unknown(key, &info.settings))?;
        Ok((info, setting))
    }

    /// Reads everything again. Returns the components whose values changed.
    pub fn reload(&mut self) -> Vec<&'static str> {
        let mut old: BTreeMap<Origin, Vec<Loaded>> = std::mem::take(&mut self.layers).into_iter().collect();
        let mut before = |o: Origin| old.remove(&o).unwrap_or_default();
        let user = self.read_folder(&self.paths.user, &before(Origin::User), true);
        let tried: Vec<Loaded> = self.read_file(self.preview_file(), &[], false).into_iter().collect();
        let chosen = |key: &str| -> Option<String> {
            let (info, _) = self.find(THEME.0, key).ok()?;
            let mut values = layer_values(info, &user, &mut vec![]);
            values.extend(layer_values(info, &tried, &mut vec![]));
            match values.get(key).cloned().or_else(|| info.setting(key).map(|s| s.default.clone())) {
                Some(Value::Text(t)) if !t.is_empty() => Some(t),
                _ => None,
            }
        };
        let (theme, look) = (chosen(THEME.1), chosen(THEME.2));
        let base = theme.clone();
        let keys = chosen(THEME.3).filter(|k| Some(k) != theme.as_ref());
        let mut missing = Vec::new();
        let mut layers = Vec::new();
        let mut own_keys = None;
        let mut folders = vec![];
        for (origin, name, word) in [(Some(Origin::Theme), theme, "theme"), (Some(Origin::Look), look, "look"), (None, keys, "theme")] {
            let Some(name) = name else { continue };
            let safe = !name.contains(['/', '\\']) && !name.starts_with('.');
            let folder = self.paths.themes.iter().rev().map(|t| t.join(&name)).find(|f| safe && f.is_dir());
            match folder {
                Some(f) => match origin {
                    Some(o) => {
                        layers.push((o, self.read_folder(&f, &[], false)));
                        folders.push((o, f));
                    }
                    None => own_keys = Some(self.read_folder(&f, &[], false)),
                },
                None if self.paths.themes.iter().any(|t| t.is_dir()) => {
                    missing.push(Diagnostic {
                        file: self.paths.user.join("theme.kdl"),
                        line: 1,
                        column: 1,
                        message: format!("The {word} \"{name}\" isn't installed."),
                        hint: "The defaults are used until it is.".into(),
                    });
                }
                None => {}
            }
        }
        // The style can only be chosen for everything, so it is known now.
        let design = match &self.scope {
            Scope::Design(d) => Some(d.clone()),
            _ => base,
        };
        layers.push((Origin::User, user));
        let style = design.clone();
        for scope in [design.map(Scope::Design), self.app.clone().map(Scope::App)].into_iter().flatten() {
            let Some(file) = scope.file() else { continue };
            let read = self.read_file(self.paths.user.join(file), &before(scope.origin()), true);
            layers.push((scope.origin(), read.into_iter().collect()));
        }
        self.layers = layers;
        self.keys = own_keys;
        let theme = self.find(THEME.0, THEME.1).map(|(i, _)| self.resolve_one(i, Origin::App).0).unwrap_or_default();
        let on = theme.get("css") != Some(&Value::Bool(false));
        let scheme = if let Some(Value::Text(t)) = theme.get("scheme") { t.as_str() } else { "dark" };
        let mut css = self.read_css(&folders, style.as_deref(), on, scheme);
        let (mut said, mut wrong) = self.css_settings(&css);
        // The CSS may say itself whether it is light or dark.
        let own = said.iter().flat_map(|(_, s)| &s.found).rfind(|f| (f.component, f.key) == ("theme", "scheme")).map(|f| f.value.clone());
        if let Some(Value::Text(own)) = own.filter(|o| *o != Value::Text(scheme.into())) {
            css = self.read_css(&folders, style.as_deref(), on, &own);
            (said, wrong) = self.css_settings(&css);
        }
        self.problems =
            self.layers.iter().flat_map(|(_, l)| l.iter().flat_map(|f| f.problems.clone())).chain(missing).chain(wrong).collect();
        if (&css.layers, css.now) != (&self.css.layers, self.css.now) {
            self.changed.insert("css");
        }
        for (origin, s) in &said {
            css.titled.extend(s.titled.iter().cloned());
            css.panels.extend(s.panels.iter().cloned());
            css.moves.extend(s.moves.iter().cloned());
            for f in &s.found {
                css.places.insert((f.component, f.key), (*origin, f.file.clone(), f.line));
            }
        }
        self.css = css;
        if !tried.is_empty() {
            self.layers.push((Origin::Preview, tried));
        }

        let new = self.resolve(&said);
        let changed: Vec<&'static str> =
            new.iter().filter(|(k, v)| self.resolved.get(*k).map(|o| &o.0) != Some(&v.0)).map(|(k, _)| *k).collect();
        self.resolved = new;
        self.changed.extend(&changed);
        changed
    }

    /// Components that changed since the last call, however it happened.
    pub fn take_changed(&mut self) -> Vec<&'static str> {
        std::mem::take(&mut self.changed).into_iter().collect()
    }

    fn read_folder(&self, folder: &Path, before: &[Loaded], user: bool) -> Vec<Loaded> {
        let mut files: Vec<PathBuf> = fs::read_dir(folder)
            .map(|d| d.filter_map(|e| Some(e.ok()?.path())).filter(|p| p.extension().is_some_and(|e| e == "kdl") && !hidden(p)).collect())
            .unwrap_or_default();
        files.sort();
        files.into_iter().filter_map(|path| self.read_file(path, before, user)).collect()
    }

    fn read_file(&self, path: PathBuf, before: &[Loaded], user: bool) -> Option<Loaded> {
        // `designs/mac.kdl` and `apps/mac.kdl` are different files.
        let kept =
            path.strip_prefix(&self.paths.user).ok().map(|n| self.paths.state.join("good").join(n.to_string_lossy().replace('/', ".")));
        let previous = |path: &Path| {
            before
                .iter()
                .find(|l| [&l.current, &l.good].into_iter().flatten().any(|s| s.path == path))
                .and_then(|l| l.good.clone())
                .or_else(|| {
                    let text = fs::read_to_string(kept.as_ref().filter(|_| user)?).ok()?;
                    read::parse(path, &text).ok()
                })
        };
        let text = match fs::read(&path) {
            Ok(bytes) => String::from_utf8(bytes).map_err(|_| Problem::new("The file isn't plain text.", "Save it as UTF-8.")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return None,
            Err(e) => Err(Problem::new(format!("The file can't be read: {e}."), "")),
        };
        let parsed = text.map_err(|p| read::diagnostic(&path, "", 0, p)).and_then(|t| read::parse(&path, &t));
        let mut problems = Vec::new();
        match parsed {
            Err(d) => Some(Loaded { current: None, good: previous(&path), problems: vec![d] }),
            Ok(source) => {
                read::strays(&self.all, &source, &mut problems);
                for info in &self.all {
                    read::component(info, &source, &mut problems);
                }
                problems.sort_by_key(|d| (d.line, d.column));
                problems.dedup();
                let good = if problems.is_empty() {
                    if let (true, Some(kept)) = (user, &kept)
                        && fs::read_to_string(kept).ok().as_deref() != Some(&source.text)
                    {
                        // Only a convenience for the next start, so failing is fine.
                        // Waiting for the disk here would delay every change by the user.
                        let _ = write(kept, &source.text, false);
                    }
                    Some(source.clone())
                } else {
                    previous(&path)
                };
                Some(Loaded { current: Some(source), good, problems })
            }
        }
    }

    /// What the files say, with what the CSS says in its place: that of a theme or a look right after it, and that of the
    /// user last.
    fn resolve(&mut self, said: &[(Origin, iterum_css::settings::Settings)]) -> Resolved {
        let mut all: Resolved = self.all.iter().map(|info| (info.name, self.resolve_one(info, Origin::App))).collect();
        self.css.places.retain(|(c, k), (from, ..)| {
            let Some((values, origins)) = all.get_mut(c) else { return false };
            let counts = origins.get(k).is_none_or(|o| *o <= *from);
            let found = said.iter().filter(|(o, _)| o == from).flat_map(|(_, s)| &s.found).rfind(|f| (f.component, f.key) == (*c, *k));
            if let (true, Some(f)) = (counts, found) {
                values.insert(f.key, f.value.clone());
                origins.insert(f.key, *from);
            }
            counts
        });
        // What is only tried out lies over all of it.
        if let Some((_, tried)) = self.layers.iter().find(|(o, _)| *o == Origin::Preview) {
            for info in &self.all {
                if let Some((values, origins)) = all.get_mut(info.name) {
                    for (key, v) in layer_values(info, tried, &mut vec![]) {
                        values.insert(key, v);
                        origins.insert(key, Origin::Preview);
                    }
                }
            }
        }
        // Movements are entries in a list. Each changes the one for the same moment.
        if let Some((v, _)) = all.get_mut("animations").filter(|_| !self.css.moves.is_empty())
            && let (Some(mut a), Some(mut c)) = (v.remove("animation"), v.remove("curve"))
        {
            iterum_css::moves::over(&self.css.moves, &mut a, &mut c);
            v.insert("animation", a);
            v.insert("curve", c);
        }
        all
    }

    /// The values of a component using layers up to `top`.
    fn resolve_one(&self, info: &'static ComponentInfo, top: Origin) -> (Values, BTreeMap<&'static str, Origin>) {
        let mut values: Values = info.settings.iter().map(|s| (s.key, s.default.clone())).collect();
        let mut origins = BTreeMap::new();
        for (origin, files) in self.layers.iter().filter(|(o, _)| *o <= top) {
            let mut found = layer_values(info, files, &mut vec![]);
            if let (Origin::Theme, Some(keys)) = (origin, &self.keys) {
                found.retain(|key, _| !is_shortcut(info.name, key));
                found.extend(layer_values(info, keys, &mut vec![]).into_iter().filter(|(key, _)| is_shortcut(info.name, key)));
            }
            for (key, value) in found {
                let setting = info.setting(key).expect("known");
                let merged = match (&setting.kind, value, values.remove(key)) {
                    (Kind::Records { settings, merge: true }, Value::Records(new), Some(Value::Records(old))) => {
                        Value::Records(merge(settings, old, new))
                    }
                    (Kind::Records { settings, merge: true }, Value::Records(new), _) => Value::Records(merge(settings, vec![], new)),
                    (_, new, _) => new,
                };
                values.insert(key, merged);
                origins.insert(key, *origin);
            }
        }
        (values, origins)
    }

    /// The files changes are made in.
    fn user_files(&self) -> &[Loaded] {
        let wanted = self.scope.origin();
        self.layers.iter().find(|(o, _)| *o == wanted).map_or(&[], |(_, l)| l)
    }

    /// The values without what was chosen for this scope.
    fn below(&self) -> Origin {
        match self.scope {
            Scope::Everything => Origin::Look,
            Scope::Design(_) => Origin::User,
            Scope::App(_) => Origin::Design,
        }
    }

    /// Changes one setting. `None` goes back to the theme's value.
    pub fn set(&mut self, component: &str, key: &str, value: Option<Value>) -> Result<(), Error> {
        let (info, setting) = self.find(component, key)?;
        let title = format!("{}: {}", info.title, setting.title);
        self.apply(&title, &[Change { component: component.into(), key: key.into(), value }])
    }

    /// Makes several changes as one step in the history. Either all are made or none.
    pub fn apply(&mut self, title: &str, changes: &[Change]) -> Result<(), Error> {
        let _lock = self.lock()?;
        self.reload();
        let mut history = History::load(&self.paths.state);
        history.note_hand_edits(&self.paths.user);

        // Another desktop style changes what things look like, not which keys do what (SPEC section 4). Those of the
        // style before stay, unless the same change says something about them.
        let is = |c: &Change, key: &str| c.component == THEME.0 && c.key == key;
        let style = changes.iter().any(|c| is(c, THEME.1)) && !changes.iter().any(|c| is(c, THEME.3));
        let now = |key: &str| match self.values(THEME.0).and_then(|v| v.get(key)) {
            Some(Value::Text(t)) => t.clone(),
            _ => String::new(),
        };
        let keep = (style && now(THEME.3).is_empty() && self.find(THEME.0, THEME.3).is_ok()).then(|| Change {
            component: THEME.0.into(),
            key: THEME.3.into(),
            value: Some(Value::Text(now(THEME.1))),
        });

        let mut texts: BTreeMap<PathBuf, (Option<String>, String)> = BTreeMap::new();
        let mut record = Vec::new();
        for change in changes.iter().chain(keep.as_ref()) {
            let (info, setting) = self.find(&change.component, &change.key)?;
            let value = change.value.clone().map(|v| setting.check(v)).transpose()?;
            let lower = self.resolve_one(info, self.below()).0.remove(setting.key).expect("known");
            let before = layer_values(info, self.user_files(), &mut vec![]).remove(setting.key);
            let own = value.and_then(|v| match (&setting.kind, v, &lower) {
                (_, v, l) if v == *l => None,
                (Kind::Records { settings, merge: true }, Value::Records(want), Value::Records(low)) => {
                    {
                        // Lines that are already in the file keep their order.
                        let old = if let Some(Value::Records(r)) = &before { r.as_slice() } else { &[] };
                        let mut new = difference(settings, low, &want);
                        new.sort_by_key(|n| old.iter().position(|o| identity(settings, o) == identity(settings, n)).unwrap_or(usize::MAX));
                        Some(Value::Records(new))
                    }
                }
                (_, v, _) => Some(v),
            });
            record.push(SettingChange { component: info.name.into(), key: setting.key.into(), before });
            self.edit_files(info, setting, own.as_ref(), &mut texts)?;
        }
        texts.retain(|_, (before, after)| before.as_ref() != Some(after) && !(before.is_none() && after.is_empty()));
        if texts.is_empty() {
            return Ok(());
        }
        let files: Vec<FileChange> =
            texts.into_iter().map(|(path, (before, after))| FileChange { path, before, after: Some(after) }).collect();
        write_all(&files, false)?;
        history.add(Entry::new(title, files, record));
        history.save(&self.paths.state).map_err(|e| Error::Io(self.paths.state.clone(), e))?;
        self.reload();
        Ok(())
    }

    /// Changes that depend on those before them, such as a list that is compared with a set chosen in the same breath.
    /// They are one step in the history.
    pub fn apply_in_turn(&mut self, title: &str, steps: &[Vec<Change>]) -> Result<(), Error> {
        let before = self.history().len();
        for s in steps {
            self.apply(title, s)?;
        }
        let _lock = self.lock()?;
        let mut history = History::load(&self.paths.state);
        let n = history.entries.len().saturating_sub(before);
        history.join_last(n);
        history.save(&self.paths.state).map_err(|e| Error::Io(self.paths.state.clone(), e))
    }

    /// Edits the texts, choosing the file a setting is already in.
    fn edit_files(
        &self,
        info: &'static ComponentInfo,
        setting: &'static Setting,
        value: Option<&Value>,
        texts: &mut BTreeMap<PathBuf, (Option<String>, String)>,
    ) -> Result<(), Error> {
        let has_setting =
            |doc: &KdlDocument| read::blocks(info, doc).iter().any(|b| b.nodes().iter().any(|n| n.name().value() == setting.key));
        let has_block = |doc: &KdlDocument| !info.bare && doc.nodes().iter().any(|n| n.name().value() == info.name);
        let mut open: Vec<(PathBuf, Option<String>, String, KdlDocument)> = Vec::new();
        let default_path = match self.scope.file() {
            Some(f) => self.paths.user.join(f),
            None if self.scope == Scope::Everything => self.paths.user.join(format!("{}.kdl", info.file)),
            None => return Err(Error::Problem(Problem::new("That isn't the name of a program or a desktop style.", ""))),
        };
        if self.scope != Scope::Everything && (info.name == THEME.0 && setting.key == THEME.1) {
            return Err(Error::Problem(Problem::new(
                "The desktop style is always for everything.",
                "Choose single settings for this program instead.",
            )));
        }
        for file in self.user_files() {
            match (&file.current, file.problems.first()) {
                (Some(s), _) => {
                    let (before, now) = texts.get(&s.path).cloned().unwrap_or_else(|| (Some(s.text.clone()), s.text.clone()));
                    let doc = read::parse(&s.path, &now).map_err(Error::Broken)?.doc;
                    open.push((s.path.clone(), before, now, doc));
                }
                (None, Some(problem)) if problem.file == default_path => return Err(Error::Broken(problem.clone())),
                _ => {}
            }
        }
        for (path, (before, now)) in texts.iter() {
            if !open.iter().any(|(p, ..)| p == path) {
                let doc = read::parse(path, now).map_err(Error::Broken)?.doc;
                open.push((path.clone(), before.clone(), now.clone(), doc));
            }
        }
        let home = open
            .iter()
            .rposition(|(.., d)| has_setting(d))
            .or_else(|| open.iter().rposition(|(.., d)| has_block(d)))
            .or_else(|| open.iter().position(|(p, ..)| *p == default_path));
        if home.is_none() {
            if value.is_none() {
                return Ok(());
            }
            open.push((default_path, None, String::new(), KdlDocument::new()));
        }
        let home = home.unwrap_or(open.len() - 1);
        for (i, (path, before, now, doc)) in open.into_iter().enumerate() {
            let wanted = if i == home { value } else { None };
            if i != home && !has_setting(&doc) {
                continue;
            }
            let new = edit::set(&now, &doc, info, setting, wanted);
            // Never write something that doesn't say what was asked.
            let stuck = || {
                Error::Problem(Problem::new(
                    format!("\"{}\" couldn't be changed automatically in {}.", setting.key, path.display()),
                    "Please change it in the file.",
                ))
            };
            let source = read::parse(&path, &new).map_err(|_| stuck())?;
            let mut old_problems = Vec::new();
            let mut others = read::component(info, &Source { path: path.clone(), text: now.clone(), doc: doc.clone() }, &mut old_problems);
            let mut after = read::component(info, &source, &mut vec![]);
            others.remove(setting.key);
            if !read::same_value(setting, after.remove(setting.key).as_ref(), wanted) || others != after {
                return Err(stuck());
            }
            texts.insert(path, (before, new));
        }
        Ok(())
    }

    /// Takes back the last change and returns what it was.
    pub fn undo(&mut self) -> Result<String, Error> {
        self.step(true)
    }

    pub fn redo(&mut self) -> Result<String, Error> {
        self.step(false)
    }

    fn step(&mut self, back: bool) -> Result<String, Error> {
        let _lock = self.lock()?;
        let mut history = History::load(&self.paths.state);
        history.note_hand_edits(&self.paths.user);
        let entry = if back { history.back() } else { history.forward() };
        let entry = entry.ok_or(if back { Error::NothingToUndo } else { Error::NothingToRedo })?;
        write_all(&entry.files, back)?;
        history.save(&self.paths.state).map_err(|e| Error::Io(self.paths.state.clone(), e))?;
        self.reload();
        Ok(entry.title)
    }

    /// Installed desktop styles and looks.
    pub fn themes(&self) -> Vec<String> {
        let folders = self.paths.themes.iter().filter_map(|t| fs::read_dir(t).ok()).flatten().filter_map(|e| Some(e.ok()?.path()));
        let mut names: Vec<String> =
            folders.filter(|p| p.is_dir() && !hidden(p)).filter_map(|p| Some(p.file_name()?.to_string_lossy().into_owned())).collect();
        names.sort();
        names.dedup();
        names
    }

    /// Every change, oldest first, and whether it is in effect.
    pub fn history(&self) -> Vec<Entry> {
        History::load(&self.paths.state).entries
    }

    pub(crate) fn lock(&self) -> Result<File, Error> {
        let path = self.paths.state.join("lock");
        let open = || {
            fs::create_dir_all(&self.paths.state)?;
            let f = File::create(&path)?;
            f.lock()?;
            Ok(f)
        };
        open().map_err(|e| Error::Io(path.clone(), e))
    }
}

fn hidden(p: &Path) -> bool {
    p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))
}

/// What a folder of files says about a component. Later files win.
fn layer_values(info: &'static ComponentInfo, files: &[Loaded], problems: &mut Vec<Diagnostic>) -> Values {
    let mut out = Values::new();
    for file in files {
        let Some(current) = file.current.as_ref().or(file.good.as_ref()) else { continue };
        let mut values = read::component(info, current, problems);
        if let (false, Some(good)) = (file.problems.is_empty(), &file.good) {
            let named = |key: &str| read::blocks(info, &current.doc).iter().any(|b| b.nodes().iter().any(|n| n.name().value() == key));
            for (key, value) in read::component(info, good, &mut vec![]) {
                if !values.contains_key(key) && named(key) {
                    values.insert(key, value);
                }
            }
        }
        for (key, value) in values {
            let joined = match (out.remove(key), value) {
                (Some(Value::List(mut a)), Value::List(b)) => {
                    a.extend(b);
                    Value::List(a)
                }
                (Some(Value::Records(mut a)), Value::Records(b)) => {
                    a.extend(b);
                    Value::Records(a)
                }
                (_, v) => v,
            };
            out.insert(key, joined);
        }
    }
    out
}

fn identity<'a>(settings: &'a [Setting], r: &'a Record) -> Vec<&'a Value> {
    settings.iter().filter(|s| s.identity).map(|s| r.get(s.key).unwrap_or(&s.default)).collect()
}

/// An entry with nothing but its identity means "remove it".
fn removes(settings: &[Setting], r: &Record) -> bool {
    r.keys().all(|k| settings.iter().any(|s| s.identity && s.key == k))
}

fn merge(settings: &[Setting], old: Vec<Record>, new: Vec<Record>) -> Vec<Record> {
    let mut out = old;
    for r in new {
        let same = out.iter().position(|o| identity(settings, o) == identity(settings, &r));
        match (same, removes(settings, &r)) {
            (Some(i), true) => {
                out.remove(i);
            }
            (Some(i), false) => out[i] = r,
            (None, true) => {}
            (None, false) => out.push(r),
        }
    }
    out
}

/// What the user's file must say so that merging it with `low` gives `want`.
fn difference(settings: &[Setting], low: &[Record], want: &[Record]) -> Vec<Record> {
    let removed = low.iter().filter(|l| !want.iter().any(|w| identity(settings, w) == identity(settings, l))).map(|l| {
        l.iter().filter(|(k, _)| settings.iter().any(|s| s.identity && s.key == **k)).map(|(k, v)| (k.clone(), v.clone())).collect()
    });
    want.iter().filter(|w| !low.iter().any(|l| read::same(settings, l, w))).cloned().chain(removed).collect()
}

/// Replaces a file in one step, so a power cut leaves the old or the new one, never half.
/// A file that is a link, as many people keep in a dotfiles folder, stays a link.
fn write(path: &Path, text: &str, safe: bool) -> io::Result<()> {
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.into());
    let folder = target.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(folder)?;
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let temporary = folder.join(format!(".{name}.{}.new", std::process::id()));
    let result = (|| {
        let mut f = File::create(&temporary)?;
        io::Write::write_all(&mut f, text.as_bytes())?;
        if let Ok(old) = fs::metadata(&target) {
            f.set_permissions(old.permissions())?;
        }
        if safe {
            f.sync_all()?;
        }
        fs::rename(&temporary, &target)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn put(path: &Path, text: Option<&String>) -> io::Result<()> {
    match text {
        Some(t) => write(path, t, true),
        None => match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

/// Writes all files, or puts back the ones already written if one fails.
pub(crate) fn write_all(files: &[FileChange], back: bool) -> Result<(), Error> {
    let sides = |f: &FileChange| if back { (f.after.clone(), f.before.clone()) } else { (f.before.clone(), f.after.clone()) };
    for (i, f) in files.iter().enumerate() {
        if let Err(e) = put(&f.path, sides(f).1.as_ref()) {
            for f in &files[..i] {
                let _ = put(&f.path, sides(f).0.as_ref());
            }
            return Err(Error::Io(f.path.clone(), e));
        }
    }
    Ok(())
}
