// SPDX-License-Identifier: GPL-3.0-or-later
//! How programs reach the internet, where a school or a company wants it to go through a server of its own.

use iterum_schema::{Choice, Component};

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxyHow {
    /// Straight to the internet.
    Off,
    /// Through the server named below.
    Address,
    /// A file says which server to take for which page. Browsers follow it; some other programs can't.
    Script,
}

/// A server that everything to the internet goes through. Schools and companies give you its address. Most home networks have none.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "System", title = "Proxy")]
pub struct Proxy {
    /// Whether a server is used, and how it is found.
    #[setting(default = ProxyHow::Off, title = "Use")]
    pub how: ProxyHow,
    /// The server, such as `proxy.example.org:8080`. In front of it `http://` or `socks5://`, if it isn't the usual kind.
    #[setting(default = "")]
    pub address: String,
    /// Where the file is, such as `https://example.org/proxy.pac`.
    #[setting(default = "")]
    pub script: String,
    /// What is reached without it. `*.example.org` stands for everything there.
    #[setting(node = "except", default = vec!["localhost".to_string(), "127.0.0.0/8".to_string(), "::1".to_string(), "*.local".to_string()])]
    pub except: Vec<String>,
}

/// Seeing and using this PC from another one, with any program for VNC. Off until you switch it on.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "System", title = "This PC from another one")]
pub struct Remote {
    /// Lets others in who know the password. Settings or `iterumctl remote password` sets it.
    #[setting(default = false)]
    pub enabled: bool,
    /// The others see the screen, but can't click or type.
    #[setting(default = false)]
    pub only_look: bool,
    /// Where it listens. `0.0.0.0` is every network, `127.0.0.1` only this PC, such as for a tunnel through SSH.
    #[setting(default = "0.0.0.0", suggest = "0.0.0.0|127.0.0.1", advanced)]
    pub address: String,
}

/// The parts of an address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub socks: bool,
    pub host: String,
    pub port: u16,
}

impl Server {
    /// Reads `[http://|socks5://]HOST:PORT`. What doesn't fit is refused with the reason.
    pub fn parse(t: &str) -> Result<Self, String> {
        let t = t.trim();
        let (kind, rest) = t.split_once("://").unwrap_or(("http", t));
        let socks = match kind {
            "http" | "https" => false,
            "socks5" | "socks5h" | "socks" => true,
            _ => return Err(format!("\"{kind}\" is no kind of proxy. There are http and socks5.")),
        };
        let rest = rest.trim_end_matches('/');
        // It would stand in a file that anybody may read, and in the list of processes.
        if rest.contains('@') {
            return Err("A name and password don't belong into the address. The server asks for them.".into());
        }
        let (host, port) = rest.rsplit_once(':').ok_or("The number behind the colon is missing, such as :8080.")?;
        let host = host.trim_matches(|c| c == '[' || c == ']');
        if host.is_empty() || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b)) {
            return Err(format!("\"{host}\" is no name of a server."));
        }
        let port = port.parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(|| format!("\"{port}\" is no number from 1 to 65535."))?;
        Ok(Self { socks, host: host.into(), port })
    }

    pub fn url(&self) -> String {
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        // With the h, the server also looks up the names, as it has to where nothing else gets out.
        format!("{}://{host}:{}", if self.socks { "socks5h" } else { "http" }, self.port)
    }
}

/// What programs look for, in both ways of writing.
pub const PROXY_WORDS: [&str; 8] =
    ["http_proxy", "https_proxy", "all_proxy", "no_proxy", "HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY"];

impl Proxy {
    /// The server, if one is used.
    pub fn server(&self) -> Option<Server> {
        (self.how == ProxyHow::Address).then(|| Server::parse(&self.address).ok()).flatten()
    }

    /// For programs that look into their environment, as most without a window do. Empty when there is no server.
    pub fn environment(&self) -> Vec<(&'static str, String)> {
        let Some(s) = self.server() else { return vec![] };
        let url = s.url();
        // Here a star isn't known. A name stands for everything below it.
        let but = self.except.iter().map(|e| e.trim_start_matches("*.")).collect::<Vec<_>>().join(",");
        let all = [&url, &url, &url, &but];
        PROXY_WORDS.iter().zip(all.iter().cycle()).map(|(w, v)| (*w, v.to_string())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_read_and_mistakes_explained() {
        let s = |t: &str| Server::parse(t).map(|s| s.url());
        assert_eq!(s("proxy.example.org:8080").unwrap(), "http://proxy.example.org:8080");
        assert_eq!(s(" http://10.0.0.1:3128/ ").unwrap(), "http://10.0.0.1:3128");
        assert_eq!(s("socks5://[::1]:1080").unwrap(), "socks5h://[::1]:1080");
        for (bad, why) in [
            ("proxy", "missing"),
            ("proxy:0", "no number"),
            ("proxy:99999", "no number"),
            ("ftp://a:1", "no kind"),
            ("http://me:secret@a:1", "don't belong"),
            (":80", "no name"),
            ("a b:80", "no name"),
            ("a;rm:80", "no name"),
        ] {
            assert!(s(bad).is_err_and(|e| e.contains(why)), "{bad}");
        }
    }

    #[test]
    fn programs_are_told_only_when_there_is_one() {
        let mut p = Proxy { address: "a:1".into(), ..Proxy::default() };
        assert!(p.environment().is_empty(), "off");
        p.how = ProxyHow::Address;
        let e = p.environment();
        assert!(e.contains(&("https_proxy", "http://a:1".into())) && e.contains(&("NO_PROXY", "localhost,127.0.0.0/8,::1,local".into())));
        p.address = "nonsense".into();
        assert!(p.environment().is_empty(), "better none than a wrong one");
    }
}
