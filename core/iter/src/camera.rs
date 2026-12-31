// SPDX-License-Identifier: GPL-3.0-or-later
//! Switches every camera of this PC off, for all programs and all users, until it is switched on again. The
//! kernel then doesn't drive them at all, so no program can get around it.

use crate::system::{Done, Root, run};

const OFF: &str = "/etc/modprobe.d/iterum-camera.conf";
/// What drives cameras: those on USB, which nearly all are, and those of newer laptops with an Intel processor.
const DRIVERS: [&str; 3] = ["uvcvideo", "intel_ipu6_isys", "intel_ipu6"];

pub fn is_off(root: &Root) -> bool {
    root.at(OFF).exists()
}

pub fn set(root: &Root, on: bool) -> Done {
    if on {
        if let Err(e) = std::fs::remove_file(root.at(OFF))
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Err(format!("{OFF}: {e}"));
        }
        for d in DRIVERS.iter().rev() {
            // Only the ones this PC has. The others say that there is no such device.
            let _ = run("modprobe", &[d]);
        }
        return Ok(());
    }
    let lines: String = DRIVERS.iter().map(|d| format!("install {d} /bin/false\n")).collect();
    root.write(OFF, &format!("# Cameras are switched off. Switch them on again with: iter camera on\n{lines}"))?;
    let still = DRIVERS.iter().filter(|d| root.at(&format!("/sys/module/{d}")).exists() && run("modprobe", &["-r", d]).is_err()).count();
    if still > 0 {
        return Err("A program uses the camera at the moment. It is off for every other, and for this one after a restart.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switch_that_stays() {
        let r = Root(std::env::temp_dir().join(format!("iter-camera-{}", std::process::id())));
        assert!(!is_off(&r));
        set(&r, false).unwrap();
        assert!(is_off(&r) && r.read(OFF).unwrap().contains("install uvcvideo /bin/false"));
        let _ = std::fs::remove_dir_all(&r.0);
    }
}
