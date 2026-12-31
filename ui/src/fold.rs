// SPDX-License-Identifier: GPL-3.0-or-later
//! Layouts that follow the width of the window, so everything still works at 380 × 260
//! (SPEC section 4: "Text always fits").

use std::cell::{Cell, RefCell};

use gtk::subclass::prelude::*;
use gtk::{gdk, glib, prelude::*};

/// How much room a window has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Room {
    /// Below 480: only what is needed to use it.
    Little,
    /// Below 700: the bar at the side shows only pictures.
    Some,
    Plenty,
}

impl Room {
    fn of(width: i32) -> Self {
        match width {
            ..480 => Self::Little,
            480..700 => Self::Some,
            _ => Self::Plenty,
        }
    }
}

type Tell = Box<dyn Fn(Room)>;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Fold {
        pub child: RefCell<Option<gtk::Widget>>,
        pub tell: RefCell<Option<Tell>>,
        pub now: Cell<Option<Room>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Fold {
        const NAME: &'static str = "IterumFold";
        type Type = super::Fold;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_css_name("fold");
        }
    }

    impl ObjectImpl for Fold {
        fn dispose(&self) {
            if let Some(c) = self.child.take() {
                c.unparent();
            }
        }
    }

    impl WidgetImpl for Fold {
        fn measure(&self, way: gtk::Orientation, size: i32) -> (i32, i32, i32, i32) {
            let Some(c) = &*self.child.borrow() else { return (0, 0, -1, -1) };
            let (_, natural, ..) = c.measure(way, if size < 0 { size } else { size.max(c.measure(opposite(way), -1).0) });
            // Smaller than the child says it needs: it gets another layout before it is shown that small.
            let least = if way == gtk::Orientation::Horizontal { 340 } else { 200 };
            (least, natural.max(least), -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            let room = Room::of(width);
            if self.now.replace(Some(room)) != Some(room) {
                let me = self.obj().downgrade();
                // Not now, in the middle of giving out the space.
                glib::idle_add_local_once(move || {
                    if let Some(m) = me.upgrade() {
                        m.apply();
                    }
                });
            }
            if let Some(c) = &*self.child.borrow() {
                let w = width.max(c.measure(gtk::Orientation::Horizontal, -1).0);
                let h = height.max(c.measure(gtk::Orientation::Vertical, w).0);
                c.allocate(w, h, baseline, None);
            }
        }
    }

    fn opposite(way: gtk::Orientation) -> gtk::Orientation {
        if way == gtk::Orientation::Horizontal { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal }
    }

    /// Two things side by side, or the second below the first when there isn't room for both.
    #[derive(Default)]
    pub struct Beside {
        pub gap: Cell<i32>,
        /// The least the first one gets before the second goes below.
        pub least: Cell<i32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Beside {
        const NAME: &'static str = "IterumBeside";
        type Type = super::Beside;
        type ParentType = gtk::LayoutManager;
    }

    impl ObjectImpl for Beside {}

    fn two(w: &gtk::Widget) -> (Option<gtk::Widget>, Option<gtk::Widget>) {
        let shown = |c: Option<gtk::Widget>| c.filter(gtk::Widget::should_layout);
        let first = w.first_child();
        let second = first.as_ref().and_then(gtk::Widget::next_sibling);
        (shown(first), shown(second))
    }

    impl Beside {
        fn below(&self, b: &gtk::Widget, width: i32) -> bool {
            self.least.get() + self.gap.get() + b.measure(gtk::Orientation::Horizontal, -1).1 > width
        }
    }

    impl LayoutManagerImpl for Beside {
        fn request_mode(&self, _: &gtk::Widget) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }

        fn measure(&self, w: &gtk::Widget, way: gtk::Orientation, size: i32) -> (i32, i32, i32, i32) {
            let (a, b) = two(w);
            let of = |c: &Option<gtk::Widget>, size: i32| {
                c.as_ref().map_or((0, 0), |c| {
                    let m = c.measure(way, size);
                    (m.0, m.1)
                })
            };
            if way == gtk::Orientation::Horizontal {
                let (a, b) = (of(&a, -1), of(&b, -1));
                return (a.0.max(b.0), a.1 + self.gap.get() + b.1, -1, -1);
            }
            let (Some(first), Some(second)) = (&a, &b) else {
                let h = of(&a, size).0.max(of(&b, size).0);
                return (h, h, -1, -1);
            };
            let width = if size < 0 { i32::MAX / 4 } else { size };
            let h = if self.below(second, width) {
                first.measure(way, size).1 + self.gap.get() / 2 + second.measure(way, size).1
            } else {
                let wide = second.measure(gtk::Orientation::Horizontal, -1).1;
                let rest = if size < 0 { -1 } else { (size - wide - self.gap.get()).max(1) };
                first.measure(way, rest).1.max(second.measure(way, wide).1)
            };
            (h, h, -1, -1)
        }

        fn allocate(&self, w: &gtk::Widget, width: i32, height: i32, _: i32) {
            let (a, b) = two(w);
            let (Some(first), Some(second)) = (&a, &b) else {
                for c in [a, b].into_iter().flatten() {
                    c.size_allocate(&gdk::Rectangle::new(0, 0, width, height), -1);
                }
                return;
            };
            let gap = self.gap.get();
            if self.below(second, width) {
                let h = first.measure(gtk::Orientation::Vertical, width).1.min(height);
                first.size_allocate(&gdk::Rectangle::new(0, 0, width, h), -1);
                let at = h + gap / 2;
                let wide = second.measure(gtk::Orientation::Horizontal, -1);
                let wide = if second.hexpands() { width } else { wide.1.clamp(wide.0, width.max(wide.0)) };
                second.size_allocate(&gdk::Rectangle::new(0, at, wide, (height - at).max(1)), -1);
            } else {
                let wide = second.measure(gtk::Orientation::Horizontal, -1).1;
                let rest = width - wide - gap;
                let place = |c: &gtk::Widget, x: i32, w: i32| {
                    let h = c.measure(gtk::Orientation::Vertical, w).1.min(height);
                    c.size_allocate(&gdk::Rectangle::new(x, (height - h) / 2, w, h), -1);
                };
                place(first, 0, rest);
                place(second, rest + gap, wide);
            }
        }
    }
}

