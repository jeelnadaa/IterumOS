// SPDX-License-Identifier: GPL-3.0-or-later
//! Every part of a Qt program, drawn from the theme.
//!
//! Qt asks a style for each part of a window. Kvantum is such a style, and takes the parts from a
//! picture (SVG) with a name for each piece, and a file that says how large everything is. Both are
//! made here from the look, so the parts have the shapes, sizes and colours of our own programs.

use std::fmt::Write;

use iterum_components::{Material, PartKind};
use iterum_schema::parse_color;

use crate::others::Shape;
use crate::theme::{Look, colors};

/// A colour as SVG wants it, and how solid it is.
#[derive(Clone, Debug, PartialEq)]
struct Ink(String, f32);

impl Ink {
    /// Reads `#RRGGBB`, and `alpha(COLOUR, SHARE)` as our style sheets write it.
    fn read(text: &str) -> Self {
        if let Some((c, a)) = text.strip_prefix("alpha(").and_then(|t| t.strip_suffix(')')).and_then(|t| t.rsplit_once(',')) {
            let Self(c, own) = Self::read(c.trim());
            return Self(c, own * a.trim().parse::<f32>().unwrap_or(1.0));
        }
        let text = match text {
            "white" => "#FFFFFF",
            "black" => "#000000",
            other => other,
        };
        let c = parse_color(text).unwrap_or([0.5, 0.5, 0.5, 1.0]);
        let v = |x: f32| (x * 255.0).round() as u8;
        Self(format!("#{:02x}{:02x}{:02x}", v(c[0]), v(c[1]), v(c[2])), c[3])
    }

    fn at(&self, share: f32) -> Self {
        Self(self.0.clone(), self.1 * share)
    }

    fn fill(&self) -> String {
        format!("fill=\"{}\" fill-opacity=\"{:.3}\"", self.0, self.1)
    }
}

/// Where the next piece goes. Every piece needs a place of its own in the picture.
struct Sheet {
    svg: String,
    x: f32,
    y: f32,
}

impl Sheet {
    fn place(&mut self, w: f32) -> (f32, f32) {
        if self.x + w > 900.0 {
            self.x = 0.0;
            self.y += 60.0;
        }
        let at = (self.x, self.y);
        self.x += w + 8.0;
        at
    }

    /// One piece with a size, drawn from its own corner.
    fn piece(&mut self, id: &str, (w, h): (f32, f32), inside: &str) {
        let (x, y) = self.place(w);
        // The empty rectangle gives every piece exactly its size, whatever is drawn in it.
        let _ = writeln!(
            self.svg,
            "<g id=\"{id}\" transform=\"translate({x} {y})\"><rect width=\"{w}\" height=\"{h}\" fill=\"#000000\" fill-opacity=\"0\"/>{inside}</g>"
        );
    }

