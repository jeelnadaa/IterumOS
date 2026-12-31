// SPDX-License-Identifier: GPL-3.0-or-later
//! Puts the user's boot animation in place (SPEC section 5.8).
//!
//! It becomes part of the file the PC starts from. So the state before is kept as with an update: when
//! making it fails, the usual animation comes back at once, and when the PC doesn't start with it, the
//! start menu goes back to the state before after two tries.

use std::path::Path;

use iterum_components::BootAnimation;
use iterum_pictures::boot::{Look, write};

use crate::system::{Done, Root};

/// The parts a theme is made from.
const SOURCE: &str = "/usr/share/iterum/boot";
const THEMES: &str = "/usr/share/plymouth/themes";
const OWN: &str = "iterum-own";
const USUAL: &str = "iterum";
const CONF: &str = "/etc/plymouth/plymouthd.conf";
/// What the one in place was made from, to see whether something changed since.
const MADE_FROM: &str = "/usr/share/plymouth/themes/iterum-own/settings";

/// As words for a command: `background=#15171C accent=#F2B01E …`.
pub fn words(set: &BootAnimation) -> Vec<String> {
    vec![
        format!("style={}", set.style),
        format!("background={}", set.background),
        format!("foreground={}", set.foreground),
        format!("accent={}", set.accent),
        format!("logo={}", set.logo),
        format!("speed={:?}", set.speed),
        format!("motion={}", set.motion),
    ]
}

pub fn from_words(words: &[&str]) -> Done<BootAnimation> {
    let mut set = BootAnimation::default();
    for w in words {
        let (k, v) = w.split_once('=').ok_or_else(|| format!("\"{w}\" isn't NAME=VALUE."))?;
        match k {
            "style" => set.style = v.into(),
            "background" => set.background = v.into(),
            "foreground" => set.foreground = v.into(),
            "accent" => set.accent = v.into(),
            "logo" => set.logo = v.into(),
            "speed" => set.speed = v.parse().map_err(|_| format!("\"{v}\" isn't a number."))?,
            "motion" => set.motion = v.parse().map_err(|_| format!("\"{v}\" is neither true nor false."))?,
            _ => return Err(format!("There is no \"{k}\" here.")),
        }
    }
    Ok(set)
}

/// The words the animation in place was made from. `None` for the usual one.
pub fn now(root: &Root) -> Option<String> {
    root.read(CONF)?.lines().any(|l| l.trim() == format!("Theme={OWN}")).then(|| root.read(MADE_FROM).unwrap_or_default())
}

/// Whether what is chosen is also what is shown.
pub fn is_in_place(root: &Root, set: &BootAnimation) -> bool {
    let usual = words(&BootAnimation::default());
    match now(root) {
        Some(n) => n == words(set).join("\n"),
        None => words(set) == usual,
    }
}

fn conf(old: &str, theme: &str) -> String {
    let mut done = false;
    let mut out: String = old
        .lines()
        .map(|l| {
            if l.trim_start().starts_with("Theme=") {
                done = true;
                format!("Theme={theme}\n")
            } else {
                format!("{l}\n")
            }
        })
        .collect();
    if !done {
        if !out.contains("[Daemon]") {
            out.push_str("[Daemon]\n");
        }
        out = out.replacen("[Daemon]\n", &format!("[Daemon]\nTheme={theme}\n"), 1);
    }
    out
}

/// Needs to be root. `rebuild` makes the file the PC starts from, and says whether that worked.
pub fn put(root: &Root, set: &BootAnimation, rebuild: impl Fn() -> Done) -> Done {
    // Checked first, so that nothing is touched when it can't be used.
    let look = Look::new(set)?;
    let usual = words(set) == words(&BootAnimation::default());
    let folder = root.at(THEMES).join(OWN);
    let before = root.read(CONF);
    if !usual {
        let new = root.at(THEMES).join(".iterum-new");
        let _ = std::fs::remove_dir_all(&new);
        write(&look, &root.at(SOURCE), &new, &format!("{THEMES}/{OWN}"))?;
        readable(&new)?;
        std::fs::write(new.join("settings"), words(set).join("\n")).map_err(|e| e.to_string())?;
        // The description has to be called like the folder.
        std::fs::rename(new.join("iterum.plymouth"), new.join(format!("{OWN}.plymouth"))).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::rename(&new, &folder).map_err(|e| e.to_string())?;
    }
    root.write(CONF, &conf(before.as_deref().unwrap_or(""), if usual { USUAL } else { OWN }))?;
    if let Err(e) = rebuild() {
        // The usual one always works.
        root.write(CONF, &conf(before.as_deref().unwrap_or(""), USUAL))?;
        let again = rebuild();
        let _ = std::fs::remove_dir_all(&folder);
        return Err(match again {
            Ok(()) => format!("The animation couldn't be put in place, so the usual one is back. {e}"),
            Err(f) => format!("The file the PC starts from couldn't be made. Don't restart before this works: sudo mkinitcpio -P\n{f}"),
        });
    }
    if usual {
        let _ = std::fs::remove_dir_all(&folder);
    }
    Ok(())
}

