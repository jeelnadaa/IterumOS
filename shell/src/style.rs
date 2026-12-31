// SPDX-License-Identifier: GPL-3.0-or-later
//! How the shell looks. The colours come from the theme, see `iterum_ui::theme`.
//!
//! There are three materials. Glass lets the blurred wallpaper through and has light on its edges.
//! Flat is one colour of the picture; there the bar and the panels are parts of the frame around the
//! desktop. Plain is grey.

use gtk::gdk;
use iterum_components::{DesktopFrame, Edge, Material, Taskbar};
use iterum_ui::Live;

const CSS: &str = r#"
/* Bars */
.bar { background: alpha(@it_tint, it_opacity); color: @it_text; }
.bar.edge-bottom { border-top: 1px solid alpha(@it_line, 0.7); }
.bar.edge-top { border-bottom: 1px solid alpha(@it_line, 0.7); }
.bar.edge-left { border-right: 1px solid alpha(@it_line, 0.7); }
.bar.edge-right { border-left: 1px solid alpha(@it_line, 0.7); }
.bar.afloat { border: 1px solid alpha(@it_line, 0.8); border-radius: it_cornerspx; padding: 0 6px; }
.bar.afloat.upright { padding: 6px 0; }
.bar button, .menubar button { background: transparent; color: inherit; border: none; border-radius: it_smallpx; padding: 0 8px; min-height: 0; min-width: 0; margin: 4px 2px; transition: background 160ms; }
.bar button:hover, .menubar button:hover { background: alpha(currentColor, 0.09); }
.bar button:active, .bar button:checked, .menubar button:active, .menubar button:checked { background: alpha(currentColor, 0.16); }
.bar button.lit { background: alpha(currentColor, 0.16); }
.bar.upright button { padding: 6px 0; margin: 2px 3px; }
.bar.upright .clock { font-size: 0.8em; }
.bar button.task { padding: 0 9px; }
.bar button image { transition: 320ms cubic-bezier(0.2, 1.3, 0.4, 1); }
.bar button.task:hover image { -gtk-icon-transform: scale(1.12); }
.bar button.task:active image, .bar button.start:active image { -gtk-icon-transform: scale(0.84); }
.bar button.task.active { background: alpha(currentColor, 0.13); }
.bar button.task.urgent { background: alpha(@it_accent, 0.35); }
.bar .mark { min-width: 5px; min-height: 3px; border-radius: 2px; background: transparent; margin-bottom: 1px; transition: 260ms cubic-bezier(0.16, 1, 0.3, 1); }
.bar .mark.running { background: alpha(currentColor, 0.6); }
.bar .mark.active { background: @it_accent_shape; min-width: 18px; }
.bar .clock { font-size: 0.92em; font-feature-settings: "tnum"; }
.bar .desktops button { min-width: 22px; padding: 0 6px; font-size: 0.92em; color: @it_muted; }
.bar .desktops button.here { background: @it_accent; color: @it_on_accent; font-weight: 600; }
.bar .desktops button.full { color: @it_text; }
.bar button.corner { margin: 0; padding: 0; min-width: 8px; border-left: 1px solid alpha(@it_line, 0.7); border-radius: 0; }
.bar .badge { background: @it_accent; color: @it_on_accent; border-radius: 99px; min-width: 15px; min-height: 15px; font-size: 0.72em; font-weight: 700; padding: 0 2px; }
.bar .news { background: @it_accent_shape; border-radius: 99px; min-width: 9px; min-height: 9px; }

.menubar { background: alpha(@it_tint, it_opacity); color: @it_text; }
.menubar button { margin: 3px 1px; padding: 0 9px; }
.menubar .program { font-weight: 700; }

.dock { background: alpha(@it_tint, it_opacity); border: 1px solid alpha(@it_line, 0.8); border-radius: it_cornerspx; padding: 6px 10px; }
.dock button { background: transparent; border: none; padding: 0; margin: 0; }
.dock button:active image { filter: brightness(0.7); }
.dock .mark { min-width: 4px; min-height: 4px; border-radius: 4px; background: transparent; }
.dock .mark.running { background: currentColor; }

