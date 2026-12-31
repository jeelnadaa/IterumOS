// SPDX-License-Identifier: GPL-3.0-or-later
//! One declaration per component. The config files, the visual editor, the
//! command line and the guide are all made from it, so none can fall behind.
//!
//! ```
//! use iterum_schema::{Choice, Component};
//!
//! #[derive(Choice, Clone, Copy, Debug, PartialEq)]
//! enum Side {
//!     /// On the left.
//!     Left,
//!     /// On the right.
//!     Right,
//! }
//!
//! /// Shows what is inside the selected file.
//! #[derive(Component, Clone, Debug)]
//! #[component(group = "Files")]
//! struct PreviewPanel {
//!     /// Which side of the window the panel sits on.
//!     #[setting(default = Side::Right)]
//!     position: Side,
//!     /// Panel width.
//!     #[setting(default = 320u32, range = 160..=800, unit = "px")]
//!     width: u32,
//! }
//!
//! let info = PreviewPanel::info();
//! assert_eq!(info.name, "preview-panel");
//! assert_eq!(info.settings[1].title, "Width");
//! assert_eq!(PreviewPanel::default().width, 320);
//! ```

extern crate self as iterum_schema;

use std::collections::BTreeMap;

pub mod keys;

pub use iterum_schema_derive::{Choice, Component};
use serde::{Deserialize, Serialize};

pub type Values = BTreeMap<&'static str, Value>;
/// One entry in a list such as shortcuts or window rules.
pub type Record = BTreeMap<String, Value>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    Gradient(Gradient),
    List(Vec<String>),
    Records(Vec<Record>),
}

/// One to four colours, and the direction they run in. `accent` stands for the accent colour.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gradient {
    pub colors: Vec<String>,
    pub angle: i64,
}

impl Gradient {
    pub fn solid(color: &str) -> Self {
        Self { colors: vec![color.into()], angle: 0 }
    }
}

impl From<&str> for Gradient {
    fn from(color: &str) -> Self {
        Self::solid(color)
    }
}

