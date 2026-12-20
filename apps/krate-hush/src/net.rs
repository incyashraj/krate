// The house online: one room on the hub per house code. The hub only
// relays; it numbers the people in the room (1 to 4) and says who came and
// went. The lowest number present is the host: it runs the Keeper, the
// doors, the items and the day, and tells everyone else ten times a second.
// When the host leaves, the next lowest number carries on from the last
// thing it was told.
//
// On a hub that offers it (`best` in its `role`), the hub decides instead:
// it measures everyone's round trip, names the nearest player host when
// play starts and again when a host leaves, and may move a spread-out
// group's house to a room in the middle of them first. Hush only follows:
// `host` says who runs the house, `move` says which room it is in now.
use alloc::string::String;
use alloc::vec::Vec;
use krate::net::ws::{self, WsEvent, WsMessage};

/// The hub's room address; a local hub for tests replaces it at build time
/// (`HUSH_SERVER=ws://127.0.0.1:8787 cargo component build --release`) or
/// per run (`hub=ws://127.0.0.1:8787`).
pub const SERVER: &str = match option_env!("HUSH_SERVER") {
    Some(s) => s,
    None => "wss://hub.krate.tech",
};

#[derive(Clone, PartialEq, Debug)]
pub enum Link {
    Off,
    Connecting,
    Live,
    /// The room already has four people (or two, on a hub not yet updated).
    Full,
    /// Nobody has opened a house with that code.
    NoHouse,
    Failed(String),
}

pub struct Net {
    pub server: String,
    pub code: String,
    handle: Option<u64>,
    pub me: u8,
    /// Who is in the room, by number 1..=4.
    pub present: [bool; 5],
    pub link: Link,
    retry: f32,
    tries: u32,
    pub sent: u32,
    pub received: u32,
    /// The room said it is full before we had a number.
    saw_role: bool,
    /// Joining a friend's house: only if someone opened it.
    join_only: bool,
    /// Ask the hub to place the house and choose the host (`nobest` turns
    /// it off, to measure the old way).
    pub want_best: bool,
    /// The hub offers it.
    pub best: bool,
    /// Who the hub named host, if it did.
    pub lead: Option<u8>,
    /// The room the house moved to (the code people type stays the same).
    room: Option<String>,
    /// Seconds left of a move: the others arrive without a greeting.
    pub moving: f32,
    moved_from: [bool; 5],
    /// Each player's round trip to the room, ms (0: not measured).
    pub rtt: [u16; 5],
    /// The hub has been asked to start play.
    pub asked_play: bool,
}

pub enum Incoming {
    /// From the hub: our number and who is here.
    Role,
    Joined(u8),
    Gone(u8),
    /// From the hub: who runs the house, now play has started.
    Host(u8),
    /// From another player.
    Peer(String),
    /// Bytes from another player (voices).
    Bytes(Vec<u8>),
}

fn json_num(text: &str, key: &str) -> Option<i64> {
    let at = text.find(key)? + key.len();
    let rest = text[at..].trim_start_matches([' ', ':', '"']);
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '-'))
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

fn json_str<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let at = text.find(key)? + key.len();
    let rest = text[at..].trim_start_matches([' ', ':']);
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(&rest[..end])
}

fn json_list(text: &str, key: &str) -> Vec<u8> {
    let Some(at) = text.find(key) else {
        return Vec::new();
    };
    let rest = &text[at + key.len()..];
    let Some(open) = rest.find('[') else {
        return Vec::new();
    };
    let Some(close) = rest.find(']') else {
        return Vec::new();
    };
    if close < open {
        return Vec::new();
    }
    rest[open + 1..close]
        .split(',')
        .filter_map(|s| s.trim().parse().ok())
        .collect()
}

impl Net {
    pub fn new(server: &str) -> Net {
        Net {
            server: String::from(server),
            code: String::new(),
            handle: None,
            me: 1,
            present: [false; 5],
            link: Link::Off,
            retry: 0.0,
            tries: 0,
            sent: 0,
            received: 0,
            saw_role: false,
            join_only: false,
            want_best: true,
            best: false,
            lead: None,
            room: None,
            moving: 0.0,
            moved_from: [false; 5],
            rtt: [0; 5],
            asked_play: false,
        }
    }

    pub fn online(&self) -> bool {
        self.link != Link::Off
    }

    /// The room for a house code (the code people type; the room on the hub
    /// carries the game's name so other games never share it).
    pub fn join(&mut self, code: &str) {
        self.start(code);
        self.join_only = false;
        self.open();
    }

    /// Into a house a friend opened, and only if they did: a code nobody
    /// opened answers `Link::NoHouse` instead of an empty house.
    pub fn join_existing(&mut self, code: &str) {
        self.start(code);
        self.join_only = true;
        self.open();
    }

