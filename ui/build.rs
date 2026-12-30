// SPDX-License-Identifier: GPL-3.0-or-later
//! Packs the icons in `icons/` into the programs that use this library.

use std::{env, fs, path::Path};

fn main() {
    println!("cargo::rerun-if-changed=icons");
    let mut names: Vec<_> = fs::read_dir("icons")
        .expect("icons folder")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.ends_with(".svg"))
        .collect();
    names.sort();
    let files: String = names.iter().map(|n| format!("<file alias=\"scalable/actions/{n}\">{n}</file>")).collect();
    let xml = format!("<gresources><gresource prefix=\"/org/iterum/icons\">{files}</gresource></gresources>");
    let list = Path::new(&env::var("OUT_DIR").expect("set by cargo")).join("icons.xml");
    fs::write(&list, xml).expect("write");
    glib_build_tools::compile_resources(&["icons"], list.to_str().expect("text"), "icons.gresource");
}