    /// A rectangle with round corners, cut into nine pieces so it can have any size.
    fn pane(&mut self, id: &str, r: f32, fill: &Ink, line: Option<(&Ink, f32)>) {
        const LONG: f32 = 24.0;
        let f = fill.fill();
        self.piece(id, (LONG, LONG), &format!("<rect width=\"{LONG}\" height=\"{LONG}\" {f}/>"));
        let r = r.max(1.0);
        for side in ["top", "bottom", "left", "right"] {
            let (w, h) = if matches!(side, "top" | "bottom") { (LONG, r) } else { (r, LONG) };
            let mut inside = format!("<rect width=\"{w}\" height=\"{h}\" {f}/>");
            if let Some((ink, t)) = line {
                let (x, y, w, h) = match side {
                    "top" => (0.0, 0.0, w, t),
                    "bottom" => (0.0, h - t, w, t),
                    "left" => (0.0, 0.0, t, h),
                    _ => (w - t, 0.0, t, h),
                };
                let _ = write!(inside, "<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" {}/>", ink.fill());
            }
            self.piece(&format!("{id}-{side}"), (w, h), &inside);
        }
        for (corner, turn) in [("topleft", 0), ("topright", 90), ("bottomright", 180), ("bottomleft", 270)] {
            // The upper left one, turned round its middle for the others.
            let mut inside = format!("<path d=\"M0 {r}A{r} {r} 0 0 1 {r} 0V{r}Z\" {f}/>");
            if let Some((ink, t)) = line {
                let i = (r - t).max(0.0);
                let _ = write!(inside, "<path d=\"M0 {r}A{r} {r} 0 0 1 {r} 0V{t}A{i} {i} 0 0 0 {t} {r}Z\" {}/>", ink.fill());
            }
            let half = r / 2.0;
            self.piece(&format!("{id}-{corner}"), (r, r), &format!("<g transform=\"rotate({turn} {half} {half})\">{inside}</g>"));
        }
    }

    /// A line drawing in a square of 16.
    fn sign(&mut self, id: &str, d: &str, ink: &Ink, thick: f32) {
        self.piece(
            id,
            (16.0, 16.0),
            &format!(
                "<path d=\"{d}\" fill=\"none\" stroke=\"{}\" stroke-opacity=\"{:.3}\" stroke-width=\"{thick}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
                ink.0, ink.1
            ),
        );
    }
}

/// The states of a part, as Kvantum names them. `focused` is under the pointer.
const STATES: [&str; 5] = ["normal", "focused", "pressed", "toggled", "disabled"];

struct Inks {
    text: Ink,
    muted: Ink,
    accent: Ink,
    on_accent: Ink,
    raised: Ink,
    lift: Ink,
    lift2: Ink,
    well: Ink,
    hair: Ink,
    none: Ink,
}

fn inks(look: &Look) -> Inks {
    let all = colors(look);
    let get = |n: &str| Ink::read(all.iter().find(|(k, _)| *k == n).map_or("#808080", |(_, v)| v.as_str()));
    let hard = look.theme.high_contrast;
    // Strong contrast has no half-clear parts, but a line around each.
    let clear = |n: &str| if hard { get("surface") } else { get(n) };
    Inks {
        text: get("text"),
        muted: get("muted"),
        accent: get("accent"),
        on_accent: get("on_accent"),
        raised: get("raised"),
        lift: clear("lift"),
        lift2: if hard { get("text").at(0.25) } else { get("lift2") },
        well: clear("well"),
        hair: if hard { get("text") } else { get("hair") },
        none: Ink("#000000".into(), 0.0),
    }
}

/// How round the parts are: rows, cards, buttons and fields, the bar behind tabs.
struct Round {
    row: u32,
    card: u32,
    field: u32,
}

fn round(look: &Look, shape: &Shape) -> Round {
    let [row, card, field] = shape.round(look);
    Round { row, card, field }
}

/// What the user chose for a single part, or what the theme says.
fn chosen(look: &Look, kind: PartKind, usual: &Ink) -> Ink {
    look.parts.of(kind).and_then(|p| p.color.as_deref()).filter(|c| parse_color(c).is_some()).map_or_else(|| usual.clone(), Ink::read)
}

fn corners(look: &Look, kind: PartKind, usual: u32) -> u32 {
    look.parts.of(kind).and_then(|p| p.corners).unwrap_or(usual)
}

/// The picture with every part.
pub fn svg(look: &Look, shape: &Shape) -> String {
    let (c, r) = (inks(look), round(look, shape));
    let own = |kind: PartKind, usual: &Ink| chosen(look, kind, usual);
    let around = |kind: PartKind, usual: u32| corners(look, kind, usual) as f32;
    let flat = look.theme.material == Material::Flat;
    let hard = look.theme.high_contrast.then_some((&c.hair, 1.0));
    let mut s = Sheet { svg: String::new(), x: 0.0, y: 0.0 };
    let (row, card) = (around(PartKind::List, r.row), around(PartKind::Card, r.card));
    let (field, press, tab) = (around(PartKind::Field, r.field), around(PartKind::Button, r.field), around(PartKind::Tab, r.field));
    let (button, over) = (own(PartKind::Button, &c.lift), own(PartKind::Button, &c.lift2));
    let (well, picked) = (own(PartKind::Field, &c.well), own(PartKind::List, &c.accent.at(0.26)));

    // Buttons. The small ones have the round corners too, as far as their height allows.
    for (id, normal) in [("button", &button), ("tbutton", &c.none)] {
        for (state, ink) in [("normal", normal), ("focused", &over), ("pressed", &over), ("toggled", &over)] {
            s.pane(&format!("{id}-{state}"), press, ink, hard);
        }
    }
    s.pane("button-default-indicator", press, &c.none, Some((&c.accent, 2.0)));
    // Fields to type in
    s.pane("lineedit-normal", field, &well, hard);
    s.pane("lineedit-focused", field, &well, Some((&c.accent, 2.0)));
    // Tabs lie in a hollow, and the open one is raised.
    s.pane("tabbarframe-normal", tab, &c.well, hard);
    for (state, ink) in [("normal", &c.none), ("focused", &c.lift), ("pressed", &c.lift2), ("toggled", &own(PartKind::Tab, &c.lift2))] {
        s.pane(&format!("tab-{state}"), (tab - 3.0).max(1.0), ink, None);
    }
    // Rows of lists and trees
    for (state, ink) in [("normal", c.none.clone()), ("focused", c.lift.clone()), ("pressed", picked.clone()), ("toggled", picked.clone())]
    {
        s.pane(&format!("itemview-{state}"), row, &ink, None);
    }
    for (id, inks) in [("menuitem", [&c.none, &c.lift2, &c.lift2, &c.lift2]), ("menubaritem", [&c.none, &c.lift, &c.lift2, &c.lift2])] {
        for (state, ink) in STATES.iter().zip(inks) {
            s.pane(&format!("{id}-{state}"), row, ink, None);
        }
    }
    // Panes
    s.pane("menu-normal", around(PartKind::Menu, r.card), &own(PartKind::Menu, &c.raised), Some((&c.hair, 1.0)));
    s.pane("tooltip-normal", around(PartKind::Tooltip, r.row), &own(PartKind::Tooltip, &c.raised), Some((&c.hair, 1.0)));
    s.pane("group-normal", card, &own(PartKind::Card, &c.lift), hard);
    s.pane("common-normal", row, &c.none, Some((&c.hair, 1.0)));
    s.pane("dock-normal", 1.0, &c.none, None);
    for id in ["menubar-normal", "titlebar-normal"] {
        s.pane(id, 1.0, &c.none, None);
    }
    // A sign that these may have rounder corners than their frame is wide.
    for id in ["button", "tbutton", "lineedit", "tab", "tabbarframe", "itemview", "menuitem", "menubaritem"] {
        s.piece(&format!("expand-{id}-normal"), (8.0, 8.0), "");
    }
    // The heads of columns have only a line below.
    s.piece("header-normal", (24.0, 24.0), "");
    for side in ["top", "left", "right", "topleft", "topright"] {
        s.piece(&format!("header-normal-{side}"), (if side.contains("top") { 24.0 } else { 1.0 }, 1.0), "");
    }
    for side in ["bottom", "bottomleft", "bottomright"] {
        let w = if side == "bottom" { 24.0 } else { 1.0 };
        s.piece(&format!("header-normal-{side}"), (w, 1.0), &format!("<rect width=\"{w}\" height=\"1\" {}/>", c.hair.fill()));
    }
    // Sliders, progress and scroll bars
    s.pane("slider-normal", 2.0, &c.well, hard);
    s.pane("slider-toggled", 2.0, &c.well, hard);
    s.pane("progress-normal", 2.0, &c.well, hard);
    s.pane("progress-pattern-normal", 2.0, &own(PartKind::Progress, &c.accent), None);
    for (state, share) in [("normal", 0.3), ("focused", 0.5), ("pressed", 0.6)] {
        s.pane(&format!("scrollbarslider-{state}"), 3.0, &own(PartKind::ScrollBar, &c.text).at(share), None);
    }
    let knob = own(PartKind::Slider, &if flat { c.text.clone() } else { Ink("#ffffff".into(), 1.0) });
    let ((kw, kh), kr) = if flat { ((10.0, 24.0), 3.0) } else { ((24.0, 18.0), 9.0) };
    for kind in ["slidercursor", "slidercursor-tickless"] {
        for state in ["normal", "focused", "pressed", "disabled"] {
            let ink = if state == "disabled" { knob.at(0.5) } else { knob.clone() };
            s.piece(&format!("{kind}-{state}"), (kw, kh), &format!("<rect width=\"{kw}\" height=\"{kh}\" rx=\"{kr}\" {}/>", ink.fill()));
        }
    }
    marks(&mut s, &Inks { accent: own(PartKind::Check, &c.accent), ..inks(look) }, flat);
    signs(&mut s, &c);
    // The ring around what the keyboard is on
    s.pane("focus", row, &c.none, Some((&c.accent, 2.0)));
    let end = s.y + 60.0;
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"920\" height=\"{end}\" viewBox=\"0 0 920 {end}\">\n{}</svg>\n", s.svg)
}

