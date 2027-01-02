// SPDX-License-Identifier: GPL-3.0-or-later
//! Talks to language models, on this PC or anywhere: the two ways nearly all services speak, OpenAI's and Anthropic's.
//!
//! Answers are read while they come. As soon as one step is complete it is given on, and the next one may still be on its
//! way.

use std::io::{BufRead, BufReader, Read};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::costs::Usage;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    #[default]
    OpenAi,
    Anthropic,
}

/// A key or a token. It is never printed, also not by accident in a message about something else.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_empty() { "none" } else { "(secret)" })
    }
}

/// Where a model is, and how to talk to it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Service {
    pub name: String,
    pub way: Way,
    /// Up to the version, such as `https://api.example.org/v1`.
    pub address: String,
    pub model: String,
    pub secret: Secret,
    /// The secret is a token from signing in, and not a key.
    pub signed_in: bool,
    pub headers: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Text(String),
    /// A picture as PNG, in base64.
    Picture(String),
    Call {
        id: String,
        name: String,
        input: Value,
    },
    Result {
        id: String,
        text: String,
        failed: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    /// The person and results of steps, or the model.
    pub ours: bool,
    pub parts: Vec<Part>,
}

impl Message {
    pub fn said(text: impl Into<String>) -> Self {
        Self { ours: true, parts: vec![Part::Text(text.into())] }
    }
}

/// Something the model can use, with fixed fields.
#[derive(Clone, Debug, PartialEq)]
pub struct Tool {
    pub name: std::borrow::Cow<'static, str>,
    pub about: String,
    /// JSON schema.
    pub input: Value,
}

/// What comes while the model answers.
#[derive(Clone, Debug, PartialEq)]
pub enum Bit {
    Text(String),
    /// A call is complete, and can be carried out while the rest still comes.
    Call {
        id: String,
        name: String,
        input: Value,
    },
}

/// The whole answer, to send it back with the next question.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Turn {
    pub parts: Vec<Part>,
    pub usage: Usage,
}

fn agent(service: &Service) -> ureq::Agent {
    // A model on this PC may have to be read from the disk first.
    let begins = if service.is_here() { 300 } else { 60 };
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_recv_response(Some(Duration::from_secs(begins)))
        // Redirects could carry the key to somebody else.
        .max_redirects(0)
        .http_status_as_error(false)
        .user_agent("IterumOS")
        .build()
        .into()
}

impl Service {
    /// Whether it runs on this PC, so that nothing leaves it.
    pub fn is_here(&self) -> bool {
        let host = crate::scope::server(&self.address).unwrap_or_default();
        host == "localhost" || host == "127.0.0.1" || self.address.contains("//[::1]")
    }

    /// A key is never sent without encryption, except to this PC.
    pub fn check(&self) -> Result<(), String> {
        if !self.address.starts_with("https://") && !self.is_here() {
            return Err("This address isn't encrypted, so everybody on the way could read along. It has to begin with https://.".into());
        }
        if crate::scope::server(&self.address).is_none() && !self.is_here() {
            return Err("That isn't the address of a server.".into());
        }
        Ok(())
    }

    fn url(&self, path: &str) -> String {
        format!("{}/{path}", self.address.trim_end_matches('/'))
    }

    fn with_headers<B>(&self, mut r: ureq::RequestBuilder<B>) -> ureq::RequestBuilder<B> {
        if !self.secret.0.is_empty() {
            r = match self.way {
                Way::Anthropic if !self.signed_in => r.header("x-api-key", &self.secret.0),
                _ => r.header("authorization", format!("Bearer {}", self.secret.0)),
            };
        }
        if self.way == Way::Anthropic {
            r = r.header("anthropic-version", "2023-06-01");
        }
        for (k, v) in &self.headers {
            r = r.header(k, v);
        }
        r
    }

