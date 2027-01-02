// SPDX-License-Identifier: GPL-3.0-or-later
//! Asks the system whether a password is right. This program never decides itself.

use std::ffi::{CStr, CString};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;

use iterum_ui::tr;
use pam_client2::{Context, ConversationHandler, ErrorCode, Flag};
use serde_json::{Value, json};

/// Gives the typed password to PAM and keeps what PAM wants to say.
struct Answers {
    password: Option<String>,
    said: Vec<String>,
}

impl ConversationHandler for Answers {
    fn prompt_echo_on(&mut self, _: &CStr) -> Result<CString, ErrorCode> {
        Err(ErrorCode::CONV_ERR)
    }
    fn prompt_echo_off(&mut self, _: &CStr) -> Result<CString, ErrorCode> {
        // Only once. A second question, such as for a code, would need its own field.
        let p = self.password.take().ok_or(ErrorCode::CONV_ERR)?;
        CString::new(p).map_err(|_| ErrorCode::CONV_ERR)
    }
    fn text_info(&mut self, t: &CStr) {
        self.said.push(t.to_string_lossy().into_owned());
    }
    fn error_msg(&mut self, t: &CStr) {
        self.said.push(t.to_string_lossy().into_owned());
    }
}

/// Is this the password of the user who runs this? Takes a while, so call it in a thread.
pub fn unlock(user: &str, password: String) -> Result<(), String> {
    let answers = Answers { password: Some(password), said: vec![] };
    let mut pam = Context::new("iterum-lock", Some(user), answers).map_err(|e| e.to_string())?;
    let result = pam.authenticate(Flag::NONE).and_then(|()| pam.acct_mgmt(Flag::NONE));
    result.map_err(|e| {
        let said = pam.conversation().said.join(" ");
        if said.is_empty() { words(e.code()) } else { in_words(&said) }
    })
}

fn words(e: ErrorCode) -> String {
    match e {
        ErrorCode::AUTH_ERR | ErrorCode::USER_UNKNOWN => tr("That password isn't right."),
        ErrorCode::MAXTRIES => tr("Too many tries. Wait a moment."),
        ErrorCode::ACCT_EXPIRED => tr("This account has expired."),
        ErrorCode::NEW_AUTHTOK_REQD => tr("This password has expired."),
        _ => format!("{} ({e:?})", tr("The password can't be checked.")),
    }
}

/// What the system says, in the user's language where we know it. A child reads here that the time is over.
fn in_words(said: &str) -> String {
    let said = said.trim();
    match said.strip_prefix("The PC can be used again from") {
        Some(when) => format!("{}{when}", tr("The PC can be used again from")),
        None => tr(said),
    }
}