/// Ticks and circles, in windows, menus and lists.
fn marks(s: &mut Sheet, c: &Inks, flat: bool) {
    const SIZE: f32 = 18.0;
    let inner = SIZE - 2.0;
    let stroke = |d: &str| {
        format!(
            "<path d=\"{d}\" fill=\"none\" stroke=\"{}\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
            c.on_accent.0
        )
    };
    for before in ["", "menu-", "item-"] {
        for (kind, round) in [("checkbox", if flat { 4.0 } else { 5.0 }), ("radio", inner / 2.0)] {
            if before == "item-" && kind == "radio" {
                continue;
            }
            for state in ["normal", "focused"] {
                let ring = if state == "focused" { &c.text } else { &c.muted };
                let empty = format!(
                    "<rect x=\"1.5\" y=\"1.5\" width=\"{0}\" height=\"{0}\" rx=\"{round}\" {1} stroke=\"{2}\" stroke-width=\"1\"/>",
                    inner - 1.0,
                    c.well.fill(),
                    ring.0
                );
                s.piece(&format!("{before}{kind}-{state}"), (SIZE, SIZE), &empty);
                let full = format!("<rect x=\"1\" y=\"1\" width=\"{inner}\" height=\"{inner}\" rx=\"{round}\" {}/>", c.accent.fill());
                let mark = if kind == "radio" {
                    format!("<circle cx=\"9\" cy=\"9\" r=\"3.2\" {}/>", c.on_accent.fill())
                } else {
                    stroke("M5.2 9.4L8 12.1L12.9 6.4")
                };
                s.piece(&format!("{before}{kind}-checked-{state}"), (SIZE, SIZE), &format!("{full}{mark}"));
                if kind == "checkbox" {
                    s.piece(&format!("{before}{kind}-tristate-{state}"), (SIZE, SIZE), &format!("{full}{}", stroke("M5.5 9H12.5")));
                }
            }
        }
    }
}