glib::wrapper! {
    /// Holds what is in a window and tells when it should be laid out differently.
    pub struct Fold(ObjectSubclass<imp::Fold>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

glib::wrapper! {
    pub struct Beside(ObjectSubclass<imp::Beside>) @extends gtk::LayoutManager;
}

impl Fold {
    /// `tell` hears how much room there is, first when the window opens.
    pub fn new(child: &impl IsA<gtk::Widget>, tell: impl Fn(Room) + 'static) -> Self {
        let me: Self = glib::Object::new();
        me.set_overflow(gtk::Overflow::Hidden);
        me.set_hexpand(true);
        me.set_vexpand(true);
        child.set_parent(&me);
        me.imp().child.replace(Some(child.clone().upcast()));
        me.imp().tell.replace(Some(Box::new(tell)));
        me
    }

    fn apply(&self) {
        let Some(room) = self.imp().now.get() else { return };
        for (class, on) in [("narrow", room < Room::Plenty), ("tiny", room == Room::Little)] {
            if on { self.add_css_class(class) } else { self.remove_css_class(class) }
        }
        if let Some(t) = &*self.imp().tell.borrow() {
            t(room);
        }
    }
}

/// Leaves only the pictures of a list at the side. Its rows are boxes with a picture and a name, and
/// keep the name for screen readers and as a tip.
pub fn only_signs(list: &gtk::ListBox, on: bool) {
    let mut i = 0;
    while let Some(row) = list.row_at_index(i) {
        i += 1;
        let Some(line) = row.child() else { continue };
        let mut child = line.first_child();
        let mut name = None;
        while let Some(c) = child {
            child = c.next_sibling();
            if let Some(l) = c.downcast_ref::<gtk::Label>() {
                name = Some(l.text());
            }
            if !c.is::<gtk::Image>() {
                c.set_visible(!on);
            }
        }
        row.set_tooltip_text(name.as_deref().filter(|_| on));
        line.set_halign(if on { gtk::Align::Center } else { gtk::Align::Fill });
    }
}

/// A row with something flexible and something beside it, which goes below when it is tight.
pub fn beside(first: &impl IsA<gtk::Widget>, second: &impl IsA<gtk::Widget>, gap: i32, least: i32) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    b.append(first);
    b.append(second);
    let l: Beside = glib::Object::new();
    l.imp().gap.set(gap);
    l.imp().least.set(least);
    b.set_layout_manager(Some(l));
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rooms() {
        assert_eq!(
            [340, 479, 480, 699, 700, 3000].map(Room::of),
            [Room::Little, Room::Little, Room::Some, Room::Some, Room::Plenty, Room::Plenty]
        );
        assert!(Room::Little < Room::Some && Room::Some < Room::Plenty);
    }
}
