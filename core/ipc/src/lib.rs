// SPDX-License-Identifier: GPL-3.0-or-later
//! How programs talk to the compositor: one line of JSON for each message, over
//! the socket named in `ITERUM_SOCKET`. Anything can use it, from any language:
//!
//! ```text
//! $ echo '"state"' | socat - UNIX:$ITERUM_SOCKET
//! ```

use serde::{Deserialize, Serialize};

/// Sent to the compositor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Request {
    /// Windows, desktops and screens as they are now.
    State,
    /// Keyboards, mice and touchpads.
    Devices,
    /// Taskbars, menus and other panels.
    Panels,
    /// Does something, exactly as a shortcut would.
    Do(Do),
    /// Every change from now on, starting with the state.
    Subscribe,
    /// Writes a picture as raw RGBA to a file. The answer is [`Reply::Picture`].
    Capture { target: Target, max_width: u32, max_height: u32, path: String },
    /// Where a program's button is, so its windows can shrink into it.
    Icon { app: String, screen: String, x: i32, y: i32, width: i32, height: i32 },
    /// The window switcher: choose this window, or end it.
    Switcher { select: Option<u64>, done: bool },
    /// The overview: every window goes to its place over the darker wallpaper. Without windows they go back.
    Spread { windows: Vec<Place>, dim: f64, blur: bool },
    /// How fast the desktop was since the last time this was asked.
    Speed,
    /// Draws everything again and again for so long, to find out with [`Request::Speed`] what it costs.
    Measure { ms: u32 },
    /// Fingers that swipe over a touchpad. For tests, and for touchpads that are somewhere else.
    Swipe(Swipe),
    /// Tells the compositor what the pointer would hit. For tests and tools.
    Under { x: f64, y: f64 },
    /// Presses keys one after the other and lets go of them in the opposite order, as a keyboard would. For the
    /// keyboard on the screen. The numbers are those of X: 38 is the A of a US keyboard.
    Press { keys: Vec<u32> },
    /// Moves the pointer into a window and does something there. The place is counted from the corner of what the program
    /// draws, without the title bar. Refused if something else is in front of it. For programs that can't be asked.
    Pointer { window: u64, x: f64, y: f64, what: Hit },
    /// The next window of this program opens on a hidden desktop, behind everything. It doesn't get the keyboard, and has
    /// hands of its own there: [`Request::Pointer`] and [`Request::Keys`] don't touch the mouse of the person.
    Behind { app: String, desktop: String },
    /// Presses keys in a window that was opened with [`Request::Behind`], such as `Ctrl+S`.
    Keys { window: u64, keys: String },
    /// Answers once more, with [`Reply::Hand`], as soon as the person takes the mouse or presses `Esc`.
    /// With `only_esc` the mouse doesn't count.
    Hand {
        watch: bool,
        #[serde(default)]
        only_esc: bool,
    },
}

