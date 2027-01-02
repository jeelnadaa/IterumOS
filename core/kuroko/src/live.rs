// SPDX-License-Identifier: GPL-3.0-or-later
//! Talks to models that hear, see and speak in real time (SPEC section 14: "All in one, for talking in real time").
//!
//! One connection stays open. The sound of the microphone goes in as it comes, pictures of the window when something
//! changed in it, and the model answers with sound, words and steps at the same time. This is the way of OpenAI's Realtime,
//! which servers on one's own PC speak as well. Only what is said over the connection is here; what happens then is up to the
//! service.

use serde_json::{Value, json};
use tungstenite::client::IntoClientRequest;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use crate::costs::Usage;
use crate::model::{Secret, Tool};
use crate::oauth::base64;

/// The sound in both directions: mono, 16 bits, so many samples in a second.
pub const RATE: u32 = 24_000;

/// What comes from the model.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// The connection is ready.
    Ready,
    /// The person began to speak. What is being played has to end at once.
    Speaks,
    /// What the person said, so far or all of it.
    Heard {
        text: String,
        done: bool,
    },
    /// More of the answer in words.
    Says(String),
    /// More of it as sound.
    Sound(Vec<u8>),
    /// A step is complete.
    Call {
        id: String,
        name: String,
        input: Value,
    },
    /// An answer is over.
    Turn(Usage),
    Failed(String),
}

fn unbase64(t: &str) -> Vec<u8> {
    let value = |b: u8| match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    };
    let (mut out, mut bits, mut n) = (Vec::with_capacity(t.len() * 3 / 4), 0u32, 0);
    for v in t.bytes().filter_map(value) {
        bits = bits << 6 | u32::from(v);
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    out
}

/// The first message: who it is, what it can use, and how it hears and speaks.
pub fn begin(model: &str, instructions: &str, tools: &[Tool], voice: &str, speaks: bool) -> Value {
    let tools: Vec<Value> =
        tools.iter().map(|t| json!({ "type": "function", "name": t.name, "description": t.about, "parameters": t.input })).collect();
    let pcm = json!({ "type": "audio/pcm", "rate": RATE });
    let mut output = json!({ "format": pcm });
    if !voice.is_empty() {
        output["voice"] = voice.into();
    }
    json!({ "type": "session.update", "session": {
        "type": "realtime",
        "model": model,
        "instructions": instructions,
        "output_modalities": [if speaks { "audio" } else { "text" }],
        "tools": tools,
        "tool_choice": "auto",
        "audio": {
            // The words of the person are needed for the rules: what a task may touch is settled from them alone.
            "input": { "format": pcm, "turn_detection": { "type": "server_vad", "interrupt_response": true }, "transcription": { "model": "gpt-transcribe" } },
            "output": output,
        },
    }})
}

pub fn sound(pcm: &[u8]) -> Value {
    json!({ "type": "input_audio_buffer.append", "audio": base64(pcm) })
}

/// A picture of the window, as something the person shows.
pub fn picture(png: &str) -> Value {
    json!({ "type": "conversation.item.create", "item": { "type": "message", "role": "user", "content": [
        { "type": "input_image", "image_url": format!("data:image/png;base64,{png}"), "detail": "low" }
    ]}})
}

pub fn words(text: &str) -> Value {
    json!({ "type": "conversation.item.create", "item": { "type": "message", "role": "user", "content": [{ "type": "input_text", "text": text }] } })
}

/// What came of a step.
pub fn result(id: &str, text: &str) -> Value {
    json!({ "type": "conversation.item.create", "item": { "type": "function_call_output", "call_id": id, "output": text } })
}

/// It shall go on, such as after the result of a step.
pub fn go_on() -> Value {
    json!({ "type": "response.create" })
}

/// It shall be quiet and do nothing more.
pub fn stop() -> Value {
    json!({ "type": "response.cancel" })
}

/// What a message from the service means. Nothing for the many that only say that all is well.
pub fn read(v: &Value) -> Option<News> {
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    Some(match v["type"].as_str()? {
        "session.updated" => News::Ready,
        "input_audio_buffer.speech_started" => News::Speaks,
        "conversation.item.input_audio_transcription.delta" => News::Heard { text: text("delta"), done: false },
        "conversation.item.input_audio_transcription.completed" => News::Heard { text: text("transcript"), done: true },
        "response.output_text.delta" | "response.output_audio_transcript.delta" => News::Says(text("delta")),
        "response.output_audio.delta" => News::Sound(unbase64(v["delta"].as_str()?)),
        "response.function_call_arguments.done" => {
            let args = v["arguments"].as_str().filter(|t| !t.trim().is_empty()).unwrap_or("{}");
            News::Call { id: text("call_id"), name: text("name"), input: serde_json::from_str(args).unwrap_or(Value::Null) }
        }
        "response.done" => {
            let u = &v["response"]["usage"];
            let n = |k: &str| u[k].as_u64().unwrap_or(0);
            News::Turn(Usage { input: n("input_tokens"), output: n("output_tokens") })
        }
        "error" => News::Failed(v["error"]["message"].as_str().unwrap_or("it has a fault of its own").to_string()),
        _ => return None,
    })
}