/// What a piece of text means, so the editor can show the right control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    Plain,
    Color,
    Path,
    Font,
    /// A key combination such as `Super+E`.
    Keys,
    /// An installed program.
    App,
    Command,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Bool,
    Int {
        min: i64,
        max: i64,
        step: i64,
        unit: &'static str,
    },
    Float {
        min: f64,
        max: f64,
        step: f64,
        unit: &'static str,
    },
    /// `suggest` holds common answers, separated by `|`. Others are allowed.
    Text {
        kind: TextKind,
        suggest: &'static str,
    },
    Choice(&'static [ChoiceInfo]),
    Gradient,
    /// Several values, written as repeated lines. No choices means any text.
    List {
        choices: &'static [ChoiceInfo],
        kind: TextKind,
        suggest: &'static str,
    },
    /// Several entries with settings of their own. With `merge`, an entry
    /// replaces the one from the theme with the same identity settings, and an
    /// entry that has nothing else removes it.
    Records {
        settings: &'static [Setting],
        merge: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChoiceInfo {
    pub value: &'static str,
    pub title: &'static str,
    pub help: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    pub key: &'static str,
    pub title: &'static str,
    pub help: &'static str,
    pub kind: Kind,
    pub default: Value,
    pub optional: bool,
    /// Shown under "Advanced" in the visual editor.
    pub advanced: bool,
    /// In an entry: written on its own line instead of beside the name.
    pub child: bool,
    /// In an entry: written without its name, straight after the entry's name.
    pub positional: bool,
    /// In an entry: tells entries apart, such as the keys of a shortcut.
    pub identity: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ComponentInfo {
    pub name: &'static str,
    pub title: &'static str,
    pub help: &'static str,
    pub group: &'static str,
    /// File name without `.kdl`.
    pub file: &'static str,
    /// The settings stand at the top of the file, not inside `name { }`.
    pub bare: bool,
    pub settings: Vec<Setting>,
}

impl ComponentInfo {
    pub fn setting(&self, key: &str) -> Option<&Setting> {
        self.settings.iter().find(|s| s.key == key)
    }
}

pub trait Component: Default + Clone {
    fn info() -> &'static ComponentInfo;
    /// Missing or unusable values keep their default.
    fn from_values(values: &Values) -> Self;
    fn values(&self) -> Values;
}

pub trait Choice: Sized + Copy + 'static {
    const OPTIONS: &'static [ChoiceInfo];
    const ALL: &'static [Self];
    fn parse(text: &str) -> Option<Self>;
    fn as_str(&self) -> &'static str;
}

/// Limits and meaning given in `#[setting(...)]`.
#[derive(Clone, Copy, Debug)]
pub struct Hints {
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
    pub unit: &'static str,
    pub text: Option<TextKind>,
    pub suggest: &'static str,
}

/// A type that can be used for a setting.
pub trait SettingType: Sized {
    fn kind(hints: &Hints) -> Kind;
    fn from_value(value: &Value) -> Option<Self>;
    fn to_value(&self) -> Value;
}

impl SettingType for bool {
    fn kind(_: &Hints) -> Kind {
        Kind::Bool
    }
    fn from_value(value: &Value) -> Option<Self> {
        if let Value::Bool(b) = value { Some(*b) } else { None }
    }
    fn to_value(&self) -> Value {
        Value::Bool(*self)
    }
}

macro_rules! whole_numbers {
    ($($t:ty),*) => {$(
        impl SettingType for $t {
            fn kind(h: &Hints) -> Kind {
                Kind::Int {
                    min: h.min.map_or(<$t>::MIN as i64, |v| v as i64),
                    max: h.max.map_or(<$t>::MAX as i64, |v| v as i64),
                    step: h.step.map_or(1, |v| v as i64),
                    unit: h.unit,
                }
            }
            fn from_value(value: &Value) -> Option<Self> {
                if let Value::Int(i) = value { <$t>::try_from(*i).ok() } else { None }
            }
            fn to_value(&self) -> Value { Value::Int(i64::from(*self)) }
        }
    )*};
}
whole_numbers!(i32, u32);

impl SettingType for f64 {
    fn kind(h: &Hints) -> Kind {
        Kind::Float { min: h.min.unwrap_or(f64::MIN), max: h.max.unwrap_or(f64::MAX), step: h.step.unwrap_or(0.05), unit: h.unit }
    }
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Float(f) => Some(*f),
            Value::Int(i) => Some(*i as f64),
            _ => None,
        }
    }
    fn to_value(&self) -> Value {
        Value::Float(*self)
    }
}

impl SettingType for String {
    fn kind(h: &Hints) -> Kind {
        Kind::Text { kind: h.text.unwrap_or(TextKind::Plain), suggest: h.suggest }
    }
    fn from_value(value: &Value) -> Option<Self> {
        if let Value::Text(t) = value { Some(t.clone()) } else { None }
    }
    fn to_value(&self) -> Value {
        Value::Text(self.clone())
    }
}

impl SettingType for Gradient {
    fn kind(_: &Hints) -> Kind {
        Kind::Gradient
    }
    fn from_value(value: &Value) -> Option<Self> {
        if let Value::Gradient(g) = value { Some(g.clone()) } else { None }
    }
    fn to_value(&self) -> Value {
        Value::Gradient(self.clone())
    }
}

/// Text or choices that can be used in a list.
pub trait ListItem: Sized {
    const CHOICES: &'static [ChoiceInfo];
    fn parse_item(text: &str) -> Option<Self>;
    fn item(&self) -> String;
}

impl ListItem for String {
    const CHOICES: &'static [ChoiceInfo] = &[];
    fn parse_item(text: &str) -> Option<Self> {
        Some(text.into())
    }
    fn item(&self) -> String {
        self.clone()
    }
}

