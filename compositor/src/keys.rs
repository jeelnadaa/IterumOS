// SPDX-License-Identifier: GPL-3.0-or-later
//! A keyboard that has just the letters of one text. No Wayland here, only what has to be pressed.

/// The first key a program can see, and how many different letters fit on one keyboard.
const FIRST: u32 = 9;
const MANY: usize = 240;

/// Layouts in the language of xkb, each with the keys to press. Nothing if there is a sign in it that no key can have.
pub fn pressed_for(text: &str) -> Option<Vec<(String, Vec<u32>)>> {
    let mut all = vec![];
    let (mut letters, mut codes): (Vec<char>, Vec<u32>) = (vec![], vec![]);
    for c in text.replace("\r\n", "\n").chars() {
        name(c)?;
        let at = letters.iter().position(|l| *l == c).unwrap_or_else(|| {
            if letters.len() == MANY {
                all.push((layout(&letters), std::mem::take(&mut codes)));
                letters.clear();
            }
            letters.push(c);
            letters.len() - 1
        });
        codes.push(FIRST + at as u32);
    }
    all.push((layout(&letters), codes));
    Some(all)
}

fn name(c: char) -> Option<String> {
    Some(match c {
        '\n' | '\r' => "Return".into(),
        '\t' => "Tab".into(),
        c if c.is_control() => return None,
        c => format!("U{:04X}", u32::from(c)),
    })
}

fn layout(letters: &[char]) -> String {
    let (mut codes, mut signs) = (String::new(), String::new());
    for (i, c) in letters.iter().enumerate() {
        codes += &format!("<K{i}> = {};\n", FIRST + i as u32);
        signs += &format!("key <K{i}> {{ [ {} ] }};\n", name(*c).unwrap_or_default());
    }
    format!(
        "xkb_keymap {{\nxkb_keycodes \"text\" {{\nminimum = 8;\nmaximum = 255;\n{codes}}};\nxkb_types \"text\" {{ include \"complete\" }};\n\
         xkb_compatibility \"text\" {{ include \"complete\" }};\nxkb_symbols \"text\" {{\n{signs}}};\n}};\n"
    )
}

#[cfg(test)]
mod tests {
    use smithay::input::keyboard::xkb;

    use super::*;

    /// What a program makes of it, with the same library that all of them use.
    fn read(text: &str) -> String {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let mut out = String::new();
        for (map, codes) in pressed_for(text).unwrap() {
            let map = xkb::Keymap::new_from_string(&context, map, xkb::KEYMAP_FORMAT_TEXT_V1, xkb::KEYMAP_COMPILE_NO_FLAGS).unwrap();
            let state = xkb::State::new(&map);
            out.extend(codes.into_iter().map(|c| state.key_get_utf8(xkb::Keycode::new(c))));
        }
        out
    }

    #[test]
    fn every_letter_comes_out_as_it_was() {
        for t in ["Hello, World!", "Grüße, 5 € & „mehr“ \\ \"x\" {1}", "Привет 你好 안녕 مرحبا नमस्ते", "😀👍🏽", "aaa  bbb"]
        {
            assert_eq!(read(t), t);
        }
        assert_eq!(read("one\ntwo\tthree\r\n"), "one\rtwo\tthree\r", "Enter and Tab are keys");
        // More different signs than one keyboard has keys.
        let many: String = (0x4E00..0x4E00 + 700).filter_map(char::from_u32).collect();
        assert_eq!((read(&many), pressed_for(&many).unwrap().len()), (many.clone(), 3));
        assert!(pressed_for("a\u{7}b").is_none());
    }
}
