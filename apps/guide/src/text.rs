// SPDX-License-Identifier: GPL-3.0-or-later
//! The small part of Markdown the pages use, turned into widgets.
//!
//! Links begin with `page:`, `part:`, `setting:`, `open:` or `https:`.

use gtk::accessible::Property;
use gtk::{glib, pango, prelude::*};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Head(u8, String),
    Text(String),
    /// Whether it is numbered.
    List(bool, Vec<String>),
    Table(Vec<Vec<String>>),
    Code(String),
}

pub fn read(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(l) = lines.next() {
        let t = l.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with("```") {
            let code: Vec<&str> = lines.by_ref().take_while(|l| !l.trim().starts_with("```")).collect();
            out.push(Block::Code(code.join("\n")));
        } else if let Some(h) = t.strip_prefix("# ") {
            out.push(Block::Head(1, h.into()));
        } else if let Some(h) = t.strip_prefix("## ") {
            out.push(Block::Head(2, h.into()));
        } else if let Some(h) = t.strip_prefix("### ") {
            out.push(Block::Head(3, h.into()));
        } else if t.starts_with('|') {
            let mut rows = vec![cells(t)];
            while let Some(l) = lines.next_if(|l| l.trim().starts_with('|')) {
                // The line below the head: |---|---|
                if !l.chars().all(|c| "|-: ".contains(c)) {
                    rows.push(cells(l.trim()));
                }
            }
            out.push(Block::Table(rows));
        } else if let Some(first) = item(t) {
            let numbered = !t.starts_with("- ");
            let mut items = vec![first];
            while let Some(l) = lines.next_if(|l| item(l.trim()).is_some()) {
                items.extend(item(l.trim()));
            }
            out.push(Block::List(numbered, items));
        } else {
            let mut all = t.to_string();
            while let Some(l) = lines.next_if(|l| {
                let l = l.trim();
                !l.is_empty() && !l.starts_with(['#', '|', '`']) && item(l).is_none()
            }) {
                all.push(' ');
                all.push_str(l.trim());
            }
            out.push(Block::Text(all));
        }
    }
    out
}

fn item(l: &str) -> Option<String> {
    if let Some(t) = l.strip_prefix("- ") {
        return Some(t.into());
    }
    let (n, t) = l.split_once(". ")?;
    (!n.is_empty() && n.len() < 3 && n.bytes().all(|b| b.is_ascii_digit())).then(|| t.into())
}

/// `| a | b |`. A `|` inside a word in backticks doesn't end a cell.
fn cells(l: &str) -> Vec<String> {
    let (mut out, mut now, mut code) = (Vec::new(), String::new(), false);
    for c in l.trim().trim_start_matches('|').trim_end_matches('|').chars() {
        match c {
            '`' => {
                code = !code;
                now.push(c);
            }
            '|' if !code => out.push(std::mem::take(&mut now).trim().to_string()),
            c => now.push(c),
        }
    }
    out.push(now.trim().to_string());
    out
}

/// `**bold**`, `` `code` `` and `[words](link)`, as GTK writes them.
pub fn markup(text: &str) -> String {
    let safe = |t: &str| glib::markup_escape_text(t).to_string();
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(['*', '`', '[']) {
        out.push_str(&safe(&rest[..at]));
        rest = &rest[at..];
        let found = if let Some(t) = rest.strip_prefix("**") {
            t.find("**").map(|e| (format!("<b>{}</b>", markup(&t[..e])), 2 + e + 2))
        } else if let Some(t) = rest.strip_prefix('`') {
            t.find('`').map(|e| (format!("<tt>{}</tt>", safe(&t[..e])), 1 + e + 1))
        } else if let Some(t) = rest.strip_prefix('[') {
            t.find("](").and_then(|m| {
                let end = t[m..].find(')')? + m;
                Some((format!("<a href=\"{}\">{}</a>", safe(&t[m + 2..end]), markup(&t[..m])), 1 + end + 1))
            })
        } else {
            None
        };
        let (add, used) = found.unwrap_or_else(|| (safe(&rest[..1]), 1));
        out.push_str(&add);
        rest = &rest[used..];
    }
    out + &safe(rest)
}

/// The words without any signs, for the search.
pub fn plain(b: &Block) -> String {
    let clean = |t: &str| {
        let mut out = String::new();
        let mut rest = t;
        while let Some(m) = rest.find("](") {
            out.push_str(&rest[..m]);
            rest = rest[m..].find(')').map_or("", |e| &rest[m + e + 1..]);
        }
        (out + rest).replace(['`', '[', '*'], "")
    };
    match b {
        Block::Head(_, t) | Block::Text(t) => clean(t),
        Block::List(_, l) => l.iter().map(|t| clean(t)).collect::<Vec<_>>().join("\n"),
        Block::Table(r) => r.iter().map(|r| r.iter().map(|c| clean(c)).collect::<Vec<_>>().join("  ")).collect::<Vec<_>>().join("\n"),
        Block::Code(c) => c.clone(),
    }
}