    fn start(&mut self, code: &str) {
        self.close();
        self.code = String::from(code);
        self.present = [false; 5];
        self.saw_role = false;
        self.tries = 0;
        self.room = None;
        self.lead = None;
        self.best = false;
        self.moving = 0.0;
        self.rtt = [0; 5];
        self.asked_play = false;
    }

    fn open(&mut self) {
        let room = match &self.room {
            Some(r) => r.clone(),
            None => alloc::format!("hush{}", self.code),
        };
        // Back from a drop, or moving with the house: the same number.
        let seat = if self.saw_role {
            alloc::format!("&seat={}", self.me)
        } else {
            String::new()
        };
        let url = alloc::format!(
            "{}/play/{}?seats=4{}{}{}",
            self.server.trim_end_matches('/'),
            room,
            if self.join_only { "&join=1" } else { "" },
            if self.want_best { "&best=1" } else { "" },
            seat
        );
        self.link = Link::Connecting;
        match ws::open(&url) {
            Ok(h) => self.handle = Some(h),
            Err(e) => {
                self.link = Link::Failed(alloc::format!("{e:?}"));
                self.handle = None;
            }
        }
    }

    pub fn close(&mut self) {
        if let Some(h) = self.handle.take() {
            ws::close(h);
        }
        self.link = Link::Off;
        self.present = [false; 5];
    }

    /// The host: the one the hub named, or else the lowest number in the
    /// room.
    pub fn host(&self) -> u8 {
        if !self.online() {
            return self.me;
        }
        if let Some(l) = self.lead {
            if l == self.me || self.present[l as usize] {
                return l;
            }
        }
        (1..=4u8)
            .find(|p| self.present[*p as usize] || *p == self.me)
            .unwrap_or(self.me)
    }

    pub fn is_host(&self) -> bool {
        self.host() == self.me
    }

    /// Ask the hub to start play: it places the house and names the host.
    pub fn ask_play(&mut self) {
        if let (Some(h), true) = (self.handle, self.link == Link::Live) {
            let _ = ws::send(h, WsMessage::Text(String::from("{\"t\":\"hub-play\"}")));
            self.asked_play = true;
        }
    }

    /// My round trip to the host, through the room, ms (0: not known).
    pub fn rtt_to_host(&self) -> u32 {
        let h = self.host();
        if h == self.me {
            return 0;
        }
        let (a, b) = (self.rtt[self.me as usize], self.rtt[h as usize]);
        if a == 0 || b == 0 {
            return 0;
        }
        a as u32 + b as u32
    }

    pub fn count(&self) -> usize {
        (1..=4)
            .filter(|p| self.present[*p] || *p == self.me as usize)
            .count()
    }

    pub fn send(&mut self, text: &str) {
        if self.link != Link::Live {
            return;
        }
        if let Some(h) = self.handle {
            if text.len() <= 8000 && ws::send(h, WsMessage::Text(String::from(text))).is_ok() {
                self.sent += 1;
            }
        }
    }

    /// Bytes to everyone else in the room, under its 8 KB cap.
    pub fn send_bytes(&mut self, bytes: Vec<u8>) {
        if self.link != Link::Live || bytes.len() > 8000 {
            return;
        }
        if let Some(h) = self.handle {
            if ws::send(h, WsMessage::Binary(bytes)).is_ok() {
                self.sent += 1;
            }
        }
    }