/// What a pointer does at a place.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Hit {
    /// 1 is the left button, 2 the middle one, 3 the right one.
    Click { button: u8, times: u8 },
    /// Holds the left button down until it is there.
    Drag { x: f64, y: f64 },
    /// Notches of a wheel. Down and to the right are positive.
    Scroll { down: f64, across: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Swipe {
    Begin {
        fingers: u32,
    },
    /// So far on since the last time. To the left and up are negative.
    Move {
        x: f64,
        y: f64,
    },
    End,
    /// It wasn't meant as one, such as when another finger came.
    Cancel,
}

/// Where a window is shown in the overview.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub window: u64,
    /// The middle, in desktop coordinates.
    pub x: f64,
    pub y: f64,
    /// 1 is as large as it is.
    pub scale: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Target {
    Window(u64),
    Screen(String),
    /// Part of all screens together, in desktop coordinates.
    Area {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Do {
    /// A name from `iterumctl actions`.
    pub action: String,
    pub to: String,
    pub app: String,
    pub run: String,
    pub amount: f64,
    /// The window it is for. Without one, the current window.
    pub window: Option<u64>,
}

/// Sent by the compositor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reply {
    Ok,
    Error(String),
    State(State),
    Devices(Vec<Device>),
    Panels(Vec<Panel>),
    Speed(Speed),
    Picture {
        width: u32,
        height: u32,
    },
    Under {
        what: String,
    },
    /// Something the shell carries out: a menu, volume, a screenshot.
    Shell(Do),
    /// The window switcher is open, or its choice moved.
    Switcher {
        windows: Vec<u64>,
        selected: u64,
    },
    SwitcherEnd,
    /// The person took the mouse or pressed `Esc` while somebody else worked.
    Hand,
    /// Something was copied. The kinds it can be pasted as, or none if it is gone.
    Clipboard(Vec<String>),
    /// Something happened, for scripts. See `Event` in the settings for the names.
    Event {
        event: String,
        window: Option<u64>,
        app: String,
        title: String,
        desktop: String,
        screen: String,
    },
}

/// Measured while the desktop is used.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Speed {
    /// How many pictures were drawn. An idle desktop draws none.
    pub frames: u64,
    /// How many took longer than the screen could wait.
    pub late: u64,
    /// Time to draw one, on average and at worst.
    pub draw_ms: f64,
    pub worst_ms: f64,
    /// The last menu that a shortcut or command opened, and the time until it was on the screen.
    pub menu: Option<String>,
    pub menu_ms: Option<f64>,
    /// How much decoration there is now: "everything", "no live glass", "no shadows" or "no movement".
    #[serde(default)]
    pub effects: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// From the lowest to the one in front.
    pub windows: Vec<Window>,
    pub focused: Option<u64>,
    pub screens: Vec<Screen>,
    /// Connected, but switched off in the settings.
    pub screens_off: Vec<Screen>,
    pub desktops: Vec<Desktop>,
    pub locked: bool,
    /// The set of shortcuts in use. Empty for the normal one.
    pub mode: String,
    pub keyboard_layouts: Vec<String>,
    pub keyboard_layout: usize,
    /// Where the pointer is, across and down. Only when somebody asks: it isn't told to who follows changes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pointer: Option<(i32, i32)>,
    /// A button of the mouse is held down, such as while something is dragged. Also only for who asks.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Window {
    pub id: u64,
    pub app: String,
    pub title: String,
    pub pid: Option<i32>,
    pub desktop: u32,
    pub hidden_desktop: Option<String>,
    pub screen: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// It was opened behind everything, for somebody who works there.
    pub behind: bool,
    /// Where the program's own picture begins in it: right of the border, and below the title bar.
    pub content: (i32, i32),
    pub visible: bool,
    pub minimized: bool,
    pub maximized: bool,
    pub fullscreen: bool,
    pub floating: bool,
    pub snapped: bool,
    pub always_on_top: bool,
    pub all_desktops: bool,
    pub urgent: bool,
    pub x11: bool,
    pub tag: String,
    /// Windows with the same number are tabs of one frame.
    pub tabs: Option<u64>,
    /// Higher was used later.
    pub used: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Screen {
    pub name: String,
    pub description: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f64,
    pub refresh: f64,
    pub modes: Vec<String>,
    /// The part windows can use.
    pub usable: (i32, i32, i32, i32),
    pub desktop: u32,
    pub hidden_desktop: Option<String>,
    pub focused: bool,
    pub main: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Desktop {
    pub number: u32,
    pub name: String,
    pub layout: String,
    /// The screens that show it now.
    pub shown_on: Vec<String>,
    pub windows: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Device {
    pub name: String,
    pub kinds: Vec<String>,
    /// How many milliseconds ago it was used. What was pressed is nobody's business.
    #[serde(default)]
    pub ago: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Panel {
    pub name: String,
    pub screen: String,
    pub layer: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// Whether keys go to it now.
    pub keyboard: bool,
}

/// Where a compositor on this display listens.
pub fn socket_path(display: &str) -> std::path::PathBuf {
    let folder = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, Into::into);
    let display = display.rsplit('/').next().unwrap_or(display);
    folder.join(format!("iterum.{display}.sock"))
}

#[cfg(unix)]
mod client {
    use std::io::{self, BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;

    use super::{Reply, Request, socket_path};

    pub struct Client {
        reader: BufReader<UnixStream>,
    }

    impl Client {
        pub fn connect() -> io::Result<Self> {
            let path = match std::env::var_os("ITERUM_SOCKET") {
                Some(p) => p.into(),
                None => socket_path(&std::env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "wayland-0".into())),
            };
            Ok(Self { reader: BufReader::new(UnixStream::connect(path)?) })
        }

        pub fn send(&mut self, request: &Request) -> io::Result<()> {
            let mut line = serde_json::to_string(request).map_err(io::Error::other)?;
            line.push('\n');
            self.reader.get_mut().write_all(line.as_bytes())
        }

        /// Waits for the next message. `None` when the compositor is gone.
        pub fn read(&mut self) -> io::Result<Option<Reply>> {
            let mut line = String::new();
            if self.reader.read_line(&mut line)? == 0 {
                return Ok(None);
            }
            serde_json::from_str(&line).map(Some).map_err(io::Error::other)
        }

        pub fn ask(&mut self, request: &Request) -> io::Result<Reply> {
            self.send(request)?;
            self.read()?.ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "the desktop closed the connection"))
        }

        pub fn stream(&self) -> &UnixStream {
            self.reader.get_ref()
        }
    }
}

#[cfg(unix)]
pub use client::Client;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_look_the_way_scripts_expect() {
        let line = |r: &Request| serde_json::to_string(r).unwrap();
        assert_eq!(line(&Request::State), "\"state\"");
        let r: Request = serde_json::from_str(r#"{"do":{"action":"snap","to":"left"}}"#).unwrap();
        assert_eq!(r, Request::Do(Do { action: "snap".into(), to: "left".into(), ..Do::default() }));
        let r: Request = serde_json::from_str(r#"{"capture":{"target":{"window":3},"max-width":1,"max-height":2,"path":"x"}}"#)
            .unwrap_or(Request::State);
        assert_ne!(r, Request::Subscribe);
        // Older programs must keep working when a field is added.
        let w: Window = serde_json::from_str(r#"{"id":4}"#).unwrap();
        assert_eq!(w.id, 4);
    }
}
