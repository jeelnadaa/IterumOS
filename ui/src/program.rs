// SPDX-License-Identifier: GPL-3.0-or-later
//! How the inside of our programs looks in each design: the bar at the side, the top row, cards,
//! buttons and switches. The sizes are those of `design/prototype`, which SPEC says is the measure.

use iterum_components::{Material, Side, TitleBar};

use crate::theme::Look;

/// What differs between the designs. The round corners follow the corners of the theme.
struct Design {
    /// Rows, tiles, large cards, and fields to type in, as a share of the corners.
    round: [f64; 4],
    side: u32,
    head: u32,
    text: f64,
}

pub fn css(look: &Look, bar: &TitleBar) -> String {
    let theme = &look.theme;
    if theme.high_contrast || theme.material == Material::Plain {
        return String::new();
    }
    let flat = theme.material == Material::Flat;
    let left = bar.merged && bar.buttons_side == Side::Left;
    let d = if flat {
        Design { round: [0.35, 0.45, 0.5, 0.4], side: 184, head: 56, text: 15.0 }
    } else if left {
        Design { round: [0.34, 0.52, 0.6, 0.63], side: 192, head: 54, text: 14.0 }
    } else {
        Design { round: [0.4, 0.55, 0.65, 0.5], side: 200, head: 54, text: 14.0 }
    };
    let [s, m, l, f] = d.round.map(|k| (f64::from(theme.corners) * k).round() as u32);
    let (side, head, text, inner) = (d.side, d.head, d.text, f.saturating_sub(3));
    // The tabs of a terminal are its top row.
    let tabs = if flat { 56 } else { 44 };
    let gap = (tabs - 30) / 2;
    let mut out = format!(
        r#"
.main, .side {{ font-size: {text}px; }}
.side {{ min-width: {side}px; border: none; }}
.narrow .side {{ min-width: 58px; }}
.sidebar {{ padding: 10px; }}
.sidebar row {{ padding: 8px 10px; margin: 1px 0; border-radius: {s}px; min-height: 20px; }}
.sidebar row:hover {{ background: @it_lift; }}
.sidebar row image {{ color: @it_muted; }}
.sidebar row:selected image {{ color: inherit; }}
.sidebar .heading {{ font-size: 12px; font-weight: 600; }}
.head {{ min-height: {head}px; padding-top: 0; padding-bottom: 0; padding-left: 16px; }}
notebook.top-row > header {{ min-height: {tabs}px; }}
notebook.top-row > header > tabs > tab {{ margin: {gap}px 2px; }}
.head .title {{ font-size: 20px; font-weight: 600; letter-spacing: -0.01em; }}
.head button.flat, .head .flat > button {{ min-width: 32px; min-height: 32px; padding: 0; border-radius: {s}px; }}
.head button.flat:hover, .head .flat > button:hover {{ background: @it_lift; }}
.head button.well {{ background: @it_well; min-width: 36px; min-height: 36px; padding: 0; border-radius: {f}px; }}
.head button.well:hover {{ background: @it_lift2; }}
.head entry {{ min-height: 34px; padding: 0 12px; }}
.pathbar button {{ padding: 5px 8px; border-radius: 8px; color: @it_muted; background: none; font-weight: 400; }}
.pathbar button:hover {{ background: @it_lift; }}
.pathbar button:last-child {{ color: @it_text; font-size: 16px; font-weight: 600; }}
button {{ background: @it_lift; border: none; border-radius: {f}px; padding: 8px 12px; }}
button:hover {{ background: @it_lift2; }}
button:active, button:checked {{ background: @it_lift2; }}
button.suggested-action {{ padding: 9px 16px; }}
entry, spinbutton, dropdown > button {{ background: @it_well; border: none; border-radius: {f}px; }}
.seg {{ background: @it_well; border-radius: {f}px; padding: 3px; }}
.seg button {{ background: none; border: none; border-radius: {inner}px; padding: 6px 13px; min-height: 18px; min-width: 18px; }}
.seg button:checked {{ background: @it_lift2; box-shadow: 0 2px 8px alpha(black, 0.2); font-weight: 600; }}
.card {{ background: @it_lift; border: none; border-radius: {l}px; }}
.card > row {{ margin: 0 16px; padding: 12px 0; border-radius: 0; border-bottom: 1px solid @it_hair; }}
.card > row:first-child, .card > row:last-child {{ border-radius: 0; }}
.card > row:last-child {{ border-bottom: none; }}
.well {{ background: @it_well; border-radius: {m}px; }}
.foot {{ padding: 9px 18px; font-size: 12px; color: @it_muted; }}
.foot .room > trough, .foot .room > trough > progress {{ min-height: 5px; border-radius: 3px; border: none; }}
.foot .room > trough {{ min-width: 90px; background: @it_well; }}
.foot .room > trough > progress {{ background: @it_accent_shape; min-width: 5px; }}
switch {{ background: @it_well; border: none; border-radius: 14px; min-width: 46px; min-height: 27px; }}
switch:checked {{ background: @it_accent_shape; }}
switch > slider, switch:checked > slider {{ background: white; border-radius: 11px; min-width: 21px; min-height: 21px; margin: 3px; box-shadow: 0 2px 6px alpha(black, 0.33); }}
scale > trough {{ background: @it_well; min-height: 5px; }}
scale > trough > highlight {{ background: none; }}
scale > trough > slider {{ background: white; border: none; border-radius: 99px; min-width: 24px; min-height: 18px; margin: -7px 0; box-shadow: 0 2px 6px alpha(black, 0.4); }}
scale.vertical > trough {{ min-width: 5px; min-height: 40px; }}
scale.vertical > trough > slider {{ min-width: 24px; min-height: 18px; margin: 0 -10px; }}
.pic {{ border-radius: 9px; }}
.file-tile {{ border-radius: {m}px; padding: 12px 8px 10px; }}
"#
    );
    out.push_str(&if flat {
        format!(
            ".side {{ background: {}; }}\n\
             .sidebar {{ padding: 12px 10px; }}\n\
             .sidebar row {{ padding: 8px 11px; }}\n\
             .sidebar row:selected {{ background: @it_accent; color: @it_on_accent; font-weight: 600; box-shadow: none; }}\n\
             .head {{ padding-left: 18px; }}\n\
             .head .title {{ font-size: 22px; font-weight: 700; letter-spacing: -0.015em; }}\n\
             switch {{ border-radius: 7px; }}\n\
             switch > slider, switch:checked > slider {{ border-radius: 5px; }}\n\
             scale > trough > slider {{ background: @it_text; border-radius: 3px; min-width: 10px; min-height: 24px; margin: -10px 0; box-shadow: none; }}\n",
            if look.dark { "alpha(black, 0.12)" } else { "alpha(#0B1A1E, 0.05)" }
        )
    } else if left {
        ".sidebar { padding: 0 9px 9px; }\n\
         .sidebar row { padding: 7px 10px; }\n\
         .sidebar row image { color: @it_accent_text; }\n\
         .sidebar row:selected { background: @it_accent; color: @it_on_accent; font-weight: 600; box-shadow: none; }\n\
         .side { background: @it_lift; box-shadow: inset 0 0 0 1px @it_hair; }\n\
         .side-top { min-height: 46px; }\n\
         .pair, .head .seg { background: @it_lift; border-radius: 17px; box-shadow: inset 0 0 0 1px @it_hair; }\n\
         .head entry { background: @it_lift; box-shadow: inset 0 0 0 1px @it_hair; }\n\
         window.background:not(.bare):not(.lock) { background: alpha(@it_tint, 0.69); }\n"
            .into()
    } else {
        format!(
            "window.background:not(.bare):not(.lock) {{ background: alpha(@it_tint, 0.6); }}\n\
             .main {{ background: alpha(@it_tint, 0.34); border-radius: {l}px 0 0 0; box-shadow: inset 1px 1px 0 @it_hair; }}\n\
             .sidebar row:selected {{ background-color: @it_lift2; background-image: linear-gradient(@it_accent_shape, @it_accent_shape); \
             background-size: 3px 17px; background-repeat: no-repeat; background-position: 0 50%; box-shadow: none; font-weight: 600; }}\n"
        )
    });
    out
}
