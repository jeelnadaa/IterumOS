// SPDX-License-Identifier: GPL-3.0-or-later
//! The server that updates and the services of the whole PC go through, where a school or a company has one.
//!
//! What one user's programs use is in their own settings (`proxy` in `iterumctl list`). Services belong to nobody, and
//! `sudo` takes the user's values away on purpose, so the system keeps its own.

use iterum_components::{PROXY_WORDS, Proxy, ProxyHow, Server};
use serde::{Deserialize, Serialize};

use crate::system::{Done, Root, run};

const KEPT: &str = "/etc/iterum/proxy.json";
/// systemd gives these to each service it starts.
const SERVICES: &str = "/etc/systemd/system.conf.d/iterum-proxy.conf";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub address: String,
    pub except: Vec<String>,
}

/// The one of the whole system, if there is one.
pub fn now(root: &Root) -> Option<Kept> {
    let k: Kept = serde_json::from_str(&root.read(KEPT)?).ok()?;
    Server::parse(&k.address).is_ok().then_some(k)
}

/// What programs have to find in their environment. Empty without one.
pub fn environment(root: &Root) -> Vec<(&'static str, String)> {
    now(root)
        .map_or_else(Vec::new, |k| Proxy { how: ProxyHow::Address, address: k.address, except: k.except, ..Proxy::default() }.environment())
}

/// Keeps it, or with `None` forgets it. Needs to be root.
pub fn set(root: &Root, new: Option<&Kept>) -> Done {
    match new {
        Some(k) => {
            Server::parse(&k.address)?;
            if let Some(e) = k.except.iter().find(|e| !e.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:/*".contains(&b))) {
                return Err(format!("\"{e}\" is no name of a server."));
            }
            root.write(KEPT, &serde_json::to_string_pretty(k).map_err(|e| e.to_string())?)?;
            let all: String = environment(root).iter().map(|(n, v)| format!("DefaultEnvironment=\"{n}={v}\"\n")).collect();
            root.write(SERVICES, &format!("# From `iter proxy`. `iter proxy off` removes it.\n[Manager]\n{all}"))?;
        }
        None => {
            for f in [KEPT, SERVICES] {
                match std::fs::remove_file(root.at(f)) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{f}: {e}")),
                    _ => {}
                }
            }
        }
    }
    if root.0 == std::path::Path::new("/") && std::path::Path::new("/run/systemd/system").exists() {
        // Services that run go on as they are, and have it from their next start on.
        run("systemctl", &["daemon-reload"])?;
    }
    Ok(())
}

/// Starts this program once more with the proxy around it, so that everything it starts has it. Comes back when there is
/// nothing to change.
#[cfg(unix)]
pub fn put_on(root: &Root) {
    use std::os::unix::process::CommandExt;
    let all = environment(root);
    // What the user's own desktop says counts more.
    if all.is_empty() || PROXY_WORDS.iter().any(|w| std::env::var_os(w).is_some()) {
        return;
    }
    let Ok(me) = std::env::current_exe() else { return };
    let e = std::process::Command::new(me).args(std::env::args_os().skip(1)).envs(all).exec();
    eprintln!("It goes on without the proxy: {e}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn services_hear_of_it_and_forget_it_again() {
        let t = std::env::temp_dir().join(format!("iter-proxy-{}", std::process::id()));
        let r = Root(t.clone());
        assert!(now(&r).is_none() && environment(&r).is_empty());
        set(&r, None).unwrap();
        let k = Kept { address: "proxy.school.example:3128".into(), except: vec!["*.school.example".into(), "10.0.0.0/8".into()] };
        set(&r, Some(&k)).unwrap();
        assert_eq!(now(&r), Some(k.clone()));
        let text = r.read(SERVICES).unwrap();
        assert!(text.contains("[Manager]\nDefaultEnvironment=\"http_proxy=http://proxy.school.example:3128\"\n"), "{text}");
        assert!(text.contains("DefaultEnvironment=\"no_proxy=school.example,10.0.0.0/8\"\n"), "{text}");
        // Nothing can be smuggled into the file that root reads.
        for bad in ["x\"\nDefaultEnvironment=LD_PRELOAD=/tmp/a", "a b", "%h"] {
            assert!(set(&r, Some(&Kept { except: vec![bad.into()], ..k.clone() })).is_err(), "{bad}");
            assert!(set(&r, Some(&Kept { address: format!("{bad}:80"), ..k.clone() })).is_err(), "{bad}");
        }
        assert_eq!(now(&r), Some(k), "and what was there stays");
        set(&r, None).unwrap();
        assert!(now(&r).is_none() && r.read(SERVICES).is_none());
        std::fs::remove_dir_all(t).unwrap();
    }
}
