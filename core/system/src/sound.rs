// SPDX-License-Identifier: GPL-3.0-or-later
//! Speakers, microphones and the programs that use them (SPEC section 4, "Devices and everyday settings").
//!
//! It talks to PipeWire through the tools that come with it. They stay the same between versions,
//! while its library would tie us to one.

use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

type Done<T = ()> = Result<T, String>;

/// The largest volume. Above 100 % sound gets louder than it was recorded, and may crackle.
pub const LOUDEST: u32 = 150;
/// The name of the output that plays on several others.
const TOGETHER: &str = "iterum-together";
/// The microphone without noise, and the output that belongs to it and that nobody needs.
const CLEAN: &str = "iterum-clean";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Way {
    #[default]
    Output,
    Input,
}

/// A plug or a mode of a device, such as headphones or speakers.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Port {
    pub name: String,
    pub label: String,
    /// Something is plugged in, as far as the PC can tell.
    pub plugged: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Device {
    /// Stays the same when it is unplugged and plugged in again.
    pub name: String,
    pub label: String,
    pub way: Way,
    /// New sound goes here.
    pub standard: bool,
    pub volume: u32,
    /// -100 is only left, 100 only right.
    pub balance: i32,
    pub muted: bool,
    pub ports: Vec<Port>,
    pub port: String,
    /// `usb`, `bluetooth`, `pci`, or empty.
    pub bus: String,
    /// New each time it is plugged in.
    #[serde(skip)]
    pub serial: u32,
}

/// A program that plays or records.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Stream {
    pub id: u32,
    pub way: Way,
    pub program: String,
    pub what: String,
    pub volume: u32,
    pub muted: bool,
    /// The device it uses now.
    pub device: String,
    /// It has its own device and doesn't follow the standard one.
    pub own_device: bool,
    #[serde(skip)]
    node: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Sound {
    pub devices: Vec<Device>,
    pub streams: Vec<Stream>,
}

#[derive(Deserialize)]
struct Info {
    #[serde(default)]
    default_sink_name: String,
    #[serde(default)]
    default_source_name: String,
}

#[derive(Deserialize)]
struct RawPort {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    availability: String,
}

/// A sink, a source, or a program's stream: they look nearly the same.
#[derive(Deserialize)]
struct Raw {
    index: u32,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    mute: bool,
    #[serde(default)]
    volume: BTreeMap<String, RawVolume>,
    #[serde(default)]
    balance: f64,
    #[serde(default)]
    ports: Vec<RawPort>,
    active_port: Option<String>,
    sink: Option<u32>,
    source: Option<u32>,
    #[serde(default)]
    properties: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct RawVolume {
    value: f64,
}

impl Raw {
    fn volume(&self) -> u32 {
        let most = self.volume.values().map(|v| v.value).fold(0.0, f64::max);
        (most / 655.36).round() as u32
    }

