// SPDX-License-Identifier: GPL-3.0-or-later
//! Small icons of programs that run in the background (`StatusNotifierItem`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gdk, gio, glib, prelude::*};
use iterum_ui::tr;

use crate::bar::{Choices, popup};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_XML: &str = r#"<node><interface name="org.kde.StatusNotifierWatcher">
<method name="RegisterStatusNotifierItem"><arg type="s" direction="in"/></method>
<method name="RegisterStatusNotifierHost"><arg type="s" direction="in"/></method>
<property name="RegisteredStatusNotifierItems" type="as" access="read"/>
<property name="IsStatusNotifierHostRegistered" type="b" access="read"/>
<property name="ProtocolVersion" type="i" access="read"/>
<signal name="StatusNotifierItemRegistered"><arg type="s"/></signal>
<signal name="StatusNotifierItemUnregistered"><arg type="s"/></signal>
<signal name="StatusNotifierHostRegistered"/>
</interface></node>"#;
const ITEM: &str = "org.kde.StatusNotifierItem";

#[derive(Clone)]
struct Item {
    /// Bus name and object path.
    name: String,
    path: String,
    proxy: gio::DBusProxy,
}

impl Item {
    fn text(&self, k: &str) -> String {
        self.proxy.cached_property(k).and_then(|v| v.get()).unwrap_or_default()
    }
    fn key(&self) -> String {
        format!("{}{}", self.name, self.path)
    }
}

#[derive(Default)]
pub struct Tray {
    items: RefCell<Vec<Item>>,
    widgets: RefCell<Vec<(glib::WeakRef<gtk::Box>, i32)>>,
    owners: RefCell<HashMap<String, gio::WatcherId>>,
    bus: RefCell<Option<gio::DBusConnection>>,
    owner: RefCell<Option<gio::OwnerId>>,
}

/// The largest picture a program sent, as something GTK can draw.
fn pixmap(v: &glib::Variant) -> Option<gdk::Texture> {
    let all: Vec<(i32, i32, Vec<u8>)> = v.get()?;
    let (w, h, data) = all
        .into_iter()
        .filter(|(w, h, d)| *w > 0 && *h > 0 && *w <= 1024 && *h <= 1024 && d.len() as i64 >= i64::from(*w) * i64::from(*h) * 4)
        .max_by_key(|(w, ..)| *w)?;
    Some(gdk::MemoryTexture::new(w, h, gdk::MemoryFormat::A8r8g8b8, &glib::Bytes::from_owned(data), w as usize * 4).upcast())
}

impl Tray {
    pub fn new() -> Rc<Self> {
        Rc::new(Self::default())
    }

    pub fn start(self: &Rc<Self>) {
        let node = gio::DBusNodeInfo::for_xml(WATCHER_XML).expect("our own text is right");
        let me = self.clone();
        let owner = gio::bus_own_name(
            gio::BusType::Session,
            WATCHER,
            gio::BusNameOwnerFlags::NONE,
            move |bus, _| {
                *me.bus.borrow_mut() = Some(bus.clone());
                let info = node.lookup_interface(WATCHER).expect("it is in there");
                let (m, p) = (me.clone(), me.clone());
                let r = bus
                    .register_object("/StatusNotifierWatcher", &info)
                    .method_call(move |_, sender, _, _, method, args, call| {
                        if method == "RegisterStatusNotifierItem" {
                            let what: String = args.child_value(0).get().unwrap_or_default();
                            let sender = sender.unwrap_or_default().to_string();
                            // Some send a path, some a bus name, some both.
                            let (name, path) =
                                if what.starts_with('/') { (sender, what) } else { (what, "/StatusNotifierItem".to_string()) };
                            m.add(name, path);
                        }
                        call.return_value(None);
                    })
                    .property(move |_, _, _, _, key| match key {
                        "RegisteredStatusNotifierItems" => p.items.borrow().iter().map(Item::key).collect::<Vec<_>>().to_variant(),
                        "IsStatusNotifierHostRegistered" => true.to_variant(),
                        _ => 0i32.to_variant(),
                    })
                    .build();
                if let Err(e) = r {
                    eprintln!("Tray icons don't work: {e}");
                }
            },
            |bus, _| {
                let _ = bus.emit_signal(None, "/StatusNotifierWatcher", WATCHER, "StatusNotifierHostRegistered", None);
            },
            |_, _| {},
        );
        *self.owner.borrow_mut() = Some(owner);
    }

