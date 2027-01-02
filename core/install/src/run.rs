// SPDX-License-Identifier: GPL-3.0-or-later
//! Carries out a plan. Everything that writes to a disk is in this file.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Serialize;

use crate::answers::Install;
use crate::disks::{self, Disk, Firmware, Kind, Part};
use crate::plan::{Plan, Role, Step};

/// The kernel's own list, with AppArmor added.
const LIMITS: &str = "lsm=landlock,lockdown,yama,integrity,apparmor,bpf";

/// The colours of the text console. The first is its background: that of the start animation instead of black, so
/// that the short moment between it and the desktop doesn't flash. The others are the usual ones.
const CONSOLE: &str = "vt.default_red=21,170,0,170,0,170,0,170,85,255,85,255,85,255,85,255 vt.default_grn=23,0,170,85,0,0,170,170,85,85,255,255,85,85,255,255 vt.default_blu=28,0,0,0,170,170,170,170,85,85,85,85,255,255,255,255";

/// Where the new system is put together.
pub(crate) const TARGET: &str = "/run/iterum-install";
pub const LOG: &str = "/var/log/iterum-install.log";
const MAPPED: &str = "iterum-root";
const OPTIONS: &str = "noatime,compress=zstd:1";
/// Parts of the system that don't belong into a snapshot, or have to survive going back to one.
const VOLUMES: [(&str, &str); 5] =
    [("@", "/"), ("@home", "/home"), ("@snapshots", "/.snapshots"), ("@log", "/var/log"), ("@cache", "/var/cache")];

/// What a window or a terminal shows while it runs.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum News {
    Stage {
        name: &'static str,
        /// Of the whole installation, 0 to 100.
        percent: u32,
    },
    Percent(u32),
    /// To be written down. It opens the disk if the password is forgotten.
    RecoveryKey(String),
    Done,
    Failed(String),
}

pub(crate) type Tell<'a> = &'a mut dyn FnMut(News);

pub(crate) struct Work<'a> {
    log: fs::File,
    tell: Tell<'a>,
}

pub(crate) type Done<T = ()> = Result<T, String>;

fn show(c: &Command) -> String {
    let all: Vec<String> = std::iter::once(c.get_program()).chain(c.get_args()).map(|a| a.to_string_lossy().into_owned()).collect();
    all.join(" ")
}

impl<'a> Work<'a> {
    pub(crate) fn new(tell: Tell<'a>) -> Done<Self> {
        let log = fs::File::create(LOG).map_err(|e| format!("{LOG}: {e}"))?;
        Ok(Self { log, tell })
    }

    /// Opens a disk that is locked with a password, and says where what is in it can be found.
    pub(crate) fn unlock(&mut self, part: &str, password: &str) -> Done<String> {
        self.feed(Command::new("cryptsetup").args(["open", "--key-file", "-", part, MAPPED]), password)
            .map_err(|e| if e.contains("No key") { "That isn't the password of this disk.".into() } else { e })?;
        Ok(format!("/dev/mapper/{MAPPED}"))
    }

    pub(crate) fn note(&mut self, text: &str) {
        let _ = writeln!(self.log, "{text}");
    }

    /// Runs a program and gives back what it printed. The input never goes into the log, because it can be a password.
    fn feed(&mut self, c: &mut Command, input: &str) -> Done<String> {
        self.note(&format!("$ {}", show(c)));
        let name = c.get_program().to_string_lossy().into_owned();
        c.env("LC_ALL", "C").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = c.spawn().map_err(|e| format!("{name} didn't start: {e}"))?;
        if let Some(mut i) = child.stdin.take() {
            // A program that doesn't read its input is no problem.
            let _ = i.write_all(input.as_bytes());
        }
        let out = child.wait_with_output().map_err(|e| format!("{name}: {e}"))?;
        let (text, errors) = (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned());
        self.note(text.trim_end());
        self.note(errors.trim_end());
        if out.status.success() {
            return Ok(text);
        }
        let why: Vec<&str> = errors.lines().chain(text.lines()).filter(|l| !l.trim().is_empty()).collect();
        Err(format!("{name} failed: {}", why.last().unwrap_or(&"it gave no reason")))
    }

    pub(crate) fn run(&mut self, program: &str, args: &[&str]) -> Done<String> {
        self.feed(Command::new(program).args(args), "")
    }

    /// Runs a program inside the new system.
    pub(crate) fn inside(&mut self, args: &[&str], input: &str) -> Done<String> {
        self.feed(Command::new("arch-chroot").arg(TARGET).args(args), input)
    }