    fn property(&self, k: &str) -> &str {
        self.properties.get(k).map_or("", String::as_str)
    }
}

fn tool(program: &str, args: &[&str]) -> Done<String> {
    let o = Command::new(program).args(args).env("LC_ALL", "C").stdin(Stdio::null()).output().map_err(|e| format!("{program}: {e}"))?;
    if o.status.success() {
        return Ok(String::from_utf8_lossy(&o.stdout).into_owned());
    }
    let why = String::from_utf8_lossy(&o.stderr);
    Err(if why.contains("Connection") { "The sound system isn't running.".into() } else { why.trim().to_string() })
}

fn json<T: serde::de::DeserializeOwned>(args: &[&str]) -> Done<T> {
    let text = tool("pactl", &[&["--format=json"], args].concat())?;
    serde_json::from_str(&text).map_err(|e| format!("The answer of the sound system can't be read: {e}"))
}

fn devices(raw: Vec<Raw>, way: Way, standard: &str) -> Vec<Device> {
    raw.into_iter()
        // What a speaker plays can also be recorded. That isn't a microphone.
        .filter(|r| way == Way::Output || (r.property("device.class") != "monitor" && !r.name.ends_with(".monitor")))
        .filter(|r| r.name == CLEAN || !r.name.starts_with(CLEAN))
        .map(|r| Device {
            standard: r.name == standard,
            label: if r.description.is_empty() || r.description == "(null)" { r.name.clone() } else { r.description.clone() },
            way,
            volume: r.volume(),
            balance: (r.balance * 100.0).round() as i32,
            muted: r.mute,
            port: r.active_port.clone().unwrap_or_default(),
            bus: r.property("device.bus").to_string(),
            serial: r.index,
            ports: r
                .ports
                .into_iter()
                .map(|p| Port { plugged: p.availability != "not available", label: p.description, name: p.name })
                .collect(),
            name: r.name,
        })
        .collect()
}

fn streams(raw: Vec<Raw>, way: Way, devices: &[Device], own: &[String]) -> Vec<Stream> {
    raw.into_iter()
        // Volume meters listen too, but nobody means them.
        .filter(|r| r.property("media.name") != "Peak detect" && r.property("node.name") != "iterum-level")
        .filter(|r| {
            ![TOGETHER, CLEAN, "echo-cancel"].iter().any(|n| r.property("node.name").contains(n) || r.property("media.name").contains(n))
        })
        .filter_map(|r| {
            let to = r.sink.or(r.source)?;
            let first = |keys: &[&str]| keys.iter().map(|k| r.property(k)).find(|v| !v.is_empty()).unwrap_or("").to_string();
            Some(Stream {
                id: r.index,
                way,
                program: first(&["application.name", "node.name", "application.process.binary"]),
                what: first(&["media.name"]),
                volume: r.volume(),
                muted: r.mute,
                device: devices.iter().find(|d| d.serial == to && d.way == way).map(|d| d.name.clone()).unwrap_or_default(),
                own_device: own.iter().any(|o| o == r.property("object.id")),
                node: r.property("object.id").to_string(),
            })
        })
        .collect()
}

/// The objects that were sent to one device, from the list `pw-metadata` prints.
fn sent(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| l.contains("key:'target.object'") && !l.contains("value:'-1'"))
        .filter_map(|l| l.split("id:").nth(1)?.split_whitespace().next().map(String::from))
        .collect()
}

impl Sound {
    /// Only the devices, which is quicker.
    pub fn devices() -> Done<Vec<Device>> {
        let info: Info = json(&["info"])?;
        let mut all = devices(json(&["list", "sinks"])?, Way::Output, &info.default_sink_name);
        all.extend(devices(json(&["list", "sources"])?, Way::Input, &info.default_source_name));
        Ok(all)
    }

    pub fn read() -> Done<Self> {
        let all = Self::devices()?;
        let own = sent(&tool("pw-metadata", &[]).unwrap_or_default());
        let mut s = streams(json(&["list", "sink-inputs"])?, Way::Output, &all, &own);
        s.extend(streams(json(&["list", "source-outputs"])?, Way::Input, &all, &own));
        Ok(Self { devices: all, streams: s })
    }

    pub fn of(&self, way: Way) -> impl Iterator<Item = &Device> {
        self.devices.iter().filter(move |d| d.way == way)
    }

    /// By its exact name, its number in the list, or a part of what is shown.
    pub fn find(&self, way: Way, what: &str) -> Done<&Device> {
        let small = what.to_lowercase();
        if let Some(d) = self.of(way).find(|d| d.name == what || d.label.to_lowercase() == small) {
            return Ok(d);
        }
        if let Some(d) = what.parse::<usize>().ok().and_then(|n| self.of(way).nth(n.checked_sub(1)?)) {
            return Ok(d);
        }
        let hits: Vec<&Device> = self.of(way).filter(|d| d.label.to_lowercase().contains(&small)).collect();
        match hits.as_slice() {
            [one] => Ok(one),
            [] => Err(format!("There is no device called \"{what}\". See: iterumctl sound")),
            many => Err(format!("\"{what}\" could be: {}", many.iter().map(|d| d.label.as_str()).collect::<Vec<_>>().join(", "))),
        }
    }

    pub fn stream(&self, id: u32) -> Done<&Stream> {
        self.streams.iter().find(|s| s.id == id).ok_or_else(|| format!("No program with the number {id} plays or records now."))
    }
}

impl Way {
    fn kind(self) -> &'static str {
        if self == Self::Output { "sink" } else { "source" }
    }

    fn stream(self) -> &'static str {
        if self == Self::Output { "sink-input" } else { "source-output" }
    }
}

