// SPDX-License-Identifier: GPL-3.0-or-later
//! What runs on this PC and how busy it is. Task Manager and `iterumctl` both use this.
//!
//! * [`own_look`] starts programs that have a look of their own.
//! * [`load`] reads processes, processor, memory, disks and network from the kernel.
//! * [`startup`] lists and switches what starts by itself.
//! * [`weather`] asks for the weather at a place, once the user has named one.
//! * [`sound`] lists speakers and microphones, and says which program uses which.

pub mod load;
pub mod own_look;
pub mod sound;
pub mod startup;
pub mod weather;