/// One question to greetd: its length, then JSON.
fn ask(s: &mut (impl Read + Write), q: &Value) -> std::io::Result<Value> {
    let text = q.to_string();
    s.write_all(&(text.len() as u32).to_ne_bytes())?;
    s.write_all(text.as_bytes())?;
    let mut length = [0; 4];
    s.read_exact(&mut length)?;
    let length = u32::from_ne_bytes(length) as usize;
    if length > 1_000_000 {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let mut data = vec![0; length];
    s.read_exact(&mut data)?;
    Ok(serde_json::from_slice(&data)?)
}

/// Logs the user in through greetd. The session starts when this program ends. `safe` is without the user's
/// settings.
pub fn login(user: &str, password: String, safe: bool) -> Result<(), String> {
    let path = std::env::var_os("GREETD_SOCK").ok_or("greetd isn't there")?;
    let mut s = UnixStream::connect(path).map_err(|e| e.to_string())?;
    talk(&mut s, user, password, if safe { &["iterum-session", "--safe"] } else { &["iterum-session"] })
}

fn talk(s: &mut (impl Read + Write), user: &str, password: String, command: &[&str]) -> Result<(), String> {
    let mut password = Some(password);
    let mut said = String::new();
    let bad = |e: std::io::Error| e.to_string();
    let mut answer = ask(s, &json!({"type": "create_session", "username": user})).map_err(bad)?;
    // A handful of questions at most. More means something goes in circles.
    for _ in 0..12 {
        match answer["type"].as_str() {
            Some("success") => {
                let a = ask(s, &json!({"type": "start_session", "cmd": command, "env": []})).map_err(bad)?;
                return if a["type"] == "success" { Ok(()) } else { Err(a["description"].as_str().unwrap_or("").to_string()) };
            }
            Some("auth_message") => {
                let response = match answer["auth_message_type"].as_str() {
                    Some("secret") => password.take(),
                    _ => {
                        said = answer["auth_message"].as_str().unwrap_or("").to_string();
                        None
                    }
                };
                answer = ask(s, &json!({"type": "post_auth_message_response", "response": response})).map_err(bad)?;
            }
            _ => {
                let wrong = answer["error_type"] == "auth_error";
                let text = answer["description"].as_str().unwrap_or("").to_string();
                // Without this the next try is refused, because a session is still half made.
                let _ = ask(s, &json!({"type": "cancel_session"}));
                return Err(if !said.is_empty() {
                    in_words(&said)
                } else if wrong {
                    words(ErrorCode::AUTH_ERR)
                } else {
                    text
                });
            }
        }
    }
    Err(tr("The password can't be checked."))
}

/// People who can log in, from `/etc/passwd`: login name and full name.
pub fn people(passwd: &str) -> Vec<(String, String)> {
    let one = |l: &str| {
        let f: Vec<&str> = l.split(':').collect();
        let [name, _, id, _, full, _, shell] = f.as_slice() else { return None };
        let person = id.parse::<u32>().is_ok_and(|i| (1000..60_000).contains(&i));
        let full = full.split(',').next().filter(|n| !n.is_empty()).unwrap_or(name);
        (person && !shell.ends_with("nologin") && !shell.ends_with("false")).then(|| ((*name).to_string(), full.to_string()))
    };
    passwd.lines().filter_map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_people_can_log_in() {
        let text = "root:x:0:0:root:/root:/usr/bin/bash\nada:x:1000:1000:Ada L,,,:/home/ada:/usr/bin/bash\nbob:x:1001:1001::/home/bob:/bin/zsh\n\
                    nobody:x:65534:65534::/:/usr/bin/nologin\nbuild:x:1002:1002::/:/usr/bin/nologin\nbroken line\n";
        assert_eq!(people(text), [("ada".into(), "Ada L".into()), ("bob".into(), "bob".into())]);
    }

    /// Plays greetd: checks what it is asked and answers from a list.
    fn with_greetd(script: Vec<(&'static str, Value)>, password: &str) -> Result<(), String> {
        let (mut ours, mut theirs) = UnixStream::pair().unwrap();
        let greetd = std::thread::spawn(move || {
            for (wanted, answer) in script {
                let mut n = [0; 4];
                theirs.read_exact(&mut n).unwrap();
                let mut data = vec![0; u32::from_ne_bytes(n) as usize];
                theirs.read_exact(&mut data).unwrap();
                let q = String::from_utf8(data).unwrap();
                assert!(q.contains(wanted), "{q} should contain {wanted}");
                let a = answer.to_string();
                theirs.write_all(&(a.len() as u32).to_ne_bytes()).unwrap();
                theirs.write_all(a.as_bytes()).unwrap();
            }
        });
        let r = talk(&mut ours, "ada", password.into(), &["iterum-session"]);
        drop(ours);
        greetd.join().unwrap();
        r
    }

    #[test]
    fn logging_in_through_greetd() {
        let secret = json!({"type": "auth_message", "auth_message_type": "secret", "auth_message": "Password:"});
        let ok = json!({"type": "success"});
        let r =
            with_greetd(vec![("create_session", secret.clone()), ("\"hunter2\"", ok.clone()), ("iterum-session", ok.clone())], "hunter2");
        assert_eq!(r, Ok(()));
        // Without a password greetd says yes at once.
        assert_eq!(with_greetd(vec![("create_session", ok.clone()), ("start_session", ok.clone())], ""), Ok(()));
        let no = json!({"type": "error", "error_type": "auth_error", "description": "pam_authenticate: AUTH_ERR"});
        let r = with_greetd(vec![("create_session", secret.clone()), ("\"wrong\"", no.clone()), ("cancel_session", ok.clone())], "wrong");
        assert_eq!(r, Err("That password isn't right.".into()));
        // What the system says is more useful than our own words.
        let info =
            json!({"type": "auth_message", "auth_message_type": "error", "auth_message": "The account is locked (10 minutes left)."});
        let r = with_greetd(vec![("create_session", info), ("null", secret), ("\"x\"", no), ("cancel_session", ok)], "x");
        assert_eq!(r, Err("The account is locked (10 minutes left).".into()));
    }
}