    /// Everything that arrived since last time.
    pub fn poll(&mut self, dt: f32) -> Vec<Incoming> {
        let mut out = Vec::new();
        if self.moving > 0.0 {
            self.moving = (self.moving - dt).max(0.0);
        }
        // A dropped connection comes back after a short wait, unless the
        // room was full.
        if self.handle.is_none() {
            if matches!(self.link, Link::Failed(_)) && self.tries < 20 && !self.code.is_empty() {
                self.retry -= dt;
                if self.retry <= 0.0 {
                    self.tries += 1;
                    self.open();
                }
            }
            return out;
        }
        let h = self.handle.unwrap_or(0);
        for _ in 0..64 {
            match ws::poll(h) {
                WsEvent::Pending => break,
                WsEvent::Opened => {
                    self.link = Link::Live;
                    self.tries = 0;
                }
                WsEvent::Message(WsMessage::Text(t)) => {
                    self.received += 1;
                    if t.starts_with('{') {
                        if t.starts_with("{\"t\":\"hub-ping\"") {
                            // The hub measuring us: answer at once.
                            let n = json_num(&t, "\"n\"").unwrap_or(0);
                            let _ = ws::send(
                                h,
                                WsMessage::Text(alloc::format!(
                                    "{{\"t\":\"hub-pong\",\"n\":{}}}",
                                    n
                                )),
                            );
                            if let Some(at) = t.find("\"rtt\"") {
                                let list = &t[at..];
                                for p in 1..=4usize {
                                    let key = alloc::format!("\"{}\"", p);
                                    self.rtt[p] =
                                        json_num(list, &key).unwrap_or(0).clamp(0, 9999) as u16;
                                }
                            }
                            continue;
                        }
                        if t.starts_with("{\"t\":\"move\"") {
                            // The house moved to a room in the middle of us:
                            // over to it, keeping our number.
                            if let Some(to) = json_str(&t, "\"to\"") {
                                if !to.is_empty()
                                    && to.len() <= 32
                                    && to
                                        .bytes()
                                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
                                {
                                    self.room = Some(String::from(to));
                                    self.moving = 8.0;
                                    self.moved_from = self.present;
                                    let _ = ws::close(h);
                                    self.handle = None;
                                    self.open();
                                    break;
                                }
                            }
                            continue;
                        }
                        if t.starts_with("{\"t\":\"host\"") {
                            let p = json_num(&t, "\"p\"").unwrap_or(0) as u8;
                            if (1..=4).contains(&p) {
                                let list = json_list(&t, "\"present\"");
                                if !list.is_empty() {
                                    self.present = [false; 5];
                                    for q in list {
                                        if (1..=4).contains(&q) && q != self.me {
                                            self.present[q as usize] = true;
                                        }
                                    }
                                }
                                if let Some(at) = t.find("\"rtt\"") {
                                    let list = &t[at..];
                                    for q in 1..=4usize {
                                        let key = alloc::format!("\"{}\"", q);
                                        self.rtt[q] =
                                            json_num(list, &key).unwrap_or(0).clamp(0, 9999) as u16;
                                    }
                                }
                                self.lead = Some(p);
                                self.moving = 0.0;
                                out.push(Incoming::Host(p));
                            }
                            continue;
                        }
                        if let Some(hn) = json_num(&t, "\"host\"") {
                            if (1..=4).contains(&hn) {
                                self.lead = Some(hn as u8);
                            }
                        }
                        if t.contains("\"refused\"") && t.contains("no-house") {
                            self.link = Link::NoHouse;
                            self.tries = 99;
                            let _ = ws::close(h);
                            self.handle = None;
                            break;
                        } else if t.contains("\"role\"") {
                            self.me = json_num(&t, "\"p\"").unwrap_or(1).clamp(1, 4) as u8;
                            self.best = t.contains("\"best\"");
                            if !t.contains("\"host\"") {
                                self.lead = None;
                            }
                            // Moving with the house: the others are on their
                            // way too, not gone.
                            self.present = if self.moving > 0.0 {
                                self.moved_from
                            } else {
                                [false; 5]
                            };
                            let list = json_list(&t, "\"present\"");
                            if list.is_empty() {
                                // An older hub: two seats, the other one taken
                                // if anyone else is here.
                                let peers = json_num(&t, "\"peers\"").unwrap_or(0);
                                if peers > 0 {
                                    let other = if self.me == 1 { 2 } else { 1 };
                                    self.present[other] = true;
                                }
                            }
                            for p in list {
                                if (1..=4).contains(&p) && p != self.me {
                                    self.present[p as usize] = true;
                                }
                            }
                            self.saw_role = true;
                            // In the house now: coming back after a drop may
                            // reopen it, as anyone in it could.
                            self.join_only = false;
                            out.push(Incoming::Role);
                        } else if t.contains("\"peer-joined\"") {
                            let p = json_num(&t, "\"p\"").unwrap_or(0) as u8;
                            if (1..=4).contains(&p) && p != self.me {
                                self.present[p as usize] = true;
                                // Someone we came with: no greeting.
                                if !(self.moving > 0.0 && self.moved_from[p as usize]) {
                                    out.push(Incoming::Joined(p));
                                }
                            }
                        } else if t.contains("\"peer-gone\"") {
                            let p = json_num(&t, "\"p\"").unwrap_or(0) as u8;
                            if (1..=4).contains(&p) {
                                self.present[p as usize] = false;
                                out.push(Incoming::Gone(p));
                            }
                        }
                    } else {
                        out.push(Incoming::Peer(t));
                    }
                }
                WsEvent::Message(WsMessage::Binary(b)) => {
                    self.received += 1;
                    out.push(Incoming::Bytes(b));
                }
                WsEvent::Closed | WsEvent::UnknownHandle => {
                    self.handle = None;
                    if self.link != Link::Off && self.link != Link::NoHouse {
                        self.link = Link::Failed(String::from("the connection closed"));
                        self.retry = 1.5;
                    }
                    break;
                }
                WsEvent::Failed(why) => {
                    self.handle = None;
                    if self.link == Link::NoHouse || why.contains("4404") {
                        self.link = Link::NoHouse;
                        self.tries = 99;
                    // A full room answers 409 before the upgrade.
                    } else if !self.saw_role
                        && (why.contains("409") || why.to_ascii_lowercase().contains("full"))
                    {
                        self.link = Link::Full;
                        self.tries = 99;
                    } else {
                        self.link = Link::Failed(why);
                        self.retry = 1.5 + self.tries as f32;
                    }
                    break;
                }
            }
        }
        out
    }
}
