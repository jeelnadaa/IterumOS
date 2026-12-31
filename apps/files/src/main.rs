// SPDX-License-Identifier: GPL-3.0-or-later
//! The file manager.
//!
//!     iterum-files [FOLDER or FILE...] [--select]
//!
//! It also answers other programs that want to show a file, such as a browser
//! after a download (`org.freedesktop.FileManager1`).

mod archive;
mod ask;
mod clip;
mod folder;
mod item;
mod jobs;
mod ops;
mod pane;
mod places;
mod preview;
mod window;

use std::cell::OnceCell;
use std::rc::Rc;

use gtk::{gio, glib, prelude::*};
use iterum_ui::Live;

pub const APP: &str = "org.iterum.Files";
const HELP: &str = "\
iterum-files: look at files and put them in order

  iterum-files [FOLDER...]      open folders, each in a window
  iterum-files --select FILE    open the folder a file is in, and choose the file
  iterum-files --service        only answer other programs; started by the system
";

const SHOW: &str = r#"<node><interface name="org.freedesktop.FileManager1">
<method name="ShowFolders"><arg type="as" direction="in"/><arg type="s" direction="in"/></method>
<method name="ShowItems"><arg type="as" direction="in"/><arg type="s" direction="in"/></method>
<method name="ShowItemProperties"><arg type="as" direction="in"/><arg type="s" direction="in"/></method>
</interface></node>"#;

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{HELP}");
        return glib::ExitCode::SUCCESS;
    }
    if let Some(o) = args.iter().find(|a| a.starts_with("--") && *a != "--select" && *a != "--service") {
        eprint!("Unknown option: {o}\n\n{HELP}");
        return 2.into();
    }
    let app = gtk::Application::builder().application_id(APP).flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE).build();
    let live: Rc<OnceCell<Live>> = Rc::default();
    let l = live.clone();
    app.connect_startup(move |app| {
        let started = iterum_ui::start(APP);
        iterum_ui::theme::install(&started);
        window::prepare(app);
        serve(app, &started);
        let _ = l.set(started);
    });
    app.connect_command_line(move |app, line| {
        let Some(live) = live.get() else { return 1.into() };
        let args = line.arguments();
        let names: Vec<&std::ffi::OsString> = args.iter().skip(1).filter(|a| !a.to_string_lossy().starts_with("--")).collect();
        let files: Vec<gio::File> = names.iter().map(|n| line.create_file_for_arg(n)).collect();
        if args.iter().any(|a| a == "--service") {
            // Stays for a moment. A window keeps it longer.
            let hold = app.hold();
            glib::timeout_add_seconds_local_once(20, move || drop(hold));
        } else if args.iter().any(|a| a == "--select") {
            show(app, live, files);
        } else if files.is_empty() {
            window::open(app, live, &gio::File::for_path(glib::home_dir()), vec![]);
        } else {
            for f in files {
                // A file instead of a folder: show where it is.
                if f.query_file_type(gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE) == gio::FileType::Regular {
                    show(app, live, vec![f]);
                } else {
                    window::open(app, live, &f, vec![]);
                }
            }
        }
        glib::ExitCode::SUCCESS
    });
    app.run()
}

/// Opens the folders these files are in, one window each, with the files chosen.
fn show(app: &gtk::Application, live: &Live, files: Vec<gio::File>) {
    let mut folders: Vec<(gio::File, Vec<gio::File>)> = Vec::new();
    for f in files {
        let folder = f.parent().unwrap_or_else(|| f.clone());
        match folders.iter_mut().find(|(d, _)| d.equal(&folder)) {
            Some((_, l)) => l.push(f),
            None => folders.push((folder, vec![f])),
        }
    }
    for (folder, files) in folders.into_iter().take(10) {
        window::open(app, live, &folder, files);
    }
}

fn serve(app: &gtk::Application, live: &Live) {
    let node = gio::DBusNodeInfo::for_xml(SHOW).expect("our own text is right");
    let (app, live) = (app.clone(), live.clone());
    // Never given back: other programs can ask as long as this one runs.
    gio::bus_own_name(
        gio::BusType::Session,
        "org.freedesktop.FileManager1",
        gio::BusNameOwnerFlags::ALLOW_REPLACEMENT,
        move |bus, _| {
            let info = node.lookup_interface("org.freedesktop.FileManager1").expect("it is in there");
            let (app, live) = (app.clone(), live.clone());
            let r = bus
                .register_object("/org/freedesktop/FileManager1", &info)
                .method_call(move |_, _, _, _, method, args, call| {
                    let uris: Vec<String> = args.child_value(0).get().unwrap_or_default();
                    let files: Vec<gio::File> = uris.iter().map(|u| gio::File::for_uri(u)).collect();
                    if method == "ShowFolders" {
                        for f in files.iter().take(10) {
                            window::open(&app, &live, f, vec![]);
                        }
                    } else {
                        show(&app, &live, files);
                    }
                    call.return_value(None);
                })
                .build();
            if let Err(e) = r {
                eprintln!("Other programs can't show files here: {e}");
            }
        },
        |_, _| {},
        |_, _| {},
    );
}