impl Device {
    /// Makes it the standard device. What plays moves along, unless it has its own device.
    pub fn choose(&self) -> Done {
        tool("pactl", &[&format!("set-default-{}", self.way.kind()), &self.name]).map(drop)
    }

    pub fn set_volume(&self, percent: u32) -> Done {
        let set = format!("set-{}-volume", self.way.kind());
        if self.balance != 0 {
            // One value for both sides would put the balance back in the middle.
            let [l, r] = sides(percent.min(LOUDEST), self.balance);
            return tool("pactl", &[&set, &self.name, &l, &r]).map(drop);
        }
        tool("pactl", &[&set, &self.name, &format!("{}%", percent.min(LOUDEST))]).map(drop)
    }

    /// `None` switches it.
    pub fn mute(&self, on: Option<bool>) -> Done {
        tool("pactl", &[&format!("set-{}-mute", self.way.kind()), &self.name, word(on)]).map(drop)
    }

    pub fn set_port(&self, port: &str) -> Done {
        if !self.ports.iter().any(|p| p.name == port) {
            return Err(format!("{} has no \"{port}\".", self.label));
        }
        tool("pactl", &[&format!("set-{}-port", self.way.kind()), &self.name, port]).map(drop)
    }

    /// Louder on one side: -100 to 100.
    pub fn set_balance(&self, balance: i32) -> Done {
        let [l, r] = sides(self.volume, balance);
        tool("pactl", &[&format!("set-{}-volume", self.way.kind()), &self.name, &l, &r])
            .map(drop)
            .map_err(|e| if e.contains("volume") { format!("{} has only one side.", self.label) } else { e })
    }

    /// Plays a short tone here, first left, then right.
    pub fn test(&self) -> Done {
        let mut c = Command::new("pacat")
            .args(["--playback", "--format=s16le", "--rate=48000", "--channels=2", "--client-name=IterumOS", "--stream-name=Test"])
            .arg(format!("--device={}", self.name))
            .stdin(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("pacat: {e}"))?;
        c.stdin.take().ok_or("pacat takes no sound")?.write_all(&tone()).map_err(|e| e.to_string())?;
        let ok = c.wait().map_err(|e| e.to_string())?.success();
        if ok { Ok(()) } else { Err(format!("{} can't play.", self.label)) }
    }
}

impl Stream {
    /// Sends this program to one device, or `None` to follow the standard one again.
    /// The sound system remembers it for the next time the program plays.
    pub fn send(&self, to: Option<&Device>) -> Done {
        match to {
            Some(d) if d.way != self.way => Err(format!("{} can't be used for that.", d.label)),
            Some(d) => tool("pw-metadata", &[&self.node, "target.object", &d.serial.to_string(), "Spa:Id"]).map(drop),
            None => {
                tool("pw-metadata", &["-d", &self.node, "target.object"])?;
                tool("pw-metadata", &["-d", &self.node, "target.node"]).map(drop)
            }
        }
    }

    pub fn set_volume(&self, percent: u32) -> Done {
        let v = format!("{}%", percent.min(LOUDEST));
        tool("pactl", &[&format!("set-{}-volume", self.way.stream()), &self.id.to_string(), &v]).map(drop)
    }

    pub fn mute(&self, on: Option<bool>) -> Done {
        tool("pactl", &[&format!("set-{}-mute", self.way.stream()), &self.id.to_string(), word(on)]).map(drop)
    }
}

/// The volume of the left and the right side.
fn sides(volume: u32, balance: i32) -> [String; 2] {
    let b = f64::from(balance.clamp(-100, 100)) / 100.0;
    [1.0 - b, 1.0 + b].map(|k: f64| format!("{}%", (f64::from(volume) * k.clamp(0.0, 1.0)).round()))
}

fn word(on: Option<bool>) -> &'static str {
    match on {
        Some(true) => "1",
        Some(false) => "0",
        None => "toggle",
    }
}

