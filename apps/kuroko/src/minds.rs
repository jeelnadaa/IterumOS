// SPDX-License-Identifier: GPL-3.0-or-later
//! The services from the settings, with what they need to be used: keys out of the password store, and tokens that are
//! fetched anew before they end.

use iterum_components::{Kuroko, ModelService, Speaks};
use iterum_kuroko::model::{Secret, Service, Way};
use iterum_kuroko::oauth::{self, Provider, Token};

use crate::vault::{Kind, Vault};

pub fn provider(s: &ModelService, client_secret: Option<String>) -> Provider {
    Provider {
        client: s.client.clone(),
        client_secret: Secret(client_secret.unwrap_or_default()),
        sign_in_page: s.sign_in_page.clone(),
        code_page: s.code_page.clone(),
        token_page: s.token_page.clone(),
        rights: s.rights.clone(),
    }
}

/// A service as it is in the settings, without anything secret.
pub fn plain(s: &ModelService) -> Service {
    Service {
        name: s.name.clone(),
        way: match s.way {
            Speaks::Openai => Way::OpenAi,
            Speaks::Anthropic => Way::Anthropic,
        },
        address: s.address.trim().into(),
        model: s.model.clone(),
        headers: s.header.split_once(':').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).into_iter().collect(),
        ..Service::default()
    }
}

/// A service that is ready to be used.
pub fn ready(k: &Kuroko, name: &str) -> Result<(ModelService, Service), String> {
    let s = k.service(name).ok_or_else(|| format!("There is no service called \"{name}\" in the settings."))?.clone();
    let mut m = plain(&s);
    m.check()?;
    if k.only_here && !m.is_here() {
        return Err(format!("\"{name}\" isn't on this PC, and nothing may leave it."));
    }
    // Most programs for models on this PC want no key, and then no password store is needed either.
    let vault = match Vault::open() {
        Ok(v) => v,
        Err(_) if m.is_here() => return Ok((s, m)),
        Err(e) => return Err(e),
    };
    if let Some(key) = vault.read(name, Kind::Key)? {
        m.secret = Secret(key);
    } else if let Some(t) = vault.read(name, Kind::Token)? {
        let mut t: Token = serde_json::from_str(&t).map_err(|_| "You have to sign in again.")?;
        if t.is_old() {
            t = oauth::renew(&provider(&s, vault.read(name, Kind::Client)?), &t)?;
            vault.keep(name, Kind::Token, &serde_json::to_string(&t).map_err(|e| e.to_string())?)?;
        }
        m.secret = Secret(t.access);
        m.signed_in = true;
    } else if !m.is_here() {
        return Err(format!("\"{name}\" has no key yet. Settings or `iterumctl kuroko connect` takes it."));
    }
    Ok((s, m))
}
