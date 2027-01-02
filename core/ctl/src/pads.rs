// SPDX-License-Identifier: GPL-3.0-or-later
//! Controllers for games: `iterumctl devices test`, and the part that turns one button into another.

type Result = std::result::Result<(), String>;

#[cfg(target_os = "linux")]
pub fn test() -> Result {
    use iterum_components::codes;
    use iterum_system::controllers::{Told, all, watch};
    let all = all();
    if all.is_empty() {
        return Err("There is no controller. Keys and the mouse are tested in Settings, under Devices.".into());
    }
    println!("Press something. Ctrl+C ends it.");
    std::thread::scope(|s| {
        for c in &all {
            println!("{}  {}, {} buttons{}", c.name, c.id, c.buttons, if c.rumble { ", rumbles" } else { "" });
            s.spawn(move || {
                watch(&c.path, |t| {
                    match t {
                        Told::Button(b, down) => println!("{}: {} {}", c.name, codes::name(b), if down { "down" } else { "up" }),
                        Told::Axis(a, v) if !a.is_empty() && (v == 0.0 || v.abs() > 0.15) => println!("{}: {a} {v:+.2}", c.name),
                        Told::Axis(..) => {}
                        Told::Gone => println!("{} is gone", c.name),
                    }
                    true
                });
            });
        }
    });
    Ok(())
}

/// Runs in the background while there are changes. The desktop starts it, and it ends with the desktop.
#[cfg(target_os = "linux")]
pub fn hold() -> Result {
    use std::io::Read;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let devices: iterum_components::Devices = iterum_components::load().get();
    let stay = Arc::new(AtomicBool::new(true));
    let s = stay.clone();
    // Whoever started us holds the other end, and lets go of it however it ends.
    std::thread::spawn(move || {
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        s.store(false, Ordering::Relaxed);
    });
    let change = move |name: &str| {
        devices
            .devices
            .iter()
            .find(|d| iterum_components::matches(&d.name, name))
            .map(iterum_components::Device::changes)
            .unwrap_or_default()
    };
    iterum_system::controllers::hold_all(&change, move || stay.load(Ordering::Relaxed));
    Ok(())
}

#[cfg(not(target_os = "linux"))]
pub fn test() -> Result {
    Err("This only works inside IterumOS.".into())
}

#[cfg(not(target_os = "linux"))]
pub fn hold() -> Result {
    test()
}