    fn add(self: &Rc<Self>, name: String, path: String) {
        if self.items.borrow().iter().any(|i| i.name == name && i.path == path) || self.items.borrow().len() > 60 {
            return;
        }
        let me = self.clone();
        glib::spawn_future_local(async move {
            let made = gio::DBusProxy::for_bus_future(gio::BusType::Session, gio::DBusProxyFlags::NONE, None, &name, &path, ITEM).await;
            let Ok(proxy) = made else { return };
            let item = Item { name: name.clone(), path, proxy };
            // Changes come as signals of their own, without the new value.
            let (m, i) = (Rc::downgrade(&me), item.clone());
            item.proxy.connect_local("g-signal", false, move |_| {
                if let Some(m) = m.upgrade() {
                    m.reread(i.clone());
                }
                None
            });
            me.items.borrow_mut().push(item);
            let m = Rc::downgrade(&me);
            let watched = name.clone();
            let id = gio::bus_watch_name(
                gio::BusType::Session,
                &name,
                gio::BusNameWatcherFlags::NONE,
                |_, _, _| {},
                move |_, _| {
                    if let Some(m) = m.upgrade() {
                        m.items.borrow_mut().retain(|i| i.name != watched);
                        m.fill();
                    }
                },
            );
            me.owners.borrow_mut().insert(name, id);
            me.fill();
        });
    }

    fn reread(self: &Rc<Self>, item: Item) {
        let me = self.clone();
        glib::spawn_future_local(async move {
            let args = (ITEM,).to_variant();
            let r = item
                .proxy
                .connection()
                .call_future(
                    Some(&item.name),
                    &item.path,
                    "org.freedesktop.DBus.Properties",
                    "GetAll",
                    Some(&args),
                    None,
                    gio::DBusCallFlags::NONE,
                    2000,
                )
                .await;
            if let Ok(v) = r {
                let all = glib::VariantDict::new(Some(&v.child_value(0)));
                for k in ["Status", "IconName", "IconPixmap", "AttentionIconName", "Title", "ToolTip", "Menu"] {
                    if let Some(x) = all.lookup_value(k, None) {
                        item.proxy.set_cached_property(k, Some(&x));
                    }
                }
                me.fill();
            }
        });
    }

    pub fn widget(self: &Rc<Self>, size: i32, upright: bool) -> gtk::Widget {
        let b = gtk::Box::new(if upright { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal }, 0);
        b.update_property(&[Property::Label(&tr("Background programs"))]);
        self.widgets.borrow_mut().push((b.downgrade(), size));
        self.fill();
        b.upcast()
    }

    fn fill(self: &Rc<Self>) {
        self.widgets.borrow_mut().retain(|(w, _)| w.upgrade().is_some());
        let widgets: Vec<_> = self.widgets.borrow().iter().filter_map(|(w, s)| Some((w.upgrade()?, *s))).collect();
        for (b, size) in widgets {
            crate::panel::clear(&b);
            for i in self.items.borrow().iter().filter(|i| i.text("Status") != "Passive") {
                b.append(&self.button(i, size));
            }
        }
    }

    fn button(self: &Rc<Self>, i: &Item, size: i32) -> gtk::Button {
        let image = gtk::Image::builder().pixel_size(size).build();
        let name = if i.text("Status") == "NeedsAttention" && !i.text("AttentionIconName").is_empty() {
            i.text("AttentionIconName")
        } else {
            i.text("IconName")
        };
        let folder = i.text("IconThemePath");
        if name.starts_with('/') {
            image.set_from_file(Some(&name));
        } else if !folder.is_empty()
            && let Some(f) = ["png", "svg"].iter().map(|e| std::path::Path::new(&folder).join(format!("{name}.{e}"))).find(|p| p.exists())
        {
            image.set_from_file(Some(f));
        } else if !name.is_empty() {
            image.set_icon_name(Some(&name));
        } else if let Some(t) = i.proxy.cached_property("IconPixmap").as_ref().and_then(pixmap) {
            image.set_paintable(Some(&t));
        } else {
            image.set_icon_name(Some("application-x-executable-symbolic"));
        }
        let title = [i.text("Title"), i.text("Id")].into_iter().find(|t| !t.is_empty()).unwrap_or_else(|| tr("Background program"));
        let b = crate::bar::button(&title, &image);
        let (p, has_menu) = (i.proxy.clone(), i.proxy.cached_property("ItemIsMenu").and_then(|v| v.get()).unwrap_or(false));
        let (item, weak) = (i.clone(), b.downgrade());
        b.connect_clicked(move |_| {
            if has_menu {
                if let Some(b) = weak.upgrade() {
                    open_menu(&item, &b);
                }
            } else {
                p.call("Activate", Some(&(0i32, 0i32).to_variant()), gio::DBusCallFlags::NONE, 2000, gio::Cancellable::NONE, |_| {});
            }
        });
        let click = gtk::GestureClick::builder().button(0).build();
        let item = i.clone();
        click.connect_pressed(move |g, _, _, _| match g.current_button() {
            3 => {
                if let Some(b) = g.widget().and_downcast::<gtk::Button>() {
                    open_menu(&item, &b);
                }
            }
            2 => item.proxy.call(
                "SecondaryActivate",
                Some(&(0i32, 0i32).to_variant()),
                gio::DBusCallFlags::NONE,
                2000,
                gio::Cancellable::NONE,
                |_| {},
            ),
            _ => {}
        });
        b.add_controller(click);
        b
    }
}