impl<C: Choice> ListItem for C {
    const CHOICES: &'static [ChoiceInfo] = C::OPTIONS;
    fn parse_item(text: &str) -> Option<Self> {
        C::parse(text)
    }
    fn item(&self) -> String {
        self.as_str().into()
    }
}

impl<T: ListItem> SettingType for Vec<T> {
    fn kind(h: &Hints) -> Kind {
        Kind::List { choices: T::CHOICES, kind: h.text.unwrap_or(TextKind::Plain), suggest: h.suggest }
    }
    fn from_value(value: &Value) -> Option<Self> {
        if let Value::List(l) = value { l.iter().map(|t| T::parse_item(t)).collect() } else { None }
    }
    fn to_value(&self) -> Value {
        Value::List(self.iter().map(ListItem::item).collect())
    }
}

#[doc(hidden)]
pub fn records_from<T: Component>(value: &Value) -> Option<Vec<T>> {
    let Value::Records(records) = value else { return None };
    Some(
        records
            .iter()
            .map(|r| {
                let values = T::info().settings.iter().filter_map(|s| Some((s.key, r.get(s.key)?.clone()))).collect();
                T::from_values(&values)
            })
            .collect(),
    )
}

/// Only what differs from the default is kept, so files stay short.
#[doc(hidden)]
pub fn records_to<T: Component>(items: &[T]) -> Value {
    let defaults = T::default().values();
    Value::Records(
        items
            .iter()
            .map(|t| {
                t.values()
                    .into_iter()
                    .filter(|(k, v)| defaults.get(k) != Some(v) || T::info().setting(k).is_some_and(|s| s.positional))
                    .map(|(k, v)| (k.to_string(), v))
                    .collect()
            })
            .collect(),
    )
}

/// `#RGB`, `#RRGGBB` or `#RRGGBBAA` as red, green, blue and alpha from 0 to 1.
pub fn parse_color(text: &str) -> Option<[f32; 4]> {
    let hex = text.strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let long = match hex.len() {
        3 => hex.chars().flat_map(|c| [c, c]).chain(['f', 'f']).collect(),
        6 => format!("{hex}ff"),
        8 => hex.to_string(),
        _ => return None,
    };
    let mut out = [0.0; 4];
    for (i, o) in out.iter_mut().enumerate() {
        *o = f32::from(u8::from_str_radix(&long[i * 2..i * 2 + 2], 16).ok()?) / 255.0;
    }
    Some(out)
}

/// The closest known word, if it is close enough to be a typing mistake.
pub fn closest<'a>(word: &str, known: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    known
        .into_iter()
        .map(|k| (strsim::damerau_levenshtein(word, k), k))
        .filter(|(d, k)| *d <= 1 + k.chars().count().min(word.chars().count()) / 4)
        .min_by_key(|(d, _)| *d)
        .map(|(_, k)| k)
}

fn options(list: &[ChoiceInfo]) -> String {
    list.iter().map(|c| c.value).collect::<Vec<_>>().join(", ")
}

/// What is wrong with a value, and what to do about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub message: String,
    pub hint: String,
}

impl Problem {
    pub fn new(message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self { message: message.into(), hint: hint.into() }
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)?;
        if self.hint.is_empty() { Ok(()) } else { write!(f, " {}", self.hint) }
    }
}

