// SPDX-License-Identifier: GPL-3.0-or-later
//! Signing in to a service in the browser (OAuth 2, with PKCE), or with a code typed on another device.
//!
//! The PC never sees the password. What comes back is a token, and the caller puts it into the password store.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::engine::Stop;
use crate::model::Secret;

/// How long the page in the browser may take. Somebody may have to look for a password first.
const PATIENCE: Duration = Duration::from_secs(600);

/// Where somebody signs in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Provider {
    pub client: String,
    /// Some services give one to every program. It isn't a real secret on somebody's own PC, but it is treated as one.
    pub client_secret: Secret,
    pub sign_in_page: String,
    pub code_page: String,
    pub token_page: String,
    pub rights: String,
}

/// What signing in gives.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Token {
    pub access: String,
    #[serde(default)]
    pub refresh: String,
    /// When it ends, in seconds since 1970. 0 for never.
    #[serde(default)]
    pub until: u64,
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Token(until {})", self.until)
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Token {
    /// A new one is fetched a little before, so that no question comes back refused.
    pub fn is_old(&self) -> bool {
        self.until != 0 && now() + 60 >= self.until
    }
}

/// Base64 as addresses need it, without the signs that mean something there.
pub fn base64url(b: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(b.len() * 4 / 3 + 3);
    for c in b.chunks(3) {
        let n = u32::from(c[0]) << 16 | u32::from(c.get(1).copied().unwrap_or(0)) << 8 | u32::from(c.get(2).copied().unwrap_or(0));
        for i in 0..=c.len() {
            out.push(char::from(SIGNS[(n >> (18 - 6 * i) & 63) as usize]));
        }
    }
    out
}

/// The usual base64, for pictures.
pub fn base64(b: &[u8]) -> String {
    let mut t = base64url(b).replace('-', "+").replace('_', "/");
    while !t.len().is_multiple_of(4) {
        t.push('=');
    }
    t
}

/// Something nobody can guess.
fn random() -> Result<String, String> {
    let mut b = [0u8; 32];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(|e| e.to_string())?;
    Ok(base64url(&b))
}

pub fn challenge(verifier: &str) -> String {
    base64url(&Sha256::digest(verifier.as_bytes()))
}

fn escape(t: &str) -> String {
    t.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") })
        .collect()
}

