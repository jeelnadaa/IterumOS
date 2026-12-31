// SPDX-License-Identifier: GPL-3.0-or-later
//! How the shell looks. The colours come from the theme, see `iterum_ui::theme`.

use gtk::gdk;
use iterum_ui::Live;

const CSS: &str = r#"
/* Bars */
.bar { background: alpha(@it_surface, it_opacity); color: @it_text; }
.bar.edge-bottom { border-top: 1px solid alpha(@it_line, 0.7); }
.bar.edge-top { border-bottom: 1px solid alpha(@it_line, 0.7); }
.bar.edge-left { border-right: 1px solid alpha(@it_line, 0.7); }
.bar.edge-right { border-left: 1px solid alpha(@it_line, 0.7); }
.bar.afloat { border: 1px solid alpha(@it_line, 0.8); border-radius: it_cornerspx; }
.bar button, .menubar button { background: transparent; border: none; border-radius: it_smallpx; padding: 0 8px; min-height: 0; min-width: 0; margin: 4px 2px; }
.bar button:hover, .menubar button:hover { background: alpha(@it_text, 0.09); }
.bar button:active, .bar button:checked, .menubar button:active, .menubar button:checked { background: alpha(@it_text, 0.15); }
.bar.upright button { padding: 6px 0; margin: 2px 3px; }
.bar.upright .clock { font-size: 0.8em; }
.bar button.task { padding: 0 9px; }
.bar button.task.active { background: alpha(@it_text, 0.13); }
.bar button.task.urgent { background: alpha(@it_accent, 0.35); }
.bar .mark { min-width: 5px; min-height: 3px; border-radius: 2px; background: transparent; margin-bottom: 1px; }
.bar .mark.running { background: @it_muted; }
.bar .mark.active { background: @it_accent_shape; min-width: 16px; }
.bar .clock { font-size: 0.92em; }
.bar .desktops button { min-width: 22px; padding: 0 6px; font-size: 0.92em; color: @it_muted; }
.bar .desktops button.here { background: @it_accent; color: @it_on_accent; font-weight: 600; }
.bar .desktops button.full { color: @it_text; }
.bar button.corner { margin: 0; padding: 0; min-width: 8px; border-left: 1px solid alpha(@it_line, 0.7); border-radius: 0; }
.bar .badge { background: @it_accent; color: @it_on_accent; border-radius: 99px; min-width: 15px; min-height: 15px; font-size: 0.72em; font-weight: 700; padding: 0 2px; }

.menubar { background: alpha(@it_surface, it_opacity); color: @it_text; }
.menubar button { margin: 2px 1px; padding: 0 9px; }
.menubar .program { font-weight: 700; }

.dock { background: alpha(@it_surface, it_opacity); border: 1px solid alpha(@it_line, 0.8); border-radius: it_dockpx; padding: 6px 8px; }
.dock button { background: transparent; border: none; padding: 0; margin: 0; }
.dock .mark { min-width: 4px; min-height: 4px; border-radius: 4px; background: transparent; }
.dock .mark.running { background: @it_text; }

/* Menus */
window.bare > .sheet { background: alpha(@it_surface, it_opacity); color: @it_text; border: 1px solid alpha(@it_line, 0.8); border-radius: it_cornerspx; padding: 16px; }
.sheet .tile { background: alpha(@it_text, 0.06); border: 1px solid transparent; border-radius: it_smallpx; padding: 10px 8px; }
.sheet .tile:hover { background: alpha(@it_text, 0.11); }
.sheet .tile.on { background: @it_accent; color: @it_on_accent; }
.sheet .zone { min-width: 0; min-height: 0; padding: 0; border-radius: 4px; background: alpha(@it_text, 0.14); }
.sheet .zone:hover, .sheet .zone:focus-visible { background: @it_accent; }
.sheet .tile.on:hover { background: mix(@it_accent, white, 0.1); }
.sheet button.app { background: transparent; border: 1px solid transparent; border-radius: it_smallpx; padding: 10px 4px; }
.sheet button.app:hover, .sheet flowboxchild:selected button.app { background: alpha(@it_text, 0.09); }
.sheet button.app label { font-size: 0.92em; }
.sheet flowboxchild { padding: 0; background: transparent; border-radius: it_smallpx; }
.sheet row { padding: 6px 10px; }
.sheet entry.find { min-height: 36px; font-size: 1.05em; border-radius: 99px; padding: 0 14px; background: alpha(@it_bg, 0.6); }
.sheet .foot { border-top: 1px solid alpha(@it_line, 0.8); padding-top: 10px; }
.grid { background: alpha(@it_bg, 0.82); padding: 48px; }
.grid button.app { background: transparent; border: none; padding: 16px 8px; }
.grid button.app:hover { background: alpha(@it_text, 0.09); }

.search-sheet { padding: 10px; }
.search-sheet entry { min-height: 44px; font-size: 1.3em; background: transparent; border: none; padding: 0 10px; }
.search-sheet entry:focus-within { outline: none; }
.search-sheet row { padding: 8px 12px; }
.search-sheet row:selected { background: @it_accent; color: @it_on_accent; }
.search-sheet row:selected .muted { color: @it_on_accent; }

.switcher { padding: 14px; }
.switcher .item { border-radius: it_cornerspx; padding: 10px; border: 2px solid transparent; }
.switcher .item.here { border-color: @it_accent_shape; background: alpha(@it_text, 0.08); }
.switcher picture { border-radius: it_smallpx; }

.overview { background: alpha(@it_bg, 0.86); padding: 0 32px; }
.overview .item { border-radius: it_cornerspx; padding: 8px; border: 2px solid transparent; background: transparent; }
.overview .item:hover, .overview .item:focus-visible { border-color: @it_accent_shape; background: alpha(@it_text, 0.07); }
.overview .desk { min-width: 150px; min-height: 84px; background: alpha(@it_text, 0.08); border: 2px solid transparent; border-radius: it_cornerspx; }
.overview .desk.here { border-color: @it_accent_shape; }

.note { background: alpha(@it_surface, it_note); color: @it_text; border: 1px solid alpha(@it_line, 0.9); border-radius: it_cornerspx; padding: 12px; }
.note.critical { border-color: @it_bad; }
.note .title, .center .title { font-size: 1em; font-weight: 600; }
.level { padding: 12px 18px; }
.level progressbar > trough { min-height: 5px; min-width: 180px; }

calendar { background: transparent; border: none; color: @it_text; }
calendar label.today { background: @it_accent; color: @it_on_accent; border-radius: 99px; }

.choice { background: alpha(@it_text, 0.05); border: 2px solid transparent; border-radius: it_cornerspx; padding: 14px; }
.choice:hover { border-color: @it_accent_shape; }
.shot-screen { background: transparent; }
.shot-bar { padding: 8px; }
"#;

pub fn install(live: &Live) {
    use iterum_components::Theme;
    let Some(display) = gdk::Display::default() else { return };
    let provider = gtk::CssProvider::new();
    gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
    let update = {
        let live = live.clone();
        move || {
            let t: Theme = live.get();
            let opacity = if t.high_contrast { 1.0 } else { t.opacity };
            provider.load_from_string(
                &CSS.replace("it_opacity", &opacity.to_string())
                    .replace("it_note", &opacity.max(0.92).to_string())
                    .replace("it_cornerspx", &format!("{}px", t.corners))
                    .replace("it_smallpx", &format!("{}px", t.corners / 2))
                    .replace("it_dockpx", &format!("{}px", t.corners + 10)),
            );
        }
    };
    update();
    std::mem::forget(live.on_change(move |c| {
        if c.contains(&"theme") {
            update();
        }
    }));
}
