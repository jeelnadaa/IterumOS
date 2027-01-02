// SPDX-License-Identifier: GPL-3.0-or-later
//! The IterumOS compositor: draws windows, and turns keys, mouse and touch into
//! actions. It runs no add-on code, and the shell is a separate program, so
//! neither can take open windows down with it.
//!
//! Parts of this follow Smithay's example compositor "anvil" (MIT licence,
//! https://github.com/Smithay/smithay).

mod actions;
mod anim;
mod backend;
mod behind;
mod binds;
mod capture;
mod devices;
mod fit;
mod geometry;
mod grabs;
mod handlers;
mod idle;
mod input;
mod ipc;
mod keys;
mod layout;
mod logind;
mod reader;
mod render;
mod rules;
mod screencopy;
mod screens;
mod speed;
mod state;
mod sticky;
mod windows;
mod x11;

use smithay::reexports::calloop::EventLoop;
use smithay::reexports::wayland_server::Display;
use state::State;

const HELP: &str = "\
iterum-compositor: the IterumOS desktop's window system

  iterum-compositor [--window] [--once] [-- COMMAND...]

  --window     run inside a window of another desktop, for development
  --once       end when COMMAND ends, as the login screen needs
  COMMAND      start this once the desktop is ready

Without --window it takes over the screen, so start it from a text login.
";

fn main() {
    let filter =
        tracing_subscriber::EnvFilter::try_from_env("ITERUM_LOG").unwrap_or_else(|_| "info,smithay::backend::renderer::gles=warn".into());
    tracing_subscriber::fmt().with_env_filter(filter).with_ansi(false).without_time().with_writer(std::io::stderr).init();

    let (mut window, mut once) = (false, false);
    let mut command = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--window" => window = true,
            "--once" => once = true,
            "--" => command = args.by_ref().collect(),
            "--help" | "-h" => {
                print!("{HELP}");
                return;
            }
            _ => {
                eprintln!("Unknown option: {a}\n\n{HELP}");
                std::process::exit(2);
            }
        }
    }

    let mut events: EventLoop<'static, State> = EventLoop::try_new().expect("the kernel gives an event loop");
    let display: Display<State> = Display::new().expect("the Wayland library works");
    let mut state = State::new(&events, display);
    let started = if window { backend::window::start(&mut state) } else { backend::screen::start(&mut state) };
    if let Err(e) = started {
        tracing::error!("The desktop can't start: {e}");
        std::process::exit(1);
    }
    state.end_with_shell = once;
    if !window {
        state.wait_for_first_picture();
    }
    state.ready(&command);

    while state.running {
        if let Err(e) = events.dispatch(None, &mut state) {
            tracing::error!("The event loop stopped: {e}");
            state.failed = true;
            break;
        }
        state.after_events();
    }
    state.stop();
    if state.failed {
        std::process::exit(3);
    }
}