impl Setting {
    /// Checks a value and converts it where nothing is lost, such as `1` to `1.0`.
    pub fn check(&self, value: Value) -> Result<Value, Problem> {
        let wrong = |expected: &str, hint: String| Err(Problem::new(format!("\"{}\" needs {expected}.", self.key), hint));
        let one_of = |text: &str, choices: &[ChoiceInfo]| {
            if choices.is_empty() || choices.iter().any(|c| c.value == text) {
                return Ok(());
            }
            let hint = match closest(text, choices.iter().map(|c| c.value)) {
                Some(c) => format!("Did you mean \"{c}\"?"),
                None => format!("Use one of: {}.", options(choices)),
            };
            Err(Problem::new(format!("\"{text}\" is not a choice for \"{}\".", self.key), hint))
        };
        if value == Value::None && self.optional {
            return Ok(value);
        }
        // `rotation 90` and `to=2` mean text that happens to be a number.
        let value = match (&self.kind, value) {
            (Kind::Text { .. } | Kind::Choice(_), Value::Int(i)) => Value::Text(i.to_string()),
            (_, v) => v,
        };
        match (&self.kind, value) {
            (Kind::Bool, v @ Value::Bool(_)) => Ok(v),
            (Kind::Bool, _) => wrong("yes or no", "Write #true or #false.".into()),
            (Kind::Int { min, max, unit, .. }, Value::Int(i)) => {
                if (*min..=*max).contains(&i) {
                    return Ok(Value::Int(i));
                }
                wrong(&format!("a number from {min} to {max}"), format!("{i}{unit} is outside that."))
            }
            (Kind::Int { min, max, .. }, _) => {
                wrong(&format!("a whole number from {min} to {max}"), format!("For example: {} {min}", self.key))
            }
            (Kind::Float { min, max, unit, .. }, v @ (Value::Int(_) | Value::Float(_))) => {
                let f = f64::from_value(&v).expect("a number");
                if f.is_finite() && (*min..=*max).contains(&f) {
                    return Ok(Value::Float(f));
                }
                wrong(&format!("a number from {min} to {max}"), format!("{f}{unit} is outside that."))
            }
            (Kind::Float { min, max, .. }, _) => wrong(&format!("a number from {min} to {max}"), String::new()),
            (Kind::Text { kind: TextKind::Color, suggest }, Value::Text(t)) if suggest.split('|').any(|s| s == t) && !t.is_empty() => {
                Ok(Value::Text(t))
            }
            (Kind::Text { kind: TextKind::Color, .. }, Value::Text(t)) => match parse_color(&t) {
                Some(_) => Ok(Value::Text(t)),
                None => wrong("a colour", format!("\"{t}\" isn't one. Write it like \"#F2B01E\".")),
            },
            (Kind::Text { kind: TextKind::Keys, .. }, Value::Text(t)) => keys::normalize(&t).map(Value::Text),
            (Kind::Text { .. }, v @ Value::Text(_)) => Ok(v),
            (Kind::Text { .. }, _) => wrong("text", "Put it in quotes.".into()),
            (Kind::Choice(choices), Value::Text(t)) => one_of(&t, choices).map(|()| Value::Text(t)),
            (Kind::Choice(choices), _) => wrong("one of the choices", format!("Use one of: {}.", options(choices))),
            (Kind::Gradient, Value::Text(t)) => self.check(Value::Gradient(Gradient::solid(&t))),
            (Kind::Gradient, Value::Gradient(g)) => {
                if g.colors.is_empty() || g.colors.len() > 4 {
                    return wrong("one to four colours", String::new());
                }
                if let Some(bad) = g.colors.iter().find(|c| *c != "accent" && parse_color(c).is_none()) {
                    return wrong("colours", format!("\"{bad}\" isn't one. Write it like \"#F2B01E\"."));
                }
                if !(0..=360).contains(&g.angle) {
                    return wrong("an angle from 0 to 360", String::new());
                }
                Ok(Value::Gradient(g))
            }
            (Kind::Gradient, _) => wrong("a colour", "Write it like \"#F2B01E\".".into()),
            (Kind::List { choices, .. }, Value::List(l)) => {
                for t in &l {
                    one_of(t, choices)?;
                }
                Ok(Value::List(l))
            }
            (Kind::List { .. }, _) => wrong("a list of text", String::new()),
            (Kind::Records { settings, .. }, Value::Records(records)) => {
                let checked: Result<Vec<Record>, Problem> = records
                    .into_iter()
                    .map(|r| {
                        r.into_iter()
                            .map(|(k, v)| {
                                let s = settings.iter().find(|s| s.key == k).ok_or_else(|| unknown(&k, settings))?;
                                Ok((k, s.check(v)?))
                            })
                            .collect()
                    })
                    .collect();
                checked.map(Value::Records)
            }
            (Kind::Records { .. }, _) => wrong("a list of entries", String::new()),
        }
    }
}

