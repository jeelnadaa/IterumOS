// SPDX-License-Identifier: GPL-3.0-or-later
//! One terminal, with the program that runs inside.

use std::path::PathBuf;

use gtk::{gdk, gio, glib, pango, prelude::*};
use iterum_components::{CursorShape, Material, Terminal};
use iterum_ui::Live;
use vte::prelude::*;

/// Colours 0 to 15. They keep enough contrast on our own backgrounds.
const DARK: [&str; 16] = [
    "#2B2F36", "#F0716B", "#7CC47F", "#F2B01E", "#6FA8F5", "#C792EA", "#5CC8CF", "#D5DAE1", "#7D8590", "#FF938C", "#9ADB9C", "#FFCB5C",
    "#94C0FF", "#DDB3F7", "#86DEE4", "#FFFFFF",
];
const LIGHT: [&str; 16] = [
    "#1C1F24", "#B3261E", "#1E7B34", "#8A5A00", "#1F5FBF", "#8A3FB0", "#0F7580", "#5B6470", "#3E4650", "#C9382F", "#2A8F42", "#9C6A00",
    "#2F70D0", "#9B51C2", "#1C8792", "#22262C",
];

/// Web addresses. They end before punctuation that belongs to the sentence.
const LINK: &str = r#"(https?://|file://|mailto:|www\.)[^\s"'<>\[\]{}|\\^`]*[^\s"'<>\[\]{}|\\^`.,;:!?)]"#;

fn color(text: &str) -> gdk::RGBA {
    gdk::RGBA::parse(text).unwrap_or(gdk::RGBA::BLACK)
}

/// What lies behind the text, also in the space around it.
pub fn ground(live: &Live) -> gdk::RGBA {
    let set: Terminal = live.get();
    let iterum_ui::theme::Look { theme, palette: from_picture, dark, .. } = iterum_ui::theme::look(live);
    let or = |own: &str, usual: &str| if gdk::RGBA::parse(own).is_ok() { color(own) } else { color(usual) };
    // In the flat look a terminal is a darker piece of the frame, also in the light one.
    let flat = theme.material == Material::Flat;
    let frame = iterum_ui::theme::darker(&from_picture.frame);
    let mut back = or(
        &set.background,
        if flat {
            &frame
        } else if dark {
            "#080B0E"
        } else {
            "#14191F"
        },
    );
    // The window below is glass already, so half of it is enough to calm the text.
    let glass = theme.material == Material::Glass && !theme.high_contrast && set.background.is_empty();
    back.set_alpha(set.opacity as f32 * if glass { if dark { 0.72 } else { 0.85 } } else { 1.0 });
    back
}

pub fn style(t: &vte::Terminal, live: &Live, zoom: f64) {
    let set: Terminal = live.get();
    let iterum_ui::theme::Look { theme, dark, .. } = iterum_ui::theme::look(live);
    let or = |own: &str, usual: &str| if gdk::RGBA::parse(own).is_ok() { color(own) } else { color(usual) };
    // A terminal is dark in every design, also in the light ones. Contrast and an own colour win.
    let dark = dark || !theme.high_contrast && set.background.is_empty() && theme.material != Material::Plain;
    let front = or(&set.foreground, if dark { "#E6EDF2" } else { "#1C1F24" });
    let back = ground(live);
    // `ground` is painted by the page around it, so the space at the edges has the same colour.
    t.set_clear_background(false);
    let palette: Vec<gdk::RGBA> = if dark { DARK } else { LIGHT }.iter().map(|c| color(c)).collect();
    t.set_colors(Some(&front), Some(&back), &palette.iter().collect::<Vec<_>>());
    t.set_color_cursor(Some(&color(&theme.accent)));
    t.set_color_cursor_foreground(Some(&color(iterum_ui::theme::text_on(&theme.accent))));
    let mut font = pango::FontDescription::from_string(if set.font.is_empty() { &theme.code_font } else { &set.font });
    font.set_size(set.font_size as i32 * pango::SCALE);
    t.set_font_desc(Some(&font));
    t.set_font_scale(zoom);
    t.set_cell_height_scale(1.22);
    t.set_cursor_shape(match set.cursor {
        CursorShape::Block => vte::CursorShape::Block,
        CursorShape::Bar => vte::CursorShape::Ibeam,
        CursorShape::Underline => vte::CursorShape::Underline,
    });
    t.set_cursor_blink_mode(if set.blink { vte::CursorBlinkMode::On } else { vte::CursorBlinkMode::Off });
    t.set_scrollback_lines(i64::from(set.scrollback));
    for m in [WidgetExt::set_margin_top, WidgetExt::set_margin_start, WidgetExt::set_margin_end, WidgetExt::set_margin_bottom] {
        m(t, set.padding as i32);
    }
}