/* Menus */
window.bare .sheet { background: alpha(@it_tint, it_opacity); color: @it_text; border: 1px solid alpha(@it_line, 0.8); border-radius: it_cornerspx; padding: 18px; }
.sheet .tile { background: alpha(currentColor, 0.07); border: 1px solid transparent; border-radius: it_smallpx; padding: 10px 8px; transition: background 160ms; }
.sheet .tile:hover { background: alpha(currentColor, 0.13); }
.sheet .tile.on { background: @it_accent; color: @it_on_accent; }
.sheet .zone { min-width: 0; min-height: 0; padding: 0; border-radius: 4px; background: alpha(currentColor, 0.14); }
.sheet .zone:hover, .sheet .zone:focus-visible { background: @it_accent; }
.sheet .tile.on:hover { background: mix(@it_accent, white, 0.1); }
.sheet button, .grid button { color: inherit; }
.sheet button.app { background: transparent; border: 1px solid transparent; border-radius: it_smallpx; padding: 10px 4px; transition: background 160ms; }
.sheet button.app:hover, .sheet flowboxchild:selected button.app { background: alpha(currentColor, 0.09); }
.sheet button.app image, .grid button.app image { transition: 320ms cubic-bezier(0.2, 1.3, 0.4, 1); }
.sheet button.app:hover image, .grid button.app:hover image { -gtk-icon-transform: scale(1.08); }
.sheet button.app:active image, .grid button.app:active image { -gtk-icon-transform: scale(0.88); }
.sheet button.app label { font-size: 0.92em; }
.sheet flowboxchild { padding: 0; background: transparent; border-radius: it_smallpx; }
.sheet row { padding: 6px 10px; }
.sheet entry.find { min-height: 38px; font-size: 1.05em; border-radius: it_smallpx; padding: 0 14px; background: alpha(@it_bg, 0.5); }
.sheet .foot { border-top: 1px solid alpha(currentColor, 0.12); padding-top: 10px; }
.grid { background: alpha(@it_bg, 0.82); padding: 48px; }
.grid button.app { background: transparent; border: none; padding: 16px 8px; }
.grid button.app:hover { background: alpha(currentColor, 0.09); }

.search-sheet { padding: 10px; }
.search-sheet entry { min-height: 44px; font-size: 1.3em; background: transparent; border: none; padding: 0 10px; }
.search-sheet entry:focus-within { outline: none; }
.search-sheet row { padding: 8px 12px; }
.search-sheet row:selected { background: @it_accent; color: @it_on_accent; }
.search-sheet row:selected .muted { color: @it_on_accent; }

.switcher { padding: 14px; }
.switcher .item { border-radius: it_cornerspx; padding: 10px; border: 2px solid transparent; transition: background 120ms, border-color 120ms; }
.switcher .item.here { border-color: @it_accent_shape; background: alpha(currentColor, 0.1); }
.switcher picture { border-radius: it_smallpx; }

.overview { background: alpha(@it_bg, 0.86); padding: 0 32px; }
.overview .item { border-radius: it_cornerspx; padding: 8px; border: 2px solid transparent; background: transparent; }
.overview .item:hover, .overview .item:focus-visible { border-color: @it_accent_shape; background: alpha(currentColor, 0.07); }
.overview .desk { min-width: 150px; min-height: 84px; background: alpha(currentColor, 0.08); border: 2px solid transparent; border-radius: it_cornerspx; }
.overview .desk.here { border-color: @it_accent_shape; }

.note { background: alpha(@it_tint, it_note); color: @it_text; border: 1px solid alpha(@it_line, 0.9); border-radius: it_cornerspx; padding: 12px; }
.note.critical { border-color: @it_bad; }
.note .title, .center .title { font-size: 1em; font-weight: 600; }
.level { padding: 12px 18px; }
.level progressbar > trough { min-height: 5px; min-width: 180px; }

calendar { background: transparent; border: none; color: inherit; }
calendar label.today { background: @it_accent; color: @it_on_accent; border-radius: 99px; }

.choice { background: alpha(currentColor, 0.06); border: 2px solid transparent; border-radius: it_cornerspx; padding: 14px; transition: background 200ms, border-color 200ms; }
.choice:hover, .choice:focus-visible { border-color: @it_accent_shape; background: alpha(currentColor, 0.1); }
.shot-screen { background: transparent; }
.shot-bar { padding: 8px; }

/* The programs by name, in large letters. */
.index row { padding: 9px 12px; border-radius: it_smallpx; font-size: 1.75em; font-weight: 600; letter-spacing: -0.01em; transition: background 120ms; }
.index row:hover, .index row:selected { background: @it_accent; color: @it_on_accent; }
.lately button { background: transparent; border: none; padding: 9px 8px; }
.lately button:hover { background: alpha(currentColor, 0.1); }