    /// The models that can be used with this key. Also the way to find out whether it is right.
    pub fn models(&self) -> Result<Vec<String>, String> {
        self.check()?;
        let mut r = self.with_headers(agent(self).get(self.url("models"))).call().map_err(|e| self.no_answer(&e))?;
        let status = r.status().as_u16();
        let text = r.body_mut().with_config().limit(4 << 20).read_to_string().map_err(|e| self.no_answer(&e))?;
        if status >= 300 {
            return Err(self.refused(status, &text));
        }
        let v: Value = serde_json::from_str(&text).map_err(|_| format!("{} doesn't speak this way.", self.name))?;
        let mut all: Vec<String> = v["data"].as_array().into_iter().flatten().filter_map(|m| Some(m["id"].as_str()?.to_string())).collect();
        all.sort();
        Ok(all)
    }

    fn no_answer(&self, e: &ureq::Error) -> String {
        format!("{} doesn't answer: {e}", self.name)
    }

    fn refused(&self, status: u16, text: &str) -> String {
        let said =
            serde_json::from_str::<Value>(text).ok().and_then(|v| v["error"]["message"].as_str().map(String::from)).unwrap_or_default();
        let why = match status {
            401 | 403 => "the key isn't right, or may not do this",
            402 => "the account has no money left",
            404 => "it doesn't know this model or address",
            429 => "it was asked too often, or the limit is reached",
            500.. => "it has a fault of its own at the moment",
            _ => "it didn't accept this",
        };
        // Some services repeat the key in what they say. It must not get into a log that way.
        let said = if self.secret.0.is_empty() { said } else { said.replace(&self.secret.0, "(secret)") };
        format!("{}: {why}. {said}", self.name).trim().to_string()
    }

    /// Asks the model, and gives each bit on as it comes. `on` says whether to go on.
    pub fn think(&self, system: &str, messages: &[Message], tools: &[Tool], on: &mut dyn FnMut(&Bit) -> bool) -> Result<Turn, String> {
        self.check()?;
        let (path, body) = match self.way {
            Way::OpenAi => ("chat/completions", openai_body(&self.model, system, messages, tools)),
            Way::Anthropic => ("messages", anthropic_body(&self.model, system, messages, tools)),
        };
        let body = body.to_string();
        let send = || {
            self.with_headers(agent(self).post(self.url(path)))
                .header("content-type", "application/json")
                .header("accept", "text/event-stream")
                .send(&body)
        };
        // A line that broke before a single word came back is tried once more. Nothing was done yet, so nothing is done twice.
        let mut r = match send() {
            Err(ureq::Error::Io(_)) => send(),
            r => r,
        }
        .map_err(|e| self.no_answer(&e))?;
        let status = r.status().as_u16();
        if status >= 300 {
            let text = r.body_mut().with_config().limit(1 << 20).read_to_string().unwrap_or_default();
            return Err(self.refused(status, &text));
        }
        let reader = r.body_mut().as_reader();
        match self.way {
            Way::OpenAi => read_openai(reader, on),
            Way::Anthropic => read_anthropic(reader, on),
        }
        .map_err(|e| format!("{}: {e}", self.name))
    }
}

/// The sound of the microphone as a file: 16 bits, one channel, 16,000 a second.
pub fn wav(sound: &[u8]) -> Vec<u8> {
    const RATE: u32 = 16_000;
    let size = u32::try_from(sound.len()).unwrap_or(u32::MAX - 36);
    let mut f = b"RIFF".to_vec();
    f.extend((36 + size).to_le_bytes());
    f.extend(b"WAVEfmt ");
    f.extend(16u32.to_le_bytes());
    f.extend([1u16, 1].map(u16::to_le_bytes).concat());
    f.extend([RATE, RATE * 2].map(u32::to_le_bytes).concat());
    f.extend([2u16, 16].map(u16::to_le_bytes).concat());
    f.extend(b"data");
    f.extend(size.to_le_bytes());
    f.extend(sound);
    f
}

/// How sound comes back from [`Service::speak`]: samples in a second.
pub const SPOKEN_RATE: u32 = 24_000;

