// SPDX-License-Identifier: GPL-3.0-or-later
//! What the installer needs to know.
//!
//! It is declared like every other part of IterumOS, so a file with answers has
//! the same form, help and checks as the settings files.

use iterum_config::Diagnostic;
use iterum_schema::{Choice, Component};

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    /// Next to the system that is there. Makes room by shrinking a partition, or uses free space.
    NextTo,
    /// A whole disk. Everything on it is erased.
    WholeDisk,
    /// One partition you choose. Only that partition is erased.
    Partition,
}

/// Answers for installing without questions.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "System", title = "Installation")]
pub struct Install {
    /// Where to install.
    #[setting(node = "where", default = Where::WholeDisk)]
    pub place: Where,
    /// The disk, such as /dev/nvme0n1.
    #[setting(default = "")]
    pub disk: String,
    /// The number of the partition to use, or to shrink. 0 picks the best for "next-to".
    #[setting(default = 0u32, range = 0..=128)]
    pub partition: u32,
    /// How much space IterumOS gets next to another system, such as 200GB. Empty takes half of what can be freed.
    #[setting(default = "")]
    pub size: String,
    /// Encrypts everything, so nobody can read it without the password.
    #[setting(default = true)]
    pub encrypt: bool,
    /// The password for the disk. Empty uses the password of the user.
    #[setting(default = "")]
    pub disk_password: String,
    /// Your name, as it is shown.
    #[setting(default = "")]
    pub full_name: String,
    /// The name you log in with: small letters and numbers.
    #[setting(default = "")]
    pub user: String,
    /// Your password. Don't leave a file with this lying around.
    #[setting(default = "")]
    pub password: String,
    /// Goes to the desktop without asking for the password. The disk password still protects an encrypted PC.
    #[setting(default = false)]
    pub auto_login: bool,
    /// The name of this PC in the network.
    #[setting(default = "iterum")]
    pub pc_name: String,
    /// Language, such as de_DE.
    #[setting(default = "en_US")]
    pub language: String,
    /// Keyboard layout, such as de.
    #[setting(default = "us")]
    pub keyboard: String,
    /// A form of the layout, such as nodeadkeys.
    #[setting(default = "")]
    pub keyboard_variant: String,
    /// Time zone, such as Europe/Berlin.
    #[setting(default = "UTC")]
    pub time_zone: String,
    /// The desktop to start with: windows, mac or tiling. Empty asks at the first start.
    #[setting(default = "")]
    pub theme: String,
}

pub fn read(text: &str) -> Result<Install, Vec<Diagnostic>> {
    iterum_config::read_one(std::path::Path::new("answers"), text)
}

/// Why a name can't be used to log in.
pub fn bad_user(name: &str) -> Option<&'static str> {
    let fine = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_';
    match name {
        "" => Some("A name to log in is needed."),
        n if !n.starts_with(|c: char| c.is_ascii_lowercase()) => Some("The name has to start with a small letter."),
        n if !n.chars().all(fine) => Some("Only small letters, numbers, - and _ can be in the name."),
        n if n.len() > 31 => Some("The name is too long."),
        // These exist on every system.
        "root" | "bin" | "daemon" | "mail" | "ftp" | "http" | "nobody" | "dbus" | "greeter" | "live" | "polkitd" | "rtkit" | "git"
        | "uuidd" | "tss" => Some("The system uses this name itself."),
        _ => None,
    }
}

pub fn bad_pc_name(name: &str) -> Option<&'static str> {
    let fine = |c: char| c.is_ascii_alphanumeric() || c == '-';
    match name {
        "" => Some("The PC needs a name."),
        n if !n.chars().all(fine) || n.starts_with('-') || n.ends_with('-') => {
            Some("Only letters, numbers and - can be in the name of the PC.")
        }
        n if n.len() > 63 => Some("The name of the PC is too long."),
        _ => None,
    }
}