    fn write(&mut self, path: &str, text: &str) -> Done {
        self.note(&format!("writing {path}"));
        let p = at(path);
        fs::create_dir_all(p.parent().unwrap_or(Path::new("/"))).and_then(|()| fs::write(&p, text)).map_err(|e| format!("{path}: {e}"))
    }

    pub(crate) fn stage(&mut self, name: &'static str, percent: u32) {
        self.note(&format!("\n== {name}"));
        (self.tell)(News::Stage { name, percent });
    }
}

pub(crate) fn at(path: &str) -> PathBuf {
    Path::new(TARGET).join(path.trim_start_matches('/'))
}

// -- asking how far something can shrink

/// The smallest size a file system can have with the files that are in it.
pub fn limit(p: &Part) -> Done<u64> {
    match p.fs.as_str() {
        "ntfs" => {
            let out = Command::new("ntfsresize").args(["--info", "--force", "--no-progress-bar", &p.path]).env("LC_ALL", "C").output();
            let out = out.map_err(|e| format!("ntfsresize: {e}"))?;
            ntfs_limit(&(String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr)))
        }
        "ext4" => {
            let read = |program: &str, args: &[&str]| {
                Command::new(program)
                    .args(args)
                    .env("LC_ALL", "C")
                    .output()
                    .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                    .unwrap_or_default()
            };
            ext_limit(&read("resize2fs", &["-P", &p.path]), &read("dumpe2fs", &["-h", &p.path]))
                .ok_or_else(|| "This partition has to be checked first. Start the system on it once and shut it down.".into())
        }
        _ => Err("This kind of partition can't be made smaller.".into()),
    }
}

fn ntfs_limit(text: &str) -> Done<u64> {
    let low = text.to_lowercase();
    if low.contains("hibernat") || low.contains("unsafe state") || low.contains("fast restart") {
        return Err("Windows is only asleep, not shut down, so its files can't be touched safely. Start Windows, hold Shift while you click \"Shut down\", and come back.".into());
    }
    if low.contains("inconsistent") || low.contains("chkdsk") && !low.contains("you might resize") {
        return Err(
            "Windows found a fault on this partition. Start Windows, run \"chkdsk /f C:\" as administrator, restart twice, and come back."
                .into(),
        );
    }
    let n = text.lines().find_map(|l| l.split("You might resize at ").nth(1)?.split_whitespace().next()?.parse().ok());
    n.ok_or_else(|| "It isn't clear how full this partition is, so it is left alone.".into())
}

fn ext_limit(min: &str, about: &str) -> Option<u64> {
    let blocks: u64 = min.rsplit(':').next()?.trim().parse().ok()?;
    let size: u64 = about.lines().find_map(|l| l.strip_prefix("Block size:"))?.trim().parse().ok()?;
    Some(blocks * size)
}

// -- the installation

/// Installs. On failure everything is unmounted again, and the reason is given back.
pub fn install(plan: &Plan, a: &Install, tell: Tell) -> Done {
    let problems = a.problems();
    if !problems.is_empty() {
        return Err(problems.join(" "));
    }
    #[cfg(unix)]
    if !rustix::process::geteuid().is_root() {
        return Err("Installing needs administrator rights.".into());
    }
    let image = image().ok_or("This only works from the IterumOS USB stick: the system to install isn't here.")?;
    let mut w = Work::new(tell)?;
    // Left over from an earlier try.
    clean_up(&mut w);
    let result = everything(&mut w, plan, a, &image);
    if let Err(e) = &result {
        w.note(&format!("FAILED: {e}"));
    }
    clean_up(&mut w);
    result?;
    (w.tell)(News::Done);
    Ok(())
}

fn image() -> Option<PathBuf> {
    ["/run/archiso/copytoram/airootfs.sfs", "/run/archiso/bootmnt/iterum/x86_64/airootfs.sfs"]
        .iter()
        .map(PathBuf::from)
        .find(|p| p.exists())
}

pub(crate) fn clean_up(w: &mut Work) {
    let _ = w.run("sync", &[]);
    if Path::new(TARGET).exists() {
        let _ = w.run("umount", &["--recursive", "--quiet", TARGET]);
    }
    if Path::new("/dev/mapper").join(MAPPED).exists() {
        let _ = w.run("cryptsetup", &["close", MAPPED]);
    }
}