/// Tells the prompt the colours of the design. See `packages/files/shell/bashrc`.
pub fn tell_prompt(live: &Live) {
    let accent = iterum_ui::theme::look(live).theme.accent;
    let part = |kind: u32, c: gdk::RGBA| {
        let v = |x: f32| (x * 255.0).round() as u8;
        format!("{kind};2;{};{};{}", v(c.red()), v(c.green()), v(c.blue()))
    };
    let text = format!("{} {}\n", part(48, color(&accent)), part(38, color(iterum_ui::theme::text_on(&accent))));
    let file = glib::user_runtime_dir().join("iterum-prompt");
    if std::fs::read_to_string(&file).is_ok_and(|t| t == text) {
        return;
    }
    // Whole or not at all, because a prompt may be reading it now.
    let new = glib::user_runtime_dir().join(format!("iterum-prompt.{}", std::process::id()));
    if let Err(e) = std::fs::write(&new, text).and_then(|()| std::fs::rename(&new, &file)) {
        eprintln!("The prompt keeps its colours: {e}");
    }
}

pub fn new(live: &Live) -> vte::Terminal {
    let t =
        vte::Terminal::builder().hexpand(true).vexpand(true).allow_hyperlink(true).scroll_on_keystroke(true).pointer_autohide(true).build();
    // The multiline flag is needed by VTE; the pattern itself is fixed.
    if let Ok(r) = vte::Regex::for_match(LINK, 0x0000_0400) {
        let n = t.match_add_regex(&r, 0);
        t.match_set_cursor_name(n, "pointer");
    }
    style(&t, live, 1.0);
    let l = live.clone();
    t.connect_selection_changed(move |t| {
        if t.has_selection() && l.get::<Terminal>().copy_on_select {
            t.copy_clipboard_format(vte::Format::Text);
        }
    });
    t
}

/// Shells say `user@computer:folder`. The folder is what tells two tabs apart.
pub fn place(title: &str) -> Option<&str> {
    let (who, folder) = title.split_once(':')?;
    if !who.contains('@') || who.contains(' ') {
        return None;
    }
    let folder = folder.trim();
    let home = glib::home_dir();
    if Some(folder) == home.to_str() {
        return Some("~");
    }
    Some(folder.trim_end_matches('/').rsplit('/').next().filter(|n| !n.is_empty()).unwrap_or("/"))
}

/// The link under the pointer.
pub fn link_at(t: &vte::Terminal, x: f64, y: f64) -> Option<String> {
    let l = t.check_hyperlink_at(x, y).or_else(|| t.check_match_at(x, y).0)?;
    Some(if l.starts_with("www.") { format!("https://{l}") } else { l.into() })
}