fn unescape(t: &str) -> String {
    let b = t.replace('+', " ").into_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        let two = b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match two.filter(|_| b[i] == b'%') {
            Some(c) => {
                out.push(c);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn with(page: &str, fields: &[(&str, &str)]) -> String {
    let q = fields.iter().map(|(k, v)| format!("{k}={}", escape(v))).collect::<Vec<_>>().join("&");
    format!("{page}{}{q}", if page.contains('?') { '&' } else { '?' })
}

/// A page where a secret goes has to be encrypted, except on this PC.
fn check(page: &str) -> Result<(), String> {
    let here = crate::scope::server(page).is_some_and(|h| h == "localhost" || h == "127.0.0.1");
    if here || (page.starts_with("https://") && crate::scope::server(page).is_some()) {
        return Ok(());
    }
    Err(format!("\"{page}\" has to be an address that begins with https://."))
}

fn post(page: &str, body: &str, kind: &str) -> Result<(u16, Value), String> {
    check(page)?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .max_redirects(0)
        .http_status_as_error(false)
        .user_agent("IterumOS")
        .build()
        .into();
    let r = agent.post(page).header("content-type", kind).header("accept", "application/json").send(body);
    let mut r = r.map_err(|e| format!("The service doesn't answer: {e}"))?;
    let text = r.body_mut().with_config().limit(1 << 20).read_to_string().map_err(|e| e.to_string())?;
    Ok((r.status().as_u16(), serde_json::from_str(&text).unwrap_or(Value::Null)))
}

fn form(page: &str, fields: &[(&str, &str)]) -> Result<(u16, Value), String> {
    let used: Vec<String> = fields.iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| format!("{k}={}", escape(v))).collect();
    post(page, &used.join("&"), "application/x-www-form-urlencoded")
}

fn token(status: u16, v: &Value, before: &str) -> Result<Token, String> {
    let Some(access) = v["access_token"].as_str().filter(|_| status < 300) else {
        let why = v["error_description"].as_str().or_else(|| v["error"].as_str()).unwrap_or("it gave no reason");
        return Err(format!("The service refused: {why}"));
    };
    let until = v["expires_in"].as_u64().map_or(0, |s| now() + s);
    // Some give the one for fetching a new token only the first time.
    let refresh = v["refresh_token"].as_str().unwrap_or(before);
    Ok(Token { access: access.into(), refresh: refresh.into(), until })
}

/// Waits for the browser to come back with the code.
fn wait_for_code(l: &TcpListener, state: &str, stop: &Stop) -> Result<String, String> {
    l.set_nonblocking(true).map_err(|e| e.to_string())?;
    let end = Instant::now() + PATIENCE;
    loop {
        if stop.is_stopped() {
            return Err("It was stopped.".into());
        }
        if Instant::now() > end {
            return Err("Nobody signed in, so it was ended.".into());
        }
        let Ok((c, _)) = l.accept() else {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        if let Some(answer) = visit(c, state) {
            return answer;
        }
    }
}

/// One visit of the browser. Nothing if it wanted something else, such as a picture for the tab.
fn visit(mut c: TcpStream, state: &str) -> Option<Result<String, String>> {
    let _ = c.set_nonblocking(false);
    let _ = c.set_read_timeout(Some(Duration::from_secs(3)));
    let mut line = String::new();
    BufReader::new((&c).take(16 << 10)).read_line(&mut line).ok()?;
    let path = line.split(' ').nth(1)?;
    let query = path.strip_prefix("/callback?");
    let of = |k: &str| query?.split('&').find_map(|p| p.strip_prefix(k)?.strip_prefix('=')).map(unescape);
    // Any page in the browser can come by here. Only the one that was sent away knows the state.
    let (status, text, answer) = if query.is_none() || of("state").as_deref() != Some(state) {
        ("404 Not Found", "There is nothing here.", None)
    } else if let Some(code) = of("code") {
        ("200 OK", "You are signed in. You can close this page.", Some(Ok(code)))
    } else {
        let why = of("error_description").or_else(|| of("error")).unwrap_or_default();
        ("200 OK", "You are not signed in. You can close this page.", Some(Err(format!("The service refused: {why}"))))
    };
    let page = format!(
        "<!doctype html><meta charset=utf-8><title>IterumOS</title><body style=\"font: 18px sans-serif; margin: 20vh auto; width: 24em\">{text}"
    );
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        page.len()
    );
    let _ = c.write_all(format!("{head}{page}").as_bytes());
    answer
}

/// Signs in through the browser. `open` shows a page there.
pub fn sign_in(p: &Provider, open: &dyn Fn(&str), stop: &Stop) -> Result<Token, String> {
    check(&p.sign_in_page)?;
    check(&p.token_page)?;
    let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
    let back = format!("http://127.0.0.1:{}/callback", l.local_addr().map_err(|e| e.to_string())?.port());
    let (verifier, state) = (random()?, random()?);
    let challenge = challenge(&verifier);
    let mut q = vec![
        ("response_type", "code"),
        ("client_id", &p.client),
        ("redirect_uri", &back),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        ("state", &state),
    ];
    if !p.rights.is_empty() {
        q.push(("scope", &p.rights));
    }
    open(&with(&p.sign_in_page, &q));
    let code = wait_for_code(&l, &state, stop)?;
    let (status, v) = form(
        &p.token_page,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &back),
            ("client_id", &p.client),
            ("client_secret", &p.client_secret.0),
            ("code_verifier", &verifier),
        ],
    )?;
    token(status, &v, "")
}

/// OpenRouter lets every program sign in, without asking first, and gives a key of its own for it.
pub fn sign_in_openrouter(site: &str, open: &dyn Fn(&str), stop: &Stop) -> Result<Secret, String> {
    let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
    let back = format!("http://localhost:{}/callback", l.local_addr().map_err(|e| e.to_string())?.port());
    let (verifier, state) = (random()?, random()?);
    let q = [
        ("callback_url", back.as_str()),
        ("code_challenge", &challenge(&verifier)),
        ("code_challenge_method", "S256"),
        ("key_label", "Kuroko on IterumOS"),
        ("state", &state),
    ];
    open(&with(&format!("{site}/auth"), &q));
    let code = wait_for_code(&l, &state, stop)?;
    let body = json!({ "code": code, "code_verifier": verifier, "code_challenge_method": "S256" }).to_string();
    let (status, v) = post(&format!("{site}/api/v1/auth/keys"), &body, "application/json")?;
    match v["key"].as_str().filter(|_| status < 300) {
        Some(k) => Ok(Secret(k.into())),
        None => Err(format!("The service refused: {}", v["error"]["message"].as_str().unwrap_or("it gave no reason"))),
    }
}