/// A setting name nobody declared.
pub fn unknown(key: &str, settings: &[Setting]) -> Problem {
    let hint = match closest(key, settings.iter().map(|s| s.key)) {
        Some(k) => format!("Did you mean \"{k}\"?"),
        None => format!("Known settings: {}.", settings.iter().map(|s| s.key).collect::<Vec<_>>().join(", ")),
    };
    Problem::new(format!("There is no setting \"{key}\"."), hint)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Choice, Clone, Copy, Debug, PartialEq)]
    enum Side {
        /// Left side.
        Left,
        /// Right side.
        Right,
    }

    /// One key.
    #[derive(Component, Clone, Debug, PartialEq)]
    struct Bind {
        /// The keys.
        #[setting(positional, identity, kind = "Keys")]
        keys: String,
        /// What happens.
        action: String,
    }

    /// Everything.
    #[derive(Component, Clone, Debug, PartialEq)]
    #[component(name = "demo", group = "Test")]
    struct Demo {
        /// Side.
        #[setting(default = Side::Right)]
        side: Side,
        /// Size.
        #[setting(default = 10u32, range = 1..=20, unit = "px")]
        icon_size: u32,
        /// Speed.
        #[setting(default = 1.0, range = 0.5..=2.0)]
        speed: f64,
        /// Colour.
        #[setting(default = "#fff", kind = "Color")]
        color: String,
        /// Maybe.
        name: Option<String>,
        /// Many.
        #[setting(node = "side-item")]
        sides: Vec<Side>,
        /// Keys.
        #[setting(node = "bind", records, merge)]
        binds: Vec<Bind>,
    }

    #[test]
    fn a_component_survives_being_turned_into_values_and_back() {
        let demo = Demo {
            side: Side::Left,
            icon_size: 7,
            speed: 0.75,
            color: "#123456".into(),
            name: Some("x".into()),
            sides: vec![Side::Right, Side::Left],
            binds: vec![Bind { keys: "Super+E".into(), action: "files".into() }],
        };
        assert_eq!(Demo::from_values(&demo.values()), demo);
        assert_eq!(Demo::from_values(&Values::new()), Demo::default());
    }

    #[test]
    fn every_default_is_allowed_by_its_own_rules() {
        for s in &Demo::info().settings {
            assert_eq!(s.check(s.default.clone()).as_ref(), Ok(&s.default), "{}", s.key);
        }
    }

    #[test]
    fn mistakes_are_explained() {
        let s = |k| Demo::info().setting(k).unwrap();
        let hint = |k, v: Value| s(k).check(v).unwrap_err().to_string();
        assert_eq!(hint("side", Value::Text("rigth".into())), "\"rigth\" is not a choice for \"side\". Did you mean \"right\"?");
        assert!(hint("side", Value::Text("up".into())).contains("left, right"));
        assert!(hint("icon-size", Value::Int(21)).contains("1 to 20"));
        assert!(hint("icon-size", Value::Float(1.5)).contains("whole number"));
        assert!(hint("speed", Value::Float(f64::NAN)).contains("0.5 to 2"));
        assert!(hint("color", Value::Text("amber".into())).contains("#F2B01E"));
        assert!(unknown("icon-sise", &Demo::info().settings).hint.contains("icon-size"));
        assert_eq!(s("speed").check(Value::Int(1)), Ok(Value::Float(1.0)));
        assert_eq!(s("name").check(Value::Int(2)), Ok(Value::Text("2".into())));
    }

    #[test]
    fn colours() {
        assert_eq!(parse_color("#fff"), Some([1.0; 4]));
        assert_eq!(parse_color("#00000000"), Some([0.0; 4]));
        for bad in ["fff", "#ffff", "#gggggg", "", "#", "#é12345", "#+12345"] {
            assert_eq!(parse_color(bad), None, "{bad}");
        }
    }
}
