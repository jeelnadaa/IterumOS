// SPDX-License-Identifier: GPL-3.0-or-later
//! Starts a program that has a look of its own (SPEC section 6.2).
//!
//! The shell writes the styles of such a program into a folder. Here the program is started so that it
//! sees them where it would see those of all others. Whoever starts programs asks this first.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// Programs read their style from fixed places in the folder with settings. One with its own look gets
/// its own folders there.
pub const PLACES: [&str; 4] = ["gtk-4.0", "qt6ct", "qt5ct", "Kvantum"];

/// A file beside those folders with what else belongs to it, as `NAME=VALUE` lines.
pub const EXTRA: &str = "environment";

fn dir(var: &str, fallback: &str) -> PathBuf {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/".into()));
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(fallback))
}

/// Where the styles of all such programs are.
pub fn folder() -> PathBuf {
    dir("XDG_DATA_HOME", ".local/share").join("iterum/apps")
}

/// The command that starts it, or `None` when it looks like all others. `line` is what a shell would run.
pub fn command(app: &str, line: &str) -> Option<Command> {
    static ALLOWED: OnceLock<bool> = OnceLock::new();
    // Some systems forbid folders of one's own. Then the program starts and looks like all others,
    // which is better than not starting.
    let allowed = || works("bwrap");
    if !own(&folder(), app)?.is_dir() || !*ALLOWED.get_or_init(allowed) {
        return None;
    }
    build(&folder(), &dir("XDG_CONFIG_HOME", ".config"), app, line)
}

fn works(program: &str) -> bool {
    Command::new(program)
        .args(["--dev-bind", "/", "/", "--", "true"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// The folder of a program, when it has one with a finished look.
fn own(all: &Path, app: &str) -> Option<PathBuf> {
    let app = app.strip_suffix(".desktop").unwrap_or(app);
    let found = std::fs::read_dir(all).ok()?.filter_map(Result::ok).find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(app))?;
    Some(found.path()).filter(|p| p.join(EXTRA).is_file())
}

fn build(all: &Path, config: &Path, app: &str, line: &str) -> Option<Command> {
    let own = own(all, app)?;
    let extra = std::fs::read_to_string(own.join(EXTRA)).ok()?;
    let mut c = Command::new("bwrap");
    c.args(["--dev-bind", "/", "/"]);
    for p in PLACES.iter().filter(|p| own.join(p).is_dir()) {
        // It has to be there to be covered.
        let _ = std::fs::create_dir_all(config.join(p));
        c.arg("--bind").arg(own.join(p)).arg(config.join(p));
    }
    for (name, value) in extra.lines().filter_map(|l| l.split_once('=')) {
        c.args(["--setenv", name, value]);
    }
    c.args(["--", "sh", "-c", &format!("exec {line}")]);
    Some(c)
}

/// What a program's file in the Start menu says to run, without the places for files.
pub fn line_of(app: &str) -> Option<String> {
    let name = format!("{}.desktop", app.strip_suffix(".desktop").unwrap_or(app));
    let shared = std::env::var("XDG_DATA_DIRS").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let mut places = vec![dir("XDG_DATA_HOME", ".local/share")];
    places.extend(shared.split(':').map(PathBuf::from));
    let text = places.iter().find_map(|p| std::fs::read_to_string(p.join("applications").join(&name)).ok())?;
    exec(&text)
}

fn exec(text: &str) -> Option<String> {
    let main = text.split("\n[").find(|p| p.trim_start_matches('[').starts_with("Desktop Entry]"))?;
    let line = main.lines().find_map(|l| l.strip_prefix("Exec="))?;
    // `%U` and the like stand for files, `%%` for the sign itself.
    Some(
        line.split_whitespace()
            .filter(|w| !(w.len() == 2 && w.starts_with('%') && *w != "%%"))
            .collect::<Vec<_>>()
            .join(" ")
            .replace("%%", "%"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_programs_with_a_look_are_started_differently() {
        let t = std::env::temp_dir().join(format!("iterum-own-look-{}", std::process::id()));
        let (all, config) = (t.join("apps"), t.join("config"));
        assert!(build(&all, &config, "firefox", "firefox").is_none(), "nobody has one");
        std::fs::create_dir_all(all.join("org.A.B/gtk-4.0")).unwrap();
        assert!(build(&all, &config, "org.a.b", "x").is_none(), "not written yet");
        std::fs::write(all.join("org.A.B").join(EXTRA), "GTK_THEME=Iterum-for-B\n").unwrap();
        assert!(build(&all, &config, "firefox", "firefox").is_none());
        let c = build(&all, &config, "org.a.b.desktop", "prog --new 'a b'").unwrap();
        let args: Vec<String> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args[..3], ["--dev-bind", "/", "/"]);
        assert!(
            args.windows(3).any(|w| w[0] == "--bind" && w[1].ends_with("org.A.B/gtk-4.0") && w[2].ends_with("config/gtk-4.0")),
            "{args:?}"
        );
        assert!(args.windows(3).any(|w| w == ["--setenv", "GTK_THEME", "Iterum-for-B"]), "{args:?}");
        assert_eq!(args.last().unwrap(), "exec prog --new 'a b'");
        assert!(config.join("gtk-4.0").is_dir());
        std::fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn it_is_tried_before_it_is_relied_on() {
        assert!(!works("/nowhere/bwrap") && !works("false"));
        assert!(works("true"));
    }

    #[test]
    fn the_line_of_a_program_is_read() {
        let t = "[Desktop Entry]\nName=X\nExec=/usr/bin/x --at 50%% %U\nActions=new;\n\n[Desktop Action new]\nExec=x --new\n";
        assert_eq!(exec(t).as_deref(), Some("/usr/bin/x --at 50%"));
        assert_eq!(exec("[Desktop Entry]\nName=X\n"), None);
    }
}