/// What to do on the other device.
#[derive(Clone, Debug, PartialEq)]
pub struct Elsewhere {
    pub page: String,
    pub code: String,
}

/// Signs in with a code that is typed on another device, such as a phone. `show` tells the person where and what.
pub fn sign_in_elsewhere(p: &Provider, show: &dyn Fn(&Elsewhere), stop: &Stop) -> Result<Token, String> {
    let (status, v) = form(&p.code_page, &[("client_id", &p.client), ("scope", &p.rights)])?;
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    let (code, device) = (text("user_code"), text("device_code"));
    let page = v["verification_uri"].as_str().or_else(|| v["verification_url"].as_str()).unwrap_or_default().to_string();
    if status >= 300 || code.is_empty() || device.is_empty() || check(&page).is_err() {
        return Err(format!("The service refused: {}", v["error_description"].as_str().unwrap_or("it gave no code")));
    }
    show(&Elsewhere { page, code });
    let mut every = v["interval"].as_u64().unwrap_or(5).clamp(1, 60);
    let end = Instant::now() + Duration::from_secs(v["expires_in"].as_u64().unwrap_or(600).min(3600));
    while Instant::now() < end {
        if !stop.wait(Duration::from_secs(every)) {
            return Err("It was stopped.".into());
        }
        let (status, v) = form(
            &p.token_page,
            &[
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ("device_code", &device),
                ("client_id", &p.client),
                ("client_secret", &p.client_secret.0),
            ],
        )?;
        match v["error"].as_str() {
            Some("authorization_pending") => {}
            Some("slow_down") => every += 5,
            _ => return token(status, &v, ""),
        }
    }
    Err("The code is too old by now.".into())
}

/// Fetches a new token before the old one ends.
pub fn renew(p: &Provider, old: &Token) -> Result<Token, String> {
    if old.refresh.is_empty() {
        return Err("You have to sign in again.".into());
    }
    let (status, v) = form(
        &p.token_page,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", &old.refresh),
            ("client_id", &p.client),
            ("client_secret", &p.client_secret.0),
        ],
    )?;
    token(status, &v, &old.refresh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_known_example_of_pkce_comes_out() {
        // From RFC 7636, appendix B.
        assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert_eq!(
            (base64url(b""), base64url(b"f"), base64url(b"fo"), base64url(b"foo")),
            (String::new(), "Zg".into(), "Zm8".into(), "Zm9v".into())
        );
        assert_eq!(unescape(&escape("a b&c=ü/%")), "a b&c=ü/%");
        assert_eq!(unescape("%zz%4"), "%zz%4");
        assert_eq!((base64(b"f"), base64(b"fo"), base64(&[251, 255, 254])), ("Zg==".into(), "Zm8=".into(), "+//+".into()));
    }

    #[test]
    fn a_token_is_never_shown_and_knows_when_it_ends() {
        let t = Token { access: "secret-a".into(), refresh: "secret-r".into(), until: now() + 30 };
        assert!(!format!("{t:?}").contains("secret-") && t.is_old());
        assert!(!Token { until: 0, ..t.clone() }.is_old() && !Token { until: now() + 3600, ..t }.is_old());
    }

    #[test]
    fn nothing_secret_goes_out_in_the_open() {
        let p = Provider { sign_in_page: "https://a.example/x".into(), token_page: "http://a.example/token".into(), ..Provider::default() };
        assert!(sign_in(&p, &|_| panic!("it must not get that far"), &Stop::default()).unwrap_err().contains("https"));
        assert!(renew(&p, &Token { refresh: "r".into(), ..Token::default() }).unwrap_err().contains("https"));
    }
}