fn everything(w: &mut Work, plan: &Plan, a: &Install, image: &Path) -> Done {
    w.stage("Preparing the disk", 0);
    let disk = same_disk(plan)?;
    let made = divide(w, plan, &disk)?;
    let (boot, system) = (made.boot.ok_or("The start partition is missing.")?, made.system.ok_or("The system partition is missing.")?);

    w.stage("Making the file systems", 4);
    w.run("mkfs.fat", &["-F", "32", "-n", "ITERUMBOOT", &boot.path])?;
    let root = if a.encrypt { encrypt(w, a, &system)? } else { system.path.clone() };
    w.run("mkfs.btrfs", &["--force", "--label", "IterumOS", &root])?;
    mount(w, plan, &disk, &boot, &root)?;

    w.stage("Copying the system", 8);
    copy(w, image)?;

    w.stage("Setting it up", 78);
    let facts = Facts::read(w, &boot, &system, &root)?;
    set_up(w, plan, a, &facts, &disk)?;

    w.stage("Making it start", 88);
    starter(w, plan, &facts, &disk)?;

    w.stage("Finishing", 97);
    // For starting over one day. Without it the system is complete all the same.
    if let Err(e) = w.inside(&["iter", "snapshot-first-day"], "") {
        eprintln!("The state of the first day couldn't be kept: {e}");
    }
    let _ = fs::copy(LOG, at(LOG));
    w.run("sync", &[])?;
    Ok(())
}

/// Reads the disk again. If anything about it changed since the plan was made, nothing is done.
fn same_disk(plan: &Plan) -> Done<Disk> {
    let d = disks::read()?.into_iter().find(|d| d.path == plan.disk).ok_or("The disk is gone.")?;
    if d.fingerprint() != plan.fingerprint {
        return Err("The disk changed since you looked at the plan. Nothing was done. Start again.".into());
    }
    if d.live {
        return Err("The system you are using now runs from this disk.".into());
    }
    Ok(d)
}

#[derive(Default)]
struct Made {
    boot: Option<Part>,
    system: Option<Part>,
}

fn type_of(role: Role, plan: &Plan) -> (&'static str, &'static str) {
    match role {
        Role::Bios => ("21686148-6449-6E6F-744E-656564454649", "IterumOS starter"),
        // On a disk of our own the PC itself looks here. Next to another system, only our starter does.
        Role::Boot if plan.efi.is_none() && plan.firmware == Firmware::Uefi => {
            ("C12A7328-F81F-11D2-BA4B-00A0C93EC93B", "IterumOS start files")
        }
        Role::Boot => ("BC13C2FF-59E6-4262-A352-B275FD6F7172", "IterumOS start files"),
        Role::System => ("4F68BCE3-E8CD-4DB1-96E7-FBCAF984B709", "IterumOS"),
    }
}

fn divide(w: &mut Work, plan: &Plan, disk: &Disk) -> Done<Made> {
    let mut made = Made::default();
    for step in &plan.steps {
        match step {
            Step::Wipe => {
                for p in &disk.parts {
                    w.run("wipefs", &["--all", "--force", &p.path])?;
                }
                w.run("wipefs", &["--all", "--force", &disk.path])?;
                w.feed(Command::new("sfdisk").args(["--wipe", "always", &disk.path]), "label: gpt\n")?;
            }
            Step::Shrink { number, fs, to } => {
                let p = disk.part(*number).ok_or("A partition is gone.")?;
                shrink(w, p, fs, *to)?;
                let sectors = to / disk.sector;
                w.feed(Command::new("sfdisk").args(["--no-reread", "-N", &number.to_string(), &disk.path]), &format!("size={sectors}\n"))?;
            }
            Step::Delete { number } => {
                let p = disk.part(*number).ok_or("A partition is gone.")?;
                w.run("wipefs", &["--all", "--force", &p.path])?;
                w.run("sfdisk", &["--no-reread", "--delete", &disk.path, &number.to_string()])?;
            }
            Step::Create { role, start, size } => {
                let (kind, name) = type_of(*role, plan);
                let line = format!("start={}, size={}, type={kind}, name=\"{name}\"\n", start / disk.sector, size / disk.sector);
                w.feed(Command::new("sfdisk").args(["--no-reread", "--append", "--wipe-partitions", "always", &disk.path]), &line)?;
                let _ = w.run("partprobe", &[&disk.path]);
                let new = appears(disk, *start, *size)?;
                match role {
                    Role::Boot => made.boot = Some(new),
                    Role::System => made.system = Some(new),
                    Role::Bios => {}
                }
            }
        }
        let _ = w.run("partprobe", &[&disk.path]);
        let _ = w.run("udevadm", &["settle", "--timeout=20"]);
    }
    Ok(made)
}

