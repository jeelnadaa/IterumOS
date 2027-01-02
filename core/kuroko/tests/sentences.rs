// SPDX-License-Identifier: GPL-3.0-or-later
//! SPEC section 14, step B: two hundred everyday sentences, understood without a model.

use iterum_kuroko::step::Step;
use iterum_kuroko::words::understand;

fn short(s: &Step) -> String {
    let text = match s {
        Step::Do { action, app, .. } if action == "open" => format!("open {app}"),
        Step::Do { action, to, .. } => format!("{action} {to}"),
        Step::Set { setting, value } => format!("set {setting} {value}"),
        Step::Change { setting, by } => format!("change {setting} {by}"),
        Step::Undo => "undo".into(),
        Step::Volume { percent } => format!("volume {percent}"),
        Step::Brightness { percent } => format!("brightness {percent}"),
        Step::Type { text } => format!("type {text}"),
        Step::Press { keys } => format!("press {keys}"),
        Step::Click { name, .. } => format!("click {name}"),
        Step::Timer { seconds, name } => format!("timer {seconds} {name}"),
        Step::Web { address } => format!("web {address}"),
        Step::Say { text } => format!("say {text}"),
    };
    text.trim().to_string()
}

#[test]
fn two_hundred_sentences_without_a_model() {
    let (mut all, mut right, mut wrong) = (0, 0, vec![]);
    for l in include_str!("../data/sentences.txt").lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let (sentence, want) = l.split_once('|').unwrap();
        let got = understand(sentence).map_or_else(|| "?".to_string(), |s| s.iter().map(short).collect::<Vec<_>>().join("; "));
        if want == "?" {
            // Said in a way that isn't in the list. It must be left to a model, and never be taken for something else.
            if got != "?" {
                wrong.push(format!("{sentence}: {got} instead of nothing"));
            }
            continue;
        }
        all += 1;
        if got == want {
            right += 1;
        } else {
            wrong.push(format!("{sentence}: {got} instead of {want}"));
        }
    }
    assert!(wrong.is_empty(), "{} of {all} wrong:\n{}", wrong.len(), wrong.join("\n"));
    assert!(right >= 200, "{right}");
}