/// Does what the settings say: at login, when a device arrives that was missing then, and when somebody
/// changed the file. Returns whether everything is as wanted, else a device is still missing.
///
/// `choose` makes the result the standard device. At login the sound system remembers that itself, and
/// somebody may have chosen another one since.
pub fn restore(without_noise: bool, joined: &[String], choose: bool) -> Done<bool> {
    let s = Sound { devices: Sound::devices()?, streams: vec![] };
    let mut all = true;
    let now = joined_now()?;
    // A name that fits nothing belongs to a device that isn't there.
    let wanted: Vec<&Device> = joined.iter().filter_map(|n| s.find(Way::Output, n).ok()).collect();
    if joined.len() < 2 {
        if now.is_some() {
            together(&[])?;
        }
    } else if wanted.len() < joined.len() {
        all = false;
    } else if now.is_none_or(|n| !wanted.iter().map(|d| &d.name).eq(n.iter())) {
        let d = join(&wanted)?;
        if choose {
            d.choose()?;
        }
    }
    let clean_now = s.of(Way::Input).any(is_clean);
    if !without_noise {
        if clean_now {
            clean(None)?;
        }
    } else if !clean_now {
        match s.of(Way::Input).find(|d| d.standard) {
            Some(m) => {
                let d = without_noise_of(m)?;
                if choose {
                    d.choose()?;
                }
            }
            None => all = false,
        }
    }
    Ok(all)
}

/// Whether an output is the one that plays on several others.
pub fn is_together(d: &Device) -> bool {
    d.name == TOGETHER
}

/// The outputs that play together now.
fn joined_now() -> Done<Option<Vec<String>>> {
    let modules = tool("pactl", &["list", "short", "modules"])?;
    Ok(modules.lines().find(|l| l.contains(TOGETHER)).map(slaves))
}

fn slaves(line: &str) -> Vec<String> {
    let names = line.split("slaves=").nth(1).and_then(|n| n.split_whitespace().next()).unwrap_or_default();
    names.split(',').filter(|n| !n.is_empty()).map(String::from).collect()
}

/// Plays the same sound on all of these. Fewer than two turns it off.
pub fn together(devices: &[&Device]) -> Done {
    if devices.len() < 2 { apart() } else { join(devices)?.choose() }
}

fn apart() -> Done {
    for line in tool("pactl", &["list", "short", "modules"])?.lines().filter(|l| l.contains(TOGETHER)) {
        tool("pactl", &["unload-module", line.split_whitespace().next().unwrap_or("")])?;
    }
    Ok(())
}