/// Arrows and other small signs, in the same thin lines as our icons.
fn signs(s: &mut Sheet, c: &Inks) {
    let arrows = [
        ("up", "M3.5 10L8 5.5L12.500 10"),
        ("down", "M3.5 6L8 10.5L12.5 6"),
        ("left", "M10 3.5L5.5 8L10 12.5"),
        ("right", "M6 3.5L10.5 8L6 12.5"),
    ];
    let inks = |state: &str| match state {
        "focused" | "pressed" => c.text.clone(),
        "disabled" => c.muted.at(0.5),
        _ => c.muted.clone(),
    };
    for state in ["normal", "focused", "pressed", "disabled"] {
        let ink = inks(state);
        for (way, d) in arrows {
            for before in ["arrow", "flat-arrow"] {
                s.sign(&format!("{before}-{way}-{state}"), d, &ink, 1.7);
            }
        }
        for (id, d) in [
            ("iarrow-plus", "M8 3V13M3 8H13"),
            ("iarrow-minus", "M3 8H13"),
            ("iarrow-up", arrows[0].1),
            ("iarrow-down", arrows[1].1),
            ("tree-plus", arrows[3].1),
            ("tree-minus", arrows[1].1),
            ("tab-close", "M4.5 4.5L11.5 11.5M11.5 4.5L4.5 11.5"),
            ("mdi-close", "M4 4L12 12M12 4L4 12"),
            ("mdi-minimize", "M4 8H12"),
            ("mdi-maximize", "M4 4H12V12H4Z"),
            ("mdi-restore", "M4 6H10V12H4ZM6 6V4H12V10H10"),
            ("mdi-shade", arrows[0].1),
        ] {
            s.sign(&format!("{id}-{state}"), d, &ink, 1.7);
        }
    }
    s.sign("mdi-menu-normal", "M4 5H12M4 8H12M4 11H12", &c.muted, 1.7);
    s.sign("menuitem-right-normal", arrows[3].1, &c.muted, 1.7);
    s.sign("menuitem-right-focused", arrows[3].1, &c.text, 1.7);
    s.sign("menuitem-left-normal", arrows[2].1, &c.muted, 1.7);
    s.sign("menuitem-left-focused", arrows[2].1, &c.text, 1.7);
    s.sign("menuitem-tearoff-focused", "M2 8H14", &c.muted, 1.2);
    s.sign("resize-grip-normal", "M13 6L6 13M13 10L10 13", &c.muted.at(0.6), 1.4);
    for state in ["normal", "focused", "pressed"] {
        s.sign(&format!("splitter-grip-{state}"), "M8 3V13", &c.muted.at(if state == "normal" { 0.35 } else { 0.8 }), 2.0);
    }
    s.sign("toolbar-handle", "M8 2V14", &c.muted.at(0.4), 1.4);
    s.sign("toolbar-separator", "M8 2V14", &c.hair, 1.0);
    s.sign("menuitem-separator", "M0 8H16", &c.hair, 1.0);
    s.sign("slider-tick-normal", "M8 4V12", &c.muted, 1.0);
    let dial = |inside: String| format!("<circle cx=\"8\" cy=\"8\" r=\"7.5\" {}/>{inside}", c.lift2.fill());
    s.piece("dial", (16.0, 16.0), &dial(String::new()));
    s.piece("dial-handle", (4.0, 4.0), &format!("<circle cx=\"2\" cy=\"2\" r=\"2\" {}/>", c.accent.fill()));
}

