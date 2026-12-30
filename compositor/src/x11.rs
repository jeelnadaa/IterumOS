// SPDX-License-Identifier: GPL-3.0-or-later
//! Older programs that use X11.
//!
//! They run through xwayland-satellite, a separate program that shows each X11
//! window as a normal Wayland one. It only starts when the first X11 program
//! does, and if it crashes, nothing else is affected.

use std::fs;
use std::io::Write;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use smithay::reexports::calloop::generic::Generic;
use smithay::reexports::calloop::{Interest, LoopHandle, Mode, PostAction, RegistrationToken};
use smithay::reexports::rustix::io::{FdFlags, fcntl_setfd};
use tracing::{info, warn};

use crate::state::State;

const PROGRAM: &str = "xwayland-satellite";

pub struct X11 {
    number: u32,
    listeners: Vec<UnixListener>,
    files: Vec<PathBuf>,
    watching: Vec<RegistrationToken>,
}

impl Drop for X11 {
    fn drop(&mut self) {
        for f in &self.files {
            let _ = fs::remove_file(f);
        }
    }
}

impl X11 {
    pub fn name(&self) -> String {
        format!(":{}", self.number)
    }

    /// Reserves a display number. Nothing runs until a program connects to it.
    pub fn start(handle: &LoopHandle<'static, State>) -> Option<Self> {
        let works = Command::new(PROGRAM)
            .args([":0", "--test-listenfd-support"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if !works.is_ok_and(|s| s.success()) {
            warn!("{PROGRAM} isn't installed, so older X11 programs won't start.");
            return None;
        }
        let mut x = (0..50).find_map(Self::reserve)?;
        info!("X11 programs use display {}", x.name());
        x.watch(handle);
        Some(x)
    }

    fn reserve(number: u32) -> Option<Self> {
        let lock = PathBuf::from(format!("/tmp/.X{number}-lock"));
        if let Ok(old) = fs::read_to_string(&lock) {
            // Left behind by something that crashed.
            let alive = old.trim().parse::<u32>().is_ok_and(|p| PathBuf::from(format!("/proc/{p}")).exists());
            if alive || fs::remove_file(&lock).is_err() {
                return None;
            }
        }
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&lock).ok()?;
        writeln!(file, "{:>10}", std::process::id()).ok()?;
        let mut x = Self { number, listeners: vec![], files: vec![lock], watching: vec![] };

        let path = format!("/tmp/.X11-unix/X{number}");
        let hidden = SocketAddr::from_abstract_name(&path).ok()?;
        // Someone else's: try the next number.
        x.listeners.push(UnixListener::bind_addr(&hidden).ok()?);
        let _ = fs::create_dir("/tmp/.X11-unix");
        let _ = fs::remove_file(&path);
        // Not fatal: programs use the hidden address first.
        if let Ok(l) = UnixListener::bind(&path) {
            x.listeners.push(l);
            x.files.push(path.into());
        }
        Some(x)
    }

    fn watch(&mut self, handle: &LoopHandle<'static, State>) {
        for l in &self.listeners {
            // Connections nobody answered would start the helper again and again.
            let _ = l.set_nonblocking(true);
            while l.accept().is_ok() {}
            let _ = l.set_nonblocking(false);
            let Ok(copy) = l.try_clone() else { continue };
            let added = handle.insert_source(Generic::new(copy, Interest::READ, Mode::Level), |_, _, state| {
                state.start_x11_helper();
                Ok(PostAction::Remove)
            });
            if let Ok(token) = added {
                self.watching.push(token);
            }
        }
    }
}

impl State {
    fn start_x11_helper(&mut self) {
        let Some(x) = &mut self.x11 else { return };
        // The source that called us removes itself; removing it twice is harmless.
        for token in x.watching.drain(..) {
            self.handle.remove(token);
        }
        let Some(x) = &self.x11 else { return };
        let mut c = Command::new(PROGRAM);
        c.arg(x.name());
        let fds: Vec<OwnedFd> = x.listeners.iter().filter_map(|l| l.try_clone().ok()).map(OwnedFd::from).collect();
        for fd in &fds {
            // The helper inherits these. Without this they would close when it starts.
            let _ = fcntl_setfd(fd, FdFlags::empty());
            c.args(["-listenfd", &fd.as_raw_fd().to_string()]);
        }
        self.set_environment(&mut c);
        c.env_remove("DISPLAY").stdin(Stdio::null()).stdout(Stdio::null());
        info!("Starting {PROGRAM}");
        let child = c.spawn();
        drop(fds);
        match child {
            Ok(mut child) => {
                let (tell, told) = smithay::reexports::calloop::channel::channel();
                std::thread::spawn(move || {
                    let _ = child.wait();
                    let _ = tell.send(());
                });
                let _ = self.handle.insert_source(told, |event, (), state: &mut State| {
                    if let smithay::reexports::calloop::channel::Event::Msg(()) = event {
                        info!("{PROGRAM} ended");
                        let handle = state.handle.clone();
                        if let Some(x) = &mut state.x11 {
                            x.watch(&handle);
                        }
                    }
                });
            }
            Err(e) => warn!("{PROGRAM} didn't start: {e}"),
        }
    }
}
