// SPDX-License-Identifier: GPL-3.0-or-later
//! Keys and tokens in the password store of the desktop, over the interface every one of them offers
//! (org.freedesktop.secrets). They are in no file of ours, and in no message.

use std::collections::HashMap;
use std::time::Duration;

use glib::variant::{FromVariant, ObjectPath, ToVariant};

const STORE: &str = "org.freedesktop.secrets";
const SERVICE: &str = "org.freedesktop.Secret.Service";
const PATH: &str = "/org/freedesktop/secrets";

/// What is kept for a service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Key,
    Token,
    /// What some services give every program for signing in.
    Client,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Key => "key",
            Self::Token => "token",
            Self::Client => "client",
        }
    }
}

pub struct Vault {
    bus: gio::DBusConnection,
    session: ObjectPath,
}

type Secret = (ObjectPath, Vec<u8>, Vec<u8>, String);

fn attributes(service: &str, kind: Kind) -> HashMap<String, String> {
    [("xdg:schema", "org.iterum.Kuroko"), ("service", service), ("kind", kind.name())].map(|(k, v)| (k.to_string(), v.to_string())).into()
}

fn bad(e: glib::Error) -> String {
    format!("The password store doesn't answer: {}", e.message())
}

impl Vault {
    pub fn open() -> Result<Self, String> {
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).map_err(bad)?;
        let args = ("plain", "".to_variant()).to_variant();
        let v = bus
            .call_sync(
                Some(STORE),
                PATH,
                SERVICE,
                "OpenSession",
                Some(&args),
                None,
                gio::DBusCallFlags::NONE,
                20_000,
                gio::Cancellable::NONE,
            )
            .map_err(bad)?;
        // Nobody else can read this connection, so encrypting it once more on the way would protect nothing.
        let (_, session) = <(glib::Variant, ObjectPath)>::from_variant(&v).ok_or("The password store answers strangely.")?;
        Ok(Self { bus, session })
    }

    fn call(&self, path: &str, face: &str, method: &str, args: &glib::Variant) -> Result<glib::Variant, String> {
        self.bus
            .call_sync(Some(STORE), path, face, method, Some(args), None, gio::DBusCallFlags::NONE, 20_000, gio::Cancellable::NONE)
            .map_err(bad)
    }

    /// Some steps need the person, such as opening the store. The store asks itself, and we never see the password.
    fn finish(&self, prompt: &ObjectPath) -> Result<Option<glib::Variant>, String> {
        if prompt.as_str() == "/" {
            return Ok(None);
        }
        let context = glib::MainContext::new();
        context
            .with_thread_default(|| {
                let (give, take) = std::sync::mpsc::channel();
                let heard = self.bus.subscribe_to_signal(
                    Some(STORE),
                    Some("org.freedesktop.Secret.Prompt"),
                    Some("Completed"),
                    Some(prompt.as_str()),
                    None,
                    gio::DBusSignalFlags::NONE,
                    move |s| {
                        let _ = give.send(s.parameters.clone());
                    },
                );
                self.call(prompt.as_str(), "org.freedesktop.Secret.Prompt", "Prompt", &("",).to_variant())?;
                let end = std::time::Instant::now() + Duration::from_secs(180);
                let v = loop {
                    while context.iteration(false) {}
                    match take.recv_timeout(Duration::from_millis(30)) {
                        Ok(v) => break v,
                        Err(_) if std::time::Instant::now() > end => return Err("The password store was not opened.".into()),
                        Err(_) => {}
                    }
                };
                drop(heard);
                match <(bool, glib::Variant)>::from_variant(&v) {
                    Some((false, r)) => Ok(Some(r)),
                    _ => Err("The password store was not opened.".to_string()),
                }
            })
            .map_err(|e| e.to_string())?
    }

    fn unlock(&self, things: &[ObjectPath]) -> Result<(), String> {
        let v = self.call(PATH, SERVICE, "Unlock", &(things.to_vec(),).to_variant())?;
        let (_, prompt) = <(Vec<ObjectPath>, ObjectPath)>::from_variant(&v).ok_or("The password store answers strangely.")?;
        self.finish(&prompt).map(|_| ())
    }

    /// The place where programs put things. It is made if there is none yet.
    fn place(&self) -> Result<ObjectPath, String> {
        let v = self.call(PATH, SERVICE, "ReadAlias", &("default",).to_variant())?;
        let (at,) = <(ObjectPath,)>::from_variant(&v).ok_or("The password store answers strangely.")?;
        if at.as_str() != "/" {
            self.unlock(std::slice::from_ref(&at))?;
            return Ok(at);
        }
        let props: HashMap<String, glib::Variant> =
            [("org.freedesktop.Secret.Collection.Label".to_string(), "Passwords".to_variant())].into();
        let v = self.call(PATH, SERVICE, "CreateCollection", &(props, "default").to_variant())?;
        let (at, prompt) = <(ObjectPath, ObjectPath)>::from_variant(&v).ok_or("The password store answers strangely.")?;
        match self.finish(&prompt)? {
            Some(r) => r
                .get::<ObjectPath>()
                .or_else(|| r.str().and_then(|s| ObjectPath::try_from(s).ok()))
                .ok_or_else(|| "The password store was not opened.".into()),
            None => Ok(at),
        }
    }

    pub fn keep(&self, service: &str, kind: Kind, secret: &str) -> Result<(), String> {
        let at = self.place()?;
        let props: HashMap<String, glib::Variant> = [
            ("org.freedesktop.Secret.Item.Label".to_string(), format!("Kuroko: {service}").to_variant()),
            ("org.freedesktop.Secret.Item.Attributes".to_string(), attributes(service, kind).to_variant()),
        ]
        .into();
        let s: Secret = (self.session.clone(), vec![], secret.as_bytes().to_vec(), "text/plain".into());
        let v = self.call(at.as_str(), "org.freedesktop.Secret.Collection", "CreateItem", &(props, s, true).to_variant())?;
        let (_, prompt) = <(ObjectPath, ObjectPath)>::from_variant(&v).ok_or("The password store answers strangely.")?;
        self.finish(&prompt).map(|_| ())
    }

    fn find(&self, service: &str, kind: Kind) -> Result<Vec<ObjectPath>, String> {
        let v = self.call(PATH, SERVICE, "SearchItems", &(attributes(service, kind),).to_variant())?;
        let (mut open, closed) = <(Vec<ObjectPath>, Vec<ObjectPath>)>::from_variant(&v).ok_or("The password store answers strangely.")?;
        if open.is_empty() && !closed.is_empty() {
            self.unlock(&closed)?;
            open = closed;
        }
        Ok(open)
    }

    pub fn read(&self, service: &str, kind: Kind) -> Result<Option<String>, String> {
        let Some(at) = self.find(service, kind)?.into_iter().next() else { return Ok(None) };
        let v = self.call(at.as_str(), "org.freedesktop.Secret.Item", "GetSecret", &(self.session.clone(),).to_variant())?;
        let ((_, _, secret, _),) = <(Secret,)>::from_variant(&v).ok_or("The password store answers strangely.")?;
        Ok(String::from_utf8(secret).ok())
    }

    /// Everything that is kept for a service.
    pub fn forget(&self, service: &str) -> Result<(), String> {
        for kind in [Kind::Key, Kind::Token, Kind::Client] {
            for at in self.find(service, kind)? {
                let v = self.call(at.as_str(), "org.freedesktop.Secret.Item", "Delete", &().to_variant())?;
                let (prompt,) = <(ObjectPath,)>::from_variant(&v).ok_or("The password store answers strangely.")?;
                self.finish(&prompt)?;
            }
        }
        Ok(())
    }
}
