// SPDX-License-Identifier: GPL-3.0-or-later
//! What runs on this PC and how busy it is. Task Manager and `iterumctl` both use this.
//!
//! * [`adapters`] writes settings into the files of Firefox and VS Code.
//! * `admin` passes the administrator's password on to polkit.
//! * [`move_in`] brings files and bookmarks from the system used before.
//! * [`network`] is the network: Wi-Fi, a hotspot, VPNs and name servers.
//! * [`own_look`] starts programs that have a look of their own.
//! * [`backup`] keeps copies of the user's files on another drive.
//! * [`camera`] tells when a program uses a camera.
//! * [`controllers`] tests controllers for games, and turns one button into another.
//! * [`drives`] lists drives and sticks, connects them and lets go of them.
//! * [`load`] reads processes, processor, memory, disks and network from the kernel.
//! * [`power`] chooses speed or a longer battery.
//! * [`privacy`] remembers which program used the camera, the microphone or the screen.
//! * [`printers`] lists printers and what waits for them.
//! * [`record`] records the screen as a video.
//! * [`remote`] lets another PC see and use this one.
//! * [`standard`] chooses which program opens web pages, music and so on.
//! * [`startup`] lists and switches what starts by itself.
//! * [`turn`] switches the PC off, unless an update or the like is going on.
//! * [`udisks`] says how a drive is doing, and makes one empty.
//! * [`weather`] asks for the weather at a place, once the user has named one.
//! * [`sound`] lists speakers and microphones, and says which program uses which.

pub mod adapters;
#[cfg(unix)]
pub mod admin;
pub mod backup;
#[cfg(target_os = "linux")]
pub mod camera;
#[cfg(target_os = "linux")]
pub mod controllers;
pub mod drives;
pub mod load;
pub mod move_in;
#[cfg(target_os = "linux")]
pub mod network;
pub mod own_look;
pub mod power;
pub mod printers;
pub mod privacy;
pub mod record;
#[cfg(target_os = "linux")]
pub mod remote;
pub mod sound;
pub mod standard;
pub mod startup;
pub mod turn;
#[cfg(target_os = "linux")]
pub mod udisks;
pub mod weather;