/// The folder the program inside is in, for the next tab.
pub fn folder(t: &vte::Terminal) -> Option<PathBuf> {
    if let Some(f) = t.current_directory_uri().and_then(|u| gio::File::for_uri(&u).path()) {
        return Some(f);
    }
    // Shells that don't say where they are can still be asked through the kernel.
    let pid = pid(t)?;
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

fn pid(t: &vte::Terminal) -> Option<i32> {
    // SAFETY: set in `run` below, always with this type.
    #[allow(unsafe_code)]
    unsafe {
        t.data::<i32>("pid").map(|p| *p.as_ref())
    }
}

/// The name of a program that is running in it, or nothing when only the shell waits.
pub fn busy(t: &vte::Terminal) -> Option<String> {
    let shell = pid(t)?;
    let status = std::fs::read_to_string(format!("/proc/{shell}/stat")).ok()?;
    let front = foreground(&status)?;
    if front == shell {
        return None;
    }
    let name = std::fs::read_to_string(format!("/proc/{front}/comm")).ok()?;
    Some(name.trim().to_string())
}

/// The program that has the terminal, from `/proc/PID/stat`.
fn foreground(stat: &str) -> Option<i32> {
    // The name in brackets can contain spaces, so count from its end.
    stat.rsplit_once(')')?.1.split_whitespace().nth(5)?.parse().ok().filter(|p| *p > 0)
}

/// Starts the shell or a command.
pub fn run(t: &vte::Terminal, live: &Live, folder: Option<&std::path::Path>, command: &[String]) {
    let set: Terminal = live.get();
    let line: Vec<String> = if !command.is_empty() {
        command.to_vec()
    } else if !set.shell.is_empty() {
        vec!["sh".into(), "-c".into(), format!("exec {}", set.shell)]
    } else {
        vec![std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/bash".into())]
    };
    let mut line = line;
    // Our prompt, for the shell nobody changed. See `packages/files/shell/bashrc`.
    let ours = std::env::var("ITERUM_BASHRC").unwrap_or_else(|_| "/usr/share/iterum/bashrc".into());
    if command.is_empty() && line.len() == 1 && line[0].ends_with("/bash") && std::path::Path::new(&ours).is_file() {
        line.extend(["--rcfile".into(), ours]);
    }
    let folder = folder.filter(|f| f.is_dir()).map_or_else(glib::home_dir, std::path::Path::to_path_buf);
    let args: Vec<&str> = line.iter().map(String::as_str).collect();
    let env = ["TERM_PROGRAM=iterum-terminal", "COLORTERM=truecolor"];
    let weak = t.downgrade();
    let failed = line[0].clone();
    t.spawn_async(
        vte::PtyFlags::DEFAULT,
        folder.to_str(),
        &args,
        &env,
        glib::SpawnFlags::SEARCH_PATH,
        || {},
        -1,
        gio::Cancellable::NONE,
        move |r| {
            let Some(t) = weak.upgrade() else { return };
            match r {
                // SAFETY: only `pid` reads it, with the same type.
                #[allow(unsafe_code)]
                Ok(p) => unsafe { t.set_data("pid", p.0) },
                Err(e) => t.feed(format!("\r\n{failed}: {}\r\n", e.message()).as_bytes()),
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_in_front() {
        assert_eq!(foreground("812 (ba) sh (x)) S 800 812 812 34817 901 4194304"), Some(901));
        assert_eq!(foreground("812 (bash) S 800 812 812 0 -1 4194304"), None);
        assert_eq!(foreground("rubbish"), None);
    }

    #[test]
    fn a_tab_is_named_after_its_folder() {
        assert_eq!(place("ada@reprise:~"), Some("~"));
        assert_eq!(place("ada@reprise:~/Documents/notes"), Some("notes"));
        assert_eq!(place("ada@reprise:/"), Some("/"));
        assert_eq!(place("vim: notes"), None);
        assert_eq!(place("ssh ada@reprise: hello"), None);
        assert_eq!(place("Terminal"), None);
    }

    #[test]
    fn links_end_before_the_sentence_does() {
        let r = glib::Regex::new(LINK, glib::RegexCompileFlags::DEFAULT, glib::RegexMatchFlags::DEFAULT).unwrap().unwrap();
        for (text, want) in [
            ("see https://a.b/c?d=e#f.", "https://a.b/c?d=e#f"),
            ("(http://x.org/y)", "http://x.org/y"),
            ("\"www.iterum.org\"", "www.iterum.org"),
        ] {
            let text: glib::GString = text.into();
            let m = r.match_(text.as_gstr(), glib::RegexMatchFlags::DEFAULT).unwrap();
            assert_eq!(m.fetch(0).as_deref(), Some(want), "{text}");
        }
    }
}