fn join(devices: &[&Device]) -> Done<Device> {
    apart()?;
    if devices.iter().any(|d| d.way == Way::Input || d.name == TOGETHER) {
        return Err("Only speakers and headphones can play together.".into());
    }
    let names: Vec<&str> = devices.iter().map(|d| d.name.as_str()).collect();
    let labels: Vec<&str> = devices.iter().map(|d| d.label.as_str()).collect();
    // The name is shown in every list. Quotes would end it early.
    let label = labels.join(" + ").replace(['"', '\'', '\\'], "");
    tool(
        "pactl",
        &[
            "load-module",
            "module-combine-sink",
            &format!("sink_name={TOGETHER}"),
            &format!("slaves={}", names.join(",")),
            &format!("sink_properties='device.description=\"{label}\"'"),
        ],
    )?;
    // It needs a moment to appear.
    for _ in 0..40 {
        if let Some(d) = Sound::devices()?.into_iter().find(is_together) {
            return Ok(d);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Err("The devices can't play together.".into())
}

/// Takes steady noise such as fans and hum out of a microphone. A second microphone appears that has
/// only the voice, and becomes the standard one. `None` turns it off and goes back to the first.
///
/// PipeWire does the work with WebRTC, the same way browsers clean up calls.
pub fn clean(microphone: Option<&Device>) -> Done {
    let mut before = None;
    for line in tool("pactl", &["list", "short", "modules"])?.lines().filter(|l| l.contains(CLEAN)) {
        before = line.split("source_master=").nth(1).and_then(|m| m.split_whitespace().next()).map(String::from);
        tool("pactl", &["unload-module", line.split_whitespace().next().unwrap_or("")])?;
    }
    let Some(m) = microphone else {
        // Else the sound system chooses any microphone.
        return match before {
            Some(b) => tool("pactl", &["set-default-source", &b]).map(drop),
            None => Ok(()),
        };
    };
    without_noise_of(m)?.choose()
}

fn without_noise_of(m: &Device) -> Done<Device> {
    if m.way == Way::Output || m.name == CLEAN {
        return Err("Only a microphone can be cleaned of noise.".into());
    }
    let label = m.label.replace(['"', '\'', '\\'], "");
    tool(
        "pactl",
        &[
            "load-module",
            "module-echo-cancel",
            "aec_method=webrtc",
            "aec_args=\"webrtc.noise_suppression=true webrtc.high_pass_filter=true webrtc.gain_control=false\"",
            &format!("source_name={CLEAN}"),
            &format!("sink_name={CLEAN}-out"),
            &format!("source_master={}", m.name),
            &format!("source_properties='device.description=\"{label} ({})\"'", "without noise"),
        ],
    )?;
    for _ in 0..40 {
        if let Some(d) = Sound::devices()?.into_iter().find(is_clean) {
            return Ok(d);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Err("The noise can't be removed from this microphone.".into())
}

/// Whether a microphone is the one without noise.
pub fn is_clean(d: &Device) -> bool {
    d.name == CLEAN
}

/// Listens to a microphone and tells how loud it is, from 0 to 1, ten times a second.
/// Ends when `tell` says `false`. Nothing is kept.
pub fn listen(name: &str, mut tell: impl FnMut(f64) -> bool) -> Done {
    use std::io::Read;
    let mut c = Command::new("pacat")
        .args(["--record", "--raw", "--format=s16le", "--rate=8000", "--channels=1", "--latency-msec=50", "--client-name=iterum-level"])
        .args(["--property=node.name=iterum-level", &format!("--device={name}")])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("pacat: {e}"))?;
    let mut out = c.stdout.take().ok_or("pacat gives no sound")?;
    let mut part = [0u8; 1600];
    while out.read_exact(&mut part).is_ok() {
        let most = part.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b).unsigned_abs()).max().unwrap_or(0);
        if !tell(level(most)) {
            break;
        }
    }
    let _ = c.kill();
    let _ = c.wait();
    Ok(())
}

/// Ears hear in steps, so quiet speech already moves the bar.
fn level(most: u16) -> f64 {
    if most == 0 { 0.0 } else { ((20.0 * (f64::from(most) / 32768.0).log10() + 60.0) / 60.0).clamp(0.0, 1.0) }
}

/// Two soft notes, one on each side. 16 bit, two sides, 48 000 a second.
fn tone() -> Vec<u8> {
    let long = 48_000 * 2 / 5;
    let mut out = Vec::with_capacity(long * 8);
    for (side, high) in [(0, 440.0), (1, 660.0)] {
        for i in 0..long {
            let t = i as f64 / 48_000.0;
            let soft = (std::f64::consts::PI * i as f64 / long as f64).sin();
            let v = ((t * high * std::f64::consts::TAU).sin() * soft * 9000.0) as i16;
            for s in 0..2 {
                out.extend_from_slice(&(if s == side { v } else { 0 }).to_le_bytes());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_that_ears_agree_with() {
        assert_eq!(level(0), 0.0);
        assert_eq!(level(32768), 1.0);
        assert!(level(1) < 0.01 && level(330) > 0.3 && level(3300) > 0.6, "{} {}", level(330), level(3300));
    }

    /// Shortened from what a real laptop and a real server print.
    fn some() -> Sound {
        let sinks = r#"[
          {"index":50,"name":"alsa_output.pci-0000_00_1f.3.analog-stereo","description":"Built-in Audio","mute":false,"balance":-0.25,
           "volume":{"front-left":{"value":65536,"value_percent":"100%"},"front-right":{"value":49152}},
           "ports":[{"name":"analog-output-speaker","description":"Speakers","availability":"availability unknown"},{"name":"analog-output-headphones","description":"Headphones","availability":"not available"}],
           "active_port":"analog-output-speaker","properties":{"device.bus":"pci"}},
          {"index":61,"name":"bluez_output.AA","description":"Headset","mute":true,"volume":{"mono":{"value":19661}},"active_port":null,"properties":{"device.bus":"bluetooth"}},
          {"index":62,"name":"usb","description":"USB Headset","active_port":null}]"#;
        let sources = r#"[
          {"index":50,"name":"alsa_output.pci-0000_00_1f.3.analog-stereo.monitor","description":"Monitor of Built-in Audio","active_port":null,"properties":{"device.class":"monitor"}},
          {"index":51,"name":"mic","description":"(null)","active_port":null}]"#;
        let inputs = r#"[
          {"index":71,"sink":61,"mute":false,"volume":{"front-left":{"value":32768}},"active_port":null,"properties":{"application.name":"Player","media.name":"A song","object.id":"60"}},
          {"index":72,"sink":50,"active_port":null,"properties":{"media.name":"Peak detect"}}]"#;
        let read = |t: &str| serde_json::from_str::<Vec<Raw>>(t).unwrap();
        let mut all = devices(read(sinks), Way::Output, "bluez_output.AA");
        all.extend(devices(read(sources), Way::Input, "mic"));
        let own = sent(
            "Found \"default\" metadata 40\nupdate: id:0 key:'default.audio.sink' value:'{}' type:''\nupdate: id:60 key:'target.object' value:'61' type:'Spa:Id'\nupdate: id:7 key:'target.object' value:'-1' type:'Spa:Id'\n",
        );
        assert_eq!(own, ["60"]);
        let s = streams(read(inputs), Way::Output, &all, &own);
        Sound { devices: all, streams: s }
    }

    #[test]
    fn reads_devices_and_programs() {
        let s = some();
        let names: Vec<_> = s.devices.iter().map(|d| (d.label.as_str(), d.way, d.standard, d.volume, d.muted)).collect();
        assert_eq!(
            names,
            [
                ("Built-in Audio", Way::Output, false, 100, false),
                ("Headset", Way::Output, true, 30, true),
                ("USB Headset", Way::Output, false, 0, false),
                ("mic", Way::Input, true, 0, false)
            ]
        );
        assert_eq!(s.devices[0].balance, -25);
        assert_eq!(s.devices[0].ports.iter().map(|p| p.plugged).collect::<Vec<_>>(), [true, false]);
        assert_eq!(s.streams.len(), 1, "a volume meter isn't a program");
        let p = &s.streams[0];
        assert_eq!(
            (p.program.as_str(), p.what.as_str(), p.volume, p.device.as_str(), p.own_device),
            ("Player", "A song", 50, "bluez_output.AA", true)
        );
    }

    #[test]
    fn finds_devices_as_people_name_them() {
        let s = some();
        let name = |w: &str| s.find(Way::Output, w).map(|d| d.name.as_str());
        assert_eq!(name("bluez_output.AA"), Ok("bluez_output.AA"));
        assert_eq!(name("headset"), Ok("bluez_output.AA"), "a complete name wins over a part");
        assert_eq!(name("built"), Ok("alsa_output.pci-0000_00_1f.3.analog-stereo"));
        assert_eq!(name("3"), Ok("usb"));
        assert!(name("0").is_err() && name("9").is_err());
        assert!(name("ead").unwrap_err().contains("Headset, USB Headset"));
        assert!(s.find(Way::Input, "usb").is_err(), "a speaker isn't a microphone");
    }

    #[test]
    fn balance_makes_one_side_quieter() {
        assert_eq!(sides(80, 0), ["80%", "80%"]);
        assert_eq!(sides(80, 50), ["40%", "80%"]);
        assert_eq!(sides(50, -100), ["50%", "0%"]);
    }

    #[test]
    fn reads_which_outputs_play_together() {
        let line = "536870916\tmodule-combine-sink\tsink_name=iterum-together slaves=alsa_output.usb,bluez_output.AA sink_properties='x'\t";
        assert_eq!(slaves(line), ["alsa_output.usb", "bluez_output.AA"]);
        assert!(slaves("1\tmodule-combine-sink\tsink_name=iterum-together").is_empty());
    }

    #[test]
    fn the_test_tone_is_first_left_then_right() {
        let t = tone();
        let loud = |from: usize, side: usize| {
            t[from..from + t.len() / 2].chunks(4).map(|c| i64::from(i16::from_le_bytes([c[side * 2], c[side * 2 + 1]])).abs()).max()
        };
        assert!(loud(0, 0) > Some(8000) && loud(0, 1) == Some(0));
        assert!(loud(t.len() / 2, 1) > Some(8000) && loud(t.len() / 2, 0) == Some(0));
    }
}