/* Upright sliders, like a mixing desk. */
.fader scale { padding: 0; min-width: 46px; }
.fader scale > trough { min-width: 46px; min-height: 160px; border-radius: 8px; background: alpha(currentColor, 0.14); }
.fader scale > trough > highlight { background: currentColor; border-radius: 0 0 8px 8px; min-width: 46px; }
.fader scale > trough > slider { min-width: 46px; min-height: 10px; margin: 0; border: none; border-radius: 3px; background: @it_accent_shape; box-shadow: none; }
.fader .value { font-size: 1.35em; font-weight: 700; font-feature-settings: "tnum"; }
.switches button { background: transparent; border: none; padding: 9px 10px; font-size: 1.1em; font-weight: 600; }
.switches button:hover { background: alpha(currentColor, 0.1); }
.switches .sign { min-width: 18px; min-height: 18px; border-radius: 99px; box-shadow: inset 0 0 0 2px alpha(currentColor, 0.7); transition: border-radius 200ms, background 150ms; }
.switches button.on .sign { border-radius: 4px; background: @it_accent_shape; box-shadow: none; }

/* One piece for each desktop. */
.strip button { background: alpha(@it_frame, 0.6); border: none; border-radius: 3px; padding: 0; margin: 0; min-width: 0; min-height: 0; transition: background 200ms, border-radius 200ms; }
.strip button.here { background: @it_frame_accent; }
.strip.wide button { background: @it_frame; border-radius: 9px; }
.strip.wide button:hover { background: mix(@it_frame, @it_frame_text, 0.2); }
.strip.wide button.here { background: @it_frame_accent; }

.desktop-clock { color: @it_on_picture; transition: opacity 260ms; }
.desktop-clock.away { opacity: 0; }
.desktop-clock .time { font-weight: 800; letter-spacing: -0.055em; font-feature-settings: "tnum"; }
.desktop-clock .date { font-size: 1.7em; font-weight: 600; }
"#;

/// Light enters at the upper edge and leaves at the lower one.
const GLASS: &str = r#"
.bar.afloat, .dock, window.bare .sheet, .note { border-color: transparent; background-clip: border-box; box-shadow: inset 0 1px 0 it_rim1, inset 0 0 0 1px it_rim2, inset 0 -1px 0 it_rim3; }
.bar .muted, .sheet .muted, .note .muted, .menubar .muted { color: @it_glass_muted; }
.bar button:hover, .dock button:hover, .sheet .tile:hover { box-shadow: inset 0 1px 0 it_rim3; }
.bar button.corner { border-left-color: transparent; }
"#;

/// The bar and the panels are pieces of the frame, so they have no edge of their own.
const FRAME: &str = r#"
.bar, .bar.edge-left, .bar.edge-right, .bar.edge-top, .bar.edge-bottom, .menubar { background: @it_frame; color: @it_frame_text; border: none; }
.bar.upright button { min-width: 48px; min-height: 34px; margin: 2px 8px; border-radius: 9px; }
.bar.upright button.task { min-height: 42px; padding: 2px 0; }
.bar.upright button.task:hover image { -gtk-icon-transform: translateX(5px); }
.bar.upright button.task:active image { -gtk-icon-transform: translateX(5px) scale(0.9); }
.bar button.task.active { background: transparent; }
.bar button.lit, .bar button.on { background: @it_frame_accent; color: @it_on_frame_accent; }
.bar.upright .clock { font-size: 1.45em; font-weight: 700; line-height: 0.95; }
.bar.upright .mark { min-width: 4px; min-height: 0; margin: 0; border-radius: 0 2px 2px 0; }
.bar.upright .mark.running { min-height: 7px; background: @it_frame_muted; }
.bar.upright .mark.active { min-width: 4px; min-height: 26px; background: @it_frame_accent; }
.bar button.lit .news { background: @it_on_frame_accent; border-radius: 2px; }
.bar .news { background: @it_frame_accent; }
.bar .muted, .grown .muted, .grown .small.muted { color: @it_frame_muted; }

