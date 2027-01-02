// SPDX-License-Identifier: GPL-3.0-or-later
//! Tools from other programs, such as a calendar, over MCP (Model Context Protocol).
//!
//! A program is started and talked to over its input and output, or it is reached by its address. What it offers is given to
//! the model as more tools. What it answers was written by somebody else, like a page.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// The version of the protocol that is asked for. Older servers answer with theirs, and what is used here is in all of them.
const VERSION: &str = "2025-06-18";
/// A calendar in the cloud may need a while.
const WAITS: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub name: String,
    pub about: String,
    pub input: Value,
}

enum Way {
    Program { child: Child, input: ChildStdin, answers: Receiver<Value> },
    Address { url: String, session: Option<String>, agent: ureq::Agent },
}

pub struct Tools {
    way: Way,
    next: u64,
    pub offers: Vec<Offer>,
}

impl Drop for Tools {
    fn drop(&mut self) {
        if let Way::Program { child, .. } = &mut self.way {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Splits a command as a shell does, without anything else that a shell does.
pub fn split(line: &str) -> Vec<String> {
    let (mut out, mut now, mut quote, mut any) = (vec![], String::new(), None, false);
    let mut c = line.chars();
    while let Some(x) = c.next() {
        match (x, quote) {
            (q, Some(w)) if q == w => quote = None,
            ('\\', Some('"') | None) => now.extend(c.next()),
            (x, Some(_)) => now.push(x),
            ('"' | '\'', None) => (quote, any) = (Some(x), true),
            (x, None) if x.is_whitespace() => {
                if any || !now.is_empty() {
                    out.push(std::mem::take(&mut now));
                }
                any = false;
            }
            (x, None) => now.push(x),
        }
    }
    if any || !now.is_empty() {
        out.push(now);
    }
    out
}

impl Tools {
    /// Starts or reaches it, and asks what it offers.
    pub fn open(from: &str) -> Result<Self, String> {
        let way = if from.starts_with("https://") || from.starts_with("http://") {
            let here = crate::scope::server(from).is_some_and(|h| h == "localhost" || h == "127.0.0.1");
            if !here && !from.starts_with("https://") {
                return Err("This address isn't encrypted, so everybody on the way could read along. It has to begin with https://.".into());
            }
            let agent = ureq::Agent::config_builder()
                .timeout_global(Some(WAITS))
                .max_redirects(0)
                .http_status_as_error(false)
                .user_agent("IterumOS")
                .build()
                .into();
            Way::Address { url: from.into(), session: None, agent }
        } else {
            let words = split(from);
            let (program, args) = words.split_first().ok_or("There is no command.")?;
            let mut child = Command::new(program)
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("{program}: {e}"))?;
            let (input, output) = (child.stdin.take().ok_or("It has no input.")?, child.stdout.take().ok_or("It has no output.")?);
            let (give, answers) = channel();
            std::thread::spawn(move || {
                for l in BufReader::new(output).lines().map_while(Result::ok) {
                    // Some print a greeting first.
                    if let Ok(v) = serde_json::from_str(&l)
                        && give.send(v).is_err()
                    {
                        return;
                    }
                }
            });
            Way::Program { child, input, answers }
        };
        let mut me = Self { way, next: 1, offers: vec![] };
        me.ask(
            "initialize",
            json!({ "protocolVersion": VERSION, "capabilities": {}, "clientInfo": { "name": "Kuroko", "version": "1" } }),
        )?;
        me.tell("notifications/initialized")?;
        let mut from = Value::Null;
        // A long list comes in pages. Nobody needs more tools than this, and a model gets worse with each.
        while me.offers.len() < 64 {
            let v = me.ask("tools/list", if from.is_null() { json!({}) } else { json!({ "cursor": from }) })?;
            for t in v["tools"].as_array().into_iter().flatten() {
                let Some(name) = t["name"].as_str() else { continue };
                // Services take only such names.
                if name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') && name.len() <= 48 {
                    let about: String = t["description"].as_str().unwrap_or_default().chars().take(600).collect();
                    let input =
                        if t["inputSchema"].is_object() { t["inputSchema"].clone() } else { json!({ "type": "object", "properties": {} }) };
                    me.offers.push(Offer { name: name.into(), about, input });
                }
            }
            from = v["nextCursor"].clone();
            if from.is_null() {
                break;
            }
        }
        Ok(me)
    }

    fn tell(&mut self, method: &str) -> Result<(), String> {
        self.send(&json!({ "jsonrpc": "2.0", "method": method })).map(|_| ())
    }

    fn ask(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next;
        self.next += 1;
        let first = self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        let answer = match (&self.way, first) {
            (_, Some(v)) => v,
            (Way::Program { answers, .. }, None) => {
                let end = Instant::now() + WAITS;
                loop {
                    let v = answers
                        .recv_timeout(end.saturating_duration_since(Instant::now()))
                        .map_err(|_| "It doesn't answer.".to_string())?;
                    // Notes about what it does come in between.
                    if v["id"] == id {
                        break v;
                    }
                }
            }
            (Way::Address { .. }, None) => return Err("It doesn't answer.".into()),
        };
        if let Some(e) = answer["error"]["message"].as_str() {
            return Err(e.to_string());
        }
        Ok(answer["result"].clone())
    }

    /// Sends a message. Over an address the answer comes at once.
    fn send(&mut self, v: &Value) -> Result<Option<Value>, String> {
        match &mut self.way {
            Way::Program { input, .. } => {
                input
                    .write_all(format!("{v}\n").as_bytes())
                    .and_then(|()| input.flush())
                    .map_err(|_| "It isn't there any more.".to_string())?;
                Ok(None)
            }
            Way::Address { url, session, agent } => {
                let mut r = agent
                    .post(url.as_str())
                    .header("content-type", "application/json")
                    .header("accept", "application/json, text/event-stream")
                    .header("mcp-protocol-version", VERSION);
                if let Some(s) = session {
                    r = r.header("mcp-session-id", s.as_str());
                }
                let mut r = r.send(v.to_string()).map_err(|e| format!("It doesn't answer: {e}"))?;
                if let Some(s) = r.headers().get("mcp-session-id").and_then(|s| s.to_str().ok()) {
                    *session = Some(s.to_string());
                }
                let status = r.status().as_u16();
                let text = r.body_mut().with_config().limit(4 << 20).read_to_string().map_err(|e| format!("It doesn't answer: {e}"))?;
                if status >= 300 {
                    return Err(format!("It refused ({status})."));
                }
                // As one piece of JSON, or as a stream of events with the answer among them.
                let all = std::iter::once(text.as_str())
                    .chain(text.lines().filter_map(|l| l.strip_prefix("data:")))
                    .filter_map(|t| serde_json::from_str::<Value>(t.trim()).ok());
                Ok(all.into_iter().find(|x| x["id"] == v["id"] && !v["id"].is_null()))
            }
        }
    }

    /// Uses one of its tools. What comes back is text.
    pub fn call(&mut self, name: &str, input: &Value) -> Result<String, String> {
        /// More than this helps no model.
        const MOST: usize = 20_000;
        let v = self.ask("tools/call", json!({ "name": name, "arguments": input }))?;
        let text: Vec<&str> = v["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()).collect();
        let text: String = text.join("\n").chars().take(MOST).collect();
        if v["isError"] == true { Err(text) } else { Ok(text) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_split_as_a_shell_does() {
        assert_eq!(split(r#"npx  -y "my server" --dir '/home/a b' a\ b """#), ["npx", "-y", "my server", "--dir", "/home/a b", "a b", ""]);
        assert!(split("  ").is_empty());
        // Nothing of it is carried out.
        assert_eq!(split("a; rm -rf $HOME"), ["a;", "rm", "-rf", "$HOME"]);
    }

    /// A little server, written for the shell.
    #[test]
    #[cfg(unix)]
    fn a_program_offers_tools_and_uses_them() {
        let server = r#"sh -c 'echo hello; while read -r l; do id=$(echo "$l" | sed "s/.*\"id\":\([0-9]*\).*/\1/"); case "$l" in
            *initialize\"*) echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{}}";;
            *tools/list*) echo "{\"jsonrpc\":\"2.0\",\"method\":\"note\"}"; echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"tools\":[{\"name\":\"today\",\"description\":\"What is on today\"},{\"name\":\"bad name\"}]}}";;
            *fails*) echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"isError\":true,\"content\":[{\"type\":\"text\",\"text\":\"no such day\"}]}}";;
            *tools/call*) echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"Dentist at 9\"}]}}";; esac; done'"#;
        let mut t = Tools::open(server).unwrap();
        assert_eq!(t.offers.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(), ["today"]);
        assert_eq!(t.call("today", &json!({})).unwrap(), "Dentist at 9");
        assert_eq!(t.call("today", &json!({ "day": "fails" })).unwrap_err(), "no such day");
        assert!(Tools::open("/no/such/program").is_err());
        assert!(Tools::open("http://example.org/mcp").err().unwrap().contains("https"));
    }
}
