// SPDX-License-Identifier: GPL-3.0-or-later
//! Fetches a file of which the size and the checksum are known beforehand.

use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use sha2::{Digest, Sha256};

/// Only one program at a time fetches something into a folder. The others wait here, and find it there afterwards. It ends with
/// what this gives back.
pub fn alone(folder: &Path) -> Result<std::fs::File, String> {
    let bad = |e: std::io::Error| format!("{}: {e}", folder.display());
    std::fs::create_dir_all(folder).map_err(bad)?;
    let f = std::fs::File::options().create(true).truncate(false).write(true).open(folder.join(".fetching")).map_err(bad)?;
    f.lock().map_err(bad)?;
    Ok(f)
}

/// Downloads to a file. It is deleted again if it isn't exactly what it should be.
pub fn file(from: &str, to: &Path, sha256: &str, size: u64) -> Result<(), String> {
    let result = get(from, to, sha256, size);
    if result.is_err() {
        let _ = std::fs::remove_file(to);
    }
    result
}

fn get(from: &str, to: &Path, sha256: &str, size: u64) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(1800)))
        .user_agent("IterumOS")
        .build()
        .into();
    let mut r = agent.get(from).call().map_err(|e| format!("It can't be fetched: {e}"))?;
    // One more byte than it should have is enough to know that it is wrong.
    let mut body = r.body_mut().as_reader().take(size + 1);
    let mut f = std::fs::File::create(to).map_err(|e| format!("{}: {e}", to.display()))?;
    let (mut sum, mut long, mut b) = (Sha256::new(), 0u64, vec![0; 64 << 10]);
    loop {
        let n = body.read(&mut b).map_err(|e| format!("It can't be fetched: {e}"))?;
        if n == 0 {
            break;
        }
        long += n as u64;
        sum.update(&b[..n]);
        f.write_all(&b[..n]).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    let sum: String = sum.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if long != size || sum != sha256 {
        return Err("What came isn't what it should be, so it was deleted.".into());
    }
    Ok(())
}