impl Service {
    /// What was said, in words. `language` helps when it is known, such as `de`.
    pub fn hear(&self, model: &str, sound: &[u8], language: Option<&str>) -> Result<String, String> {
        self.check()?;
        self.has_sound()?;
        // A line that can't be in the sound: nothing else in there begins with so many of these.
        const LINE: &str = "----------------iterum-kuroko-7d1f0c52";
        let mut body = Vec::with_capacity(sound.len() + 1024);
        let fields = [("model", Some(model)), ("response_format", Some("json")), ("language", language)];
        for (k, v) in fields.into_iter().filter_map(|(k, v)| Some((k, v?))) {
            body.extend(format!("--{LINE}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes());
        }
        body.extend(
            format!("--{LINE}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"said.wav\"\r\nContent-Type: audio/wav\r\n\r\n")
                .as_bytes(),
        );
        body.extend(wav(sound));
        body.extend(format!("\r\n--{LINE}--\r\n").as_bytes());
        let r = self.with_headers(agent(self).post(self.url("audio/transcriptions")));
        let mut r =
            r.header("content-type", format!("multipart/form-data; boundary={LINE}")).send(&body[..]).map_err(|e| self.no_answer(&e))?;
        let text = r.body_mut().with_config().limit(1 << 20).read_to_string().map_err(|e| self.no_answer(&e))?;
        if r.status().as_u16() >= 300 {
            return Err(self.refused(r.status().as_u16(), &text));
        }
        let v: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", self.name))?;
        v["text"].as_str().map(|t| t.trim().to_string()).ok_or_else(|| format!("{}: the answer has no text.", self.name))
    }

    /// Reads something out. Gives the sound while it comes: 16 bits, one channel, [`SPOKEN_RATE`].
    pub fn speak(&self, model: &str, voice: &str, text: &str) -> Result<impl std::io::Read + Send + 'static + use<>, String> {
        self.check()?;
        self.has_sound()?;
        // The usual voice has a name there, too, and it has to be said.
        let voice = if voice.is_empty() { "alloy" } else { voice };
        let body = json!({ "model": model, "voice": voice, "input": text, "response_format": "pcm" }).to_string();
        let r = self.with_headers(agent(self).post(self.url("audio/speech"))).header("content-type", "application/json");
        let mut r = r.send(&body).map_err(|e| self.no_answer(&e))?;
        if r.status().as_u16() >= 300 {
            let text = r.body_mut().with_config().limit(1 << 20).read_to_string().unwrap_or_default();
            return Err(self.refused(r.status().as_u16(), &text));
        }
        Ok(r.into_body().into_reader())
    }

    fn has_sound(&self) -> Result<(), String> {
        if self.way == Way::OpenAi { Ok(()) } else { Err(format!("\"{}\" has no models for speech.", self.name)) }
    }
}

fn openai_body(model: &str, system: &str, messages: &[Message], tools: &[Tool]) -> Value {
    let mut all = vec![json!({ "role": "system", "content": system })];
    for m in messages {
        if m.ours {
            // Results are messages of their own there.
            let mut content = vec![];
            for p in &m.parts {
                match p {
                    Part::Result { id, text, .. } => all.push(json!({ "role": "tool", "tool_call_id": id, "content": text })),
                    Part::Text(t) => content.push(json!({ "type": "text", "text": t })),
                    Part::Picture(b) => {
                        content.push(json!({ "type": "image_url", "image_url": { "url": format!("data:image/png;base64,{b}") } }))
                    }
                    Part::Call { .. } => {}
                }
            }
            if !content.is_empty() {
                all.push(json!({ "role": "user", "content": content }));
            }
        } else {
            let text: String = m.parts.iter().filter_map(|p| if let Part::Text(t) = p { Some(t.as_str()) } else { None }).collect();
            let calls: Vec<Value> = m
                .parts
                .iter()
                .filter_map(|p| match p {
                    Part::Call { id, name, input } => {
                        Some(json!({ "id": id, "type": "function", "function": { "name": name, "arguments": input.to_string() } }))
                    }
                    _ => None,
                })
                .collect();
            let mut v = json!({ "role": "assistant", "content": text });
            if !calls.is_empty() {
                v["tool_calls"] = calls.into();
            }
            all.push(v);
        }
    }
    let mut body = json!({ "model": model, "messages": all, "stream": true, "stream_options": { "include_usage": true } });
    if !tools.is_empty() {
        body["tools"] = tools
            .iter()
            .map(|t| json!({ "type": "function", "function": { "name": t.name, "description": t.about, "parameters": t.input } }))
            .collect();
    }
    body
}

fn anthropic_body(model: &str, system: &str, messages: &[Message], tools: &[Tool]) -> Value {
    let all: Vec<Value> = messages
        .iter()
        .map(|m| {
            let content: Vec<Value> = m
                .parts
                .iter()
                .map(|p| match p {
                    Part::Text(t) => json!({ "type": "text", "text": t }),
                    Part::Picture(b) => json!({ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": b } }),
                    Part::Call { id, name, input } => json!({ "type": "tool_use", "id": id, "name": name, "input": input }),
                    Part::Result { id, text, failed } => {
                        json!({ "type": "tool_result", "tool_use_id": id, "content": text, "is_error": failed })
                    }
                })
                .collect();
            json!({ "role": if m.ours { "user" } else { "assistant" }, "content": content })
        })
        .collect();
    // What never changes is kept by the service, so that it needn't read it each time.
    let system = json!([{ "type": "text", "text": system, "cache_control": { "type": "ephemeral" } }]);
    let mut body = json!({ "model": model, "max_tokens": 4096, "system": system, "messages": all, "stream": true });
    if !tools.is_empty() {
        body["tools"] = tools.iter().map(|t| json!({ "name": t.name, "description": t.about, "input_schema": t.input })).collect();
    }
    body
}

/// The data in a stream of events. Each is one line of JSON after `data:`.
fn events(reader: impl Read) -> impl Iterator<Item = Result<Value, String>> {
    BufReader::new(reader).lines().filter_map(|l| {
        let l = match l {
            Ok(l) => l,
            Err(e) => return Some(Err(format!("the connection broke off: {e}"))),
        };
        let data = l.strip_prefix("data:")?.trim();
        if data.is_empty() || data == "[DONE]" {
            return None;
        }
        Some(serde_json::from_str(data).map_err(|_| "it sent something that can't be read".to_string()))
    })
}

fn complete(id: String, name: String, text: &str) -> Result<Part, String> {
    let input =
        if text.trim().is_empty() { json!({}) } else { serde_json::from_str(text).map_err(|_| "a step came broken".to_string())? };
    Ok(Part::Call { id, name, input })
}

fn give(part: &Part, on: &mut dyn FnMut(&Bit) -> bool) -> bool {
    match part {
        Part::Call { id, name, input } => on(&Bit::Call { id: id.clone(), name: name.clone(), input: input.clone() }),
        _ => true,
    }
}

fn read_openai(reader: impl Read, on: &mut dyn FnMut(&Bit) -> bool) -> Result<Turn, String> {
    let (mut turn, mut text) = (Turn::default(), String::new());
    // The call that is being written: its number, id, name and what it has so far.
    let mut open: Option<(u64, String, String, String)> = None;
    for e in events(reader) {
        let e = e?;
        if let Some(m) = e["error"]["message"].as_str() {
            return Err(m.to_string());
        }
        if let Some(u) = e["usage"].as_object() {
            let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
            turn.usage = Usage { input: n("prompt_tokens"), output: n("completion_tokens") };
        }
        let d = &e["choices"][0]["delta"];
        if let Some(t) = d["content"].as_str().filter(|t| !t.is_empty()) {
            text.push_str(t);
            if !on(&Bit::Text(t.into())) {
                return Ok(turn);
            }
        }
        for c in d["tool_calls"].as_array().into_iter().flatten() {
            let n = c["index"].as_u64().unwrap_or(0);
            // The next one begins, so the one before is complete.
            if open.as_ref().is_some_and(|o| o.0 != n)
                && let Some((_, id, name, args)) = open.take()
            {
                let p = complete(id, name, &args)?;
                let go = give(&p, on);
                turn.parts.push(p);
                if !go {
                    return Ok(turn);
                }
            }
            let o = open.get_or_insert_with(|| (n, String::new(), String::new(), String::new()));
            if let Some(id) = c["id"].as_str() {
                o.1 = id.into();
            }
            if let Some(name) = c["function"]["name"].as_str() {
                o.2.push_str(name);
            }
            if let Some(a) = c["function"]["arguments"].as_str() {
                o.3.push_str(a);
            }
        }
    }
    if let Some((n, id, name, args)) = open {
        // Some services on this PC give no number to a call.
        let id = if id.is_empty() { format!("call-{n}") } else { id };
        let p = complete(id, name, &args)?;
        give(&p, on);
        turn.parts.push(p);
    }
    if !text.is_empty() {
        turn.parts.insert(0, Part::Text(text));
    }
    Ok(turn)
}

fn read_anthropic(reader: impl Read, on: &mut dyn FnMut(&Bit) -> bool) -> Result<Turn, String> {
    let (mut turn, mut text) = (Turn::default(), String::new());
    let mut open: Option<(String, String, String)> = None;
    for e in events(reader) {
        let e = e?;
        match e["type"].as_str().unwrap_or_default() {
            "error" => return Err(e["error"]["message"].as_str().unwrap_or("it has a fault of its own").to_string()),
            "message_start" => turn.usage.input = e["message"]["usage"]["input_tokens"].as_u64().unwrap_or(0),
            "message_delta" => turn.usage.output = e["usage"]["output_tokens"].as_u64().unwrap_or(turn.usage.output),
            "content_block_start" if e["content_block"]["type"] == "tool_use" => {
                let s = |k: &str| e["content_block"][k].as_str().unwrap_or_default().to_string();
                open = Some((s("id"), s("name"), String::new()));
            }
            "content_block_delta" => {
                if let Some(t) = e["delta"]["text"].as_str() {
                    text.push_str(t);
                    if !on(&Bit::Text(t.into())) {
                        return Ok(turn);
                    }
                }
                if let (Some(o), Some(t)) = (&mut open, e["delta"]["partial_json"].as_str()) {
                    o.2.push_str(t);
                }
            }
            "content_block_stop" => {
                if !text.is_empty() {
                    turn.parts.push(Part::Text(std::mem::take(&mut text)));
                }
                if let Some((id, name, args)) = open.take() {
                    let p = complete(id, name, &args)?;
                    let go = give(&p, on);
                    turn.parts.push(p);
                    if !go {
                        return Ok(turn);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(turn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_read_while_they_come() {
        let open = "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"lo\"}}]}\n\n\
            data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"a\",\"function\":{\"name\":\"do\",\"arguments\":\"{\\\"act\"}}]}}]}\n\n\
            data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"ion\\\":\\\"close\\\"}\"}}]}}]}\n\n\
            data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":1,\"id\":\"b\",\"function\":{\"name\":\"look\",\"arguments\":\"\"}}]}}]}\n\n\
            data: {\"choices\":[],\"usage\":{\"prompt_tokens\":9,\"completion_tokens\":4}}\n\ndata: [DONE]\n";
        let anthropic = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":9}}}\n\n\
            data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\"}}\n\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello\"}}\n\ndata: {\"type\":\"content_block_stop\"}\n\n\
            data: {\"type\":\"content_block_start\",\"content_block\":{\"type\":\"tool_use\",\"id\":\"a\",\"name\":\"do\"}}\n\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"partial_json\":\"{\\\"action\\\":\"}}\n\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"partial_json\":\"\\\"close\\\"}\"}}\n\ndata: {\"type\":\"content_block_stop\"}\n\n\
            data: {\"type\":\"content_block_start\",\"content_block\":{\"type\":\"tool_use\",\"id\":\"b\",\"name\":\"look\"}}\n\ndata: {\"type\":\"content_block_stop\"}\n\n\
            data: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":4}}\n\n";
        let want = vec![
            Part::Text("Hello".into()),
            Part::Call { id: "a".into(), name: "do".into(), input: json!({ "action": "close" }) },
            Part::Call { id: "b".into(), name: "look".into(), input: json!({}) },
        ];
        for (i, text) in [open, anthropic].into_iter().enumerate() {
            let mut bits = vec![];
            let mut on = |b: &Bit| {
                bits.push(b.clone());
                true
            };
            let t = if i == 0 { read_openai(text.as_bytes(), &mut on) } else { read_anthropic(text.as_bytes(), &mut on) }.unwrap();
            assert_eq!(t, Turn { parts: want.clone(), usage: Usage { input: 9, output: 4 } });
            assert_eq!(bits.iter().filter(|b| matches!(b, Bit::Call { .. })).count(), 2);
            // Stopped in the middle: nothing more is read.
            let mut n = 0;
            let mut once = |_: &Bit| {
                n += 1;
                false
            };
            let _ = if i == 0 { read_openai(text.as_bytes(), &mut once) } else { read_anthropic(text.as_bytes(), &mut once) };
            assert_eq!(n, 1);
        }
        for bad in [
            "data: {broken\n",
            "data: {\"error\":{\"message\":\"too busy\"}}\n",
            "data: {\"type\":\"error\",\"error\":{\"message\":\"too busy\"}}\n",
        ] {
            assert!(read_openai(bad.as_bytes(), &mut |_| true).is_err());
        }
        assert!(
            read_anthropic("data: {\"type\":\"error\",\"error\":{\"message\":\"too busy\"}}\n".as_bytes(), &mut |_| true)
                .unwrap_err()
                .contains("too busy")
        );
    }

    #[test]
    fn a_line_that_breaks_is_tried_once_more_and_not_forever() {
        use std::io::{Read, Write};
        let asks = |broken: usize| {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let s = Service { name: "Mine".into(), address: format!("http://{}/v1", l.local_addr().unwrap()), ..Service::default() };
            let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let n = calls.clone();
            std::thread::spawn(move || {
                for c in l.incoming() {
                    let mut c = c.unwrap();
                    let _ = c.read(&mut [0; 65536]);
                    if n.fetch_add(1, std::sync::atomic::Ordering::SeqCst) >= broken {
                        let text = "data: {\"choices\":[{\"delta\":{\"content\":\"Hello\"}}]}\n\ndata: [DONE]\n\n";
                        let _ = write!(c, "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}", text.len());
                    }
                }
            });
            let r = s.think("", &[Message::said("Hello")], &[], &mut |_| true);
            (r, calls.load(std::sync::atomic::Ordering::SeqCst))
        };
        let (r, n) = asks(1);
        assert_eq!((r.unwrap().parts, n), (vec![Part::Text("Hello".into())], 2));
        let (r, n) = asks(9);
        assert!(r.unwrap_err().contains("doesn't answer"));
        assert_eq!(n, 2);
    }

    #[test]
    fn sound_becomes_a_file_that_others_can_read() {
        let f = wav(&[1, 0, 2, 0]);
        assert_eq!((&f[..4], &f[8..16], f.len()), (&b"RIFF"[..], &b"WAVEfmt "[..], 48));
        let n = |i: usize| u32::from_le_bytes(f[i..i + 4].try_into().unwrap());
        assert_eq!((n(4), n(24), n(28), n(40)), (40, 16_000, 32_000, 4));
        let s = Service { way: Way::Anthropic, address: "https://example.org".into(), name: "A".into(), ..Service::default() };
        assert!(s.hear("m", &[], None).unwrap_err().contains("no models for speech"));
    }

    #[test]
    fn a_key_is_never_shown_and_never_sent_in_the_open() {
        let s = Service {
            name: "Mine".into(),
            address: "http://example.org/v1".into(),
            secret: Secret("sk-very-secret".into()),
            ..Service::default()
        };
        assert!(!format!("{s:?}").contains("very-secret"));
        assert!(s.check().unwrap_err().contains("https"));
        assert!(!s.refused(401, "{\"error\":{\"message\":\"Wrong key sk-very-secret\"}}").contains("very-secret"));
        for here in ["http://localhost:11434/v1", "http://127.0.0.1:8080", "http://[::1]:1234/v1"] {
            assert!(Service { address: here.into(), ..s.clone() }.check().is_ok(), "{here}");
        }
        assert!(Service { address: "http://localhost.evil.org".into(), ..s.clone() }.check().is_err());
        assert!(Service { address: "https://localhost@evil.org".into(), ..s }.check().is_err());
    }
}
