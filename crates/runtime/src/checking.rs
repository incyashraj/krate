//! What stays still while Krate checks an app or takes its picture (K-1657).
//!
//! A check presses the app's buttons to see that they work. A real lamp, lock
//! or register behind one must not move for that, so a change to something on
//! the person's own network, or plugged into this computer, is answered with
//! an error in place of being sent. Reading goes, and so does what the app
//! says to itself and to a service far away.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, ToSocketAddrs as _};

use crate::uapi_dispatch::{HttpMethod, HttpRequest};

#[derive(Default)]
pub(crate) struct Checking {
    on: bool,
    /// Where each open connection goes.
    lines: HashMap<u64, (String, u16)>,
    /// The web sockets that go somewhere near.
    near_ws: HashSet<u64>,
}

impl Checking {
    pub(crate) fn new(on: bool) -> Self {
        Self {
            on,
            ..Self::default()
        }
    }

    pub(crate) fn is_on(&self) -> bool {
        self.on
    }

    /// What the app hears in place of changing something near.
    pub(crate) fn held(&self, near: impl FnOnce() -> bool) -> Option<String> {
        (self.on && near()).then(|| {
            "Krate is checking this app, so nothing real was changed. It works when a person \
             uses it"
                .to_string()
        })
    }

    pub(crate) fn request(&self, req: &HttpRequest) -> Option<String> {
        self.held(|| !only_reads(req) && is_near(host_of(&req.url)))
    }

    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn connected(&mut self, line: u64, host: &str, port: u16) {
        if self.on {
            self.lines.insert(line, (host.to_string(), port));
        }
    }

    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn goes_to(&self, line: u64) -> Option<(&str, u16)> {
        self.lines.get(&line).map(|(host, port)| (&**host, *port))
    }

    pub(crate) fn opened_ws(&mut self, ws: u64, url: &str) {
        if self.on && is_near(host_of(url)) {
            self.near_ws.insert(ws);
        }
    }

    pub(crate) fn ws(&self, ws: u64) -> Option<String> {
        self.held(|| self.near_ws.contains(&ws))
    }
}

/// Whether these bytes are one Modbus request that only reads.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn reads_registers(bytes: &[u8]) -> bool {
    matches!(bytes, [_, _, 0, 0, 0, 6, _, 1..=4, _, _, _, _])
}

fn only_reads(req: &HttpRequest) -> bool {
    matches!(req.method, HttpMethod::Get | HttpMethod::Head)
        && req.body.is_empty()
        && !req
            .headers
            .iter()
            .any(|h| h.name.to_ascii_lowercase().contains("method"))
}

fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let end = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
    let at = rest[..end]
        .rsplit_once('@')
        .map_or(&rest[..end], |(_, at)| at);
    match (at.starts_with('['), at.find(']')) {
        (true, Some(close)) => &at[..=close],
        _ => at.rsplit_once(':').map_or(at, |(host, _)| host),
    }
}

/// Whether this address is on the person's own network, where machines are.
/// A name is looked up: a public one can stand for the box in the next room.
pub(crate) fn is_near(host: &str) -> bool {
    let bare = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if let Ok(ip) = bare.parse::<IpAddr>() {
        return is_near_ip(ip);
    }
    let local = !bare.contains('.')
        || [
            ".local",
            ".lan",
            ".home.arpa",
            ".internal",
            ".localhost",
            ".home",
        ]
        .iter()
        .any(|end| bare.ends_with(end));
    local
        || (bare.as_str(), 0)
            .to_socket_addrs()
            .is_ok_and(|mut found| found.any(|at| is_near_ip(at.ip())))
}

fn is_near_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let shared = ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]);
            // 0.0.0.0 is no address to go to, and gets to this computer.
            ip.is_private()
                || ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_link_local()
                || shared
        }
        IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
            Some(four) => is_near_ip(four.into()),
            None => {
                let top = ip.segments()[0];
                ip.is_loopback()
                    || ip.is_unspecified()
                    || top & 0xFE00 == 0xFC00
                    || top & 0xFFC0 == 0xFE80
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn near_is_the_house_and_this_computer() {
        for near in [
            "127.0.0.1",
            "192.168.1.20",
            "10.0.0.4",
            "[::1]",
            "[fe80::1]",
            "homeassistant.local",
            "hub",
            "0.0.0.0",
        ] {
            assert!(is_near(near), "{near}");
        }
        assert!(!is_near("93.184.216.34") && !is_near("[2606:2800::1]"));
        assert_eq!(host_of("http://a@192.168.1.2:80/x"), "192.168.1.2");
        assert_eq!(host_of("ws://[::1]:9/x"), "[::1]");
    }

    #[test]
    fn only_a_register_read_is_a_read() {
        assert!(reads_registers(&[0, 1, 0, 0, 0, 6, 1, 3, 0, 12, 0, 2]));
        assert!(!reads_registers(&[0, 1, 0, 0, 0, 6, 1, 6, 0, 12, 0, 65]));
        assert!(!reads_registers(b"AT+OFF\r\n"));
    }
}