/// Makes a login name from a full name.
pub fn suggest_user(full: &str) -> String {
    let first = full.split_whitespace().next().unwrap_or("").to_lowercase();
    let plain = |c: char| match c {
        'ä' | 'à' | 'á' | 'â' | 'ã' | 'å' => 'a',
        'ö' | 'ò' | 'ó' | 'ô' | 'õ' | 'ø' => 'o',
        'ü' | 'ù' | 'ú' | 'û' => 'u',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ç' => 'c',
        'ñ' => 'n',
        c => c,
    };
    let name: String = first.chars().map(plain).filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).collect();
    if bad_user(&name).is_none() { name } else { String::new() }
}

impl Install {
    /// Everything that is missing or wrong, apart from the disk.
    pub fn problems(&self) -> Vec<String> {
        let mut p: Vec<String> = [bad_user(&self.user), bad_pc_name(&self.pc_name)].into_iter().flatten().map(Into::into).collect();
        if self.password.is_empty() {
            p.push("A password is needed.".into());
        }
        // These end up in system files, where a colon or a line break would start a new field.
        if self.full_name.contains([':', '\n', ',']) || self.password.contains(['\n', '\0']) || self.disk_password.contains(['\n', '\0']) {
            p.push("Names and passwords can't contain line breaks, and a name no \":\" or \",\".".into());
        }
        let word = |t: &str, more: &str| t.chars().all(|c| c.is_ascii_alphanumeric() || more.contains(c));
        for (what, text, more) in [
            ("language", &self.language, "_@.-"),
            ("keyboard", &self.keyboard, "_-,"),
            ("keyboard variant", &self.keyboard_variant, "_-,"),
            ("time zone", &self.time_zone, "_/+-"),
            ("theme", &self.theme, "_-"),
        ] {
            if !word(text, more) || text.contains("..") {
                p.push(format!("\"{text}\" can't be a {what}."));
            }
        }
        if !self.size.is_empty() && crate::parse_size(&self.size).is_none() {
            p.push(format!("\"{}\" isn't a size. Write it like 200GB.", self.size));
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_with_answers() {
        let a = read(
            "install {\n where \"partition\"\n disk \"/dev/sda\"\n partition 3\n user \"ada\"\n password \"x y\"\n encrypt #false\n}\n",
        )
        .unwrap();
        assert_eq!((a.place, a.disk.as_str(), a.partition, a.encrypt), (Where::Partition, "/dev/sda", 3, false));
        assert!(a.problems().is_empty(), "{:?}", a.problems());
        let e = read("install { dik \"/dev/sda\"; }\n").unwrap_err();
        assert!(e[0].to_string().contains("disk"), "suggests the right word: {}", e[0]);
    }

    #[test]
    fn names() {
        for n in ["ada", "a1", "x-y_z"] {
            assert_eq!(bad_user(n), None);
        }
        for n in ["", "Ada", "1a", "a b", "root", "a:b", "ä", &"a".repeat(40), "greeter"] {
            assert!(bad_user(n).is_some(), "{n}");
        }
        assert!(bad_pc_name("my-pc").is_none() && bad_pc_name("my pc").is_some() && bad_pc_name("-x").is_some());
        assert_eq!(
            (suggest_user("Jörg Müller"), suggest_user("Root"), suggest_user("李 雷")),
            ("jorg".into(), String::new(), String::new())
        );
    }

    #[test]
    fn nothing_dangerous_reaches_system_files() {
        let ok = Install { user: "ada".into(), password: "p".into(), ..Install::default() };
        assert!(ok.problems().is_empty());
        for bad in [
            Install { full_name: "A:0:0".into(), ..ok.clone() },
            Install { password: "a\nroot:x".into(), ..ok.clone() },
            Install { time_zone: "../../etc/shadow".into(), ..ok.clone() },
            Install { language: "de_DE\nx".into(), ..ok.clone() },
            Install { size: "big".into(), ..ok.clone() },
            Install { pc_name: "a b".into(), ..ok },
        ] {
            assert_eq!(bad.problems().len(), 1, "{bad:?}");
        }
    }
}