/// The kernel and udev need a moment until everyone can see a new partition.
fn appears(disk: &Disk, start: u64, size: u64) -> Done<Part> {
    for _ in 0..60 {
        let now = disks::read()?.into_iter().find(|d| d.path == disk.path).ok_or("The disk is gone.")?;
        if let Some(p) = now.parts.into_iter().find(|p| p.start == start && p.size == size && Path::new(&p.path).exists()) {
            return Ok(p);
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    Err("The new partition didn't appear.".into())
}

/// The file system first, then the partition around it. The other way round would cut files off.
fn shrink(w: &mut Work, p: &Part, fs: &str, to: u64) -> Done {
    // Asked again, because files may have changed since.
    let least = limit(p)?;
    if least >= to {
        return Err("This partition became fuller in the meantime. Nothing was done.".into());
    }
    match fs {
        "ntfs" => {
            let size = to.to_string();
            // A complete try that writes nothing.
            w.run("ntfsresize", &["--force", "--force", "--no-action", "--no-progress-bar", "--size", &size, &p.path])?;
            w.run("ntfsresize", &["--force", "--force", "--no-progress-bar", "--size", &size, &p.path])?;
        }
        "ext4" => {
            w.feed(Command::new("e2fsck").args(["-f", "-p", &p.path]), "")?;
            w.run("resize2fs", &[&p.path, &format!("{}K", to / 1024)])?;
        }
        _ => return Err("This kind of partition can't be made smaller.".into()),
    }
    Ok(())
}

fn encrypt(w: &mut Work, a: &Install, p: &Part) -> Done<String> {
    let password = if a.disk_password.is_empty() { &a.password } else { &a.disk_password };
    w.feed(
        Command::new("cryptsetup").args([
            "luksFormat",
            "--batch-mode",
            "--type",
            "luks2",
            "--label",
            "IterumOS-locked",
            "--key-file",
            "-",
            &p.path,
        ]),
        password,
    )?;
    w.feed(Command::new("cryptsetup").args(["open", "--key-file", "-", "--allow-discards", "--persistent", &p.path, MAPPED]), password)?;
    // The key is printed on its own line. It must not end up in the log.
    let out = Command::new("systemd-cryptenroll")
        .args(["--recovery-key", &p.path])
        .env("PASSWORD", password)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output();
    let key = out.ok().filter(|o| o.status.success()).and_then(|o| {
        String::from_utf8_lossy(&o.stdout).lines().map(str::trim).find(|l| l.len() > 60 && l.matches('-').count() == 7).map(String::from)
    });
    match key {
        Some(k) => (w.tell)(News::RecoveryKey(k)),
        None => return Err("The recovery key couldn't be made.".into()),
    }
    Ok(format!("/dev/mapper/{MAPPED}"))
}

fn mount(w: &mut Work, plan: &Plan, disk: &Disk, boot: &Part, root: &str) -> Done {
    fs::create_dir_all(TARGET).map_err(|e| e.to_string())?;
    w.run("mount", &[root, TARGET])?;
    for (name, _) in VOLUMES {
        w.run("btrfs", &["subvolume", "create", &format!("{TARGET}/{name}")])?;
    }
    w.run("umount", &[TARGET])?;
    for (name, path) in VOLUMES {
        let to = at(path);
        fs::create_dir_all(&to).map_err(|e| e.to_string())?;
        w.run("mount", &["-o", &format!("{OPTIONS},subvol={name}"), root, &to.to_string_lossy()])?;
    }
    fs::create_dir_all(at("/boot")).map_err(|e| e.to_string())?;
    w.run("mount", &["-o", "umask=0077", &boot.path, &at("/boot").to_string_lossy()])?;
    if let Some(p) = plan.efi.and_then(|n| disk.part(n)) {
        fs::create_dir_all(at("/efi")).map_err(|e| e.to_string())?;
        w.run("mount", &["-o", "umask=0077", &p.path, &at("/efi").to_string_lossy()])?;
    }
    Ok(())
}

fn copy(w: &mut Work, image: &Path) -> Done {
    let mut c = Command::new("unsquashfs");
    c.args(["-force", "-percentage", "-dest", TARGET])
        .arg(image)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    w.note(&format!("$ {}", show(&c)));
    let mut child = c.spawn().map_err(|e| format!("unsquashfs didn't start: {e}"))?;
    let errors = child.stderr.take();
    let errors = std::thread::spawn(move || {
        let mut t = String::new();
        if let Some(mut e) = errors {
            let _ = e.read_to_string(&mut t);
        }
        t
    });
    let mut last = 0;
    if let Some(out) = child.stdout.take() {
        for part in BufReader::new(out).split(b'\n').map_while(Result::ok) {
            if let Some(n) = String::from_utf8_lossy(&part).split(['\r', '\n']).filter_map(|t| t.trim().parse::<u32>().ok()).next_back()
                && n > last
            {
                last = n;
                (w.tell)(News::Percent(8 + n.min(100) * 70 / 100));
            }
        }
    }
    let ok = child.wait().map_err(|e| e.to_string())?.success();
    let errors = errors.join().unwrap_or_default();
    w.note(errors.trim_end());
    if ok { Ok(()) } else { Err(format!("Copying failed: {}", errors.lines().last().unwrap_or("it gave no reason"))) }
}

/// Numbers that the start files need.
struct Facts {
    boot: String,
    root: String,
    /// The locked partition, if it is encrypted.
    locked: Option<String>,
}

impl Facts {
    fn read(w: &mut Work, boot: &Part, system: &Part, root: &str) -> Done<Self> {
        let mut id = |path: &str| {
            let t = w.run("blkid", &["--probe", "--match-tag", "UUID", "--output", "value", path])?;
            let t = t.trim().to_string();
            if t.is_empty() { Err(format!("{path} has no name")) } else { Ok(t) }
        };
        Ok(Self { boot: id(&boot.path)?, root: id(root)?, locked: if root == system.path { None } else { Some(id(&system.path)?) } })
    }

    /// What the kernel has to know to find the system.
    fn command_line(&self) -> String {
        let find = match &self.locked {
            Some(l) => format!("rd.luks.name={l}=root rd.luks.options=discard root=/dev/mapper/root"),
            None => format!("root=UUID={}", self.root),
        };
        // Otherwise systemd asks the console for its size, and the answer can end up in front of the password that
        // somebody types for the disk.
        format!(
            "{find} rootflags=subvol=@ rw quiet splash systemd.tty.term.console=dumb loglevel=3 rd.udev.log_level=3 vt.global_cursor_default=0 {CONSOLE} panic=15 preempt=full {LIMITS}"
        )
    }

    fn fstab(&self, efi: Option<&str>) -> String {
        let mut t = String::from("# Which parts of the disk belong where. Made by the installer.\n");
        for (name, path) in VOLUMES {
            t += &format!("UUID={}  {path}  btrfs  {OPTIONS},subvol={name}  0 0\n", self.root);
        }
        t += &format!("UUID={}  /boot  vfat  umask=0077  0 2\n", self.boot);
        if let Some(e) = efi {
            // Another system owns it, so it is only there when needed.
            t += &format!("UUID={e}  /efi  vfat  umask=0077,noauto,x-systemd.automount,x-systemd.idle-timeout=60  0 2\n");
        }
        t
    }
}

fn set_up(w: &mut Work, plan: &Plan, a: &Install, facts: &Facts, disk: &Disk) -> Done {
    let efi = match plan.efi.and_then(|n| disk.part(n)) {
        Some(p) => Some(w.run("blkid", &["--probe", "--match-tag", "UUID", "--output", "value", &p.path])?.trim().to_string()),
        None => None,
    };
    w.write("/etc/fstab", &facts.fstab(efi.as_deref()))?;

    // What only the live system needs.
    let keep = live_settings();
    let _ = w.inside(&["userdel", "--force", "--remove", "live"], "");
    for f in [
        "/etc/sudoers.d/live",
        "/etc/mkinitcpio.conf.d/iterum-live.conf",
        "/etc/systemd/journald.conf.d/live.conf",
        "/etc/machine-id",
        "/var/lib/systemd/random-seed",
        "/usr/local/share/applications/org.iterum.Installer.desktop",
    ] {
        let _ = fs::remove_file(at(f));
    }
    w.write("/etc/machine-id", "")?;
    let extra = ["mkinitcpio-archiso", "squashfs-tools", "syslinux"];
    let _ = w.inside(&[&["pacman", "--remove", "--nosave", "--noconfirm"], &extra[..]].concat(), "");

    // Language, keyboard, time.
    let lang = format!("{}.UTF-8", a.language.split('.').next().unwrap_or("en_US"));
    let list: String = ["en_US.UTF-8", &lang].iter().map(|l| format!("{l} UTF-8\n")).collect();
    w.write("/etc/locale.gen", &list)?;
    w.inside(&["locale-gen"], "")?;
    w.write("/etc/locale.conf", &format!("LANG={lang}\n"))?;
    w.write(
        "/etc/vconsole.conf",
        &format!(
            "KEYMAP={}\nXKBLAYOUT={}\nXKBVARIANT={}\n",
            console_layout(&a.keyboard, &a.keyboard_variant),
            a.keyboard,
            a.keyboard_variant
        ),
    )?;
    if !at(&format!("/usr/share/zoneinfo/{}", a.time_zone)).is_file() {
        return Err(format!("There is no time zone {}.", a.time_zone));
    }
    let _ = fs::remove_file(at("/etc/localtime"));
    #[cfg(unix)]
    std::os::unix::fs::symlink(format!("/usr/share/zoneinfo/{}", a.time_zone), at("/etc/localtime")).map_err(|e| e.to_string())?;
    // Windows sets the clock of the PC to local time. If only one of the two did, both would be wrong in turn.
    let windows = disk.parts.iter().any(|p| matches!(p.kind, Kind::Windows | Kind::BitLocker)) && plan.efi.is_some();
    w.write("/etc/adjtime", &format!("0.0 0 0.0\n0\n{}\n", if windows { "LOCAL" } else { "UTC" }))?;
    w.write("/etc/hostname", &format!("{}\n", a.pc_name))?;
    w.write("/etc/hosts", &format!("127.0.0.1  localhost\n::1        localhost\n127.0.1.1  {}\n", a.pc_name))?;

    // The person.
    w.inside(&["useradd", "--create-home", "--groups", "wheel", "--shell", "/usr/bin/bash", "--comment", &a.full_name, &a.user], "")?;
    w.inside(&["chpasswd"], &format!("{}:{}\n", a.user, a.password))?;
    w.write("/etc/sudoers.d/wheel", "# People who may change the system, after typing their password.\n%wheel ALL=(ALL:ALL) ALL\n")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(at("/etc/sudoers.d/wheel"), fs::Permissions::from_mode(0o440)).map_err(|e| e.to_string())?;
    }
    let keyboard = format!("keyboard {{\n    layout \"{}\"\n    variant \"{}\"\n}}\n", a.keyboard, a.keyboard_variant);
    let mut files = vec![("keyboard.kdl".to_string(), keyboard)];
    files.extend(keep.into_iter().filter(|(n, _)| n != "keyboard.kdl"));
    if !a.theme.is_empty() {
        files.retain(|(n, _)| n != "theme.kdl");
        files.push(("theme.kdl".into(), format!("theme {{\n    base \"{}\"\n}}\n", a.theme)));
    }
    // The usual style isn't in any file, because only changes are. The mark says that the question was answered.
    let chosen = files.iter().any(|(n, _)| n == "theme.kdl") || Path::new("/home/live/.local/state/iterum/welcomed").exists();
    for home in [format!("/home/{}", a.user), "/var/lib/greetd".into()] {
        for (name, text) in &files {
            w.write(&format!("{home}/.config/iterum/{name}"), text)?;
        }
        if chosen {
            w.write(&format!("{home}/.local/state/iterum/welcomed"), "installer")?;
        }
    }
    w.inside(&["chown", "--recursive", &format!("{0}:{0}", a.user), &format!("/home/{}", a.user)], "")?;
    let _ = w.inside(&["usermod", "--home", "/var/lib/greetd", "greeter"], "");
    w.inside(&["chown", "--recursive", "greeter:greeter", "/var/lib/greetd"], "")?;
    let mut greetd = String::from(
        "# The login screen. Made by the installer.\n[terminal]\nvt = 1\n\n[general]\nsource_profile = true\nservice = \"iterum-login\"\n\n[default_session]\ncommand = \"systemd-cat -t iterum-login iterum-compositor --once -- iterum-lock --login\"\nuser = \"greeter\"\n",
    );
    if a.auto_login {
        greetd += &format!(
            "\n# Straight to the desktop after starting. Remove these lines to be asked.\n[initial_session]\ncommand = \"iterum-session\"\nuser = \"{}\"\n",
            a.user
        );
    }
    w.write("/etc/greetd/config.toml", &greetd)?;

    // Compressed memory instead of writing to the disk when memory runs out.
    w.write(
        "/etc/systemd/zram-generator.conf",
        "[zram0]\nzram-size = min(ram, 8192)\ncompression-algorithm = zstd\nswap-priority = 100\n",
    )?;
    w.write("/etc/sysctl.d/90-iterum-memory.conf", "# Good values for compressed memory, which is much faster than a disk.\nvm.swappiness = 150\nvm.page-cluster = 0\nvm.watermark_boost_factor = 0\nvm.watermark_scale_factor = 125\n")?;
    // Reading the rules of AppArmor takes seconds on a slow PC. Kept in the form the kernel wants, it is quick.
    let rules = at("/etc/apparmor/parser.conf");
    if let Ok(t) = fs::read_to_string(&rules) {
        w.write("/etc/apparmor/parser.conf", &format!("{}\n\n# IterumOS\nwrite-cache\nOptimize=compress-fast\n", t.trim_end()))?;
    }
    // The system is copied as it lies on the stick, where services are switched on only while it starts: the
    // firewall, printing, the watch over the memory. Here they are switched on for good.
    w.inside(&["systemctl", "preset-all"], "")?;
    w.inside(
        &["systemctl", "enable", "fstrim.timer", "btrfs-scrub@-.timer", "iterum-started-well.service", "iterum-check-updates.timer"],
        "",
    )?;
    // Keys to check updates with. The live system has none, or every stick would share them.
    let _ = fs::remove_dir_all(at("/etc/pacman.d/gnupg"));
    w.inside(&["pacman-key", "--init"], "")?;
    w.inside(&["pacman-key", "--populate"], "")?;
    Ok(())
}

/// What the user changed while trying the live system, such as the style they chose.
fn live_settings() -> Vec<(String, String)> {
    let all = fs::read_dir("/home/live/.config/iterum").into_iter().flatten().filter_map(Result::ok);
    all.filter_map(|e| {
        let name = e.file_name().into_string().ok().filter(|n| n.ends_with(".kdl"))?;
        Some((name, fs::read_to_string(e.path()).ok()?))
    })
    .collect()
}

/// The console has its own names for some layouts.
fn console_layout(layout: &str, variant: &str) -> String {
    let first = layout.split(',').next().unwrap_or("us");
    let name = match (first, variant) {
        ("gb", _) => "uk",
        ("us", "dvorak") => "dvorak",
        ("us", "colemak") => "colemak",
        ("de", "nodeadkeys") => "de-latin1-nodeadkeys",
        ("de", _) => "de-latin1",
        ("fr", _) => "fr-latin1",
        ("es", _) => "es",
        ("br", _) => "br-abnt2",
        ("jp", _) => "jp106",
        ("ch", "fr") => "fr_CH",
        ("ch", _) => "de_CH-latin1",
        ("ca", _) => "cf",
        ("pt", _) => "pt-latin1",
        ("se", _) => "sv-latin1",
        ("dk", _) => "dk-latin1",
        ("latam", _) => "la-latin1",
        ("cz", _) => "cz-qwertz",
        ("pl", _) => "pl",
        ("ru" | "it" | "no" | "fi" | "be" | "nl" | "hu" | "tr", _) => {
            return match first {
                "tr" => "trq".into(),
                "be" => "be-latin1".into(),
                f => f.into(),
            };
        }
        // Letters that a console can't show anyway. The desktop uses the right layout.
        _ => "us",
    };
    name.into()
}

/// The kernel comes with its modules, and has to be where the PC starts from.
pub(crate) fn copy_kernel() -> Done {
    let modules = fs::read_dir(at("/usr/lib/modules"))
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.join("vmlinuz").exists())
        .ok_or("The kernel is missing.")?;
    fs::copy(modules.join("vmlinuz"), at("/boot/vmlinuz-linux")).map_err(|e| format!("The kernel couldn't be copied: {e}"))?;
    Ok(())
}