/// Shows the program's own menu (`com.canonical.dbusmenu`).
fn open_menu(i: &Item, b: &gtk::Button) {
    let path = i.proxy.cached_property("Menu").and_then(|v| v.str().map(String::from)).filter(|p| p.len() > 1);
    let Some(path) = path else {
        i.proxy.call("ContextMenu", Some(&(0i32, 0i32).to_variant()), gio::DBusCallFlags::NONE, 2000, gio::Cancellable::NONE, |_| {});
        return;
    };
    let (bus, name, b) = (i.proxy.connection(), i.name.clone(), b.clone());
    glib::spawn_future_local(async move {
        let menu = "com.canonical.dbusmenu";
        let _ = bus
            .call_future(Some(&name), &path, menu, "AboutToShow", Some(&(0i32,).to_variant()), None, gio::DBusCallFlags::NONE, 1000)
            .await;
        let args = (0i32, -1i32, Vec::<String>::new()).to_variant();
        let Ok(r) = bus.call_future(Some(&name), &path, menu, "GetLayout", Some(&args), None, gio::DBusCallFlags::NONE, 2000).await else {
            return;
        };
        let mut items: Choices = Vec::new();
        entries(&r.child_value(1), &bus, &name, &path, 0, &mut items);
        if !items.is_empty() {
            popup(b.upcast_ref(), None, items);
        }
    });
}

fn entries(node: &glib::Variant, bus: &gio::DBusConnection, name: &str, path: &str, depth: usize, out: &mut Choices) {
    let children = node.child_value(2);
    for c in children.iter().filter_map(|c| c.as_variant()) {
        let id: i32 = c.child_value(0).get().unwrap_or(0);
        let props = glib::VariantDict::new(Some(&c.child_value(1)));
        let flag = |k: &str| props.lookup::<bool>(k).ok().flatten().unwrap_or(true);
        if !flag("visible") || out.len() > 80 {
            continue;
        }
        if props.lookup::<String>("type").ok().flatten().as_deref() == Some("separator") {
            out.push((String::new(), Box::new(|| {})));
            continue;
        }
        let label = props
            .lookup::<String>("label")
            .ok()
            .flatten()
            .unwrap_or_default()
            .replace("__", "\u{0}")
            .replace('_', "")
            .replace('\u{0}', "_");
        let on = props.lookup::<i32>("toggle-state").ok().flatten() == Some(1);
        let text = format!("{}{}{label}", "    ".repeat(depth), if on { "✓ " } else { "" });
        let has_children = c.child_value(2).n_children() > 0;
        if has_children && depth < 3 {
            // Submenus are shown right below their name.
            out.push((text, Box::new(|| {})));
            entries(&c, bus, name, path, depth + 1, out);
            continue;
        }
        if !flag("enabled") {
            continue;
        }
        let (bus, name, path) = (bus.clone(), name.to_string(), path.to_string());
        out.push((
            text,
            Box::new(move || {
                let time = (glib::monotonic_time() / 1000) as u32;
                let args = glib::Variant::tuple_from_iter([
                    id.to_variant(),
                    "clicked".to_variant(),
                    glib::Variant::from_variant(&0i32.to_variant()),
                    time.to_variant(),
                ]);
                bus.call(
                    Some(&name),
                    &path,
                    "com.canonical.dbusmenu",
                    "Event",
                    Some(&args),
                    None,
                    gio::DBusCallFlags::NONE,
                    2000,
                    gio::Cancellable::NONE,
                    |_| {},
                );
            }),
        ));
    }
}
