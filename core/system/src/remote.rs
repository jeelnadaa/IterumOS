// SPDX-License-Identifier: GPL-3.0-or-later
//! Seeing and using this PC from another one (SPEC section 4, "Sharing"). `wayvnc` does the work, and any program that
//! speaks VNC can be on the other side, on Windows, a Mac, a phone or Linux.
//!
//! Nobody comes in without a password, and everything on the way is encrypted. Both need files that only the user can
//! read, which are made here.

use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub type Done<T = ()> = Result<T, String>;

pub const PORT: u16 = 5900;

/// Where the password and the keys are.
pub fn folder() -> Option<PathBuf> {
    let state = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).or_else(|| Some(std::env::home_dir()?.join(".local/state")))?;
    Some(state.join("iterum/remote"))
}

fn write(path: &Path, text: &str) -> Done {
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    f.write_all(text.as_bytes()).map_err(|e| e.to_string())
}

pub fn has_password() -> bool {
    folder().is_some_and(|f| f.join("password").is_file())
}

pub fn set_password(p: &str) -> Done {
    if p.chars().count() < 8 {
        return Err("The password needs at least 8 letters. With it somebody can use this PC as you do.".into());
    }
    if p.chars().any(char::is_control) {
        return Err("The password isn't right.".into());
    }
    let f = folder().ok_or("There is no home folder.")?;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&f).map_err(|e| e.to_string())?;
    write(&f.join("password"), p)
}

/// Keys for this PC, made once.
fn keys(f: &Path) -> Done {
    let make = |file: &str, args: &[&str]| -> Done {
        if f.join(file).is_file() {
            return Ok(());
        }
        let out = Command::new("openssl").args(args).current_dir(f).stdin(Stdio::null()).output().map_err(|e| format!("openssl: {e}"))?;
        if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("").to_string()) }
    };
    make("rsa.pem", &["genrsa", "-traditional", "-out", "rsa.pem", "3072"])?;
    make(
        "tls.pem",
        &[
            "req",
            "-x509",
            "-newkey",
            "ec",
            "-pkeyopt",
            "ec_paramgen_curve:prime256v1",
            "-nodes",
            "-days",
            "3650",
            "-subj",
            "/CN=iterum",
            "-keyout",
            "tls.key",
            "-out",
            "tls.pem",
        ],
    )?;
    for k in ["rsa.pem", "tls.key"] {
        let p = f.join(k);
        std::fs::set_permissions(&p, std::os::unix::fs::PermissionsExt::from_mode(0o600)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Writes what `wayvnc` needs to let others in, and says where. `address` is where it listens.
pub fn prepare(address: &str) -> Done<PathBuf> {
    let f = folder().ok_or("There is no home folder.")?;
    let password = std::fs::read_to_string(f.join("password")).map_err(|_| "Set a password first. Without one nobody can come in.")?;
    keys(&f)?;
    let user = std::env::var("USER").unwrap_or_else(|_| "iterum".into());
    let at = |n: &str| f.join(n).display().to_string();
    // The password stands in a file, because everybody on this PC can read what a program was started with.
    write(
        &f.join("config"),
        &format!(
            "address={address}\nport={PORT}\nenable_auth=true\nusername={user}\npassword={password}\nrsa_private_key_file={}\nprivate_key_file={}\ncertificate_file={}\n",
            at("rsa.pem"),
            at("tls.key"),
            at("tls.pem")
        ),
    )?;
    Ok(f.join("config"))
}

/// The addresses of this PC in its network, for the other side.
pub fn addresses() -> Vec<String> {
    let out = Command::new("ip").args(["-json", "address", "show", "up", "scope", "global"]).stdin(Stdio::null()).output();
    let all: serde_json::Value = out.ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or_default();
    all.as_array()
        .into_iter()
        .flatten()
        .filter(|i| !i["ifname"].as_str().is_some_and(|n| ["docker", "virbr", "veth", "br-"].iter().any(|b| n.starts_with(b))))
        .flat_map(|i| i["addr_info"].as_array().cloned().unwrap_or_default())
        .filter(|a| a["family"] == "inet")
        .filter_map(|a| a["local"].as_str().map(String::from))
        .collect()
}
