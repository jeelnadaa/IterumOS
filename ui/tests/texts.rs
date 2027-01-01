// SPDX-License-Identifier: GPL-3.0-or-later
//! Everything that describes a setting, and each thing it can be, has to be known to the translators, and the languages
//! that are called complete must have it.

use std::collections::HashMap;
use std::path::Path;

use iterum_schema::{Kind, Setting};

fn read(file: &str) -> HashMap<String, String> {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../po").join(file)).unwrap();
    let inside = |l: &str| l.split_once('"').unwrap().1.trim_end().strip_suffix('"').unwrap().replace("\\\"", "\"").replace("\\\\", "\\");
    let mut all = HashMap::new();
    let mut id = String::new();
    for l in text.lines() {
        if l.starts_with("msgid ") {
            id = inside(l);
        } else if l.starts_with("msgstr ") || l.starts_with("msgstr[0]") {
            all.insert(id.clone(), inside(l));
        }
    }
    all
}

fn words(s: &'static Setting, out: &mut Vec<&'static str>) {
    out.extend([s.title, s.help]);
    match s.kind {
        Kind::Choice(all) => out.extend(all.iter().flat_map(|c| [c.title, c.help])),
        Kind::List { choices, .. } => out.extend(choices.iter().flat_map(|c| [c.title, c.help])),
        Kind::Records { settings, .. } => settings.iter().for_each(|f| words(f, out)),
        _ => {}
    }
}

#[test]
fn every_setting_and_choice_is_translated() {
    let mut all = Vec::new();
    for part in iterum_components::all() {
        all.extend([part.title, part.help, part.group]);
        part.settings.iter().for_each(|s| words(s, &mut all));
    }
    all.sort_unstable();
    all.dedup();
    all.retain(|t| !t.is_empty());
    assert!(all.len() > 900, "only {} texts were looked at", all.len());
    let known = read("iterum.pot");
    let lost: Vec<_> = all.iter().filter(|t| !known.contains_key(**t)).collect();
    assert!(lost.is_empty(), "{} texts nobody can translate. Run tools/texts.py with --schema: {lost:#?}", lost.len());
    for file in ["de.po", "es.po"] {
        let has = read(file);
        let lost: Vec<_> = all.iter().filter(|t| has.get(**t).is_none_or(String::is_empty)).collect();
        assert!(lost.is_empty(), "{file} doesn't have {lost:#?}");
    }
}