/// Plymouth reads them before anyone has logged in.
fn readable(folder: &Path) -> Done {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let set = |p: &Path, m: u32| std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).map_err(|e| e.to_string());
        set(folder, 0o755)?;
        for e in std::fs::read_dir(folder).map_err(|e| e.to_string())?.flatten() {
            set(&e.path(), 0o644)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn root(name: &str) -> Root {
        let r = Root(std::env::temp_dir().join(format!("iter-splash-{name}-{}", std::process::id())));
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../boot");
        for (a, b) in [("assets/wordmark.png", "wordmark.png"), ("iterum.script", "iterum.script"), ("iterum.plymouth", "iterum.plymouth")]
        {
            std::fs::create_dir_all(r.at(SOURCE)).unwrap();
            std::fs::copy(from.join(a), r.at(SOURCE).join(b)).unwrap();
        }
        r.write(CONF, "# mine\n[Daemon]\nShowDelay=0\nTheme=iterum\n").unwrap();
        r
    }

    fn red() -> BootAnimation {
        BootAnimation { accent: "#FF0000".into(), speed: 1.5, ..Default::default() }
    }

    #[test]
    fn it_is_put_in_place_and_taken_back() {
        let r = root("place");
        assert!(is_in_place(&r, &BootAnimation::default()) && !is_in_place(&r, &red()));
        put(&r, &red(), || Ok(())).unwrap();
        assert!(is_in_place(&r, &red()) && !is_in_place(&r, &BootAnimation::default()));
        let theme = r.at(THEMES).join(OWN);
        assert!(std::fs::read_to_string(theme.join("iterum.script")).unwrap().contains("speed = 1.5;"));
        assert!(
            std::fs::read_to_string(theme.join("iterum-own.plymouth")).unwrap().contains("ImageDir=/usr/share/plymouth/themes/iterum-own")
        );
        assert_eq!(r.read(CONF).unwrap(), "# mine\n[Daemon]\nShowDelay=0\nTheme=iterum-own\n");
        put(&r, &BootAnimation::default(), || Ok(())).unwrap();
        assert!(!theme.exists() && r.read(CONF).unwrap().contains("Theme=iterum\n"));
        std::fs::remove_dir_all(r.0).unwrap();
    }

    #[test]
    fn when_it_fails_the_usual_one_comes_back() {
        let r = root("fails");
        let times = Cell::new(0);
        let e = put(&r, &red(), || {
            times.set(times.get() + 1);
            if times.get() == 1 { Err("no space".into()) } else { Ok(()) }
        })
        .unwrap_err();
        assert!(e.contains("the usual one is back") && e.contains("no space"), "{e}");
        assert!(times.get() == 2 && is_in_place(&r, &BootAnimation::default()));
        // What can't be read is refused before anything is touched.
        let bad = BootAnimation { foreground: "#222222".into(), ..Default::default() };
        assert!(put(&r, &bad, || panic!("nothing should be made")).is_err());
        std::fs::remove_dir_all(r.0).unwrap();
    }

    #[test]
    fn words_say_everything() {
        let all = words(&red());
        let back = from_words(&all.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
        assert_eq!(back, red());
        assert!(from_words(&["speed=fast"]).is_err() && from_words(&["x=1"]).is_err() && from_words(&["x"]).is_err());
        assert_eq!(conf("", "a"), "[Daemon]\nTheme=a\n");
        assert_eq!(conf("[Daemon]\nX=1\n", "a"), "[Daemon]\nTheme=a\nX=1\n");
    }
}