/// The sizes of every part, and its letters.
pub fn config(look: &Look, shape: &Shape) -> String {
    let (c, r) = (inks(look), round(look, shape));
    let glass = look.theme.material == Material::Glass && !look.theme.high_contrast;
    let flat = look.theme.material == Material::Flat;
    let all = colors(look);
    let get = |n: &str| all.iter().find(|(k, _)| *k == n).map_or("#808080", |(_, v)| v.as_str()).to_string();
    let window = if glass { get("tint") } else { get("bg") };
    let base = if glass { window.clone() } else { get("surface") };
    let clear = if !glass {
        0
    } else if shape.mac() {
        31
    } else {
        40
    };
    let (handle_w, handle_l) = if flat { (24, 10) } else { (18, 24) };
    let text = &c.text.0;
    let letters = |on: &str| {
        format!("text.normal.color={text}\ntext.focus.color={text}\ntext.press.color={on}\ntext.toggle.color={on}\ntext.shadow=false\n",)
    };
    // The corners may be rounder than the frame is wide. Kvantum grows them up to twice this size.
    let grown = |kind: PartKind, usual: u32| corners(look, kind, usual) * 2;
    let (field, press, tab, row) =
        (grown(PartKind::Field, r.field), grown(PartKind::Button, r.field), grown(PartKind::Tab, r.field), grown(PartKind::List, r.row));
    let part = |name: &str, lines: &str| {
        let grown = lines
            .lines()
            .find_map(|l| l.strip_prefix("frame.element="))
            .map(|e| format!("frame.expandedElement={e}\n"))
            .unwrap_or_default();
        format!("\n[{name}]\ninherits=PanelButtonCommand\n{grown}{lines}\n")
    };
    let frame = |n: u32| format!("frame.top={n}\nframe.bottom={n}\nframe.left={n}\nframe.right={n}");
    let space = |v: u32, h: u32| format!("text.margin.top={v}\ntext.margin.bottom={v}\ntext.margin.left={h}\ntext.margin.right={h}");
    let mut o = format!(
        "[%General]\nauthor=IterumOS\ncomment=Made from the look of the desktop. Written again whenever it changes.\nx11drag=menubar_and_primary_toolbar\n\
         alt_mnemonic=true\nleft_tabs=true\nattach_active_tab=false\nmirror_doc_tabs=true\ngroup_toolbar_buttons=false\ntoolbar_item_spacing=2\ntoolbar_interior_spacing=4\n\
         spread_progressbar=true\nspread_menuitems=false\nspread_header=true\ncomposite=true\nmenu_shadow_depth=0\ntooltip_shadow_depth=0\nscroll_width=10\nscroll_arrows=false\nscroll_min_extent=40\n\
         transient_scrollbar=false\nslider_width=5\nslider_handle_width={handle_w}\nslider_handle_length={handle_l}\ntickless_slider_handle_size={handle_w}\ncheck_size=18\n\
         textless_progressbar=true\nprogressbar_thickness=6\nmenubar_mouse_tracking=true\ntoolbutton_style=0\nclick_behavior=0\ntranslucent_windows={glass}\nblurring=false\npopup_blurring=false\n\
         vertical_spin_indicators=false\ninline_spin_indicators=true\ninline_spin_separator=false\nspin_button_width=28\nfill_rubberband=false\nmerge_menubar_with_toolbar=true\n\
         small_icon_size=16\nlarge_icon_size=32\nbutton_icon_size=16\ntoolbar_icon_size=20\ncombo_as_lineedit=false\nsquare_combo_button=false\ncombo_menu=true\nhide_combo_checkboxes=false\n\
         combo_focus_rect=true\nlayout_spacing=8\nlayout_margin=10\ntooltip_delay=-1\nsubmenu_overlap=0\nsubmenu_delay=150\nanimate_states={}\ntree_branch_line=false\ncontrast=1.00\nintensity=1.00\nsaturation=1.00\n\
         dialog_button_layout=2\ngroupbox_top_label=true\njoined_inactive_tabs=false\nno_inactiveness=true\nno_window_pattern=true\nreduce_menu_opacity=0\nreduce_window_opacity={clear}\n\
         respect_DE=false\nscrollable_menu=true\nscrollbar_in_view=false\n",
        !look.theme.reduce_motion
    );
    let _ = write!(
        o,
        "\n[GeneralColors]\nwindow.color={window}\ninactive.window.color={window}\nbase.color={base}\ninactive.base.color={base}\nalt.base.color={}\nbutton.color={}\nlight.color={}\nmid.light.color={}\n\
         dark.color={}\nmid.color={}\nhighlight.color={}\ninactive.highlight.color={}\ntext.color={text}\nwindow.text.color={text}\nbutton.text.color={text}\ndisabled.text.color={}\ntooltip.text.color={text}\n\
         highlight.text.color={}\nlink.color={}\nlink.visited.color={}\nprogress.indicator.text.color={}\n",
        get("surface"),
        get("raised"),
        get("line"),
        get("line"),
        get("bg"),
        get("line"),
        get("accent"),
        get("accent"),
        get("muted"),
        get("on_accent"),
        get("accent_text"),
        get("accent_text"),
        get("on_accent"),
    );
    o.push_str(
        "\n[Hacks]\ntransparent_ktitle_label=true\ntransparent_dolphin_view=true\ntransparent_pcmanfm_sidepane=true\ntransparent_pcmanfm_view=true\nblur_translucent=false\ntransparent_menutitle=true\n\
         transparent_arrow_button=true\nrespect_darkness=true\nforce_size_grip=false\niconless_pushbutton=false\niconless_menu=false\ndisabled_icon_opacity=50\nnormal_default_pushbutton=false\n\
         single_top_toolbar=true\nmiddle_click_scroll=false\nno_selection_tint=true\nkinetic_scrolling=true\n",
    );
    // Everything below takes from this what it doesn't say itself.
    let _ = write!(
        o,
        "\n[PanelButtonCommand]\nframe=true\nframe.element=button\nframe.expandedElement=button\nframe.expansion={press}\n{}\ninterior=true\ninterior.element=button\nindicator.size=12\nindicator.element=arrow\n{}\ntext.margin=true\ntext.iconspacing=7\n{}min_width=+0.3font\nmin_height=+0.3font\n",
        frame(4),
        letters(text),
        space(4, 8)
    );
    for (name, lines) in [
        ("PanelButtonTool", format!("frame.element=button\n{}", space(3, 4))),
        ("ToolbarButton", format!("frame.element=tbutton\ninterior.element=tbutton\n{}", space(3, 4))),
        ("Dock", "frame=false\ninterior=false\nframe.expansion=0".into()),
        ("DockTitle", format!("frame=false\ninterior=false\nframe.expansion=0\ntext.bold=true\n{}", space(4, 6))),
        ("IndicatorSpinBox", format!("frame.element=lineedit\ninterior.element=lineedit\nframe.expansion={field}\nindicator.element=iarrow\nindicator.size=12\n{}", space(4, 4))),
        ("RadioButton", format!("frame=false\ninterior.element=radio\nframe.expansion=0\n{}", space(3, 6))),
        ("CheckBox", format!("frame=false\ninterior.element=checkbox\nframe.expansion=0\n{}", space(3, 6))),
        ("GenericFrame", format!("frame=true\ninterior=false\nframe.element=common\nframe.expansion=0\n{}", frame(1))),
        ("LineEdit", format!("frame.element=lineedit\ninterior.element=lineedit\nframe.expansion={field}\n{}", space(4, 6))),
        ("DropDownButton", "indicator.element=arrow-down".into()),
        ("IndicatorArrow", "frame=false\ninterior=false\nindicator.element=arrow\nindicator.size=12".into()),
        ("ToolboxTab", String::new()),
        ("Tab", format!("frame.element=tab\ninterior.element=tab\nindicator.element=tab\nindicator.size=14\nframe.expansion={}\nfocusFrame=true\n{}\n{}", tab.saturating_sub(6), frame(3), space(4, 10))),
        ("TabBarFrame", format!("frame=true\ninterior=true\nframe.element=tabbarframe\ninterior.element=tabbarframe\nframe.expansion={tab}\n{}", frame(3))),
        ("TabFrame", format!("frame=false\ninterior=false\nframe.expansion=0\n{}", frame(4))),
        ("TreeExpander", "frame=false\ninterior=false\nindicator.element=tree\nindicator.size=12".into()),
        ("HeaderSection", format!("frame.element=header\ninterior.element=header\nframe.expansion=0\ntext.normal.color={}\n{}\n{}", c.muted.0, frame(1), space(5, 8))),
        ("SizeGrip", "frame=false\ninterior=false\nindicator.element=resize-grip\nindicator.size=14".into()),
        ("Toolbar", format!("frame=false\ninterior=true\ninterior.element=menubar\nframe.expansion=0\nindicator.element=toolbar\nindicator.size=10\n{}", space(2, 2))),
        ("Slider", format!("frame.element=slider\ninterior.element=slider\nframe.expansion=0\n{}", frame(2))),
        ("SliderCursor", "frame=false\ninterior.element=slidercursor".into()),
        ("Progressbar", format!("frame.element=progress\ninterior.element=progress\nframe.expansion=0\ntext.margin=false\n{}", frame(2))),
        ("ProgressbarContents", format!("frame.element=progress-pattern\ninterior.element=progress-pattern\nframe.expansion=0\n{}", frame(2))),
        ("ItemView", format!("frame.element=itemview\ninterior.element=itemview\nframe.expansion={}\nmin_height=0\n{}\n{}", row, frame(3), space(3, 5))),
        ("Splitter", "frame=false\ninterior=false\nindicator.element=splitter-grip\nindicator.size=20".into()),
        ("Scrollbar", "frame=false\ninterior=false\nindicator.element=arrow\nindicator.size=10".into()),
        ("ScrollbarSlider", format!("frame=true\ninterior=true\nframe.element=scrollbarslider\ninterior.element=scrollbarslider\nframe.expansion=0\n{}", frame(3))),
        ("ScrollbarGroove", "frame=false\ninterior=false".into()),
        ("MenuItem", format!("frame.element=menuitem\ninterior.element=menuitem\nindicator.element=menuitem\nframe.expansion={}\nmin_width=0\nmin_height=0\n{}\n{}", row, frame(3), space(3, 9))),
        ("MenuBar", "frame=false\ninterior=true\ninterior.element=menubar\nframe.expansion=0".into()),
        ("MenuBarItem", format!("frame.element=menubaritem\ninterior.element=menubaritem\nframe.expansion={}\nmin_width=0\nmin_height=0\n{}\n{}", row, frame(3), space(2, 6))),
        ("TitleBar", "frame=false\ninterior=true\ninterior.element=titlebar\nframe.expansion=0\nindicator.element=mdi\nindicator.size=14\ntext.bold=true".into()),
        ("ComboBox", format!("frame.element=button\ninterior.element=button\nindicator.size=12\n{}", space(4, 6))),
        ("Menu", format!("frame.element=menu\ninterior.element=menu\nframe.expansion=0\n{}", frame(r.card.clamp(4, 12)))),
        ("GroupBox", format!("frame=true\ninterior=true\nframe.element=group\ninterior.element=group\nframe.expansion=0\ntext.bold=true\n{}\n{}", frame(r.card.clamp(4, 14)), space(4, 2))),
        ("ToolTip", format!("frame=true\ninterior=true\nframe.element=tooltip\ninterior.element=tooltip\nframe.expansion=0\n{}\n{}", frame(r.row.clamp(4, 8)), space(1, 3))),
        ("StatusBar", "frame=false\ninterior=false\nframe.expansion=0".into()),
        ("Focus", format!("frame=true\nframe.element=focus\nframe.expansion=0\n{}", frame(2))),
    ] {
        o.push_str(&part(name, &lines));
    }
    let _ = write!(o, "\n[Window]\ninterior=false\nframe=false\n\n[Dialog]\ninterits=Window\ninterior=false\nframe=false\n");
    o.replace("interits=", "inherits=")
}

