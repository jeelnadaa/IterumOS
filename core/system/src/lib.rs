// SPDX-License-Identifier: GPL-3.0-or-later
//! What runs on this PC and how busy it is. Task Manager and `iterumctl` both use this.
//!
//! * [`load`] reads processes, processor, memory, disks and network from the kernel.
//! * [`startup`] lists and switches what starts by itself.
//! * [`sound`] lists speakers and microphones, and says which program uses which.

pub mod load;
pub mod sound;
pub mod startup;