window.bare .sheet.grown, .note.grown { background: @it_frame; color: @it_frame_text; border: none; box-shadow: none; border-radius: 0; padding: 22px 24px 18px; }
window.bare .sheet.grown.round-tl { border-top-left-radius: it_framepx; }
window.bare .sheet.grown.round-tr { border-top-right-radius: it_framepx; }
window.bare .sheet.grown.round-bl { border-bottom-left-radius: it_framepx; }
window.bare .sheet.grown.round-br { border-bottom-right-radius: it_framepx; }
.notch { min-width: it_framepx; min-height: it_framepx; }
.notch.tl { background: radial-gradient(circle at 0 0, transparent it_in, @it_frame it_out); }
.notch.tr { background: radial-gradient(circle at 100% 0, transparent it_in, @it_frame it_out); }
.notch.bl { background: radial-gradient(circle at 0 100%, transparent it_in, @it_frame it_out); }
.notch.br { background: radial-gradient(circle at 100% 100%, transparent it_in, @it_frame it_out); }
.grown button { background: alpha(currentColor, 0.1); color: inherit; border-color: transparent; }
.grown button:hover { background: alpha(currentColor, 0.18); }
.grown button.flat, .grown button.app, .grown .switches button, .grown .lately button { background: transparent; }
.grown .switches button:hover, .grown .lately button:hover { background: alpha(currentColor, 0.1); }
.grown button.flat:hover { background: alpha(currentColor, 0.1); }
.grown .tile.on, .grown button.suggested-action { background: @it_frame_accent; color: @it_on_frame_accent; }
.grown entry.find, .grown.search-sheet entry { background: transparent; color: inherit; border: none; border-bottom: 2px solid alpha(currentColor, 0.2); border-radius: 0; min-height: 56px; font-size: 1.75em; font-weight: 500; padding: 0 4px; outline: none; }
.grown entry:focus-within { border-bottom-color: @it_frame_accent; outline: none; }
.grown entry placeholder { color: @it_frame_muted; }
.grown list, .grown row { background: transparent; color: inherit; }
.grown.index-sheet { padding: 22px 30px 14px 23px; }
.grown .index row:hover, .grown .index row:selected, .grown.search-sheet row:selected { background: @it_frame_accent; color: @it_on_frame_accent; }
.grown.search-sheet row:selected .muted { color: @it_on_frame_accent; }
.grown .foot { border-top: 2px solid alpha(currentColor, 0.14); }
.grown .title, .grown .heading { font-size: 1.15em; font-weight: 700; }
.grown.switcher { padding: 18px 18px 24px; }
.grown.switcher .item { border: none; padding: 12px; border-radius: 10px; }
.grown.switcher .item.here { background: @it_frame_accent; color: @it_on_frame_accent; }
.grown .note { background: transparent; color: inherit; border: none; border-top: 1px solid alpha(currentColor, 0.14); border-radius: 0; padding: 13px 4px; }
.grown scale > trough > slider { background: @it_frame_accent; border: none; border-radius: 3px; min-width: 10px; min-height: 22px; box-shadow: none; }
.grown scale > trough > highlight { background: currentColor; }
.grown .fader scale > trough > slider { min-width: 46px; min-height: 10px; }
.grown .switches button.on .sign { background: @it_frame_accent; }
.grown calendar label.today { background: @it_frame_accent; color: @it_on_frame_accent; border-radius: 7px; }
"#;

pub fn install(live: &Live) {
    use iterum_components::Theme;
    let Some(display) = gdk::Display::default() else { return };
    let provider = gtk::CssProvider::new();
    gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
    let update = {
        let live = live.clone();
        move || {
            let (t, frame): (Theme, DesktopFrame) = (live.get(), live.get());
            let glass = t.material == Material::Glass && !t.high_contrast && t.opacity < 1.0;
            let opacity = if t.high_contrast {
                1.0
            } else if glass {
                t.opacity.max(iterum_ui::theme::LEAST_GLASS)
            } else {
                t.opacity
            };
            let dark = iterum_ui::theme::is_dark(&t);
            let mut css = CSS.to_string();
            if glass {
                css.push_str(GLASS);
            }
            if frame.enabled {
                css.push_str(FRAME);
            }
            let rims = if dark {
                ["alpha(white, 0.42)", "alpha(white, 0.13)", "alpha(white, 0.2)"]
            } else {
                ["alpha(white, 0.95)", "alpha(white, 0.5)", "alpha(white, 0.7)"]
            };
            let round = frame.radius;
            for (name, value) in [
                ("it_opacity", opacity.to_string()),
                ("it_note", (opacity + 0.12).min(1.0).to_string()),
                ("it_cornerspx", format!("{}px", t.corners)),
                ("it_smallpx", format!("{}px", t.corners / 2)),
                ("it_framepx", format!("{round}px")),
                ("it_in", format!("{}px", f64::from(round) - 0.5)),
                ("it_out", format!("{}px", f64::from(round) + 0.5)),
                ("it_rim1", rims[0].into()),
                ("it_rim2", rims[1].into()),
                ("it_rim3", rims[2].into()),
            ] {
                css = css.replace(name, &value);
            }
            provider.load_from_string(&css);
        }
    };
    update();
    std::mem::forget(live.on_change(move |c| {
        if c.iter().any(|c| ["theme", "desktop-frame"].contains(c)) {
            update();
        }
    }));
}

/// The edge the bar is on, when the bar and the panels are parts of a frame.
pub fn frame_of(live: &Live) -> Option<(DesktopFrame, Option<(Edge, i32)>)> {
    let frame: DesktopFrame = live.get();
    let bar: Taskbar = live.get();
    frame.enabled.then(|| (frame, bar.enabled.then_some((bar.position, (bar.height + bar.margin) as i32))))
}
