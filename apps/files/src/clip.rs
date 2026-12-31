// SPDX-License-Identifier: GPL-3.0-or-later
//! Copying, cutting and pasting files, in the forms other file managers understand.

use std::cell::RefCell;

use gtk::{gdk, gio, glib, prelude::*};

const KIND: &str = "x-special/gnome-copied-files";

thread_local! {
    static CUT: RefCell<Vec<gio::File>> = RefCell::default();
}

pub fn is_cut(f: &gio::File) -> bool {
    CUT.with(|c| c.borrow().iter().any(|x| x.equal(f)))
}

pub fn forget_cut() {
    CUT.with(|c| c.borrow_mut().clear());
}

pub fn put(clipboard: &gdk::Clipboard, files: &[gio::File], cut: bool) {
    CUT.with(|c| *c.borrow_mut() = if cut { files.to_vec() } else { vec![] });
    let lines: Vec<String> =
        std::iter::once(if cut { "cut" } else { "copy" }.to_string()).chain(files.iter().map(|f| f.uri().into())).collect();
    let names: Vec<String> = files.iter().filter_map(|f| Some(f.path()?.to_string_lossy().into_owned())).collect();
    let all = gdk::ContentProvider::new_union(&[
        gdk::ContentProvider::for_bytes(KIND, &glib::Bytes::from_owned(lines.join("\n").into_bytes())),
        gdk::ContentProvider::for_value(&gdk::FileList::from_array(files).to_value()),
        // Pasting into a text box gives the paths.
        gdk::ContentProvider::for_value(&names.join("\n").to_value()),
    ]);
    if let Err(e) = clipboard.set_content(Some(&all)) {
        eprintln!("Copying didn't work: {e}");
    }
}

/// Reads our own kind and that of GNOME, which is the same.
pub fn read(text: &str) -> Option<(Vec<gio::File>, bool)> {
    let mut lines = text.lines();
    let cut = match lines.next()?.trim() {
        "cut" => true,
        "copy" => false,
        _ => return None,
    };
    let files: Vec<gio::File> = lines.filter(|l| l.contains("://")).map(gio::File::for_uri).collect();
    (!files.is_empty()).then_some((files, cut))
}

pub enum Paste {
    Files(Vec<gio::File>, bool),
    Picture(gdk::Texture),
    Nothing,
}

pub async fn get(clipboard: &gdk::Clipboard) -> Paste {
    let kinds = clipboard.formats();
    if kinds.contain_mime_type(KIND)
        && let Ok((stream, _)) = clipboard.read_future(&[KIND], glib::Priority::DEFAULT).await
    {
        let mut data = Vec::new();
        while let Ok(b) = stream.read_bytes_future(65_536, glib::Priority::DEFAULT).await {
            if b.is_empty() || data.len() > 10_000_000 {
                break;
            }
            data.extend_from_slice(&b);
        }
        if let Some((files, cut)) = read(&String::from_utf8_lossy(&data)) {
            return Paste::Files(files, cut);
        }
    }
    if kinds.contains_type(gdk::FileList::static_type())
        && let Ok(v) = clipboard.read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT).await
        && let Ok(l) = v.get::<gdk::FileList>()
    {
        return Paste::Files(l.files(), false);
    }
    if kinds.contains_type(gdk::Texture::static_type())
        && let Ok(Some(t)) = clipboard.read_texture_future().await
    {
        return Paste::Picture(t);
    }
    Paste::Nothing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_other_file_managers_copy() {
        let (f, cut) = read("cut\nfile:///home/a/x%20y.txt\nfile:///b").unwrap();
        assert!(cut && f.len() == 2);
        assert_eq!(f[0].path().unwrap().to_str(), Some("/home/a/x y.txt"));
        assert!(!read("copy\r\nfile:///b\r\n").unwrap().1);
        assert!(read("hello").is_none() && read("copy\n").is_none() && read("").is_none());
    }
}