fn starter(w: &mut Work, plan: &Plan, facts: &Facts, disk: &Disk) -> Done {
    copy_kernel()?;
    w.write("/etc/mkinitcpio.conf.d/iterum.conf", "# What is needed before the disk can be read. Made by the installer.\nHOOKS=(base systemd plymouth autodetect microcode modconf kms keyboard sd-vconsole block sd-encrypt filesystems fsck)\nCOMPRESSION=\"zstd\"\nCOMPRESSION_OPTIONS=(-3 -T0)\n")?;
    w.write(
        "/etc/mkinitcpio.d/linux.preset",
        "ALL_kver=\"/boot/vmlinuz-linux\"\nPRESETS=('default')\ndefault_image=\"/boot/initramfs-linux.img\"\n",
    )?;
    w.inside(&["mkinitcpio", "--preset", "linux"], "")?;
    w.write("/etc/kernel/cmdline", &format!("{}\n", facts.command_line()))?;
    let shared = plan.efi.is_some();
    // Alone, the PC starts at once. A key brings the menu when it is needed.
    boot_loader(w, plan.firmware, if shared { "/efi" } else { "/boot" }, &facts.command_line(), &disk.path, if shared { 5 } else { 0 })
}

/// The starter, its menu, and the entry for the system.
pub(crate) fn boot_loader(w: &mut Work, firmware: Firmware, esp: &str, line: &str, disk: &str, wait: u32) -> Done {
    match firmware {
        Firmware::Uefi => {
            w.inside(
                &[
                    "bootctl",
                    "install",
                    &format!("--esp-path={esp}"),
                    "--boot-path=/boot",
                    "--entry-token=literal:iterum",
                    "--make-entry-directory=no",
                ],
                "",
            )?;
            w.write(&format!("{esp}/loader/loader.conf"), &format!("# Hold the space bar while the PC starts to see the menu.\ndefault iterum*\ntimeout {wait}\nconsole-mode keep\neditor no\n"))?;
            w.write(
                "/boot/loader/entries/iterum.conf",
                &format!("title    IterumOS\nsort-key iterum-0\nlinux    /vmlinuz-linux\ninitrd   /initramfs-linux.img\noptions  {line}\n"),
            )?;
            w.inside(&["systemctl", "enable", "systemd-boot-update.service"], "")?;
        }
        Firmware::Bios => {
            fs::create_dir_all(at("/boot/limine")).map_err(|e| e.to_string())?;
            fs::copy(at("/usr/share/limine/limine-bios.sys"), at("/boot/limine/limine-bios.sys")).map_err(|e| format!("limine: {e}"))?;
            w.run("limine", &["bios-install", disk])?;
            w.write("/boot/limine/limine.conf", &format!("timeout: {}\nquiet: yes\n\n/IterumOS\n    protocol: linux\n    kernel_path: boot():/vmlinuz-linux\n    module_path: boot():/initramfs-linux.img\n    cmdline: {line}\n", wait.max(1)))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_ntfsresize_says() {
        let good = "ntfsresize v2022.10.3 (libntfs-3g)\nCurrent volume size: 510000000512 bytes (510001 MB)\nChecking filesystem consistency ...\nSpace in use       : 83000 MB (16.3%)\nCollecting resizing constraints ...\nYou might resize at 82973818880 bytes or 82974 MB (freeing 427027 MB).\nPlease make a test run using both the -n and -s options before real resizing!\n";
        assert_eq!(ntfs_limit(good), Ok(82_973_818_880));
        assert!(ntfs_limit("The disk contains an unclean file system (0, 0).\nMetadata kept in Windows cache, refused to mount.\nThe NTFS partition is in an unsafe state. Please resume and shutdown\nWindows fully (no hibernation or fast restarting)").unwrap_err().contains("Shift"));
        assert!(
            ntfs_limit("ERROR: NTFS is inconsistent. Run chkdsk /f on Windows then reboot it TWICE!").unwrap_err().contains("chkdsk /f")
        );
        assert!(ntfs_limit("something else").is_err(), "unclear means no");
    }

    #[test]
    fn what_resize2fs_says() {
        assert_eq!(
            ext_limit(
                "resize2fs 1.47\nEstimated minimum size of the filesystem: 1000\n",
                "Filesystem volume name: x\nBlock size:               4096\n"
            ),
            Some(4_096_000)
        );
        assert_eq!(ext_limit("Please run 'e2fsck -f /dev/x' first.\n", "Block size: 4096"), None);
    }

    #[test]
    fn start_files() {
        let f = Facts { boot: "B".into(), root: "R".into(), locked: Some("L".into()) };
        assert!(f.command_line().starts_with("rd.luks.name=L=root") && f.command_line().contains("rootflags=subvol=@ rw"));
        let open = Facts { locked: None, ..f };
        assert!(open.command_line().starts_with("root=UUID=R "));
        let t = open.fstab(Some("E"));
        assert_eq!(t.lines().filter(|l| l.contains("btrfs")).count(), 5);
        assert!(t.contains("UUID=E  /efi") && !open.fstab(None).contains("/efi"));
        assert_eq!(
            (console_layout("gb", ""), console_layout("de", "nodeadkeys"), console_layout("us,ru", ""), console_layout("gr", "")),
            ("uk".into(), "de-latin1-nodeadkeys".into(), "us".into(), "us".into())
        );
    }
}