/// An open connection.
pub struct Line(WebSocket<MaybeTlsStream<std::net::TcpStream>>);

impl Line {
    /// Connects. `address` is that of the service, such as `https://api.example.org/v1`.
    pub fn open(address: &str, model: &str, secret: &Secret) -> Result<Self, String> {
        let bad = |e: tungstenite::Error| match e {
            tungstenite::Error::Http(r) => format!("The service refused to talk live ({}).", r.status().as_u16()),
            e => format!("The service doesn't answer: {e}"),
        };
        let here = address.replacen("http", "ws", 1);
        let mut r = format!("{}/realtime?model={model}", here.trim_end_matches('/')).into_client_request().map_err(bad)?;
        if !secret.0.is_empty() {
            let v = format!("Bearer {}", secret.0).parse().map_err(|_| "This key can't be right.")?;
            r.headers_mut().insert("authorization", v);
        }
        let (socket, _) = tungstenite::connect(r).map_err(bad)?;
        // Sound has to go out while nothing comes in, so nobody may wait for a message.
        let tcp = match socket.get_ref() {
            MaybeTlsStream::Plain(s) => Some(s),
            MaybeTlsStream::Rustls(s) => Some(&s.sock),
            _ => None,
        };
        tcp.ok_or("This kind of connection isn't known.")?
            .set_read_timeout(Some(std::time::Duration::from_millis(10)))
            .map_err(|e| e.to_string())?;
        Ok(Self(socket))
    }

    pub fn say(&mut self, v: &Value) -> Result<(), String> {
        self.0.send(Message::text(v.to_string())).map_err(|e| format!("The connection broke off: {e}"))
    }

    /// The next message, or nothing if there is none within a hundredth of a second.
    pub fn hear(&mut self) -> Result<Option<News>, String> {
        match self.0.read() {
            Ok(Message::Text(t)) => Ok(serde_json::from_str(&t).ok().and_then(|v: Value| read(&v))),
            Ok(Message::Close(_)) => Err("The service ended the talk.".into()),
            Ok(_) => Ok(None),
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => Ok(None),
            Err(e) => Err(format!("The connection broke off: {e}")),
        }
    }

    pub fn end(mut self) {
        let _ = self.0.close(None);
        let _ = self.0.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_live_model_says_is_understood() {
        let r = |t: &str| read(&serde_json::from_str(t).unwrap());
        assert_eq!(r(r#"{"type":"session.updated"}"#), Some(News::Ready));
        assert_eq!(r(r#"{"type":"response.output_audio.delta","delta":"AQID/w=="}"#), Some(News::Sound(vec![1, 2, 3, 255])));
        assert_eq!(
            r(r#"{"type":"response.function_call_arguments.done","call_id":"c1","name":"press","arguments":"{\"name\":\"Save\"}"}"#),
            Some(News::Call { id: "c1".into(), name: "press".into(), input: json!({ "name": "Save" }) })
        );
        assert_eq!(
            r(r#"{"type":"response.function_call_arguments.done","call_id":"c","name":"look","arguments":""}"#),
            Some(News::Call { id: "c".into(), name: "look".into(), input: json!({}) })
        );
        assert_eq!(
            r(r#"{"type":"response.done","response":{"usage":{"input_tokens":7,"output_tokens":3}}}"#),
            Some(News::Turn(Usage { input: 7, output: 3 }))
        );
        assert_eq!(r(r#"{"type":"error","error":{"message":"too busy"}}"#), Some(News::Failed("too busy".into())));
        assert_eq!(r(r#"{"type":"rate_limits.updated"}"#), None);
    }

    #[test]
    fn it_is_told_who_it_is() {
        let v = begin("m", "You are Kuroko", &crate::brain::tools(true), "", true);
        assert_eq!(v["session"]["audio"]["input"]["format"]["rate"], RATE);
        assert!(v["session"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "see" && t["parameters"]["type"] == "object"));
        assert!(v["session"]["audio"]["output"].get("voice").is_none());
        assert_eq!(unbase64(sound(&[9, 8, 7, 6])["audio"].as_str().unwrap()), [9, 8, 7, 6]);
    }
}
