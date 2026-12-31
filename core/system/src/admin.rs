// SPDX-License-Identifier: GPL-3.0-or-later
//! Talks to the part of polkit that checks the administrator's password.
//!
//! Only that part, which runs as root, ever decides. We pass on what the user typed and hear yes or
//! no. The lines are those of polkit 128, `src/polkitagent/polkitagenthelper-pam.c`: we send the
//! user's name and the code of the request, it asks, we answer.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};

const SOCKET: &str = "/run/polkit/agent-helper.socket";
/// Older versions of polkit have a program with special rights instead.
const HELPER: &str = "/usr/lib/polkit-1/polkit-agent-helper-1";
/// More than any question it has. A line without an end would fill the memory.
const LONGEST: u64 = 16 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    /// It wants to know something. `hidden` when it shouldn't be seen, as a password.
    Question {
        text: String,
        hidden: bool,
    },
    /// Such as "Place your finger on the reader".
    Note(String),
    Problem(String),
    /// The end: whether it was right.
    Done(bool),
}

/// One attempt. Dropping it ends the attempt.
pub struct Attempt {
    answers: Sender<String>,
    stop: Option<UnixStream>,
    child: Option<Child>,
}

impl Attempt {
    pub fn answer(&self, text: &str) {
        let _ = self.answers.send(text.to_string());
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        if let Some(s) = &self.stop {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
        if let Some(c) = &mut self.child {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// Begins an attempt. `tell` hears what happens, in another thread. The last thing is always [`News::Done`].
pub fn begin(user: &str, cookie: &str, tell: impl Fn(News) + Send + 'static) -> Result<Attempt, String> {
    // Either would let a name or code run into the next line.
    if [user, cookie].iter().any(|t| t.is_empty() || t.contains(['\n', '\0'])) {
        return Err("The request isn't valid.".into());
    }
    // Another place is for tests. It gives nobody more rights: polkit only believes its own helper.
    let place = std::env::var("ITERUM_POLKIT_SOCKET").unwrap_or_else(|_| SOCKET.into());
    let (answers, wait) = channel();
    if let Ok(s) = UnixStream::connect(&place) {
        let copy = |s: &UnixStream| s.try_clone().map_err(|e| e.to_string());
        let (input, stop) = (copy(&s)?, copy(&s)?);
        let first = format!("{user}\n{cookie}\n");
        std::thread::spawn(move || talk(s, input, &first, &wait, tell));
        return Ok(Attempt { answers, stop: Some(stop), child: None });
    }
    let mut c = Command::new(HELPER)
        .arg(user)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("The password can't be checked: {e}"))?;
    let (Some(input), Some(output)) = (c.stdin.take(), c.stdout.take()) else { return Err("The password can't be checked.".into()) };
    let first = format!("{cookie}\n");
    std::thread::spawn(move || talk(output, input, &first, &wait, tell));
    Ok(Attempt { answers, stop: None, child: Some(c) })
}

fn talk(from: impl Read, mut to: impl Write, first: &str, answers: &Receiver<String>, tell: impl Fn(News)) {
    let mut right = false;
    if to.write_all(first.as_bytes()).and_then(|()| to.flush()).is_ok() {
        let mut from = BufReader::new(from);
        loop {
            let mut line = String::new();
            let read = from.by_ref().take(LONGEST).read_line(&mut line);
            if !read.is_ok_and(|n| n > 0) || !line.ends_with('\n') {
                break;
            }
            match understand(line.trim_end_matches('\n')) {
                Some(News::Done(yes)) => {
                    right = yes;
                    break;
                }
                Some(q @ News::Question { .. }) => {
                    tell(q);
                    // Ends when the attempt is dropped.
                    let Ok(answer) = answers.recv() else { break };
                    // A second line would answer the next question.
                    let answer = answer.split('\n').next().unwrap_or("").to_string();
                    if to.write_all(format!("{answer}\n").as_bytes()).and_then(|()| to.flush()).is_err() {
                        break;
                    }
                }
                Some(other) => tell(other),
                None => {}
            }
        }
    }
    tell(News::Done(right));
}

fn understand(line: &str) -> Option<News> {
    let line = plain(line);
    let line = line.trim_end_matches('\n');
    let after = |word: &str| line.strip_prefix(word).map(|r| r.trim().to_string());
    if let Some(text) = after("PAM_PROMPT_ECHO_OFF ") {
        return Some(News::Question { text, hidden: true });
    }
    if let Some(text) = after("PAM_PROMPT_ECHO_ON ") {
        return Some(News::Question { text, hidden: false });
    }
    if let Some(t) = after("PAM_ERROR_MSG ") {
        return Some(News::Problem(t));
    }
    if let Some(t) = after("PAM_TEXT_INFO ") {
        return Some(News::Note(t));
    }
    match line {
        "SUCCESS" => Some(News::Done(true)),
        "FAILURE" => Some(News::Done(false)),
        _ => None,
    }
}

/// Takes back what `g_strescape` did: `\n`, `\t`, `\"`, `\\`, and bytes such as `\303`.
fn plain(text: &str) -> String {
    let mut out = Vec::new();
    let mut b = text.bytes().peekable();
    while let Some(c) = b.next() {
        if c != b'\\' {
            out.push(c);
            continue;
        }
        match b.next() {
            Some(b'n') => out.push(b'\n'),
            Some(b't') => out.push(b'\t'),
            Some(b'r') => out.push(b'\r'),
            Some(d @ b'0'..=b'7') => {
                let mut n = u32::from(d - b'0');
                for _ in 0..2 {
                    if let Some(d @ b'0'..=b'7') = b.peek().copied() {
                        n = n * 8 + u32::from(d - b'0');
                        b.next();
                    }
                }
                out.push(n as u8);
            }
            Some(o) => out.push(o),
            None => {}
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The name of a user by number, from the system's list.
pub fn user_name(uid: u32) -> Option<String> {
    find_user(&std::fs::read_to_string("/etc/passwd").ok()?, uid)
}

fn find_user(text: &str, uid: u32) -> Option<String> {
    text.lines().find_map(|l| {
        let f: Vec<&str> = l.split(':').collect();
        (f.get(2)?.parse() == Ok(uid)).then(|| f[0].to_string())
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[test]
    fn lines_are_understood() {
        let q = |t: &str, hidden| Some(News::Question { text: t.into(), hidden });
        assert_eq!(understand("PAM_PROMPT_ECHO_OFF Password: "), q("Password:", true));
        assert_eq!(understand("PAM_PROMPT_ECHO_ON Code: "), q("Code:", false));
        assert_eq!(understand("PAM_TEXT_INFO Finger auf den Leser\\n"), Some(News::Note("Finger auf den Leser".into())));
        assert_eq!(understand("PAM_ERROR_MSG Pr\\303\\274fung"), Some(News::Problem("Prüfung".into())));
        assert_eq!((understand("SUCCESS"), understand("FAILURE")), (Some(News::Done(true)), Some(News::Done(false))));
        // Only the exact word lets someone in.
        for l in ["SUCCESSFUL", " SUCCESS", "success", "", "PAM_TEXT_INFO"] {
            assert!(!matches!(understand(l), Some(News::Done(_))), "{l:?}");
        }
    }

    /// The other side of the talk, as polkit has it.
    fn attempt(script: &[u8], answers: &[&str]) -> (Vec<News>, String) {
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        let input = ours.try_clone().unwrap();
        let (tx, rx) = channel();
        for a in answers {
            tx.send((*a).to_string()).unwrap();
        }
        theirs.write_all(script).unwrap();
        theirs.shutdown(std::net::Shutdown::Write).unwrap();
        let seen = Arc::new(Mutex::new(vec![]));
        let s = seen.clone();
        talk(ours, input, "ada\ncode\n", &rx, move |n| s.lock().unwrap().push(n));
        let mut sent = String::new();
        theirs.read_to_string(&mut sent).unwrap();
        (seen.lock().unwrap().clone(), sent)
    }

    #[test]
    fn a_talk_ends_with_the_answer_of_the_other_side() {
        let (news, sent) = attempt(b"PAM_PROMPT_ECHO_OFF Password: \nSUCCESS\n", &["secret\nsecond line"]);
        assert_eq!(news.last(), Some(&News::Done(true)));
        assert_eq!(sent, "ada\ncode\nsecret\n");
        let (news, _) = attempt(b"PAM_PROMPT_ECHO_OFF Password: \nPAM_ERROR_MSG no\nFAILURE\nSUCCESS\n", &["wrong"]);
        assert_eq!(news[1..], [News::Problem("no".into()), News::Done(false)], "nothing after the end counts");
        // Whatever goes wrong on the way is a no.
        for script in [&b""[..], b"PAM_PROMPT_ECHO_OFF Password: ", b"SUCCESS", b"\xff\xfe\n"] {
            assert_eq!(attempt(script, &["x"]).0, [News::Done(false)], "{script:?}");
        }
    }

    #[test]
    fn a_request_can_not_bring_lines_of_its_own() {
        assert!(begin("ada\nroot", "c", |_| ()).is_err());
        assert!(begin("ada", "c\nSUCCESS", |_| ()).is_err());
        assert!(begin("", "c", |_| ()).is_err());
    }

    #[test]
    fn users_have_names() {
        let t = "root:x:0:0::/root:/bin/bash\nada:x:1000:1000:Ada:/home/ada:/bin/bash\nbroken\n";
        assert_eq!((find_user(t, 1000), find_user(t, 0), find_user(t, 7)), (Some("ada".into()), Some("root".into()), None));
    }
}