#[cfg(test)]
mod tests {
    use iterum_components::{PartLook, Scheme, Side, Theme, TitleBar, Wallpaper, palette};

    use super::*;

    fn look(material: Material, dark: bool) -> Look {
        let theme = Theme { scheme: if dark { Scheme::Dark } else { Scheme::Light }, material, corners: 20, ..Theme::default() };
        let palette = palette::palette(&Wallpaper::default(), dark, |_| None);
        Look { theme: theme.with(&palette), palette, dark, parts: iterum_components::Parts::default(), own: vec![] }
    }

    fn shape(left: bool) -> Shape {
        Shape {
            bar: TitleBar { buttons_side: if left { Side::Left } else { Side::Right }, ..TitleBar::default() },
            corners: 14,
            css: Default::default(),
        }
    }

    #[test]
    fn colours_of_the_style_sheets_are_understood() {
        assert_eq!(Ink::read("#74B8FF"), Ink("#74b8ff".into(), 1.0));
        assert_eq!(Ink::read("alpha(white, 0.08)"), Ink("#ffffff".into(), 0.08));
        assert_eq!(Ink::read("alpha(#0B1A1E, 0.5)"), Ink("#0b1a1e".into(), 0.5));
    }

    /// Every element the sizes speak of is drawn, with its frame where it has one.
    #[test]
    fn nothing_is_missing_in_the_picture() {
        for (l, s) in [
            (look(Material::Glass, true), shape(false)),
            (look(Material::Glass, false), shape(true)),
            (look(Material::Flat, true), shape(false)),
        ] {
            let (config, svg) = (config(&l, &s), svg(&l, &s));
            let has = |id: &str| svg.contains(&format!("id=\"{id}\""));
            for part in config.split("\n[").skip(1) {
                let name = part.split(']').next().unwrap();
                let get = |k: &str| part.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('='));
                if get("interior") != Some("false")
                    && let Some(e) = get("interior.element").filter(|e| *e != "slidercursor")
                {
                    assert!(has(&format!("{e}-normal")), "{name}: {e}");
                }
                if get("frame") != Some("false")
                    && let Some(e) = get("frame.element").filter(|e| *e != "focus")
                {
                    for piece in ["top", "bottom", "left", "right", "topleft", "topright", "bottomleft", "bottomright"] {
                        assert!(has(&format!("{e}-normal-{piece}")), "{name}: {e} {piece}");
                    }
                }
            }
            let mut ids: Vec<&str> = svg.split("id=\"").skip(1).filter_map(|t| t.split('"').next()).collect();
            let all = ids.len();
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), all, "each name stands for one piece");
        }
    }

    #[test]
    fn the_theme_decides_what_the_parts_look_like() {
        let (blue, mut other) = (look(Material::Glass, true), look(Material::Glass, true));
        other.theme.accent = "#FF0066".into();
        assert!(svg(&other, &shape(false)).contains("#ff0066") && !svg(&blue, &shape(false)).contains("#ff0066"));
        other.parts.parts =
            vec![PartLook { part: PartKind::Button, corners: Some(31), color: Some("#00AA11".into()), ..PartLook::default() }];
        assert!(
            svg(&other, &shape(false)).contains("#00aa11") && config(&other, &shape(false)).contains("frame.expansion=62"),
            "one part only"
        );
        other.theme.corners = 4;
        assert_ne!(config(&other, &shape(false)), config(&blue, &shape(false)));
        assert!(config(&blue, &shape(false)).contains("translucent_windows=true"));
        assert!(config(&look(Material::Flat, true), &shape(false)).contains("reduce_window_opacity=0"));
    }
}