fn label(text: &str, link: &std::rc::Rc<dyn Fn(&str)>) -> gtk::Label {
    let l = gtk::Label::builder()
        .label(markup(text))
        .use_markup(true)
        .wrap(true)
        .wrap_mode(pango::WrapMode::WordChar)
        .xalign(0.0)
        .yalign(0.0)
        .build();
    let f = link.clone();
    l.connect_activate_link(move |_, to| {
        f(to);
        glib::Propagation::Stop
    });
    l
}

pub fn widget(b: &Block, link: &std::rc::Rc<dyn Fn(&str)>) -> gtk::Widget {
    match b {
        Block::Head(n, t) => {
            let l = label(t, link);
            l.set_accessible_role(gtk::AccessibleRole::Heading);
            l.update_property(&[Property::Level(i32::from(*n))]);
            l.add_css_class(["one", "two", "three"][usize::from(*n).clamp(1, 3) - 1]);
            l.upcast()
        }
        Block::Text(t) => label(t, link).upcast(),
        Block::List(numbered, items) => {
            let g = gtk::Grid::builder().row_spacing(7).column_spacing(12).build();
            for (i, t) in items.iter().enumerate() {
                let sign =
                    gtk::Label::builder().label(if *numbered { format!("{}.", i + 1) } else { "•".into() }).yalign(0.0).xalign(1.0).build();
                sign.add_css_class("sign");
                let words = label(t, link);
                words.set_hexpand(true);
                g.attach(&sign, 0, i as i32, 1, 1);
                g.attach(&words, 1, i as i32, 1, 1);
            }
            g.upcast()
        }
        Block::Table(rows) => {
            let g = gtk::Grid::builder().row_spacing(0).column_spacing(0).hexpand(true).build();
            g.add_css_class("table");
            for (y, r) in rows.iter().enumerate() {
                for (x, c) in r.iter().enumerate() {
                    let l = label(c, link);
                    l.set_hexpand(true);
                    l.add_css_class("cell");
                    if y == 0 {
                        l.add_css_class("first");
                    }
                    g.attach(&l, x as i32, y as i32, 1, 1);
                }
            }
            g.upcast()
        }
        Block::Code(c) => {
            let l = gtk::Label::builder()
                .label(c)
                .selectable(true)
                .can_focus(false)
                .xalign(0.0)
                .wrap(true)
                .wrap_mode(pango::WrapMode::WordChar)
                .hexpand(true)
                .build();
            l.add_css_class("monospace");
            let copy = iterum_ui::controls::icon_button("edit-copy-symbolic", &iterum_ui::tr("Copy"));
            copy.set_valign(gtk::Align::Start);
            let words = c.clone();
            copy.connect_clicked(move |b| b.clipboard().set_text(&words));
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            row.add_css_class("code");
            row.append(&l);
            row.append(&copy);
            row.upcast()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_become_blocks() {
        let b = read(
            "# Head\n\nOne line\ngoes on.\n- a\n- b\n\n1. first\n2. second\n\n| x | `a|b` |\n|---|---|\n| y | z |\n```\ncode # here\n\nmore\n```\nEnd",
        );
        assert_eq!(
            b,
            [
                Block::Head(1, "Head".into()),
                Block::Text("One line goes on.".into()),
                Block::List(false, vec!["a".into(), "b".into()]),
                Block::List(true, vec!["first".into(), "second".into()]),
                Block::Table(vec![vec!["x".into(), "`a|b`".into()], vec!["y".into(), "z".into()]]),
                Block::Code("code # here\n\nmore".into()),
                Block::Text("End".into()),
            ]
        );
        assert_eq!(plain(&Block::Text("**See** [the `x`](page:x) & more".into())), "See the x & more");
    }

    #[test]
    fn signs_become_markup_and_nothing_else_does() {
        assert_eq!(markup("a **b** `<c>` [d & e](page:f)"), "a <b>b</b> <tt>&lt;c&gt;</tt> <a href=\"page:f\">d &amp; e</a>");
        assert_eq!(markup("2 * 3 [no link] `open"), "2 * 3 [no link] `open");
        assert_eq!(markup("**[x](https://a.b/c)**"), "<b><a href=\"https://a.b/c\">x</a></b>");
    }
}
