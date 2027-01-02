// SPDX-License-Identifier: GPL-3.0-or-later
//! Arranging windows automatically. No Wayland here, only rectangles.

use std::collections::HashMap;

use iterum_components::{Dwindle, Follow, LayoutKind, MainPlace, MainSide, Master, NewWindow, Scrolling, ShareOf, SplitSide, Strip};

use crate::geometry::{Dir, Rect, inset, nearest, rect};

pub type Id = u64;

#[derive(Clone, Debug, PartialEq)]
enum Node {
    Leaf(Id),
    Split { side_by_side: bool, locked: bool, share: f64, first: Box<Node>, second: Box<Node> },
}

impl Node {
    fn leaves(&self, out: &mut Vec<Id>) {
        match self {
            Self::Leaf(id) => out.push(*id),
            Self::Split { first, second, .. } => {
                first.leaves(out);
                second.leaves(out);
            }
        }
    }

    fn remove(self, id: Id) -> Option<Self> {
        match self {
            Self::Leaf(l) => (l != id).then_some(Self::Leaf(l)),
            Self::Split { side_by_side, locked, share, first, second } => match (first.remove(id), second.remove(id)) {
                (Some(a), Some(b)) => Some(Self::Split { side_by_side, locked, share, first: Box::new(a), second: Box::new(b) }),
                (a, b) => a.or(b),
            },
        }
    }

    fn replace(&mut self, id: Id, new: &mut Option<Self>) {
        match self {
            Self::Leaf(l) if *l == id => {
                if let Some(n) = new.take() {
                    *self = n;
                }
            }
            Self::Leaf(_) => {}
            Self::Split { first, second, .. } => {
                first.replace(id, new);
                second.replace(id, new);
            }
        }
    }

    fn rename(&mut self, map: &dyn Fn(Id) -> Id) {
        match self {
            Self::Leaf(l) => *l = map(*l),
            Self::Split { first, second, .. } => {
                first.rename(map);
                second.rename(map);
            }
        }
    }

    fn contains(&self, id: Id) -> bool {
        match self {
            Self::Leaf(l) => *l == id,
            Self::Split { first, second, .. } => first.contains(id) || second.contains(id),
        }
    }

    fn place(&mut self, area: Rect, settings: &Dwindle, out: &mut Vec<(Id, Rect)>) {
        match self {
            Self::Leaf(id) => out.push((*id, area)),
            Self::Split { side_by_side, locked, share, first, second } => {
                if !*locked && !settings.keep_direction {
                    *side_by_side = f64::from(area.size.w) >= f64::from(area.size.h) * settings.width_factor;
                }
                let (a, b) = halves(area, *side_by_side, *share);
                first.place(a, settings, out);
                second.place(b, settings, out);
            }
        }
    }

    /// The split next to a window, on the way up from it, that runs in a direction.
    fn split_of(&mut self, id: Id, wanted: Option<bool>) -> Option<(&mut bool, &mut bool, &mut f64, bool)> {
        let Self::Split { side_by_side, locked, share, first, second } = self else { return None };
        let in_first = first.contains(id);
        let inner = if in_first { first } else { second };
        if !inner.contains(id) {
            return None;
        }
        // Look deeper first: the closest split wins.
        if let Self::Split { .. } = **inner {
            // Asked twice because the borrow checker can't see that None borrows nothing.
            if inner.split_of(id, wanted).is_some() {
                return inner.split_of(id, wanted);
            }
        }
        wanted.is_none_or(|w| w == *side_by_side).then_some((side_by_side, locked, share, in_first))
    }
}

fn halves(area: Rect, side_by_side: bool, share: f64) -> (Rect, Rect) {
    let Rect { loc, size } = area;
    if side_by_side {
        let w = ((f64::from(size.w) * share).round() as i32).clamp(1, (size.w - 1).max(1));
        (rect(loc.x, loc.y, w, size.h), rect(loc.x + w, loc.y, (size.w - w).max(1), size.h))
    } else {
        let h = ((f64::from(size.h) * share).round() as i32).clamp(1, (size.h - 1).max(1));
        (rect(loc.x, loc.y, size.w, h), rect(loc.x, loc.y + h, size.w, (size.h - h).max(1)))
    }
}

/// The strip is worked out as if it ran to the right. These turn what is on the screen into that, and back.
impl Turn for Strip {
    fn area(self, r: Rect) -> Rect {
        if self.upright() { rect(r.loc.y, r.loc.x, r.size.h, r.size.w) } else { r }
    }

    fn back(self, r: Rect, area: Rect) -> Rect {
        let r = if matches!(self, Self::Left | Self::Up) {
            // Seen in a mirror.
            rect(2 * area.loc.x + area.size.w - r.loc.x - r.size.w, r.loc.y, r.size.w, r.size.h)
        } else {
            r
        };
        self.area(r)
    }

