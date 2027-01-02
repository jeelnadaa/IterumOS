// SPDX-License-Identifier: GPL-3.0-or-later
//! Keys and buttons by their place on the device, whatever the layout makes of them. For turning one into another.

/// The name, and the number the kernel gives it.
pub const CODES: [(&str, u32); 119] = [
    ("Esc", 1),
    ("1", 2),
    ("2", 3),
    ("3", 4),
    ("4", 5),
    ("5", 6),
    ("6", 7),
    ("7", 8),
    ("8", 9),
    ("9", 10),
    ("0", 11),
    ("-", 12),
    ("=", 13),
    ("Backspace", 14),
    ("Tab", 15),
    ("Q", 16),
    ("W", 17),
    ("E", 18),
    ("R", 19),
    ("T", 20),
    ("Y", 21),
    ("U", 22),
    ("I", 23),
    ("O", 24),
    ("P", 25),
    ("[", 26),
    ("]", 27),
    ("Enter", 28),
    ("Ctrl", 29),
    ("A", 30),
    ("S", 31),
    ("D", 32),
    ("F", 33),
    ("G", 34),
    ("H", 35),
    ("J", 36),
    ("K", 37),
    ("L", 38),
    (";", 39),
    ("'", 40),
    ("`", 41),
    ("Shift", 42),
    ("\\", 43),
    ("Z", 44),
    ("X", 45),
    ("C", 46),
    ("V", 47),
    ("B", 48),
    ("N", 49),
    ("M", 50),
    (",", 51),
    (".", 52),
    ("/", 53),
    ("ShiftRight", 54),
    ("KP_Multiply", 55),
    ("Alt", 56),
    ("Space", 57),
    ("CapsLock", 58),
    ("F1", 59),
    ("F2", 60),
    ("F3", 61),
    ("F4", 62),
    ("F5", 63),
    ("F6", 64),
    ("F7", 65),
    ("F8", 66),
    ("F9", 67),
    ("F10", 68),
    ("NumLock", 69),
    ("ScrollLock", 70),
    ("KP_Subtract", 74),
    ("KP_Add", 78),
    ("<", 86),
    ("F11", 87),
    ("F12", 88),
    ("KP_Enter", 96),
    ("CtrlRight", 97),
    ("KP_Divide", 98),
    ("Print", 99),
    ("AltGr", 100),
    ("Home", 102),
    ("Up", 103),
    ("PageUp", 104),
    ("Left", 105),
    ("Right", 106),
    ("End", 107),
    ("Down", 108),
    ("PageDown", 109),
    ("Insert", 110),
    ("Delete", 111),
    ("Mute", 113),
    ("VolumeDown", 114),
    ("VolumeUp", 115),
    ("Pause", 119),
    ("Super", 125),
    ("SuperRight", 126),
    ("Menu", 127),
    ("Back", 158),
    ("Forward", 159),
    ("PlayPause", 164),
    ("MouseLeft", 0x110),
    ("MouseRight", 0x111),
    ("MouseMiddle", 0x112),
    ("MouseBack", 0x113),
    ("MouseForward", 0x114),
    ("South", 0x130),
    ("East", 0x131),
    ("North", 0x133),
    ("West", 0x134),
    ("ShoulderLeft", 0x136),
    ("ShoulderRight", 0x137),
    ("TriggerLeft", 0x138),
    ("TriggerRight", 0x139),
    ("Select", 0x13a),
    ("Start", 0x13b),
    ("Guide", 0x13c),
    ("StickLeft", 0x13d),
    ("StickRight", 0x13e),
    ("PenButton", 0x14b),
];

/// What stands for a key that does nothing.
pub const NOTHING: &str = "Nothing";

pub fn code(name: &str) -> Option<u32> {
    let n = name.trim();
    // A key without a name here is written by its number, as the test page shows it.
    CODES.iter().find(|(a, _)| a.eq_ignore_ascii_case(n)).map(|c| c.1).or_else(|| n.strip_prefix('#')?.parse().ok().filter(|c| *c < 0x300))
}

pub fn name(code: u32) -> String {
    // Some mice send their side buttons under other numbers.
    let code = match code {
        0x116 => 0x113,
        0x115 => 0x114,
        c => c,
    };
    CODES.iter().find(|c| c.1 == code).map_or_else(|| format!("#{code}"), |c| c.0.to_string())
}

/// `CapsLock=Ctrl`: what the key is, and what it becomes. `None` for nothing.
pub fn change(text: &str) -> Option<(u32, Option<u32>)> {
    // The key with the equals sign on it can stand on both sides.
    let at = text.char_indices().skip(1).find(|(_, c)| *c == '=')?.0;
    let (from, to) = (&text[..at], text[at + 1..].trim());
    Some((code(from)?, if to.eq_ignore_ascii_case(NOTHING) { None } else { Some(code(to)?) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_found_by_name_and_number() {
        assert_eq!(change("CapsLock=Ctrl"), Some((58, Some(29))));
        assert_eq!(change(" mouseback = Nothing "), Some((0x113, None)));
        assert_eq!(change("==-"), Some((13, Some(12))));
        assert_eq!(change("A=="), Some((30, Some(13))));
        assert_eq!(change("#183=Print"), Some((183, Some(99))));
        for bad in ["", "A", "A=", "=A", "Any=A", "A=Any", "#9999=A"] {
            assert_eq!(change(bad), None, "{bad}");
        }
        for (i, (n, c)) in CODES.iter().enumerate() {
            assert_eq!((code(n), name(*c).as_str()), (Some(*c), *n));
            assert!(CODES[..i].iter().all(|(a, b)| a != n && b != c), "{n} is there twice");
        }
        assert_eq!(name(0x116), "MouseBack");
    }
}
