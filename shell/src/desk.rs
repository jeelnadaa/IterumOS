// SPDX-License-Identifier: GPL-3.0-or-later
//! The connection to the compositor: what is open, and asking for things.

use std::cell::{Cell, Ref, RefCell};
use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::rc::Rc;

use gtk::glib;
use iterum_ipc::{Do, Reply, Request, State, Target};

type Listener<T> = Rc<dyn Fn(&T)>;
/// The windows in the switcher and the chosen one, while it is open.
pub type Switching = Option<(Vec<u64>, u64)>;

pub struct Desk {
    /// Tells us about changes. Never used for questions, so answers don't mix.
    stream: RefCell<UnixStream>,
    received: RefCell<Vec<u8>>,
    state: RefCell<State>,
    state_listeners: RefCell<Vec<(u64, Listener<State>)>>,
    action_listener: RefCell<Option<Listener<Do>>>,
    switcher_listener: RefCell<Option<Listener<Switching>>>,
    clipboard_listener: RefCell<Option<Listener<[String]>>>,
    next: Cell<u64>,
}

/// Stops listening when dropped.
pub struct Guard(Box<dyn Fn()>);

impl Drop for Guard {
    fn drop(&mut self) {
        (self.0)();
    }
}

fn path() -> std::path::PathBuf {
    std::env::var_os("ITERUM_SOCKET")
        .map_or_else(|| iterum_ipc::socket_path(&std::env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "wayland-0".into())), Into::into)
}

impl Desk {
    pub fn connect() -> std::io::Result<Rc<Self>> {
        let mut client = iterum_ipc::Client::connect()?;
        let state = match client.ask(&Request::State)? {
            Reply::State(s) => s,
            _ => State::default(),
        };
        let mut stream = UnixStream::connect(path())?;
        stream.write_all(b"\"subscribe\"\n")?;
        stream.set_nonblocking(true)?;
        let fd = stream.as_raw_fd();
        let me = Rc::new(Self {
            stream: RefCell::new(stream),
            received: RefCell::default(),
            state: RefCell::new(state),
            state_listeners: RefCell::default(),
            action_listener: RefCell::default(),
            switcher_listener: RefCell::default(),
            clipboard_listener: RefCell::default(),
            next: Cell::new(1),
        });
        let weak = Rc::downgrade(&me);
        glib_unix::unix_fd_add_local(fd, glib::IOCondition::IN | glib::IOCondition::HUP, move |_, _| match weak.upgrade() {
            Some(d) => {
                d.read();
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
        Ok(me)
    }

    fn read(&self) {
        let mut buffer = [0; 16384];
        loop {
            let n = self.stream.borrow_mut().read(&mut buffer);
            match n {
                // Without a compositor there is no desktop to be the shell of.
                Ok(0) => std::process::exit(0),
                Ok(n) => self.received.borrow_mut().extend_from_slice(&buffer[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => std::process::exit(0),
            }
        }
        // Only the newest state matters when several wait.
        let mut newest = None;
        loop {
            let line: Vec<u8> = {
                let mut r = self.received.borrow_mut();
                let Some(end) = r.iter().position(|b| *b == b'\n') else { break };
                r.drain(..=end).collect()
            };
            match serde_json::from_slice::<Reply>(&line) {
                Ok(Reply::State(s)) => newest = Some(s),
                Ok(Reply::Shell(d)) => {
                    let l = self.action_listener.borrow().clone();
                    if let Some(l) = l {
                        l(&d);
                    }
                }
                Ok(Reply::Switcher { windows, selected }) => self.tell_switcher(Some((windows, selected))),
                Ok(Reply::Clipboard(types)) => {
                    let l = self.clipboard_listener.borrow().clone();
                    if let Some(l) = l {
                        l(&types);
                    }
                }
                Ok(Reply::SwitcherEnd) => self.tell_switcher(None),
                _ => {}
            }
        }
        if let Some(s) = newest {
            *self.state.borrow_mut() = s;
            let all: Vec<_> = self.state_listeners.borrow().iter().map(|(_, l)| l.clone()).collect();
            let now = self.state.borrow().clone();
            for l in all {
                l(&now);
            }
        }
    }

    fn tell_switcher(&self, what: Switching) {
        let l = self.switcher_listener.borrow().clone();
        if let Some(l) = l {
            l(&what);
        }
    }

    pub fn state(&self) -> Ref<'_, State> {
        self.state.borrow()
    }

    pub fn on_action(&self, f: impl Fn(&Do) + 'static) {
        *self.action_listener.borrow_mut() = Some(Rc::new(f));
    }

    pub fn on_clipboard(&self, f: impl Fn(&[String]) + 'static) {
        *self.clipboard_listener.borrow_mut() = Some(Rc::new(f));
    }

    pub fn on_switcher(&self, f: impl Fn(&Switching) + 'static) {
        *self.switcher_listener.borrow_mut() = Some(Rc::new(f));
    }

    pub fn on_state(self: &Rc<Self>, f: impl Fn(&State) + 'static) -> Guard {
        let id = self.next.replace(self.next.get() + 1);
        self.state_listeners.borrow_mut().push((id, Rc::new(f)));
        let weak = Rc::downgrade(self);
        Guard(Box::new(move || {
            if let Some(d) = weak.upgrade() {
                d.state_listeners.borrow_mut().retain(|(i, _)| *i != id);
            }
        }))
    }

    pub fn ask(&self, r: &Request) -> Option<Reply> {
        // A connection of its own for each question. It takes well under a millisecond.
        iterum_ipc::Client::connect().and_then(|mut c| c.ask(r)).inspect_err(|e| eprintln!("The compositor didn't answer: {e}")).ok()
    }

    /// The state at this moment. `state` can be a few milliseconds old, which
    /// matters when a click depends on what the click before it did.
    pub fn fresh(&self) -> State {
        match self.ask(&Request::State) {
            Some(Reply::State(s)) => s,
            _ => self.state().clone(),
        }
    }

    pub fn act(&self, d: Do) {
        if let Some(Reply::Error(e)) = self.ask(&Request::Do(d)) {
            eprintln!("{e}");
        }
    }

    pub fn do_to(&self, action: &str, to: &str) {
        self.act(Do { action: action.into(), to: to.into(), ..Do::default() });
    }

    pub fn do_on(&self, action: &str, window: u64) {
        self.act(Do { action: action.into(), window: Some(window), ..Do::default() });
    }

    /// A picture of a window or screen, no larger than asked for.
    pub fn picture(&self, target: Target, width: u32, height: u32) -> Option<gtk::gdk::Texture> {
        use gtk::prelude::*;
        let folder = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, Into::into);
        let file = folder.join(format!("iterum-picture-{}", std::process::id()));
        let reply = self.ask(&Request::Capture { target, max_width: width, max_height: height, path: file.to_string_lossy().into_owned() });
        let data = std::fs::read(&file);
        let _ = std::fs::remove_file(&file);
        let Some(Reply::Picture { width, height }) = reply else { return None };
        let bytes = glib::Bytes::from_owned(data.ok()?);
        if bytes.len() < (width * height * 4) as usize {
            return None;
        }
        Some(
            gtk::gdk::MemoryTexture::new(
                width as i32,
                height as i32,
                gtk::gdk::MemoryFormat::R8g8b8a8Premultiplied,
                &bytes,
                width as usize * 4,
            )
            .upcast(),
        )
    }

    pub fn active_screen(&self) -> String {
        let s = self.state();
        s.screens.iter().find(|s| s.focused).or(s.screens.first()).map(|s| s.name.clone()).unwrap_or_default()
    }
}