    fn dir(self, d: Dir) -> Dir {
        let d = match (self.upright(), d) {
            (false, d) => d,
            (true, Dir::Left) => Dir::Up,
            (true, Dir::Right) => Dir::Down,
            (true, Dir::Up) => Dir::Left,
            (true, Dir::Down) => Dir::Right,
        };
        match (self, d) {
            (Self::Left | Self::Up, Dir::Left) => Dir::Right,
            (Self::Left | Self::Up, Dir::Right) => Dir::Left,
            (_, d) => d,
        }
    }

    fn upright(self) -> bool {
        matches!(self, Self::Down | Self::Up)
    }
}

trait Turn {
    fn area(self, r: Rect) -> Rect;
    fn back(self, r: Rect, area: Rect) -> Rect;
    fn dir(self, d: Dir) -> Dir;
    fn upright(self) -> bool;
}

/// Splits a length into parts by weight. Leaves no pixel over.
fn parts(length: i32, weights: &[f64]) -> Vec<(i32, i32)> {
    let total: f64 = weights.iter().sum::<f64>().max(f64::EPSILON);
    let mut done = 0.0;
    weights
        .iter()
        .map(|w| {
            let start = (f64::from(length) * done / total).round() as i32;
            done += w;
            let end = (f64::from(length) * done / total).round() as i32;
            (start, (end - start).max(1))
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
struct Column {
    windows: Vec<Id>,
    /// Share of the screen.
    width: f64,
}

/// Settings of all layouts, as the user has them now.
#[derive(Clone, Debug, Default)]
pub struct Settings {
    pub gap_inner: i32,
    pub gap_outer: i32,
    pub smart_gaps: bool,
    pub single_aspect: f64,
    pub dwindle: Dwindle,
    pub master: Master,
    pub scrolling: Scrolling,
}

/// How the tiled windows of one desktop on one screen are arranged.
#[derive(Clone, Debug)]
pub struct Arrangement {
    pub kind: LayoutKind,
    /// Every tiled window. The order matters for master and single.
    order: Vec<Id>,
    tree: Option<Node>,
    /// Where the next window goes, if the user chose.
    next: Option<Dir>,
    main_size: Option<f64>,
    main_count: Option<u32>,
    /// Sizes of windows inside master's areas and in columns.
    weights: HashMap<Id, f64>,
    columns: Vec<Column>,
    /// How far the strip has moved, in pixels.
    scroll: i32,
}

impl Arrangement {
    pub fn new(kind: LayoutKind) -> Self {
        Self {
            kind,
            order: vec![],
            tree: None,
            next: None,
            main_size: None,
            main_count: None,
            weights: HashMap::new(),
            columns: vec![],
            scroll: 0,
        }
    }

    pub fn windows(&self) -> &[Id] {
        &self.order
    }

    pub fn contains(&self, id: Id) -> bool {
        self.order.contains(&id)
    }

    /// Adds a window next to the current one. `pointer_first` tells whether the
    /// pointer is in the left or upper half of the current window.
    pub fn add(&mut self, id: Id, current: Option<Id>, area: Rect, s: &Settings, pointer_first: bool) {
        if self.contains(id) {
            return;
        }
        let current = current.filter(|c| self.contains(*c));
        let here = current.and_then(|c| self.order.iter().position(|o| *o == c));
        let count = self.count(s) as usize;
        let at = match s.master.new_window {
            NewWindow::Main => 0,
            NewWindow::First => count.min(self.order.len()),
            NewWindow::Last => self.order.len(),
            NewWindow::AfterCurrent => here.map_or(self.order.len(), |i| i + 1),
        };
        // Other layouts always go after the current window.
        let at = if self.kind == LayoutKind::Master { at } else { here.map_or(self.order.len(), |i| i + 1) };

        self.add_to_tree(id, current, area, s, pointer_first);
        self.order.insert(at, id);
        let column = Column { windows: vec![id], width: s.scrolling.column_width };
        let c = current.and_then(|c| self.columns.iter().position(|col| col.windows.contains(&c)));
        self.columns.insert(c.map_or(self.columns.len(), |i| i + 1), column);
    }

    fn add_to_tree(&mut self, id: Id, current: Option<Id>, area: Rect, s: &Settings, pointer_first: bool) {
        let next = if s.dwindle.keep_next { self.next } else { self.next.take() };
        let Some(mut tree) = self.tree.take() else {
            self.tree = Some(Node::Leaf(id));
            return;
        };
        let target = current.or_else(|| {
            let mut leaves = vec![];
            tree.leaves(&mut leaves);
            leaves.last().copied()
        });
        let Some(target) = target else { return };
        let mut placed = vec![];
        tree.place(area, &s.dwindle, &mut placed);
        let space = placed.iter().find(|(i, _)| *i == target).map_or(area, |(_, r)| *r);
        let wide = f64::from(space.size.w) >= f64::from(space.size.h) * s.dwindle.width_factor;
        let (side_by_side, new_first) = match next {
            Some(Dir::Left) => (true, true),
            Some(Dir::Right) => (true, false),
            Some(Dir::Up) => (false, true),
            Some(Dir::Down) => (false, false),
            None => (
                wide,
                match s.dwindle.new_window {
                    SplitSide::First => true,
                    SplitSide::Second => false,
                    SplitSide::Pointer => pointer_first,
                },
            ),
        };
        let (a, b) = if new_first { (id, target) } else { (target, id) };
        let split = Node::Split {
            side_by_side,
            locked: next.is_some(),
            share: if s.dwindle.split_for == ShareOf::Current && new_first { 1.0 - s.dwindle.split } else { s.dwindle.split },
            first: Box::new(Node::Leaf(a)),
            second: Box::new(Node::Leaf(b)),
        };
        tree.replace(target, &mut Some(split));
        self.tree = Some(tree);
    }

    pub fn remove(&mut self, id: Id) {
        self.order.retain(|o| *o != id);
        self.weights.remove(&id);
        self.tree = self.tree.take().and_then(|t| t.remove(id));
        for c in &mut self.columns {
            c.windows.retain(|w| *w != id);
        }
        self.columns.retain(|c| !c.windows.is_empty());
    }

    /// Puts another window in the place of one, as when a window joins tabs.
    pub fn exchange(&mut self, old: Id, new: Id) {
        if self.contains(new) || !self.contains(old) {
            return;
        }
        let map = |i: Id| if i == old { new } else { i };
        self.rename(&map);
    }

    fn rename(&mut self, map: &dyn Fn(Id) -> Id) {
        self.order.iter_mut().for_each(|o| *o = map(*o));
        if let Some(t) = &mut self.tree {
            t.rename(map);
        }
        self.columns.iter_mut().flat_map(|c| &mut c.windows).for_each(|w| *w = map(*w));
        self.weights = self.weights.drain().map(|(k, v)| (map(k), v)).collect();
    }

    pub fn swap(&mut self, a: Id, b: Id) {
        if self.contains(a) && self.contains(b) {
            self.rename(&|i| {
                if i == a {
                    b
                } else if i == b {
                    a
                } else {
                    i
                }
            });
        }
    }

    fn count(&self, s: &Settings) -> u32 {
        self.main_count.unwrap_or(s.master.count)
    }

    fn main_share(&self, s: &Settings) -> f64 {
        self.main_size.unwrap_or(s.master.size)
    }

    /// Every window and its place. `current` decides what scrolling and single show.
    pub fn place(&mut self, area: Rect, current: Option<Id>, s: &Settings) -> Vec<(Id, Rect)> {
        if self.order.is_empty() {
            return vec![];
        }
        let alone = self.order.len() == 1;
        let plain = s.smart_gaps && (alone || self.kind == LayoutKind::Single);
        let (inner, outer) = if plain { (0, 0) } else { (s.gap_inner, s.gap_outer) };
        // Each window gives up half the inner gap on every side, so the outer edge needs that much less.
        let mut space = inset(area, outer - inner / 2);
        if alone && s.single_aspect > 0.0 {
            let w = (f64::from(space.size.h) * s.single_aspect) as i32;
            if w < space.size.w {
                space = rect(space.loc.x + (space.size.w - w) / 2, space.loc.y, w, space.size.h);
            }
        }
        let mut out = Vec::with_capacity(self.order.len());
        match self.kind {
            LayoutKind::Dwindle => {
                if let Some(t) = &mut self.tree {
                    t.place(space, &s.dwindle, &mut out);
                }
            }
            LayoutKind::Master => self.master(space, s, &mut out),
            LayoutKind::Scrolling => self.scrolling(space, current, s, &mut out),
            LayoutKind::Single | LayoutKind::Floating => out.extend(self.order.iter().map(|id| (*id, space))),
        }
        out.into_iter().map(|(id, r)| (id, inset(r, inner / 2))).collect()
    }

    fn stack(&self, ids: &[Id], area: Rect, upright: bool, out: &mut Vec<(Id, Rect)>) {
        let weights: Vec<f64> = ids.iter().map(|i| self.weights.get(i).copied().unwrap_or(1.0)).collect();
        let length = if upright { area.size.h } else { area.size.w };
        for (id, (start, size)) in ids.iter().zip(parts(length, &weights)) {
            let r = if upright {
                rect(area.loc.x, area.loc.y + start, area.size.w, size)
            } else {
                rect(area.loc.x + start, area.loc.y, size, area.size.h)
            };
            out.push((*id, r));
        }
    }

    fn master(&self, area: Rect, s: &Settings, out: &mut Vec<(Id, Rect)>) {
        let count = (self.count(s) as usize).min(self.order.len());
        let (main, rest) = self.order.split_at(count);
        let share = self.main_share(s);
        // In the middle there have to be enough others for both sides.
        let place = match s.master.main {
            MainPlace::Center if !rest.is_empty() && rest.len() < s.master.center_from as usize => match s.master.center_otherwise {
                MainSide::Left => MainPlace::Left,
                MainSide::Right => MainPlace::Right,
                MainSide::Top => MainPlace::Top,
                MainSide::Bottom => MainPlace::Bottom,
            },
            p => p,
        };
        let beside = s.master.main_beside;
        if rest.is_empty() {
            let centered = s.master.keep_when_alone && s.master.main == MainPlace::Center;
            let space = if centered {
                let w = (f64::from(area.size.w) * share) as i32;
                rect(area.loc.x + (area.size.w - w) / 2, area.loc.y, w, area.size.h)
            } else {
                area
            };
            self.stack(main, space, matches!(place, MainPlace::Top | MainPlace::Bottom) == beside, out);
            return;
        }
        match place {
            MainPlace::Left | MainPlace::Top => {
                let (a, b) = halves(area, place == MainPlace::Left, share);
                self.stack(main, a, (place == MainPlace::Left) != beside, out);
                self.stack(rest, b, place == MainPlace::Left, out);
            }
            MainPlace::Right | MainPlace::Bottom => {
                let (b, a) = halves(area, place == MainPlace::Right, 1.0 - share);
                self.stack(main, a, (place == MainPlace::Right) != beside, out);
                self.stack(rest, b, place == MainPlace::Right, out);
            }
            MainPlace::Center => {
                let side = (f64::from(area.size.w) * (1.0 - share) / 2.0).round() as i32;
                let middle = area.size.w - 2 * side;
                let (left, right): (Vec<_>, Vec<_>) = rest.iter().enumerate().partition(|(i, _)| i % 2 == 1);
                let ids = |v: Vec<(usize, &Id)>| v.into_iter().map(|(_, id)| *id).collect::<Vec<_>>();
                self.stack(&ids(left), rect(area.loc.x, area.loc.y, side, area.size.h), true, out);
                self.stack(main, rect(area.loc.x + side, area.loc.y, middle, area.size.h), !beside, out);
                self.stack(&ids(right), rect(area.loc.x + side + middle, area.loc.y, side, area.size.h), true, out);
            }
        }
    }

    fn scrolling(&mut self, area: Rect, current: Option<Id>, s: &Settings, out: &mut Vec<(Id, Rect)>) {
        let turn = s.scrolling.direction;
        let (area, before) = (turn.area(area), out.len());
        let fill = s.scrolling.fill_single && self.columns.len() == 1;
        // From edge to edge, so that two halves are exactly the whole, also of an odd number of points.
        let mut edge = 0.0;
        let widths: Vec<i32> = self
            .columns
            .iter()
            .map(|c| {
                let share = if fill { 1.0 } else { c.width };
                let from = (f64::from(area.size.w) * edge).round() as i32;
                edge += share;
                ((f64::from(area.size.w) * edge).round() as i32 - from).max(1)
            })
            .collect();
        let total: i32 = widths.iter().sum();
        let here = current.and_then(|id| self.columns.iter().position(|c| c.windows.contains(&id))).unwrap_or(0);
        let start: i32 = widths[..here].iter().sum();
        let width = widths[here];
        self.scroll = match s.scrolling.follow {
            Follow::Center => start + width / 2 - area.size.w / 2,
            Follow::Fit => {
                let seen = (start + width).min(self.scroll + area.size.w) - start.max(self.scroll);
                if f64::from(seen) >= f64::from(width) * s.scrolling.min_visible - 0.5 {
                    self.scroll
                } else {
                    self.scroll.min(start).max(start + width - area.size.w)
                }
            }
        };
        if s.scrolling.follow == Follow::Fit || total <= area.size.w {
            self.scroll = self.scroll.clamp(0, (total - area.size.w).max(0));
        }
        let mut x = area.loc.x - self.scroll;
        for (c, w) in self.columns.iter().zip(widths) {
            self.stack(&c.windows, rect(x, area.loc.y, w, area.size.h), true, out);
            x += w;
        }
        for (_, r) in &mut out[before..] {
            *r = turn.back(*r, area);
        }
    }

    /// The window in the first column when one goes on from the last, and the other way round.
    pub fn around(&self, id: Id, dir: Dir, s: &Settings) -> Option<Id> {
        if self.kind != LayoutKind::Scrolling || !s.scrolling.wrap_focus || self.columns.len() < 2 {
            return None;
        }
        let c = self.columns.iter().position(|c| c.windows.contains(&id))?;
        let to = match s.scrolling.direction.dir(dir) {
            Dir::Right if c + 1 == self.columns.len() => self.columns.first(),
            Dir::Left if c == 0 => self.columns.last(),
            _ => None,
        };
        to.and_then(|c| c.windows.first()).copied()
    }

    /// The window beside another one, as it is arranged now.
    pub fn beside(&mut self, id: Id, dir: Dir, area: Rect, s: &Settings) -> Option<Id> {
        let placed = self.place(area, Some(id), s);
        let from = placed.iter().find(|(i, _)| *i == id)?.1;
        let others: Vec<_> = placed.iter().filter(|(i, _)| *i != id).collect();
        let rects: Vec<Rect> = others.iter().map(|(_, r)| *r).collect();
        nearest(from, dir, &rects).map(|i| others[i].0)
    }

    /// Moves a window in a direction. False when it is already at the edge.
    pub fn shift(&mut self, id: Id, dir: Dir, area: Rect, s: &Settings) -> bool {
        if self.kind == LayoutKind::Scrolling {
            let Some(c) = self.columns.iter().position(|c| c.windows.contains(&id)) else { return false };
            let w = self.columns[c].windows.iter().position(|w| *w == id).expect("found above");
            return match s.scrolling.direction.dir(dir) {
                Dir::Left | Dir::Right if self.columns[c].windows.len() > 1 => {
                    // Out of a stack into a column of its own.
                    self.columns[c].windows.remove(w);
                    let width = self.columns[c].width;
                    let before = s.scrolling.direction.dir(dir) == Dir::Left;
                    self.columns.insert(if before { c } else { c + 1 }, Column { windows: vec![id], width });
                    true
                }
                Dir::Left | Dir::Right
                    if s.scrolling.wrap_columns
                        && self.columns.len() > 1
                        && c == if s.scrolling.direction.dir(dir) == Dir::Left { 0 } else { self.columns.len() - 1 } =>
                {
                    let column = self.columns.remove(c);
                    self.columns.insert(if c == 0 { self.columns.len() } else { 0 }, column);
                    true
                }
                Dir::Left if c > 0 => {
                    self.columns.swap(c, c - 1);
                    true
                }
                Dir::Right if c + 1 < self.columns.len() => {
                    self.columns.swap(c, c + 1);
                    true
                }
                Dir::Up if w > 0 => {
                    self.columns[c].windows.swap(w, w - 1);
                    true
                }
                Dir::Down if w + 1 < self.columns[c].windows.len() => {
                    self.columns[c].windows.swap(w, w + 1);
                    true
                }
                // Alone in a column: join the one on the left.
                Dir::Down if self.columns[c].windows.len() == 1 && c > 0 => {
                    self.columns.remove(c);
                    self.columns[c - 1].windows.push(id);
                    true
                }
                _ => false,
            };
        }
        match self.beside(id, dir, area, s) {
            Some(other) => {
                self.swap(id, other);
                true
            }
            None => false,
        }
    }

    /// Moves the edge of a window. `dir` is the side that moves, `by` how far outwards.
    pub fn resize(&mut self, id: Id, dir: Dir, by: i32, area: Rect, s: &Settings) {
        let across = matches!(dir, Dir::Left | Dir::Right);
        let length = f64::from(if across { area.size.w } else { area.size.h }.max(1));
        let change = f64::from(by) / length;
        match self.kind {
            LayoutKind::Dwindle => {
                let mut placed = vec![];
                let Some(tree) = &mut self.tree else { return };
                tree.place(area, &s.dwindle, &mut placed);
                if let Some((_, _, share, in_first)) = tree.split_of(id, Some(across)) {
                    // A window can only move the edge it shares. The other key makes it smaller.
                    let grow = if matches!(dir, Dir::Right | Dir::Down) { change } else { -change };
                    let _ = in_first;
                    *share = (*share + grow * 1.0).clamp(0.05, 0.95);
                }
            }
            LayoutKind::Master => {
                let upright = !matches!(s.master.main, MainPlace::Top | MainPlace::Bottom);
                let is_main = self.order.iter().take(self.count(s) as usize).any(|o| *o == id);
                if across == upright {
                    let sign = if is_main { 1.0 } else { -1.0 };
                    self.main_size = Some((self.main_share(s) + sign * change).clamp(0.05, 0.95));
                } else {
                    let w = self.weights.entry(id).or_insert(1.0);
                    *w = (*w * (1.0 + 2.0 * change)).clamp(0.1, 10.0);
                }
            }
            LayoutKind::Scrolling => {
                if across != s.scrolling.direction.upright() {
                    self.column_width(id, change);
                } else {
                    let w = self.weights.entry(id).or_insert(1.0);
                    *w = (*w * (1.0 + 2.0 * change)).clamp(0.1, 10.0);
                }
            }
            LayoutKind::Single | LayoutKind::Floating => {}
        }
    }

    pub fn column_width(&mut self, id: Id, by: f64) {
        if let Some(c) = self.columns.iter_mut().find(|c| c.windows.contains(&id)) {
            c.width = (c.width + by).clamp(0.1, 1.0);
        }
    }

    /// The next width of the list, or the one before. From the last it goes on with the first.
    pub fn next_width(&mut self, id: Id, back: bool, s: &Settings) {
        let mut all: Vec<f64> =
            s.scrolling.widths.split([' ', ',']).filter_map(|w| w.trim().parse().ok()).filter(|w| (0.1..=1.0).contains(w)).collect();
        all.sort_by(f64::total_cmp);
        let Some(c) = self.columns.iter_mut().find(|c| c.windows.contains(&id)) else { return };
        let (first, last) = (all.first().copied(), all.last().copied());
        let to = if back {
            all.iter().rev().find(|w| **w < c.width - 0.005).copied().or(last)
        } else {
            all.iter().find(|w| **w > c.width + 0.005).copied().or(first)
        };
        c.width = to.unwrap_or(c.width);
    }

    /// The main window, if this layout has one.
    pub fn main_window(&self) -> Option<Id> {
        (self.kind == LayoutKind::Master).then(|| self.order.first().copied()).flatten()
    }

    pub fn change_main_size(&mut self, by: f64, s: &Settings) {
        self.main_size = Some((self.main_share(s) + by).clamp(0.05, 0.95));
    }

    pub fn change_main_count(&mut self, by: i32, s: &Settings) {
        self.main_count = Some((self.count(s) as i32 + by).clamp(1, self.order.len().max(1) as i32) as u32);
    }

    pub fn make_main(&mut self, id: Id) {
        if let Some(first) = self.order.first().copied()
            && self.contains(id)
        {
            if first == id {
                // Already the main window: swap with the next, so the key goes back and forth.
                if let Some(second) = self.order.get(1).copied() {
                    self.swap(first, second);
                }
            } else {
                self.swap(first, id);
            }
        }
    }

    pub fn toggle_split(&mut self, id: Id) {
        if let Some((side_by_side, locked, ..)) = self.tree.as_mut().and_then(|t| t.split_of(id, None)) {
            *side_by_side = !*side_by_side;
            *locked = true;
        }
    }

    pub fn split_next(&mut self, dir: Dir) {
        self.next = Some(dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        rect(10, 40, 1911, 1037)
    }

    fn settings() -> Settings {
        Settings { gap_inner: 0, gap_outer: 0, ..Default::default() }
    }

    fn with(kind: LayoutKind, n: u64, s: &Settings) -> Arrangement {
        let mut a = Arrangement::new(kind);
        for id in 1..=n {
            a.add(id, (id > 1).then(|| id - 1), area(), s, false);
        }
        a
    }

    /// Tiles must fill the area exactly: no gap, no overlap, nothing outside.
    fn check_exact(placed: &[(Id, Rect)], what: &str) {
        let covered: i64 = placed.iter().map(|(_, r)| i64::from(r.size.w) * i64::from(r.size.h)).sum();
        assert_eq!(covered, i64::from(area().size.w) * i64::from(area().size.h), "{what}: {placed:?}");
        for (i, (_, a)) in placed.iter().enumerate() {
            assert!(area().contains_rect(*a), "{what}: {a:?} is outside");
            for (_, b) in &placed[i + 1..] {
                assert!(a.intersection(*b).is_none_or(|x| x.size.w == 0 || x.size.h == 0), "{what}: {a:?} and {b:?} overlap");
            }
        }
    }

    #[test]
    fn tiles_fill_the_screen_exactly() {
        for kind in [LayoutKind::Dwindle, LayoutKind::Master] {
            for main in [MainPlace::Left, MainPlace::Right, MainPlace::Top, MainPlace::Bottom, MainPlace::Center] {
                for n in 1..=9 {
                    for count in 1..=3 {
                        let mut s = settings();
                        s.master.main = main;
                        s.master.count = count;
                        let placed = with(kind, n, &s).place(area(), None, &s);
                        assert_eq!(placed.len(), n as usize);
                        check_exact(&placed, &format!("{kind:?} {main:?} {n} {count}"));
                    }
                }
            }
        }
    }

    #[test]
    fn gaps_are_even() {
        let mut s = settings();
        (s.gap_inner, s.gap_outer) = (10, 20);
        let placed = with(LayoutKind::Dwindle, 2, &s).place(area(), None, &s);
        let (a, b) = (placed[0].1, placed[1].1);
        assert_eq!(a.loc.x - area().loc.x, 20);
        assert_eq!(b.loc.x - (a.loc.x + a.size.w), 10);
        assert_eq!(area().loc.x + area().size.w - (b.loc.x + b.size.w), 20);
        s.smart_gaps = true;
        assert_eq!(with(LayoutKind::Dwindle, 1, &s).place(area(), None, &s)[0].1, area());
    }

    #[test]
    fn dwindle_splits_the_longer_side() {
        let s = settings();
        let p = with(LayoutKind::Dwindle, 3, &s).place(area(), None, &s);
        let at = |id| p.iter().find(|(i, _)| *i == id).unwrap().1;
        assert!(at(1).size.h == area().size.h, "the first is the left half");
        assert!(at(2).loc.y < at(3).loc.y && at(2).loc.x == at(3).loc.x, "the right half is split again");
    }

    #[test]
    fn random_use_keeps_every_layout_whole() {
        let mut seed = 77u64;
        let mut random = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        let s = settings();
        for kind in [LayoutKind::Dwindle, LayoutKind::Master, LayoutKind::Scrolling, LayoutKind::Single] {
            let mut a = Arrangement::new(kind);
            let mut next = 1;
            let mut known: Vec<Id> = vec![];
            for step in 0..3000 {
                let some = (!known.is_empty()).then(|| known[random(known.len() as u64) as usize]);
                let dir = [Dir::Left, Dir::Right, Dir::Up, Dir::Down][random(4) as usize];
                match (random(12), some) {
                    (0..=2, _) if known.len() < 12 => {
                        a.add(next, some, area(), &s, random(2) == 0);
                        known.push(next);
                        next += 1;
                    }
                    (3..=4, Some(id)) => {
                        a.remove(id);
                        known.retain(|k| *k != id);
                    }
                    (5, Some(id)) => {
                        a.shift(id, dir, area(), &s);
                    }
                    (6, Some(id)) => a.resize(id, dir, random(400) as i32 - 200, area(), &s),
                    (7, Some(id)) => a.toggle_split(id),
                    (8, _) => a.split_next(dir),
                    (9, Some(id)) => a.make_main(id),
                    (10, _) => a.change_main_count(random(3) as i32 - 1, &s),
                    (11, Some(id)) => {
                        a.exchange(id, next);
                        known.iter_mut().filter(|k| **k == id).for_each(|k| *k = next);
                        next += 1;
                    }
                    _ => {}
                }
                let placed = a.place(area(), known.first().copied(), &s);
                let mut ids: Vec<_> = placed.iter().map(|(i, _)| *i).collect();
                ids.sort_unstable();
                let mut want = known.clone();
                want.sort_unstable();
                assert_eq!(ids, want, "{kind:?} step {step}: every window is placed once");
                assert!(placed.iter().all(|(_, r)| r.size.w >= 1 && r.size.h >= 1), "{kind:?} step {step}");
                if matches!(kind, LayoutKind::Dwindle | LayoutKind::Master) && !placed.is_empty() {
                    check_exact(&placed, &format!("{kind:?} step {step}"));
                }
            }
        }
    }

    #[test]
    fn scrolling_shows_the_current_column() {
        let s = settings();
        let mut a = with(LayoutKind::Scrolling, 5, &s);
        for current in [5, 1, 3, 2, 4] {
            let placed = a.place(area(), Some(current), &s);
            let r = placed.iter().find(|(i, _)| *i == current).unwrap().1;
            assert!(area().contains_rect(r), "{current}: {r:?}");
        }
    }

    fn at(p: &[(Id, Rect)], id: Id) -> Rect {
        p.iter().find(|(i, _)| *i == id).unwrap().1
    }

    #[test]
    fn who_makes_room_and_who_gets_the_share() {
        let mut s = settings();
        (s.dwindle.split, s.dwindle.new_window) = (0.7, SplitSide::First);
        let width = |s: &Settings, id| at(&with(LayoutKind::Dwindle, 2, s).place(area(), None, s), id).size.w;
        let most = (f64::from(area().size.w) * 0.7).round() as i32;
        assert_eq!(width(&s, 2), most, "the one on the left");
        s.dwindle.split_for = ShareOf::Current;
        assert!((width(&s, 1) - most).abs() <= 1, "the one that was there, also on the right");
        // A direction for one window, or from now on.
        for keep in [false, true] {
            let mut s = settings();
            s.dwindle.keep_next = keep;
            let mut a = with(LayoutKind::Dwindle, 1, &s);
            a.split_next(Dir::Down);
            a.add(2, Some(1), area(), &s, false);
            a.add(3, Some(2), area(), &s, false);
            let p = a.place(area(), None, &s);
            let want = if keep { area().size.w } else { at(&p, 3).size.w };
            assert!((at(&p, 2).size.w - want).abs() <= 1, "{p:?}");
            assert_eq!(at(&p, 3).loc.x == area().loc.x, keep, "the third goes below too, or beside");
        }
    }

    #[test]
    fn a_main_window_in_the_middle_waits_for_others() {
        let mut s = settings();
        s.master.main = MainPlace::Center;
        let main = |s: &Settings, n| at(&with(LayoutKind::Master, n, s).place(area(), None, s), if n == 1 { 1 } else { main_of(n, s) });
        fn main_of(n: u64, s: &Settings) -> Id {
            with(LayoutKind::Master, n, s).main_window().unwrap()
        }
        assert_eq!(main(&s, 2).loc.x, area().loc.x);
        assert!(main(&s, 3).loc.x > area().loc.x);
        (s.master.center_from, s.master.center_otherwise) = (4, MainSide::Bottom);
        assert_eq!(main(&s, 3).size.w, area().size.w);
        assert!(main(&s, 3).loc.y > area().loc.y && main(&s, 5).size.h == area().size.h);
        s.master.center_from = 1;
        assert!(main(&s, 2).loc.x > area().loc.x, "in the middle with one beside it");
        // Two main windows beside each other.
        let mut s = settings();
        (s.master.count, s.master.main_beside) = (2, true);
        let p = with(LayoutKind::Master, 4, &s).place(area(), None, &s);
        check_exact(&p, "beside");
        assert_eq!((at(&p, 1).size.h, at(&p, 2).size.h), (area().size.h, area().size.h));
    }

    #[test]
    fn a_strip_runs_in_every_direction() {
        let of = |d: Strip| {
            let mut s = settings();
            (s.scrolling.direction, s.scrolling.column_width) = (d, 0.5);
            s
        };
        for d in [Strip::Right, Strip::Left, Strip::Down, Strip::Up] {
            let s = of(d);
            let mut a = with(LayoutKind::Scrolling, 2, &s);
            let p = a.place(area(), Some(1), &s);
            check_exact(&p, &format!("{d:?}"));
            let (one, two) = (at(&p, 1).loc, at(&p, 2).loc);
            let want = match d {
                Strip::Right => two.x > one.x && two.y == one.y,
                Strip::Left => two.x < one.x && two.y == one.y,
                Strip::Down => two.y > one.y && two.x == one.x,
                Strip::Up => two.y < one.y && two.x == one.x,
            };
            assert!(want, "{d:?}: {p:?}");
            // Keys mean what one sees, whichever way the strip runs.
            let towards = [Strip::Right, Strip::Left, Strip::Down, Strip::Up].iter().position(|x| *x == d).unwrap();
            let dir = [Dir::Right, Dir::Left, Dir::Down, Dir::Up][towards];
            assert_eq!(a.beside(1, dir, area(), &s), Some(2), "{d:?}");
            assert!(a.shift(1, dir, area(), &s));
            let p = a.place(area(), Some(1), &s);
            assert_eq!((at(&p, 1).loc, at(&p, 2).loc), (two, one), "{d:?}: they changed places");
            let mut a = with(LayoutKind::Scrolling, 5, &s);
            for current in [5, 1, 3] {
                assert!(area().contains_rect(at(&a.place(area(), Some(current), &s), current)), "{d:?} {current}");
            }
        }
    }

    #[test]
    fn a_strip_can_be_a_ring_and_has_widths() {
        let mut s = settings();
        let mut a = with(LayoutKind::Scrolling, 4, &s);
        assert_eq!((a.around(4, Dir::Right, &s), a.shift(4, Dir::Right, area(), &s)), (None, false));
        (s.scrolling.wrap_focus, s.scrolling.wrap_columns) = (true, true);
        assert_eq!((a.around(4, Dir::Right, &s), a.around(1, Dir::Left, &s), a.around(2, Dir::Right, &s)), (Some(1), Some(4), None));
        assert!(a.shift(4, Dir::Right, area(), &s));
        assert_eq!(a.columns.iter().map(|c| c.windows[0]).collect::<Vec<_>>(), [4, 1, 2, 3]);
        assert!(a.shift(4, Dir::Left, area(), &s));
        assert_eq!(a.columns.iter().map(|c| c.windows[0]).collect::<Vec<_>>(), [1, 2, 3, 4]);

        let mut all = vec![];
        for _ in 0..5 {
            a.next_width(1, false, &s);
            all.push(a.columns[0].width);
        }
        assert_eq!(all, [0.667, 1.0, 0.333, 0.5, 0.667]);
        a.next_width(1, true, &s);
        assert_eq!(a.columns[0].width, 0.5);
        s.scrolling.widths = "nonsense, 7".into();
        a.next_width(1, false, &s);
        assert_eq!(a.columns[0].width, 0.5, "a list without any width changes nothing");

        // Half of the third column is enough to be seen.
        let mut s = settings();
        s.scrolling.column_width = 0.4;
        let mut a = with(LayoutKind::Scrolling, 4, &s);
        a.place(area(), Some(1), &s);
        s.scrolling.min_visible = 0.5;
        a.place(area(), Some(3), &s);
        assert_eq!(a.scroll, 0);
        s.scrolling.min_visible = 1.0;
        a.place(area(), Some(3), &s);
        assert!(a.scroll > 0);
    }

    #[test]
    fn moving_and_resizing() {
        let s = settings();
        for kind in [LayoutKind::Dwindle, LayoutKind::Master] {
            let mut a = with(kind, 2, &s);
            let width = |a: &mut Arrangement, id| a.place(area(), None, &s).into_iter().find(|(i, _)| *i == id).unwrap().1.size.w;
            let before = width(&mut a, 1);
            a.resize(1, Dir::Right, 100, area(), &s);
            assert!((width(&mut a, 1) - before - 100).abs() <= 1, "{kind:?}");
            assert_eq!(a.beside(1, Dir::Right, area(), &s), Some(2));
            assert!(a.shift(1, Dir::Right, area(), &s));
            assert_eq!(a.beside(1, Dir::Left, area(), &s), Some(2), "{kind:?}: they changed places");
            assert!(!a.shift(1, Dir::Right, area(), &s), "already at the edge");
        }
    }
}
