// What happens in the house: the items and where they are, the locks, the
// doors, the day, and the Keeper -- who walks, listens, looks, chases and
// carries people back to bed. One machine (the host) runs all of it; the
// others send what their player does and draw what the host says.
use crate::house::*;
use crate::math::*;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::f32::consts::{FRAC_PI_2, PI, TAU};
use krate::prelude::*;

// ---- items ----------------------------------------------------------------------

pub const PADLOCK_KEY: u8 = 0;
pub const CUTTERS: u8 = 1;
pub const HAMMER: u8 = 2;
pub const FUSE: u8 = 3;
pub const CELLAR_KEY: u8 = 4;
pub const HOOK: u8 = 5;
pub const CAR_KEY: u8 = 6;
pub const FUEL: u8 = 7;
pub const BOTTLE: u8 = 8;
pub const BATTERY: u8 = 9;
pub const CROWBAR: u8 = 10;
/// One flare in it; a hit puts him down for about a minute, and the bang
/// wakes the whole house.
pub const FLARE_GUN: u8 = 11;
/// The spare cartridge, hidden somewhere else.
pub const FLARE: u8 = 12;
/// Three bursts; in his face from arm's length he reels for a while.
pub const SPRAY: u8 = 13;
/// Her tune: wound, he stands and listens. Once a night.
pub const MUSIC_BOX: u8 = 14;
/// Rose's doll, laid on her coffin. It belongs in her bed.
pub const DOLL: u8 = 15;
/// A torn piece of Elias's chalk map. Three make it whole; taken, it goes
/// into the map everyone shares, not into a hand.
pub const MAP_PIECE: u8 = 16;
pub const KINDS: usize = 17;
/// Seconds into each night the chapel bell strikes twelve (every night
/// starts at two minutes to midnight).
pub const MIDNIGHT: f32 = 120.0;
/// How long the whole chalk map shows everyone after the bell.
pub const MAP_LIVE: f32 = 45.0;
/// Her tune's first phrase on the piano's keys (C D E F G A B = 1..7):
/// E G B A G.
pub const TUNE: u16 = 35765;
/// Seconds two levers may be apart and still open the cart gate.
pub const LEVER_WINDOW: f32 = 3.0;

/// What a weapon does to him, in seconds.
pub const FLARE_DOWN: f32 = 60.0;
pub const SPRAY_REEL: f32 = 15.0;
pub const TUNE_LISTEN: f32 = 8.0;

pub const ITEM_NAMES: [&str; KINDS] = [
    "BRASS KEY",
    "BOLT CUTTERS",
    "HAMMER",
    "FUSE",
    "CELLAR KEY",
    "HOOK POLE",
    "CAR KEY",
    "PETROL CAN",
    "GLASS BOTTLE",
    "BATTERY",
    "CROWBAR",
    "FLARE GUN",
    "FLARE",
    "SPRAY CAN",
    "MUSIC BOX",
    "ROSE'S DOLL",
    "TORN MAP",
];

pub const ITEM_HINTS: [&str; KINDS] = [
    "IT FITS A PADLOCK",
    "THEY WOULD CUT A CHAIN",
    "FOR PULLING NAILS",
    "A FUSE BOX IS MISSING ONE",
    "OLD AND HEAVY. FOR A DOOR DOWNSTAIRS",
    "LONG ENOUGH TO REACH A CEILING",
    "FOR AN OLD CAR",
    "STILL HALF FULL",
    "THROW IT TO MAKE A NOISE ELSEWHERE",
    "FOR YOUR TORCH",
    "STRONG ENOUGH TO PRISE BOARDS",
    "ONE SHOT. IT PUTS HIM DOWN FOR A MINUTE. VERY LOUD",
    "A CARTRIDGE. IT FITS A FLARE GUN",
    "WASP SPRAY. IN HIS FACE, FROM ARM'S LENGTH",
    "HER TUNE. HE STOPS TO LISTEN. ONCE A NIGHT",
    "HER DOLL. IT BELONGS IN HER BED",
    "A PIECE OF A CHALK MAP. THREE MAKE IT WHOLE",
];

/// Which item kinds each instance is, in order.
pub const INSTANCES: [u8; 22] = [
    PADLOCK_KEY,
    CUTTERS,
    HAMMER,
    FUSE,
    CELLAR_KEY,
    HOOK,
    CAR_KEY,
    FUEL,
    BOTTLE,
    BOTTLE,
    BATTERY,
    BATTERY,
    BATTERY,
    CROWBAR,
    FLARE_GUN,
    FLARE,
    SPRAY,
    MUSIC_BOX,
    DOLL,
    MAP_PIECE,
    MAP_PIECE,
    MAP_PIECE,
];

/// How many uses a fresh one of each kind holds.
pub fn full_charges(kind: u8) -> u8 {
    match kind {
        FLARE_GUN => 1,
        SPRAY => 3,
        MUSIC_BOX => 1,
        _ => 0,
    }
}

#[derive(Clone, Copy)]
pub struct ItemState {
    pub kind: u8,
    pub pos: V3,
    /// 0 lying somewhere, 1..=4 held by that player.
    pub holder: u8,
    pub gone: bool,
    pub flying: bool,
    pub vel: V3,
    /// Locked away until it opens (the safe; the flare gun's tin box).
    pub in_safe: bool,
    /// Shots, bursts or windings left.
    pub charges: u8,
}

// ---- the house's state flags --------------------------------------------------------

pub const F_PADLOCK: u32 = 1 << 0;
pub const F_CHAIN: u32 = 1 << 1;
pub const F_PLANK: u32 = 1 << 2;
pub const F_KEYPAD: u32 = 1 << 3;
pub const F_POWER: u32 = 1 << 4;
pub const F_SAFE: u32 = 1 << 5;
pub const F_FUELED: u32 = 1 << 6;
pub const F_IGNITION: u32 = 1 << 7;
pub const F_GARAGE: u32 = 1 << 8;
pub const F_HATCH: u32 = 1 << 9;
pub const F_BOARDS: u32 = 1 << 10;
pub const F_CELLAR: u32 = 1 << 11;
pub const F_LAMP_DEAD: u32 = 1 << 12;
pub const F_LOST: u32 = 1 << 13;
pub const F_TV: u32 = 1 << 14;
/// The tin box in the garage, prised open.
pub const F_FLAREBOX: u32 = 1 << 15;
/// The bricks across the old passage from the basement to the crypt, broken.
pub const F_TUNNEL: u32 = 1 << 16;
/// The bar across the back door, lifted from the yard.
pub const F_BACKBAR: u32 = 1 << 17;
/// The gate's dial set right: the gate stands open.
pub const F_GATE: u32 = 1 << 18;
/// The hall clock set to her hour: its case stands open.
pub const F_CLOCK: u32 = 1 << 19;
/// The nails pulled from the dumbwaiter's hatch upstairs.
pub const F_DUMB: u32 = 1 << 21;
/// The cart gate's two levers pulled together: it stands open.
pub const F_LEVERS: u32 = 1 << 22;
/// Her doll is in her bed.
pub const F_DOLLBED: u32 = 1 << 23;
/// Her tune played on the piano with her doll in her bed: she sleeps.
pub const F_REST: u32 = 1 << 24;

/// Doors the house opens and shuts by its own rules, never by a plain push.
pub fn special_door(i: usize) -> bool {
    [
        D_FRONT, D_BASEMENT, D_CUPBOARD, D_GARAGE, D_TUNNEL, D_BACKDOOR, D_GATE, D_SLAB, D_CART,
    ]
    .iter()
    .any(|d| *d as usize == i)
}

pub const FRONT_LOCKS: u32 = F_PADLOCK | F_CHAIN | F_PLANK | F_KEYPAD;

// ---- events every machine plays --------------------------------------------------------

pub const EV_DOOR_OPEN: u8 = 1;
pub const EV_DOOR_CLOSE: u8 = 2;
pub const EV_DOOR_SLAM: u8 = 3;
pub const EV_PICKUP: u8 = 4;
pub const EV_DROP: u8 = 5;
pub const EV_SHATTER: u8 = 6;
pub const EV_VASE: u8 = 7;
pub const EV_UNLOCK: u8 = 8;
pub const EV_CHAIN: u8 = 9;
pub const EV_PRY: u8 = 10;
pub const EV_BEEP_OK: u8 = 11;
pub const EV_BEEP_BAD: u8 = 12;
pub const EV_POWER: u8 = 13;
pub const EV_GARAGE: u8 = 14;
pub const EV_CAR: u8 = 15;
pub const EV_SPOTTED: u8 = 16;
pub const EV_CAUGHT: u8 = 17;
pub const EV_ESCAPED: u8 = 18;
pub const EV_LOST: u8 = 19;
pub const EV_FLICKER: u8 = 20;
pub const EV_KNOCK: u8 = 21;
pub const EV_STEPS_ABOVE: u8 = 22;
pub const EV_MUSIC_BOX: u8 = 23;
pub const EV_WHISPER: u8 = 24;
pub const EV_LAMP_DIES: u8 = 25;
pub const EV_SAFE: u8 = 26;
pub const EV_HATCH: u8 = 27;
pub const EV_FUEL: u8 = 28;
pub const EV_CREAK: u8 = 29;
pub const EV_STARE: u8 = 30;
pub const EV_DAY: u8 = 31;
pub const EV_TV: u8 = 32;
pub const EV_CHIME: u8 = 33;
pub const EV_PULLED_OUT: u8 = 34;
pub const EV_CHECK: u8 = 35;
/// His head snapped round (a wet click).
pub const EV_HEAD: u8 = 36;
/// A bear trap shut on someone (a = player).
pub const EV_TRAP: u8 = 37;
pub const EV_BELL: u8 = 38;
pub const EV_GLASS: u8 = 39;
/// The pale thing reached someone (a = player).
pub const EV_PALE: u8 = 40;
/// He shut a door someone left open, and knows.
pub const EV_SHUT_BEHIND: u8 = 41;
pub const EV_DISARM: u8 = 42;
/// A flare fired (pos where from, a 1 if it hit him).
pub const EV_FLARE: u8 = 43;
/// A burst of spray (a 1 if it caught his face).
pub const EV_SPRAY: u8 = 44;
/// The music box wound (a = player).
pub const EV_TUNE: u8 = 45;
/// He went down, or reeled (a = seconds).
pub const EV_FELL: u8 = 46;
/// He is back up, angrier (a = how angry).
pub const EV_RISE: u8 = 47;
/// Nothing left in it: a dry click.
pub const EV_DRY: u8 = 48;
/// A torn piece of the map found (a = how many found now).
pub const EV_MAP_PIECE: u8 = 49;
/// Twelve on the chapel bell.
pub const EV_MIDNIGHT: u8 = 50;
/// The hall clock's hands set (a = the hour; the case opens if it was hers).
pub const EV_CLOCK: u8 = 51;
pub const EV_CLOCK_OPEN: u8 = 52;
/// The piano played (a: 0 wrong, 1 her tune with her bed empty, 2 she sleeps).
pub const EV_PIANO: u8 = 53;
/// Her doll laid in her bed.
pub const EV_DOLLBED: u8 = 54;
/// A lever pulled (a = which), and one that sprang back alone.
pub const EV_LEVER: u8 = 55;
pub const EV_LEVER_BACK: u8 = 56;
/// The cart gate swings open.
pub const EV_CART: u8 = 57;
/// The stone door at the foot of the crypt stairs heaved up, and let fall.
pub const EV_SLAB_UP: u8 = 58;
pub const EV_SLAB_DOWN: u8 = 59;
/// The dumbwaiter's rope, running (a = where it goes: 0 down, 1 up).
pub const EV_DUMB: u8 = 60;
/// She sleeps: the house goes quiet.
pub const EV_REST: u8 = 61;

#[derive(Clone, Copy)]
pub struct Ev {
    pub id: u32,
    pub kind: u8,
    pub pos: V3,
    /// Who it is about, or which door, or how loud.
    pub a: i32,
}

// ---- people -------------------------------------------------------------------------

#[derive(Clone)]
pub struct PlayerPub {
    pub present: bool,
    pub name: String,
    pub pos: V3,
    pub yaw: f32,
    pub pitch: f32,
    pub light: bool,
    pub crouch: bool,
    pub run: bool,
    /// Which hiding place, if hiding.
    pub hidden: Option<u8>,
    /// Seconds left before the Keeper may take them again (after a catch).
    pub down: f32,
    pub escaped: bool,
    pub item: Option<u8>,
    /// Seconds still held fast in a trap, and seconds still limping from it.
    pub trapped: f32,
    pub hurt: f32,
    /// What this machine draws: where the person is shown (a little behind
    /// their last word, smoothed), how fast that moves, and the walk.
    pub shown: V3,
    pub shown_yaw: f32,
    pub speed: f32,
    pub phase: f32,
    pub stride: f32,
    /// How they chose to look.
    pub look: crate::person::Look,
}

/// What a far machine said, placed on that machine's own clock, so the
/// network's unevenness does not shake it: drawn a little behind the
/// newest word (enough that the next one is nearly always in hand),
/// interpolated between words, carried on briefly past the last.
#[derive(Clone, Default)]
pub struct Track {
    /// (their clock, s; position; facing; the host's game clock then)
    pts: Vec<(f64, V3, f32, f32)>,
    /// (arrived here, how much later than their clock said), last 3 s.
    late: Vec<(f64, f64)>,
    /// The quickest a word has come (arrival minus their clock).
    base: f64,
    /// How much later than the quickest a word comes, near the worst.
    spread: f64,
    /// How far behind this clock their words are drawn, eased toward
    /// base + delay a little at a time so the picture never jumps; and
    /// when it was last eased.
    off: f64,
    off_at: f64,
}

impl Track {
    /// A word that arrived at `t` (this clock), said at `sent` (theirs).
    pub fn push(&mut self, t: f64, sent: f64, p: V3, yaw: f32, host_t: f32) {
        // A jump (a reset, waking in bed) is not travelled: it snaps. A
        // clock that went backwards (they reloaded) starts afresh.
        if let Some(l) = self.pts.last() {
            if l.1.sub(p).len() > 2.5 || sent < l.0 - 1.0 {
                self.pts.clear();
                self.late.clear();
                self.off_at = 0.0;
            } else if sent <= l.0 {
                return;
            }
        }
        self.pts.push((sent, p, yaw, host_t));
        if self.pts.len() > 24 {
            self.pts.remove(0);
        }
        self.late.push((t, t - sent));
        self.late.retain(|l| t - l.0 < 3.0);
        self.base = self.late.iter().map(|l| l.1).fold(f64::MAX, f64::min);
        let mut d: Vec<f64> = self.late.iter().map(|l| l.1 - self.base).collect();
        d.sort_by(|a, b| a.partial_cmp(b).unwrap_or(core::cmp::Ordering::Equal));
        self.spread = d[((d.len() as f64 * 0.95) as usize).min(d.len() - 1)];
    }

    pub fn is_empty(&self) -> bool {
        self.pts.is_empty()
    }

    /// How far behind their newest word this machine draws, seconds.
    pub fn delay(&self) -> f64 {
        (self.spread + 0.06).clamp(0.06, 0.3)
    }

    /// Ease how far behind it is drawn, once a frame: at most 5% faster or
    /// slower than real time, unless it is far out (a new track).
    pub fn tick(&mut self, now: f64) {
        if self.late.is_empty() {
            return;
        }
        let want = self.base + self.delay();
        let step = now - self.off_at;
        if self.off_at == 0.0 || (want - self.off).abs() > 0.5 {
            self.off = want;
        } else if step > 0.0 {
            let most = step * 0.05;
            self.off += (want - self.off).clamp(-most, most);
        }
        self.off_at = now;
    }

    /// Where it is to be drawn now (`now` on this clock): position,
    /// facing, and the host's game clock it stands for.
    pub fn at(&self, now: f64) -> Option<(V3, f32, f32)> {
        let n = self.pts.len();
        let first = self.pts.first()?;
        let t = now - self.off;
        if t <= first.0 {
            return Some((first.1, first.2, first.3));
        }
        for w in self.pts.windows(2) {
            let (a, b) = (w[0], w[1]);
            if t <= b.0 {
                let k = ((t - a.0) / (b.0 - a.0).max(1e-6)) as f32;
                let yaw = a.2 + wrap_angle(b.2 - a.2) * k;
                return Some((a.1.lerp(b.1, k), yaw, a.3 + (b.3 - a.3) * k));
            }
        }
        let b = self.pts[n - 1];
        if n >= 2 {
            // Late: carry on the way it was going, for at most 0.2 s.
            let a = self.pts[n - 2];
            let span = (b.0 - a.0).max(1e-3);
            let e = (t - b.0).min(0.2);
            let vel = b.1.sub(a.1).scale((1.0 / span) as f32);
            if vel.len() < 8.0 {
                let k = (e / span) as f32;
                return Some((b.1.add(vel.scale(e as f32)), b.2, b.3 + (b.3 - a.3) * k));
            }
        }
        Some((b.1, b.2, b.3))
    }
}

impl PlayerPub {
    /// Follow the shown position and walk only as fast as it really moves:
    /// standing still is standing still, whatever the network does.
    pub fn show(&mut self, pos: V3, yaw: f32, dt: f32) {
        if dt > 0.0 {
            let d = pos.sub(self.shown);
            let raw = v3(d.x, 0.0, d.z).len() / dt;
            let raw = if d.len() > 2.5 { 0.0 } else { raw };
            self.speed += (raw - self.speed) * (dt * 8.0).min(1.0);
            let walking = if self.speed > 0.15 { 1.0 } else { 0.0 };
            self.stride += (walking - self.stride) * (dt * 6.0).min(1.0);
            // One step cycle for each stride the figure takes at this speed.
            self.phase +=
                dt * self.speed * crate::people::step_rate(self.speed, self.crouch) * self.stride;
            if self.phase > 1000.0 {
                self.phase -= 1000.0;
            }
        }
        self.shown = pos;
        self.shown_yaw = yaw;
    }

    pub fn empty() -> PlayerPub {
        PlayerPub {
            present: false,
            name: String::new(),
            pos: v3(2.6, 3.0, 9.0),
            yaw: -FRAC_PI_2,
            pitch: 0.0,
            light: false,
            crouch: false,
            run: false,
            hidden: None,
            down: 0.0,
            escaped: false,
            item: None,
            trapped: 0.0,
            hurt: 0.0,
            shown: v3(2.6, 3.0, 9.0),
            shown_yaw: -FRAC_PI_2,
            speed: 0.0,
            phase: 0.0,
            stride: 0.0,
            look: crate::person::Look::DEFAULT,
        }
    }
    pub fn eye(&self) -> V3 {
        self.pos
            .add(v3(0.0, if self.crouch { 0.95 } else { 1.6 }, 0.0))
    }
}

/// Where a person wakes each morning.
pub fn wake_point(p: u8) -> (V3, f32) {
    let off = (p.saturating_sub(1)) as f32 * 0.45;
    (v3(2.6 + off * 0.5, 3.0, 8.4 + off), -FRAC_PI_2)
}

// ---- the Keeper ----------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum KState {
    /// Somewhere else in the house, at the start of a day.
    Away,
    Patrol,
    Investigate,
    Chase,
    Search,
    /// Checking a hiding place.
    Check,
    /// Standing still at the end of a corridor, looking.
    Stare,
    /// Carrying someone back (a moment after a catch).
    Catch,
    /// On the floor, felled by a flare.
    Down,
    /// Clawing at his face after the spray.
    Reel,
}

impl KState {
    pub fn code(self) -> u8 {
        match self {
            KState::Away => 0,
            KState::Patrol => 1,
            KState::Investigate => 2,
            KState::Chase => 3,
            KState::Search => 4,
            KState::Check => 5,
            KState::Stare => 6,
            KState::Catch => 7,
            KState::Down => 8,
            KState::Reel => 9,
        }
    }
    pub fn from(c: u8) -> KState {
        match c {
            0 => KState::Away,
            2 => KState::Investigate,
            3 => KState::Chase,
            4 => KState::Search,
            5 => KState::Check,
            6 => KState::Stare,
            7 => KState::Catch,
            8 => KState::Down,
            9 => KState::Reel,
            _ => KState::Patrol,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            KState::Away => "away",
            KState::Patrol => "patrol",
            KState::Investigate => "investigate",
            KState::Chase => "chase",
            KState::Search => "search",
            KState::Check => "check",
            KState::Stare => "stare",
            KState::Catch => "catch",
            KState::Down => "down",
            KState::Reel => "reel",
        }
    }
}

pub struct Keeper {
    pub pos: V3,
    pub yaw: f32,
    pub state: KState,
    pub speed_now: f32,
    /// Walk cycle phase, radians.
    pub stride: f32,
    path: Vec<usize>,
    path_i: usize,
    goal: V3,
    timer: f32,
    repath: f32,
    pub target: u8,
    pub last_seen: V3,
    seen: [f32; 4],
    lost: f32,
    heard: f32,
    door_wait: f32,
    check: Option<u8>,
    search_left: u32,
    pub grace: f32,
    /// When a player was last in sight, per player (seconds ago), to tell
    /// whether they were seen hiding.
    since_seen: [f32; 4],
    pub reach: f32,
    /// 0 standing, 1 down on his knees looking under a bed.
    pub kneel: f32,
    /// His head, turned from his body (radians), and where it wants to be:
    /// it snaps toward a sound before the body follows.
    pub head: f32,
    head_want: f32,
    /// Standing dead still, listening, for this long.
    pub halt: f32,
    /// The beat after he first sees you: his head snaps round and he is
    /// still, then he comes. Long on Normal, none on Nightmare.
    pub startle: f32,
    /// He has heard someone: his breathing changes.
    pub alert: f32,
    stuck: f32,
    /// A watchdog: where he was, and how long he has been there.
    watch: (V3, f32),
    /// Each time something stops him he comes back angrier (faster, sharper).
    pub anger: u8,
    /// Standing still, listening to the music box, for this long.
    pub listen: f32,
    /// How long the flare or the spray holds him, and where he goes after.
    pub stop_for: f32,
    wake_to: Option<V3>,
    /// As drawn, on every machine: 0..1 on the floor, 0..1 reeling.
    pub fall: f32,
    pub reel_k: f32,
}

#[derive(Clone, Copy)]
pub struct Noise {
    pub pos: V3,
    pub loud: f32,
    pub age: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Phase {
    Playing,
    /// Everyone still inside lost on the fifth day.
    Lost,
}

/// The things that move when nobody is looking.
pub struct Haunt {
    pub doll_yaw: f32,
    pub doll_pos: V3,
    pub rock: f32,
    pub rock_t: f32,
    pub sheet_pos: V3,
    pub flicker: f32,
    pub flicker_room: u8,
}

pub struct Game {
    pub seed: u32,
    pub day: u8,
    pub day_time: f32,
    pub time: f32,
    pub flags: u32,
    pub items: Vec<ItemState>,
    pub door_open: Vec<f32>,
    pub door_want: Vec<bool>,
    pub vases: Vec<(V3, bool)>,
    pub keeper: Keeper,
    pub players: [PlayerPub; 4],
    pub keypad_code: [u8; 4],
    pub safe_code: [u8; 3],
    pub gate_code: [u8; 4],
    /// Which story each note spot carries.
    pub notes: Vec<u8>,
    pub events: Vec<Ev>,
    next_ev: u32,
    noises: Vec<Noise>,
    pub haunt: Haunt,
    pub phase: Phase,
    pub garage_lift: f32,
    pub hatch_open: f32,
    rng: Rng,
    away_for: f32,
    since_contact: f32,
    next_haunt: f32,
    stared_today: bool,
    /// The first day's opening beats already played (bits).
    script: u32,
    pub escaped_at: f32,
    pub catches: u32,
    /// 0 Normal, 1 Hard, 2 Nightmare.
    pub difficulty: u8,
    pub traps: Vec<Trap>,
    pub pale: Pale,
    /// What he has learned: hiding places people used, a room he guards,
    /// where he last heard someone, doors people left open.
    pub hide_memory: Vec<u8>,
    guard: Option<V3>,
    last_heard: Option<V3>,
    door_by_player: Vec<bool>,
    guarded_items: u32,
    glass_t: [f32; 4],
    /// Where the host last said the pale thing is (other machines glide to it).
    pub pale_goal: V3,
    /// A spent flare burning red where it landed, and for how long more.
    pub flare_burn: Option<(V3, f32)>,
    /// The host's clock for the snapshot being written; a joiner's copy of
    /// what the last snapshot said.
    pub sent_at: f64,
    /// The story at the start of a house, seconds in, or -1 when it is not
    /// playing. The host's clock: every machine shows the same still, and
    /// the house waits until it ends or someone skips it.
    pub film: f32,
    /// The hour Rose died, 1..12: the hall clock's case opens to it.
    pub death_hour: u8,
    /// The dumbwaiter's car, 0 at the scullery to 1 at the housekeeper's
    /// room, and which way it is going.
    pub dumb: f32,
    pub dumb_up: bool,
    /// Who holds the crypt's stone door aside (0 nobody), and from which
    /// side of it (the host's own note).
    pub slab_by: u8,
    slab_side: f32,
    /// A person held the stone up last frame (its fall is theirs to hear).
    slab_held_was: bool,
    /// Seconds each cart-gate lever stays down before it springs back.
    pub levers: [f32; 2],
    /// Seconds left of the whole map showing everyone.
    pub map_live: f32,
    /// Seconds since she was put to rest, or -1.
    pub rest: f32,
}

/// The rules each difficulty plays by.
pub struct Rules {
    pub name: &'static str,
    pub speed: f32,
    pub hearing: f32,
    pub batteries: usize,
    pub days: u8,
    pub battery_secs: f32,
    /// The day traps start appearing.
    pub traps_from: u8,
    /// Heartbeat pulse and red edges when he is near.
    pub warnings: bool,
    pub pale_speed: f32,
}

pub fn rules(d: u8) -> Rules {
    match d {
        1 => Rules {
            name: "HARD",
            speed: 1.04,
            hearing: 1.25,
            batteries: 2,
            days: 5,
            battery_secs: 150.0,
            traps_from: 1,
            warnings: true,
            pale_speed: 3.0,
        },
        2 => Rules {
            name: "NIGHTMARE",
            speed: 1.22,
            hearing: 1.5,
            batteries: 1,
            days: 1,
            battery_secs: 110.0,
            traps_from: 1,
            warnings: false,
            pale_speed: 3.5,
        },
        _ => Rules {
            name: "NORMAL",
            speed: 0.92,
            hearing: 1.0,
            batteries: 3,
            days: 5,
            battery_secs: 210.0,
            traps_from: 2,
            warnings: true,
            pale_speed: 2.4,
        },
    }
}

/// Something left on the floor for people: broken glass that crunches,
/// a trap that bites, a bell hung on a door.
#[derive(Clone, Copy)]
pub struct Trap {
    pub pos: V3,
    /// 0 glass, 1 bear trap, 2 bell on door `door`.
    pub kind: u8,
    pub armed: bool,
    pub door: u8,
}

/// The second thing in the house: pale, on all fours, in the basement. It
/// moves only while nobody's light is on it.
pub struct Pale {
    pub pos: V3,
    pub yaw: f32,
    pub moving: bool,
    pub crawl: f32,
    pub home: V3,
}

/// The kinds of thing a person can do with what is in front of them.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Target {
    Item(u8),
    Door(u8),
    Padlock,
    Chain,
    Plank,
    Keypad,
    FrontDoor,
    Boards,
    CellarLock,
    Hatch,
    FuseBox,
    Safe,
    Car,
    GarageButton,
    Note(u8),
    Hide(u8),
    Trap(u8),
    FlareBox,
    /// The bricked-up passage in the basement wall.
    Bricks,
    /// The bar across the back door.
    BackBar,
    /// The four-wheel dial in the lodge that opens the gate.
    GateDial,
    /// The attic's round window, numbers scratched on it.
    AtticWindow,
    /// The hall clock, its hands stopped.
    Clock,
    Piano,
    /// The dumbwaiter's hatch: 0 in the scullery, 1 upstairs.
    Dumbwaiter(u8),
    /// Her cot in the nursery.
    Cot,
    /// The stone door at the foot of the crypt stairs.
    Slab,
    /// A cart-gate lever: 0 by the gate, 1 by the well.
    Lever(u8),
}

impl Target {
    pub fn encode(self) -> (u8, u8) {
        match self {
            Target::Item(i) => (0, i),
            Target::Door(i) => (1, i),
            Target::Padlock => (2, 0),
            Target::Chain => (3, 0),
            Target::Plank => (4, 0),
            Target::Keypad => (5, 0),
            Target::FrontDoor => (6, 0),
            Target::Boards => (7, 0),
            Target::CellarLock => (8, 0),
            Target::Hatch => (9, 0),
            Target::FuseBox => (10, 0),
            Target::Safe => (11, 0),
            Target::Car => (12, 0),
            Target::GarageButton => (13, 0),
            Target::Note(i) => (14, i),
            Target::Hide(i) => (15, i),
            Target::Trap(i) => (16, i),
            Target::FlareBox => (17, 0),
            Target::Bricks => (18, 0),
            Target::BackBar => (19, 0),
            Target::GateDial => (20, 0),
            Target::AtticWindow => (21, 0),
            Target::Clock => (22, 0),
            Target::Piano => (23, 0),
            Target::Dumbwaiter(i) => (24, i),
            Target::Cot => (25, 0),
            Target::Slab => (26, 0),
            Target::Lever(i) => (27, i),
        }
    }
    pub fn decode(k: u8, i: u8) -> Option<Target> {
        Some(match k {
            0 => Target::Item(i),
            1 => Target::Door(i),
            2 => Target::Padlock,
            3 => Target::Chain,
            4 => Target::Plank,
            5 => Target::Keypad,
            6 => Target::FrontDoor,
            7 => Target::Boards,
            8 => Target::CellarLock,
            9 => Target::Hatch,
            10 => Target::FuseBox,
            11 => Target::Safe,
            12 => Target::Car,
            13 => Target::GarageButton,
            14 => Target::Note(i),
            15 => Target::Hide(i),
            16 => Target::Trap(i),
            17 => Target::FlareBox,
            18 => Target::Bricks,
            19 => Target::BackBar,
            20 => Target::GateDial,
            21 => Target::AtticWindow,
            22 => Target::Clock,
            23 => Target::Piano,
            24 => Target::Dumbwaiter(i.min(1)),
            25 => Target::Cot,
            26 => Target::Slab,
            27 => Target::Lever(i.min(1)),
            _ => return None,
        })
    }
}

/// What a person asked the host to do.
#[derive(Clone, Copy, Debug)]
pub enum Act {
    Use(Target),
    Drop(V3),
    Throw(V3, V3),
    Code(u16),
    SafeCode(u16),
    GateCode(u16),
    /// The hall clock's hands set to an hour.
    Clock(u16),
    /// Five keys played on the piano, C..B as 1..7.
    Piano(u16),
    Battery,
    Noise(V3, f32),
    /// Use what is in hand on him: fire, spray, wind (from the eye, along `dir`).
    Fire(V3, V3),
    /// End the story for everyone.
    Skip,
}

// ---- the story -----------------------------------------------------------------------
// Elias Wren, a piano tuner, built the house in 1974 and wanted it quiet.
// His daughter Rose cried every night in the dark he kept her in; one
// winter the crying stopped. He is the Keeper now, and hunts noise. The
// pale thing is Rose, who cannot bear the light. The notes tell it in
// pieces; the ones that belong to a room are always found there.

/// Notes that are always in their own room: (room, note).
pub const STORY_ROOMS: [(u8, u8); 9] = [
    (NURSERY, 2),
    (STUDY, 3),
    (HOUSEKEEPER, 11),
    (SERVANTS_HALL, 12),
    (CHAPEL, 13),
    (CRYPT, 14),
    (BASEMENT, 15),
    (GREENHOUSE, 17),
    (LODGE, 18),
];

pub const STORY: [&str; 19] = [
    "IF YOU ARE READING THIS, HE HAS YOU TOO.\nHIS NAME WAS ELIAS WREN. HE BUILT THIS HOUSE.\nNOW HE KEEPS IT, AND EVERYONE IN IT.\n\nHE GIVES EVERY GUEST FIVE DAYS TO LEAVE.\nNOBODY HAS.\n\nI SCRATCHED THE DAYS ON THE WALL\nSO YOU WOULD KNOW HOW LONG I LASTED.\n\n- M.",
    "HE DOES NOT SEE WELL IN THE DARK.\nBUT HE TUNED PIANOS FOR FORTY YEARS.\nHE HEARS A FLOORBOARD THE WAY YOU HEAR YOUR NAME.\n\nWALK. NEVER RUN UNLESS HE IS ALREADY COMING.\nCROUCH OVER THE DARK BOARDS.\n\nIF YOUR TORCH IS ON, HE SEES YOU\nFROM THE OTHER END OF THE HOUSE.",
    "MY DRAWING\n\nTHIS IS MUMMY AND DADDY AND ME.\nDADDY IS MAKING THE PIANO SING.\nI AM NOT ALLOWED TO SING.\n\nTHE CANDLE IS MINE. DADDY BLOWS IT OUT.\nTHE DARK IS FULL OF EYES.\n\n- ROSE, AGE 6",
    "TUNING BOOK. E. WREN.\n\nMARCH 1974. DOUBLE BRICK, EVERY WALL.\nNOT ONE SOUND GETS IN FROM THE LANE.\n\nNOVEMBER 1978. THE CHILD CRIES EVERY NIGHT.\nA HOUSE IS AN INSTRUMENT. SHE IS THE ONE STRING\nTHAT WILL NOT HOLD ITS NOTE.\n\nI WILL FIND A WAY TO QUIET IT.",
    "DEAR JUNE,\n\nELIAS HAS TAKEN THE BULBS OUT OF ROSE'S ROOM.\nHE SAYS THE LIGHT KEEPS HER AWAKE.\nSHE SCREAMS FOR IT. HE SITS ON THE STAIRS\nAND HUMS UNTIL SHE STOPS.\n\nI WANT TO BRING HER TO YOU AT CHRISTMAS.\nDO NOT WRITE BACK. HE READS THE POST.\n\n- MARGARET",
    "THE FUSE IN THE BOILER ROOM BLOWS EVERY WINTER.\nI KEEP THE SPARE IN THE ATTIC\nWHERE THE OLD THINGS SLEEP.\n\nTHE HATCH IS ON THE LANDING.\nTHE POLE IS ALWAYS WHERE I LEFT IT\nAND NEVER WHERE I LOOK.",
    "DAY 4.\nHE TAKES YOU BACK TO THE BED EVERY TIME.\nLIKE NOTHING HAPPENED.\n\nBUT HE REMEMBERS. HE IS FASTER NOW.\nAND HE IS ALWAYS CLOSER THAN THE LAST TIME.\n\nIF YOU HEAR BREATHING, DO NOT MOVE.",
    "EVERY WAY OUT OF THIS HOUSE IS LOCKED.\n\nTHE FRONT DOOR: A PADLOCK, A CHAIN, A BOARD,\nAND A KEYPAD THAT NEEDS THE POWER ON.\nTHE BACK DOOR IS BARRED FROM THE YARD SIDE.\n\nAND PAST ALL THAT, THE GARDEN WALL.\nTHE GATE HAS A DIAL, IN THE LODGE.\nFOUR NUMBERS. HE KEEPS THEM UP HIGH.",
    "THE CAR IN THE GARAGE STILL RUNS.\nI AM SURE OF IT.\n\nIT NEEDS PETROL, AND THE KEY.\nHE KEEPS THE KEY IN HIS SAFE.\nTHE GARAGE DOOR NEEDS THE POWER.\n\nTHE OLD GATE WILL NOT STOP A CAR.\nBUT HE WILL HEAR IT START FROM ANYWHERE.",
    "THE LIGHTS DIE HERE. ALL OF THEM, IN THE END.\nHE LEAVES BATTERIES IN THE ROOMS.\n\nTHERE IS SOMETHING ELSE IN THE HOUSE.\nSMALL. PALE. IT COMES OUT OF THE DARK\nAND IT SCREAMS WHEN THE TORCH FINDS IT.\n\nWHEN IT SCREAMS, HE COMES.\nI THINK IT IS AFRAID OF THE LIGHT. NOT OF US.",
    "I HEARD HIM ON THE STAIRS LAST NIGHT.\nHE STOPPED OUTSIDE MY DOOR AND HUMMED.\n\nTHE SAME TUNE AS THE MUSIC BOX IN THE NURSERY.\nWIND IT AND HE STANDS STILL TO LISTEN,\nTHE WAY HE STOOD AT HER DOOR.\n\nIT DOES NOT LAST. NOTHING HERE DOES.",
    "HOUSEHOLD BOOK. MRS. HOLT.\n\nOCT 1979. CANDLES: NONE. MR WREN'S ORDERS.\nNOV 1979. THE NURSERY TO BE LOCKED\nFROM THE OUTSIDE. MR WREN KEEPS THE KEY.\nDEC 1979. NO CRYING THESE THREE NIGHTS.\nMR WREN SAYS THE CHILD IS AT HER AUNT'S.\nJAN 1980. THE HALL CLOCK STOPPED THE NIGHT\nSHE WENT. IT IS NOT TO BE WOUND OR SET.\n\nMRS WREN HAS NOT COME DOWN TO BREAKFAST.",
    "TO ALL STAFF.\n\nNO TALKING ABOVE A WHISPER IN THE HOUSE.\nNO SHOES ON THE MAIN STAIRS.\nANY BELL BUT THE NURSERY BELL\nIS TO BE ANSWERED AT ONCE.\n\nTHE NURSERY BELL IS NOT TO BE ANSWERED.\n\n- E. WREN",
    "ORDER OF SERVICE\n\nROSE MARGARET WREN\nAGED 7. FELL ASLEEP DECEMBER 1979.\n\nHYMN: HUSH, THE WINTER LAMB.\n\nTHE COFFIN CAME IN CLOSED.\nNOBODY BUT HER FATHER SAW HER.\nHER MOTHER DID NOT COME.",
    "I OPENED ROSE'S BOX. IT IS FULL OF STONES.\n\nSHE IS NOT IN THE BOX. SHE IS STILL IN THE HOUSE,\nIN THE DARK HE KEPT HER IN.\nTHAT IS WHAT CRIES UNDER THE FLOOR.\n\nIF SHE COULD SLEEP, MAYBE HE WOULD TOO.\nHER DOLL. HER SONG. HER OWN BED.\n\n- M.",
    "THE BASEMENT RUNS UNDER THE GARDEN.\nA PASSAGE WENT TO THE FAMILY VAULT.\nHE BRICKED IT UP IN 1980.\n\nTHE MORTAR IS SOFT. A CROWBAR WOULD DO IT.\nBUT THE WHOLE HOUSE WILL HEAR THE BRICKS GO.\nHAVE SOMEONE ELSE BE SOMEWHERE ELSE.",
    "HE SCRATCHED THE GATE NUMBERS ON THE ATTIC GLASS,\nTHE ROUND WINDOW THAT LOOKS AT THE CHAPEL.\nTHE DIAL IS IN THE LODGE, BY THE GATE.\n\nTHE WHOLE HOUSE AND THE GARDEN LIE BETWEEN.\nWITH A FRIEND IT IS EASY:\nONE READS, ONE RUNS.",
    "MARGARET GREW ROSES IN HERE FOR THE GIRL.\nAFTER THAT WINTER SHE CAME IN EVERY DAY\nAND SAT WITH THE DEAD ONES.\n\nIN THE SPRING SHE WAS GONE TOO.\nHE TOLD THE LANE SHE WENT TO HER SISTER.\nHER SISTER NEVER HEARD FROM HER.",
    "GATE BOOK.\n\n12 DECEMBER 1979.\nMR WREN DROVE IN LATE AT NIGHT,\nNO LIGHTS ON THE CAR. HE TOLD ME TO\nLOCK THE GATE AND TAKE THE NIGHT OFF.\n\nI HEARD THE CHAPEL BELL AT MIDNIGHT.\nNOBODY RINGS IT. IT HAS NO ROPE.",
];

pub const NOTE_KEYPAD: u8 = 100;
pub const NOTE_SAFE: u8 = 101;
pub const NOTE_GATE: u8 = 102;

pub fn note_text(id: u8, g: &Game) -> String {
    match id {
        NOTE_KEYPAD => {
            let c = g.keypad_code;
            alloc::format!(
                "A RECEIPT, FOLDED SMALL. ON THE BACK:\n\n   FRONT DOOR   {} {} {} {}\n\nDO NOT LET HIM SEE YOU WITH THIS.",
                c[0], c[1], c[2], c[3]
            )
        }
        NOTE_SAFE => String::from(
            "A PAGE TORN FROM A HYMN BOOK. IN PENCIL:\n\nHE NUMBERS EVERYTHING HE OWNS,\nLIKE THE PIANOS HE TUNED. EVEN THE FAMILY\nIN THE GALLERY HAS A NUMBER ON ITS FRAME.\n\nHIS SAFE OPENS TO HIS WOMEN, OLDEST FIRST:\nHIS MOTHER, HIS WIFE, HIS GIRL.",
        ),
        13 => alloc::format!(
            "ORDER OF SERVICE\n\nROSE MARGARET WREN\nAGED 7. FELL ASLEEP AT {} O'CLOCK,\nDECEMBER 1979.\n\nHYMN: HUSH, THE WINTER LAMB.\nTHE TUNE OF HER MUSIC BOX.\n\nTHE COFFIN CAME IN CLOSED.\nNOBODY BUT HER FATHER SAW HER.",
            g.death_hour
        ),
        NOTE_GATE => {
            let c = g.gate_code;
            alloc::format!(
                "SCRATCHED INTO THE GLASS, DEEP, AGAIN AND AGAIN:\n\n   GATE   {} {} {} {}\n\nUNDER IT, SMALLER: SHE MUST NOT GET OUT.",
                c[0], c[1], c[2], c[3]
            )
        }
        n => String::from(*STORY.get(n as usize).unwrap_or(&"")),
    }
}

// Pools of spots each item can start at, by index into house.spots. The
// house's spot list is ordered room by room (see house.rs).
fn spots_in(house: &House, rooms: &[u8]) -> Vec<usize> {
    house
        .spots
        .iter()
        .enumerate()
        .filter(|(_, s)| rooms.contains(&s.room))
        .map(|(i, _)| i)
        .collect()
}

impl Game {
    pub fn new(house: &House, seed: u32) -> Game {
        let mut rng = Rng::new(seed);
        let mut used: Vec<usize> = Vec::new();
        let mut pick = |rng: &mut Rng, pool: Vec<usize>, used: &mut Vec<usize>| -> V3 {
            let free: Vec<usize> = pool.into_iter().filter(|i| !used.contains(i)).collect();
            if free.is_empty() {
                return v3(8.0, 0.0, 9.0);
            }
            let i = free[rng.below(free.len())];
            used.push(i);
            house.spots[i].pos
        };
        let upstairs_ground = [
            LIVING,
            HALL,
            KITCHEN,
            DINING,
            BATH_G,
            LAUNDRY,
            GARAGE,
            CORRIDOR,
            BEDROOM,
            MASTER,
            NURSERY,
            BATH_U,
            STUDY,
            SCULLERY,
            SERVANTS_HALL,
            SERVANTS_ROOMS,
            HOUSEKEEPER,
            GALLERY,
        ];
        let mut items = Vec::new();
        let mut pieces = 0u8;
        for kind in INSTANCES {
            let pool = match kind {
                CUTTERS => spots_in(house, &[STAIRS]),
                FUSE => spots_in(house, &[ATTIC]),
                FUEL => spots_in(house, &[CELLAR, BOILER]),
                CAR_KEY => Vec::new(),
                // The front door's tools stay in the old house: the wing
                // and the grounds hold the rest, so a person alone can get
                // the door open without crossing the whole manor six times.
                HOOK => spots_in(house, &[LIVING, DINING, LAUNDRY, GARAGE, BATH_G]),
                CELLAR_KEY => spots_in(house, &[MASTER, STUDY, BATH_U, NURSERY, KITCHEN, BEDROOM]),
                CROWBAR => spots_in(house, &[GARAGE, STUDY, NURSERY, LIVING, LAUNDRY]),
                HAMMER => spots_in(house, &[KITCHEN, LAUNDRY, GARAGE, DINING, BATH_U]),
                PADLOCK_KEY => spots_in(
                    house,
                    &[KITCHEN, NURSERY, BATH_G, CORRIDOR, STUDY, MASTER, BASEMENT],
                ),
                BATTERY => spots_in(house, &upstairs_ground),
                FLARE => spots_in(house, &[ATTIC, CELLAR, BOILER, STUDY, MASTER, HOUSEKEEPER]),
                SPRAY => spots_in(house, &[LAUNDRY, KITCHEN, BATH_G, BATH_U, SCULLERY]),
                MUSIC_BOX => spots_in(house, &[NURSERY]),
                _ => spots_in(house, &upstairs_ground),
            };
            // The puzzles' rewards and her doll never move: no draw from
            // the seed, so every other spot stays where it was.
            let mut charges = full_charges(kind);
            let (pos, in_safe) = if kind == MAP_PIECE {
                charges = pieces;
                pieces += 1;
                match charges {
                    0 => (house.fix.safe.add(v3(0.12, 0.3, 0.1)), true),
                    1 => (house.fix.clock.add(v3(0.08, 0.42, 0.0)), true),
                    _ => (house.fix.dumb.add(v3(0.0, 3.02, 0.0)), false),
                }
            } else if kind == DOLL {
                (house.fix.doll_tomb, false)
            } else if kind == CAR_KEY {
                (house.fix.safe.add(v3(0.0, 0.3, 0.0)), true)
            } else if kind == FLARE_GUN {
                (house.fix.flare_box.add(v3(0.0, 0.06, 0.0)), true)
            } else {
                (pick(&mut rng, pool, &mut used), false)
            };
            items.push(ItemState {
                kind,
                pos,
                holder: 0,
                gone: false,
                flying: false,
                vel: v3(0.0, 0.0, 0.0),
                in_safe,
                charges,
            });
        }
        let mut keypad_code = [0u8; 4];
        for d in keypad_code.iter_mut() {
            *d = rng.below(10) as u8;
        }
        let mut safe_code = [0u8; 3];
        for d in safe_code.iter_mut() {
            *d = 1 + rng.below(9) as u8;
        }
        let mut gate_code = [0u8; 4];
        for d in gate_code.iter_mut() {
            *d = rng.below(10) as u8;
        }
        // Notes: the first spot (the spare room's bedside) is always the
        // first letter; the codes go to two random others; the story fills
        // the rest.
        let n = house.notes.len();
        let mut notes = vec![255u8; n];
        let first = house
            .notes
            .iter()
            .position(|s| s.room == BEDROOM)
            .unwrap_or(0);
        notes[first] = 0;
        for (room, id) in STORY_ROOMS {
            if let Some(i) = (0..n).find(|i| notes[*i] == 255 && house.notes[*i].room == room) {
                notes[i] = id;
            }
        }
        let others: Vec<usize> = (0..n).filter(|i| notes[*i] == 255).collect();
        let mut order = others.clone();
        for i in (1..order.len()).rev() {
            let j = rng.below(i + 1);
            order.swap(i, j);
        }
        // The two code notes must not be in rooms their locks guard.
        let mut code_spots = order.iter().copied().filter(|i| {
            !matches!(
                house.notes[*i].room,
                BASEMENT | CRYPT | CHAPEL | GREENHOUSE | LODGE | OUTSIDE
            )
        });
        let k = code_spots.next().unwrap_or(1);
        let s = code_spots.next().unwrap_or(2);
        notes[k] = NOTE_KEYPAD;
        notes[s] = NOTE_SAFE;
        let mut loose = (1..STORY.len() as u8).filter(|id| !STORY_ROOMS.iter().any(|r| r.1 == *id));
        for i in order {
            if notes[i] == 255 {
                notes[i] = loose.next().unwrap_or(1);
            }
        }
        let doors = house.doors.len();
        let mut g = Game {
            seed,
            day: 1,
            day_time: 0.0,
            time: 0.0,
            flags: 0,
            items,
            door_open: vec![0.0; doors],
            door_want: vec![false; doors],
            vases: house.vases.iter().map(|v| (*v, false)).collect(),
            keeper: Keeper {
                pos: v3(4.5, -3.0, 8.5),
                yaw: 0.0,
                state: KState::Away,
                speed_now: 0.0,
                stride: 0.0,
                path: Vec::new(),
                path_i: 0,
                goal: v3(4.5, -3.0, 8.5),
                timer: 0.0,
                repath: 0.0,
                target: 0,
                last_seen: v3(0.0, 0.0, 0.0),
                seen: [0.0; 4],
                lost: 0.0,
                heard: 0.0,
                door_wait: 0.0,
                check: None,
                search_left: 0,
                grace: 0.0,
                since_seen: [99.0; 4],
                reach: 0.0,
                kneel: 0.0,
                head: 0.0,
                head_want: 0.0,
                halt: 0.0,
                startle: 0.0,
                alert: 0.0,
                stuck: 0.0,
                watch: (v3(0.0, 0.0, 0.0), 0.0),
                anger: 0,
                listen: 0.0,
                stop_for: 0.0,
                wake_to: None,
                fall: 0.0,
                reel_k: 0.0,
            },
            players: [
                PlayerPub::empty(),
                PlayerPub::empty(),
                PlayerPub::empty(),
                PlayerPub::empty(),
            ],
            keypad_code,
            safe_code,
            gate_code,
            notes,
            events: Vec::new(),
            next_ev: 1,
            noises: Vec::new(),
            haunt: Haunt {
                doll_yaw: 0.0,
                doll_pos: house.fix.doll,
                rock: 0.0,
                rock_t: 0.0,
                sheet_pos: house.fix.sheet,
                flicker: 0.0,
                flicker_room: 0,
            },
            phase: Phase::Playing,
            garage_lift: 0.0,
            hatch_open: 0.0,
            rng,
            away_for: 50.0,
            since_contact: 0.0,
            next_haunt: 25.0,
            stared_today: false,
            script: 0,
            escaped_at: 0.0,
            catches: 0,
            difficulty: 0,
            traps: Vec::new(),
            pale: Pale {
                pos: v3(14.6, -3.0, 11.2),
                yaw: 0.0,
                moving: false,
                crawl: 0.0,
                home: v3(14.6, -3.0, 11.2),
            },
            hide_memory: vec![0; house.hides.len()],
            guard: None,
            last_heard: None,
            door_by_player: vec![false; house.doors.len()],
            guarded_items: 0,
            glass_t: [0.0; 4],
            pale_goal: v3(14.6, -3.0, 11.2),
            flare_burn: None,
            sent_at: 0.0,
            film: -1.0,
            death_hour: 1,
            dumb: 1.0,
            dumb_up: true,
            slab_by: 0,
            slab_side: 0.0,
            slab_held_was: false,
            levers: [0.0; 2],
            map_live: 0.0,
            rest: -1.0,
        };
        // Some doors start open, some shut, the same in every game of a seed.
        for i in 0..doors {
            let open = !special_door(i) && g.rng.f() < 0.4;
            g.door_want[i] = open;
            g.door_open[i] = if open { 1.0 } else { 0.0 };
        }
        // Drawn last, so the rest of a seed's house is as it always was.
        g.death_hour = 1 + g.rng.below(12) as u8;
        g.start_day(house);
        g
    }

    pub fn keeper_goal(&self) -> V3 {
        self.keeper.goal
    }

    /// For the check run: where he is going and by which nodes.
    pub fn keeper_debug(&self) -> String {
        let k = &self.keeper;
        alloc::format!(
            "goal {:.1},{:.1},{:.1} path {:?} at {} timer {:.1} halt {:.1} guard {:?}",
            k.goal.x,
            k.goal.y,
            k.goal.z,
            k.path,
            k.path_i,
            k.timer,
            k.halt,
            self.guard.map(|g| (g.x, g.y, g.z))
        )
    }

    /// Whether he has had player `p` in sight in the last `secs`.
    pub fn saw_recently(&self, p: u8, secs: f32) -> bool {
        self.keeper
            .since_seen
            .get((p.max(1) - 1) as usize)
            .map(|s| *s < secs)
            .unwrap_or(false)
    }

    pub fn has(&self, f: u32) -> bool {
        self.flags & f != 0
    }

    /// Still shut away: in the safe, or in the tin box in the garage.
    pub fn locked(&self, it: &ItemState) -> bool {
        if it.kind == MAP_PIECE && it.in_safe {
            return !self.has(if it.charges == 1 { F_CLOCK } else { F_SAFE });
        }
        if it.holder == 0 && !self.has(F_DUMB) && self.dumb > 0.95 && self.in_car(it.pos) {
            // Behind the boards nailed over the hatch upstairs.
            return true;
        }
        it.in_safe
            && !self.has(if it.kind == FLARE_GUN {
                F_FLAREBOX
            } else {
                F_SAFE
            })
    }

    /// Where the dumbwaiter's car floor is now.
    pub fn car_floor(&self, house: &House) -> V3 {
        house.fix.dumb.add(v3(0.0, 3.0 * self.dumb, 0.0))
    }

    /// Whether a point lies in the dumbwaiter's car, wherever it is.
    pub fn in_car(&self, p: V3) -> bool {
        let c = v3(DUMB_AT.0, 0.85 + 3.0 * self.dumb, DUMB_AT.1);
        (p.x - c.x).abs() < 0.3 && (p.z - c.z).abs() < 0.36 && p.y > c.y - 0.12 && p.y < c.y + 0.6
    }

    /// How many torn pieces of the map have been found.
    pub fn map_pieces(&self) -> u8 {
        self.items
            .iter()
            .filter(|it| it.kind == MAP_PIECE && it.gone)
            .count() as u8
    }

    pub fn emit(&mut self, kind: u8, pos: V3, a: i32) {
        let id = self.next_ev;
        self.next_ev += 1;
        self.events.push(Ev { id, kind, pos, a });
        if self.events.len() > 24 {
            self.events.remove(0);
        }
    }

    pub fn noise(&mut self, pos: V3, loud: f32) {
        self.noises.push(Noise {
            pos,
            loud,
            age: 0.0,
        });
        if self.noises.len() > 16 {
            self.noises.remove(0);
        }
    }

    pub fn held_by(&self, p: u8) -> Option<usize> {
        self.items.iter().position(|it| it.holder == p && !it.gone)
    }

    pub fn holding(&self, p: u8, kind: u8) -> Option<usize> {
        self.held_by(p).filter(|i| self.items[*i].kind == kind)
    }

    /// Doors closed enough to block, as boxes.
    pub fn door_boxes(&self, house: &House) -> Vec<Aabb> {
        let mut out = Vec::new();
        for (i, d) in house.doors.iter().enumerate() {
            if d.centre.y < -50.0 {
                continue;
            }
            let shut = if i == D_GARAGE as usize {
                self.garage_lift < 0.7
            } else if i == D_TUNNEL as usize {
                !self.has(F_TUNNEL)
            } else if i == D_GATE as usize || i == D_CART as usize {
                self.door_open.get(i).copied().unwrap_or(0.0) < 0.7
            } else {
                self.door_open.get(i).copied().unwrap_or(0.0) < 0.25
            };
            let boards = i == D_CUPBOARD as usize && !self.has(F_BOARDS);
            if shut || boards {
                let end = d.hinge.add(d.along.scale(d.w));
                let side = v3(d.along.z, 0.0, -d.along.x).scale(0.06);
                out.push(aabb(
                    d.hinge.sub(side),
                    end.add(side).add(v3(0.0, d.h, 0.0)),
                ));
            }
        }
        // The crypt's stone door, wherever it has slid to.
        if let Some(o) = self.door_open.get(D_SLAB as usize) {
            let sl = house.fix.slab;
            let x = sl.x + o * SLAB_SLIDE;
            out.push(aabb(
                v3(x - 0.7, sl.y, sl.z - 0.1),
                v3(x + 0.7, sl.y + 2.6, sl.z + 0.1),
            ));
        }
        // The attic hatch, shut, is part of the floor.
        if self.hatch_open < 0.5 {
            let (x0, z0, x1, z1) = HATCH;
            out.push(aabb(v3(x0, 5.9, z0), v3(x1, 6.0, z1)));
        }
        out
    }

    // ---- the day -----------------------------------------------------------------

    fn start_day(&mut self, house: &House) {
        self.day_time = 0.0;
        self.stared_today = false;
        self.since_contact = 0.0;
        self.away_for = match self.day {
            1 => 55.0,
            2 => 40.0,
            3 => 32.0,
            4 => 26.0,
            _ => 20.0,
        } * if self.difficulty == 0 { 1.5 } else { 1.0 };
        // He starts downstairs, away from whoever is waking upstairs: you
        // hear him below before you ever see him. A different room each day;
        // the attic once its hatch is down.
        let k = &mut self.keeper;
        k.state = KState::Away;
        let starts = [3usize, 8, 0, 9, 7];
        let n = if self.day >= 3 && self.hatch_open > 0.9 {
            39
        } else {
            starts[(self.day as usize).saturating_sub(1) % starts.len()]
        };
        k.pos = house.nodes[n];
        k.path.clear();
        k.path_i = 0;
        k.timer = 0.0;
        k.seen = [0.0; 4];
        k.grace = 0.0;
        k.check = None;
        k.reach = 0.0;
        k.halt = 0.0;
        k.head = 0.0;
        k.head_want = 0.0;
        k.listen = 0.0;
        k.wake_to = None;
        k.fall = 0.0;
        k.reel_k = 0.0;
        self.noises.clear();
        for it in self.items.iter_mut() {
            if it.kind == MUSIC_BOX {
                it.charges = 1;
            }
        }
        self.next_haunt = 18.0;
        self.last_heard = None;
        self.pale.pos = self.pale.home;
        self.pale.moving = false;
        self.slab_by = 0;
        self.levers = [0.0; 2];
        self.map_live = 0.0;
        self.place_traps(house);
    }

    /// Choose how hard the house is, before anyone moves.
    pub fn set_difficulty(&mut self, house: &House, d: u8) {
        self.difficulty = d.min(2);
        let keep = rules(self.difficulty).batteries;
        let mut seen = 0;
        let d = self.difficulty;
        for it in self.items.iter_mut() {
            if it.kind == BATTERY {
                seen += 1;
                it.gone = seen > keep;
            }
            // Hard has fewer of each; Nightmare only the music box.
            match it.kind {
                FLARE_GUN => it.gone = d >= 2,
                FLARE => it.gone = d >= 1,
                SPRAY => {
                    it.gone = d >= 2;
                    it.charges = if d == 1 { 2 } else { 3 };
                }
                _ => {}
            }
        }
        self.traps.clear();
        self.place_traps(house);
    }

    /// Each morning he leaves more for you: glass in the passages, a trap in
    /// a doorway, a bell on a door.
    fn place_traps(&mut self, house: &House) {
        let r = rules(self.difficulty);
        if self.day < r.traps_from {
            return;
        }
        let days_in = (self.day - r.traps_from) as usize;
        let (wake, _) = wake_point(1);
        let passages = [1usize, 2, 5, 6, 19, 22, 23, 24, 25, 10, 11, 49, 52, 20];
        let doorways = [
            10usize, 11, 12, 13, 16, 17, 19, 26, 27, 29, 30, 22, 24, 49, 50,
        ];
        let glass_count = (2 + days_in * 2 + self.difficulty as usize).min(10);
        let bear_count = (1 + days_in / 2 + self.difficulty as usize / 2).min(3);
        let bells = if days_in >= 1 || self.difficulty >= 1 {
            (1 + days_in + self.difficulty as usize).min(4)
        } else {
            0
        };
        let have =
            |traps: &[Trap], kind: u8| traps.iter().filter(|t| t.kind == kind && t.armed).count();
        let mut tries = 0;
        while have(&self.traps, 0) < glass_count && tries < 60 {
            tries += 1;
            let n = passages[self.rng.below(passages.len())];
            let p = house.nodes[n].add(v3(self.rng.s() * 0.5, 0.0, self.rng.s() * 0.5));
            if p.sub(wake).len() > 2.0 && !self.traps.iter().any(|t| t.pos.sub(p).len() < 1.0) {
                self.traps.push(Trap {
                    pos: p,
                    kind: 0,
                    armed: true,
                    door: 0,
                });
            }
        }
        tries = 0;
        while have(&self.traps, 1) < bear_count && tries < 60 {
            tries += 1;
            let n = doorways[self.rng.below(doorways.len())];
            let p = house.nodes[n].add(v3(self.rng.s() * 0.25, 0.0, self.rng.s() * 0.25));
            if p.sub(wake).len() > 3.0 && !self.traps.iter().any(|t| t.pos.sub(p).len() < 1.5) {
                self.traps.push(Trap {
                    pos: p,
                    kind: 1,
                    armed: true,
                    door: 0,
                });
            }
        }
        tries = 0;
        while have(&self.traps, 2) < bells && tries < 40 {
            tries += 1;
            let d = 1 + self.rng.below(house.doors.len() - 1);
            if special_door(d) || house.doors[d].centre.y < -50.0 {
                continue;
            }
            if !self
                .traps
                .iter()
                .any(|t| t.kind == 2 && t.door as usize == d)
            {
                let c = house.doors[d].centre;
                self.traps.push(Trap {
                    pos: v3(c.x, c.y + 1.25, c.z),
                    kind: 2,
                    armed: true,
                    door: d as u8,
                });
            }
        }
    }

    fn step_traps(&mut self, _house: &House, dt: f32) {
        for q in 0..4 {
            let p = &mut self.players[q];
            p.trapped = (p.trapped - dt).max(0.0);
            p.hurt = (p.hurt - dt).max(0.0);
            self.glass_t[q] = (self.glass_t[q] - dt).max(0.0);
        }
        for q in 0..4 {
            let pl = self.players[q].clone();
            if !pl.present || pl.hidden.is_some() || pl.escaped || pl.down > 0.0 {
                continue;
            }
            for i in 0..self.traps.len() {
                let t = self.traps[i];
                if !t.armed || (t.pos.y - pl.pos.y).abs() > 0.6 {
                    continue;
                }
                let d = flat_dist(t.pos, pl.pos);
                if t.kind == 0 && d < 0.45 && self.glass_t[q] <= 0.0 {
                    self.glass_t[q] = 0.55;
                    let loud = if pl.crouch { 0.18 } else { 0.7 };
                    self.noise(t.pos, loud);
                    self.emit(EV_GLASS, t.pos, if pl.crouch { 0 } else { 1 });
                }
                if t.kind == 1 && d < 0.33 {
                    self.traps[i].armed = false;
                    self.players[q].trapped = 3.2;
                    self.players[q].hurt = 40.0;
                    self.noise(t.pos, 1.15);
                    self.emit(EV_TRAP, t.pos, q as i32 + 1);
                }
            }
        }
    }

    /// He pays attention: a door left open is closed and noticed; a room
    /// where someone went for something is a room he keeps coming back to.
    fn learn(&mut self, house: &House) {
        for (i, it) in self.items.iter().enumerate() {
            if it.gone
                || it.holder != 0
                || matches!(it.kind, BOTTLE | BATTERY)
                || self.guarded_items & (1 << i) != 0
            {
                continue;
            }
            let near = self.players.iter().any(|p| {
                p.present
                    && p.down <= 0.0
                    && flat_dist(p.pos, it.pos) < 2.5
                    && (p.pos.y - it.pos.y).abs() < 1.5
            });
            if near {
                self.guarded_items |= 1 << i;
                let f = house
                    .floor_at(it.pos.x, it.pos.z, it.pos.y + 0.2, true)
                    .unwrap_or(it.pos.y);
                self.guard = Some(v3(it.pos.x, f, it.pos.z));
            }
        }
        let st = self.keeper.state;
        if !matches!(
            st,
            KState::Patrol | KState::Search | KState::Away | KState::Investigate
        ) {
            return;
        }
        let kp = self.keeper.pos;
        for d in 0..house.doors.len() {
            if !self.door_by_player[d] || !self.door_want[d] {
                continue;
            }
            let c = house.doors[d].centre;
            if flat_dist(kp, c) < 1.6 && (c.y - 1.0 - kp.y).abs() < 1.0 {
                self.door_by_player[d] = false;
                self.door_want[d] = false;
                self.emit(EV_SHUT_BEHIND, c, d as i32);
                self.keeper.halt = 1.6;
                self.keeper.head_want =
                    clamp(wrap_angle(yaw_to(kp, c) - self.keeper.yaw), -1.5, 1.5);
                self.keeper.alert = 10.0;
                if st != KState::Investigate {
                    self.keeper.state = KState::Search;
                    self.keeper.search_left = 2;
                    self.keeper.timer = 0.0;
                }
            }
        }
    }

    /// The pale thing: still while any light is on it, fast when none is.
    fn step_pale(&mut self, house: &House, dt: f32) {
        if !self.has(F_CELLAR) {
            self.pale.moving = false;
            return;
        }
        let extra = self.door_boxes(house);
        let at = self.pale.pos.add(v3(0.0, 0.35, 0.0));
        let mut lit = false;
        let mut target: Option<(usize, f32)> = None;
        for q in 0..4 {
            let p = &self.players[q];
            if !p.present || p.escaped || p.down > 0.0 || level_of(p.pos.y + 0.2) != 0 {
                continue;
            }
            let eye = p.eye();
            let to = at.sub(eye);
            let d = to.len();
            if p.light
                && d < 13.0
                && to.scale(1.0 / d.max(0.01)).dot(look_dir(p.yaw, p.pitch)) > 0.8
                && !house.blocked(eye, at, &extra)
            {
                lit = true;
            }
            if p.hidden.is_none() && target.map(|t| d < t.1).unwrap_or(true) {
                target = Some((q, d));
            }
        }
        if lit {
            self.pale.moving = false;
            return;
        }
        let (goal, speed) = match target {
            Some((q, _)) => (self.players[q].pos, rules(self.difficulty).pale_speed),
            None => (self.pale.home, 0.8),
        };
        let flat = v3(goal.x - self.pale.pos.x, 0.0, goal.z - self.pale.pos.z);
        let d = flat.len();
        if d < 0.1 {
            self.pale.moving = false;
            return;
        }
        let step = (speed * dt).min(d);
        let mut next = self.pale.pos.add(flat.scale(step / d));
        next = house.collide(next, 0.3, 0.8, &extra);
        if let Some(f) = house.floor_at(next.x, next.z, self.pale.pos.y + 0.3, false) {
            next.y = f;
        }
        let moved = next.sub(self.pale.pos).len();
        self.pale.moving = moved > 0.01;
        self.pale.crawl += moved * 4.0;
        self.pale.yaw = yaw_to(self.pale.pos, goal);
        self.pale.pos = next;
        if let Some((q, _)) = target {
            let pl = &self.players[q];
            if flat_dist(pl.pos, self.pale.pos) < 0.8 && (pl.pos.y - self.pale.pos.y).abs() < 1.0 {
                let pos = pl.pos;
                self.emit(EV_PALE, pos, q as i32 + 1);
                self.catch(house, q as u8 + 1);
                self.pale.pos = self.pale.home;
            }
        }
    }

    /// The Keeper's speeds grow a little each day.
    fn speed(&self, s: KState) -> f32 {
        let d = (self.day as f32 - 1.0) * 0.1;
        let k = rules(self.difficulty).speed * (1.0 + 0.06 * self.keeper.anger as f32);
        k * match s {
            KState::Chase => [2.95, 3.25, 3.4][self.difficulty.min(2) as usize] + d * 1.0,
            KState::Investigate => 1.85 + d,
            KState::Search => 1.5 + d,
            KState::Check => 1.2,
            _ => 1.2 + d * 0.5,
        }
    }

    // ---- what a person can reach -------------------------------------------------

    /// Everything that can be used, with where it is.
    fn targets(&self, house: &House) -> Vec<(Target, V3)> {
        let mut out = Vec::new();
        for (i, it) in self.items.iter().enumerate() {
            if it.holder == 0 && !it.gone && !it.flying && !self.locked(it) {
                out.push((Target::Item(i as u8), it.pos.add(v3(0.0, 0.05, 0.0))));
            }
        }
        for (i, d) in house.doors.iter().enumerate() {
            if d.centre.y < -50.0 || i == D_GARAGE as usize {
                continue;
            }
            if i == D_FRONT as usize || i == D_GATE as usize || i == D_CART as usize {
                continue;
            }
            if i == D_TUNNEL as usize {
                if !self.has(F_TUNNEL) {
                    out.push((Target::Bricks, d.centre));
                }
                continue;
            }
            if i == D_BACKDOOR as usize && !self.has(F_BACKBAR) {
                out.push((Target::BackBar, d.centre));
                continue;
            }
            if i == D_CUPBOARD as usize && !self.has(F_BOARDS) {
                out.push((Target::Boards, d.centre));
                continue;
            }
            if i == D_BASEMENT as usize && !self.has(F_CELLAR) {
                out.push((Target::CellarLock, d.centre));
                continue;
            }
            out.push((Target::Door(i as u8), d.centre));
        }
        let front = house.doors[D_FRONT as usize].centre;
        let fz = front.z - 0.08;
        if !self.has(F_PADLOCK) {
            out.push((Target::Padlock, v3(front.x + 0.45, 1.05, fz)));
        }
        if !self.has(F_CHAIN) {
            out.push((Target::Chain, v3(front.x + 0.3, 1.5, fz)));
        }
        if !self.has(F_PLANK) {
            out.push((Target::Plank, v3(front.x - 0.1, 1.25, fz)));
        }
        out.push((Target::Keypad, house.fix.keypad));
        if self.flags & FRONT_LOCKS == FRONT_LOCKS {
            out.push((Target::FrontDoor, v3(front.x, 1.0, fz)));
        }
        if self.hatch_open < 0.5 {
            out.push((Target::Hatch, house.fix.hatch_pull));
        }
        out.push((Target::FuseBox, house.fix.fuse_box));
        out.push((Target::Safe, house.fix.safe.add(v3(-0.1, 0.4, 0.0))));
        out.push((Target::Car, house.fix.car.add(v3(1.0, 0.9, 0.6))));
        out.push((Target::GarageButton, house.fix.garage_button));
        out.push((Target::GateDial, house.fix.gate_dial));
        out.push((Target::AtticWindow, house.fix.attic_scratch));
        let ck = house.fix.clock;
        out.push((Target::Clock, v3(ck.x + 0.22, 1.75, ck.z)));
        out.push((Target::Piano, house.fix.piano));
        let d = house.fix.dumb;
        out.push((Target::Dumbwaiter(0), v3(d.x - 0.3, d.y + 0.3, d.z)));
        out.push((Target::Dumbwaiter(1), v3(d.x - 0.3, d.y + 3.3, d.z)));
        out.push((Target::Cot, house.fix.cot));
        let sl = house.fix.slab;
        out.push((
            Target::Slab,
            v3(
                sl.x + SLAB_SLIDE * self.door_open[D_SLAB as usize],
                -1.9,
                sl.z,
            ),
        ));
        for (i, l) in house.fix.levers.iter().enumerate() {
            out.push((Target::Lever(i as u8), l.add(v3(-0.22, 0.16, 0.0))));
        }
        if !self.has(F_FLAREBOX) {
            out.push((
                Target::FlareBox,
                house.fix.flare_box.add(v3(0.0, 0.08, 0.0)),
            ));
        }
        for (i, s) in house.notes.iter().enumerate() {
            out.push((Target::Note(i as u8), s.pos.add(v3(0.0, 0.02, 0.0))));
        }
        for (i, h) in house.hides.iter().enumerate() {
            out.push((Target::Hide(i as u8), h.at));
        }
        for (i, t) in self.traps.iter().enumerate() {
            if t.kind == 1 && t.armed {
                out.push((Target::Trap(i as u8), t.pos.add(v3(0.0, 0.05, 0.0))));
            }
        }
        out
    }

    /// What is under the crosshair, within reach.
    pub fn aim(&self, house: &House, eye: V3, dir: V3, extra: &[Aabb]) -> Option<(Target, V3)> {
        let mut best: Option<(f32, Target, V3)> = None;
        for (t, p) in self.targets(house) {
            let to = p.sub(eye);
            let along = to.dot(dir);
            if !(0.1..2.3).contains(&along) {
                continue;
            }
            let off = to.sub(dir.scale(along)).len();
            let slack = match t {
                Target::Door(_) | Target::Hide(_) | Target::Car | Target::FrontDoor => 0.55,
                Target::Boards | Target::CellarLock | Target::Bricks | Target::BackBar => 0.45,
                Target::AtticWindow | Target::Piano | Target::Cot | Target::Slab => 0.45,
                Target::Clock | Target::Dumbwaiter(_) | Target::Lever(_) => 0.35,
                _ => 0.28,
            };
            if off > slack + along * 0.06 {
                continue;
            }
            let score = off + along * 0.12;
            if best.as_ref().map(|b| score < b.0).unwrap_or(true) {
                // Not through a wall.
                let near = p.sub(to.norm().scale(0.25));
                let walls = &house.boxes[..house.walls_end];
                if walls
                    .iter()
                    .chain(extra.iter())
                    .any(|b| b.hit(eye, near).is_some())
                {
                    continue;
                }
                best = Some((score, t, p));
            }
        }
        best.map(|(_, t, p)| (t, p))
    }

    /// The words under the crosshair for a target, given what is in hand.
    pub fn prompt(&self, t: Target, p: u8) -> String {
        let held = self.held_by(p).map(|i| self.items[i].kind);
        let s = |x: &str| String::from(x);
        match t {
            Target::Item(i) => {
                let k = self.items[i as usize].kind;
                let empty_gun = self
                    .held_by(p)
                    .map(|g| self.items[g].kind == FLARE_GUN && self.items[g].charges == 0)
                    .unwrap_or(false);
                if k == FLARE && empty_gun {
                    s("LOAD THE FLARE")
                } else {
                    alloc::format!("TAKE {}", ITEM_NAMES[k as usize])
                }
            }
            Target::FlareBox => {
                if held == Some(CROWBAR) {
                    s("PRISE OPEN THE TIN BOX")
                } else {
                    s("A LOCKED TIN BOX. A CROWBAR WOULD OPEN IT")
                }
            }
            Target::Door(i) => {
                if self.door_want.get(i as usize).copied().unwrap_or(false) {
                    s("CLOSE THE DOOR")
                } else {
                    s("OPEN THE DOOR")
                }
            }
            Target::Padlock => {
                if held == Some(PADLOCK_KEY) {
                    s("UNLOCK THE PADLOCK")
                } else {
                    s("A PADLOCK. IT NEEDS A KEY")
                }
            }
            Target::Chain => {
                if held == Some(CUTTERS) {
                    s("CUT THE CHAIN")
                } else {
                    s("A HEAVY CHAIN. SOMETHING COULD CUT IT")
                }
            }
            Target::Plank => {
                if held == Some(HAMMER) {
                    s("PULL THE NAILS (LOUD)")
                } else {
                    s("A BOARD NAILED ACROSS. A HAMMER COULD PULL IT")
                }
            }
            Target::Keypad => {
                if self.has(F_KEYPAD) {
                    s("THE KEYPAD IS GREEN")
                } else if self.has(F_POWER) {
                    s("ENTER THE CODE")
                } else {
                    s("A KEYPAD. DEAD. NO POWER")
                }
            }
            Target::FrontDoor => s("OPEN THE FRONT DOOR AND RUN"),
            Target::Boards => {
                if held == Some(CROWBAR) {
                    s("PRISE OFF THE BOARDS (LOUD)")
                } else {
                    s("BOARDED SHUT. SOMETHING COULD PRISE IT")
                }
            }
            Target::CellarLock => {
                if held == Some(CELLAR_KEY) {
                    s("UNLOCK THE CELLAR DOOR")
                } else {
                    s("LOCKED. AN OLD KEYHOLE")
                }
            }
            Target::Hatch => {
                if held == Some(HOOK) {
                    s("PULL DOWN THE ATTIC LADDER")
                } else {
                    s("A HATCH IN THE CEILING. TOO HIGH TO REACH")
                }
            }
            Target::FuseBox => {
                if self.has(F_POWER) {
                    s("THE FUSE BOX HUMS")
                } else if held == Some(FUSE) {
                    s("PUT IN THE FUSE")
                } else {
                    s("A FUSE BOX. ONE FUSE IS MISSING")
                }
            }
            Target::Safe => {
                if self.has(F_SAFE) {
                    s("THE SAFE IS OPEN")
                } else {
                    s("A SAFE. TURN THE DIAL")
                }
            }
            Target::Car => {
                if !self.has(F_FUELED) {
                    if held == Some(FUEL) {
                        s("POUR IN THE PETROL")
                    } else {
                        s("THE CAR. THE TANK IS EMPTY")
                    }
                } else if !self.has(F_IGNITION) {
                    if held == Some(CAR_KEY) {
                        s("PUT THE KEY IN")
                    } else {
                        s("THE CAR HAS PETROL. NO KEY")
                    }
                } else if self.garage_lift < 0.9 {
                    s("THE GARAGE DOOR IS SHUT")
                } else {
                    s("DRIVE (EVERYONE CLOSE GETS IN)")
                }
            }
            Target::GarageButton => {
                if self.has(F_GARAGE) {
                    s("THE GARAGE DOOR IS OPEN")
                } else if self.has(F_POWER) {
                    s("OPEN THE GARAGE DOOR (VERY LOUD)")
                } else {
                    s("A BUTTON. NOTHING HAPPENS")
                }
            }
            Target::Bricks => {
                if held == Some(CROWBAR) {
                    s("BREAK THROUGH THE BRICKS (VERY LOUD)")
                } else {
                    s("NEW BRICKS IN AN OLD ARCH. THE MORTAR IS SOFT")
                }
            }
            Target::BackBar => {
                if self.outside_back(p) {
                    s("LIFT THE BAR OFF THE BACK DOOR")
                } else {
                    s("BARRED FROM THE YARD SIDE")
                }
            }
            Target::GateDial => {
                if self.has(F_GATE) {
                    s("THE GATE IS OPEN")
                } else {
                    s("THE GATE'S DIAL. FOUR NUMBERS")
                }
            }
            Target::AtticWindow => s("LOOK AT THE GLASS"),
            Target::Clock => {
                if self.has(F_CLOCK) {
                    s("THE CLOCK'S CASE STANDS OPEN")
                } else {
                    s("THE CLOCK STOPPED. SET ITS HANDS")
                }
            }
            Target::Piano => {
                if self.has(F_REST) {
                    s("THE PIANO IS QUIET")
                } else {
                    s("PLAY THE PIANO (IT CARRIES)")
                }
            }
            Target::Dumbwaiter(end) => {
                let here = if end == 0 {
                    self.dumb < 0.05
                } else {
                    self.dumb > 0.95
                };
                if end == 1 && !self.has(F_DUMB) {
                    if matches!(held, Some(HAMMER) | Some(CROWBAR)) {
                        s("PULL THE NAILS OUT OF THE HATCH (LOUD)")
                    } else {
                        s("A HATCH, NAILED SHUT. SOMETHING IS INSIDE")
                    }
                } else if here && held.is_some() {
                    s("PUT IT IN THE DUMBWAITER")
                } else if here {
                    if end == 0 {
                        s("HAUL IT UP")
                    } else {
                        s("LET IT DOWN")
                    }
                } else if (end == 0 && self.dumb_up) || (end == 1 && !self.dumb_up) {
                    s("PULL THE ROPE: CALL IT BACK")
                } else {
                    s("THE ROPE IS RUNNING")
                }
            }
            Target::Cot => {
                if self.has(F_DOLLBED) {
                    s("HER DOLL IS IN HER BED")
                } else if held == Some(DOLL) {
                    s("LAY HER DOLL IN HER BED")
                } else {
                    s("HER COT. IT IS EMPTY")
                }
            }
            Target::Slab => {
                if self.slab_by == p {
                    s("LET GO OF THE STONE")
                } else if self.slab_by != 0 {
                    s("SOMEONE IS HOLDING IT")
                } else {
                    s("HEAVE THE STONE ASIDE AND HOLD IT")
                }
            }
            Target::Lever(i) => {
                if self.has(F_LEVERS) {
                    s("THE CART GATE IS OPEN")
                } else if self.levers[i as usize] > 0.0 {
                    s("IT IS DOWN. PULL THE OTHER ONE NOW")
                } else {
                    s("PULL THE LEVER. ITS TWIN IS FAR AWAY")
                }
            }
            Target::Note(_) => s("READ"),
            Target::Hide(_) => s("HIDE"),
            Target::Trap(_) => s("A TRAP. SPRING IT SHUT (CAREFULLY)"),
        }
    }

    // ---- doing things (the host runs these for every player) -------------------------

    pub fn act(&mut self, house: &House, p: u8, a: Act) {
        if !(1..=4).contains(&p) || self.phase != Phase::Playing {
            return;
        }
        let pi = (p - 1) as usize;
        let at = self.players[pi].pos;
        match a {
            Act::Skip => self.film = -1.0,
            Act::Noise(pos, loud) => self.noise(pos, loud),
            Act::Battery => {
                if let Some(i) = self.holding(p, BATTERY) {
                    self.items[i].gone = true;
                    self.items[i].holder = 0;
                    self.emit(EV_PICKUP, at, p as i32);
                }
            }
            Act::Drop(pos) => {
                if let Some(i) = self.held_by(p) {
                    let floor = house
                        .floor_at(pos.x, pos.z, pos.y + 0.3, self.hatch_open > 0.5)
                        .unwrap_or(at.y);
                    self.items[i].holder = 0;
                    self.items[i].pos = v3(pos.x, floor, pos.z);
                    self.emit(EV_DROP, self.items[i].pos, 0);
                    self.noise(self.items[i].pos, 0.45);
                }
            }
            Act::Throw(from, vel) => {
                if let Some(i) = self.held_by(p) {
                    self.items[i].holder = 0;
                    self.items[i].flying = true;
                    self.items[i].pos = from;
                    self.items[i].vel = vel;
                }
            }
            Act::Code(code) => {
                if !self.has(F_POWER) || self.has(F_KEYPAD) {
                    return;
                }
                let c = self.keypad_code;
                let want = c[0] as u16 * 1000 + c[1] as u16 * 100 + c[2] as u16 * 10 + c[3] as u16;
                let pos = house.fix.keypad;
                if code == want {
                    self.flags |= F_KEYPAD;
                    self.emit(EV_BEEP_OK, pos, 0);
                } else {
                    self.emit(EV_BEEP_BAD, pos, 0);
                    self.noise(pos, 0.4);
                }
            }
            Act::SafeCode(code) => {
                if self.has(F_SAFE) {
                    return;
                }
                let c = self.safe_code;
                let want = c[0] as u16 * 100 + c[1] as u16 * 10 + c[2] as u16;
                let pos = house.fix.safe;
                if code == want {
                    self.flags |= F_SAFE;
                    self.emit(EV_SAFE, pos, 1);
                } else {
                    self.emit(EV_SAFE, pos, 0);
                }
            }
            Act::GateCode(code) => {
                if self.has(F_GATE) {
                    return;
                }
                let c = self.gate_code;
                let want = c[0] as u16 * 1000 + c[1] as u16 * 100 + c[2] as u16 * 10 + c[3] as u16;
                let pos = house.fix.gate_dial;
                if code == want {
                    self.flags |= F_GATE;
                    self.door_want[D_GATE as usize] = true;
                    self.emit(EV_BEEP_OK, pos, 0);
                    let g = house.doors[D_GATE as usize].centre;
                    self.emit(EV_DOOR_OPEN, g, D_GATE as i32);
                    // Iron on iron: the whole garden hears the gate go.
                    self.noise(g, 0.9);
                } else {
                    self.emit(EV_BEEP_BAD, pos, 0);
                    self.noise(pos, 0.35);
                }
            }
            Act::Clock(hour) => {
                if self.has(F_CLOCK) {
                    return;
                }
                let ck = house.fix.clock.add(v3(0.2, 1.7, 0.0));
                if hour == self.death_hour as u16 {
                    self.flags |= F_CLOCK;
                    self.emit(EV_CLOCK_OPEN, ck, hour as i32);
                    self.noise(ck, 0.55);
                } else {
                    // It strikes the wrong hour, loud through the hall.
                    self.emit(EV_CLOCK, ck, hour.min(12) as i32);
                    self.noise(ck, 0.85);
                }
            }
            Act::Piano(keys) => {
                if self.has(F_REST) {
                    return;
                }
                let at = house.fix.piano;
                if keys == TUNE && self.has(F_DOLLBED) {
                    self.flags |= F_REST;
                    self.rest = 0.0;
                    self.emit(EV_PIANO, at, 2);
                    self.emit(EV_REST, house.fix.cot, 0);
                } else if keys == TUNE {
                    // Her tune: he stops to hear it, then comes to the keys.
                    self.emit(EV_PIANO, at, 1);
                    self.noise(at, 0.5);
                    let k = &mut self.keeper;
                    if !matches!(k.state, KState::Down | KState::Catch) {
                        k.listen = TUNE_LISTEN * 0.6;
                        k.wake_to = Some(at);
                    }
                } else {
                    self.emit(EV_PIANO, at, 0);
                    self.noise(at, 0.8);
                }
            }
            Act::Use(t) => self.use_target(house, p, t),
            Act::Fire(from, dir) => self.fire(house, p, from, dir),
        }
    }

    /// Whether player p stands in the yard behind the wing, where the bar
    /// across the back door can be lifted.
    fn outside_back(&self, p: u8) -> bool {
        self.players
            .get((p as usize).wrapping_sub(1))
            .map(|pl| pl.pos.z > 12.0 && pl.pos.x > 22.0 && pl.pos.x < 32.0)
            .unwrap_or(false)
    }

    fn use_target(&mut self, house: &House, p: u8, t: Target) {
        let held = self.held_by(p);
        let held_kind = held.map(|i| self.items[i].kind);
        match t {
            Target::Item(i) => {
                let i = i as usize;
                let Some(it) = self.items.get(i).copied() else {
                    return;
                };
                if it.holder != 0 || it.gone || self.locked(&it) {
                    return;
                }
                // A torn piece of the map goes into the one everyone shares.
                if it.kind == MAP_PIECE {
                    self.items[i].gone = true;
                    self.items[i].in_safe = false;
                    let n = self.map_pieces();
                    self.emit(EV_MAP_PIECE, it.pos, n as i32);
                    return;
                }
                // A flare picked up with an empty flare gun in hand goes in it.
                if it.kind == FLARE {
                    if let Some(g) = held.filter(|g| self.items[*g].kind == FLARE_GUN) {
                        if self.items[g].charges == 0 {
                            self.items[g].charges = 1;
                            self.items[i].gone = true;
                            self.emit(EV_PICKUP, it.pos, p as i32);
                            return;
                        }
                    }
                }
                // One thing at a time: what was in hand goes where this was.
                if let Some(h) = held {
                    self.items[h].holder = 0;
                    self.items[h].pos = it.pos;
                    self.items[h].in_safe = false;
                }
                self.items[i].holder = p;
                self.items[i].in_safe = false;
                self.emit(EV_PICKUP, it.pos, p as i32);
            }
            Target::Door(d) => {
                let d = d as usize;
                if d >= self.door_want.len() {
                    return;
                }
                let open = !self.door_want[d];
                self.door_want[d] = open;
                self.door_by_player[d] = open;
                let c = house.doors[d].centre;
                self.emit(if open { EV_DOOR_OPEN } else { EV_DOOR_CLOSE }, c, d as i32);
                let run = self.players[(p - 1) as usize].run;
                self.noise(c, if run { 0.5 } else { 0.28 });
                // A bell he hung on it.
                if self
                    .traps
                    .iter()
                    .any(|t| t.kind == 2 && t.armed && t.door as usize == d)
                {
                    self.emit(EV_BELL, c.add(v3(0.0, 1.2, 0.0)), d as i32);
                    self.noise(c, 0.95);
                }
            }
            Target::Padlock => {
                if held_kind == Some(PADLOCK_KEY) {
                    self.flags |= F_PADLOCK;
                    self.consume(held);
                    self.emit(EV_UNLOCK, house.doors[0].centre, 0);
                    self.noise(house.doors[0].centre, 0.3);
                }
            }
            Target::Chain => {
                if held_kind == Some(CUTTERS) {
                    self.flags |= F_CHAIN;
                    self.emit(EV_CHAIN, house.doors[0].centre, 0);
                    self.noise(house.doors[0].centre, 0.55);
                }
            }
            Target::Plank => {
                if held_kind == Some(HAMMER) {
                    self.flags |= F_PLANK;
                    self.emit(EV_PRY, house.doors[0].centre, 0);
                    self.noise(house.doors[0].centre, 0.95);
                }
            }
            Target::Keypad => {}
            Target::FrontDoor => {
                if self.flags & FRONT_LOCKS == FRONT_LOCKS && !self.door_want[0] {
                    self.door_want[0] = true;
                    self.emit(EV_DOOR_OPEN, house.doors[0].centre, 0);
                }
            }
            Target::Boards => {
                if held_kind == Some(CROWBAR) {
                    self.flags |= F_BOARDS;
                    let c = house.doors[D_CUPBOARD as usize].centre;
                    self.emit(EV_PRY, c, 0);
                    self.noise(c, 0.9);
                }
            }
            Target::CellarLock => {
                if held_kind == Some(CELLAR_KEY) {
                    self.flags |= F_CELLAR;
                    self.consume(held);
                    let c = house.doors[D_BASEMENT as usize].centre;
                    self.emit(EV_UNLOCK, c, 0);
                }
            }
            Target::Hatch => {
                if held_kind == Some(HOOK) {
                    self.flags |= F_HATCH;
                    self.emit(EV_HATCH, house.fix.hatch_pull, 0);
                    self.noise(house.fix.hatch_pull, 0.5);
                }
            }
            Target::FuseBox => {
                if held_kind == Some(FUSE) && !self.has(F_POWER) {
                    self.flags |= F_POWER;
                    self.consume(held);
                    self.emit(EV_POWER, house.fix.fuse_box, 0);
                    self.noise(house.fix.fuse_box, 0.5);
                }
            }
            Target::Safe => {}
            Target::GateDial | Target::AtticWindow => {}
            Target::Bricks => {
                if held_kind == Some(CROWBAR) && !self.has(F_TUNNEL) {
                    self.flags |= F_TUNNEL;
                    let d = D_TUNNEL as usize;
                    self.door_want[d] = true;
                    self.door_open[d] = 1.0;
                    let c = house.doors[d].centre;
                    self.emit(EV_PRY, c, 0);
                    self.noise(c, 1.0);
                }
            }
            Target::BackBar => {
                if self.outside_back(p) && !self.has(F_BACKBAR) {
                    self.flags |= F_BACKBAR;
                    let d = D_BACKDOOR as usize;
                    let c = house.doors[d].centre;
                    self.emit(EV_UNLOCK, c, 0);
                    self.noise(c, 0.3);
                }
            }
            Target::Car => {
                if !self.has(F_FUELED) && held_kind == Some(FUEL) {
                    self.flags |= F_FUELED;
                    self.consume(held);
                    self.emit(EV_FUEL, house.fix.car, 0);
                } else if self.has(F_FUELED) && !self.has(F_IGNITION) && held_kind == Some(CAR_KEY)
                {
                    self.flags |= F_IGNITION;
                    self.consume(held);
                    self.emit(EV_UNLOCK, house.fix.car, 0);
                } else if self.has(F_IGNITION) && self.garage_lift > 0.9 {
                    // Everyone near the car gets in.
                    let car = house.fix.car;
                    self.emit(EV_CAR, car, 0);
                    for q in 0..4 {
                        let pl = &self.players[q];
                        if pl.present
                            && !pl.escaped
                            && pl.down <= 0.0
                            && flat_dist(pl.pos, car) < 4.0
                            && level_of(pl.pos.y + 0.2) == 1
                        {
                            self.escape(q as u8 + 1);
                        }
                    }
                }
            }
            Target::GarageButton => {
                if self.has(F_POWER) && !self.has(F_GARAGE) {
                    self.flags |= F_GARAGE;
                    self.emit(EV_GARAGE, house.fix.garage_button, 0);
                    self.noise(house.fix.garage_button, 1.2);
                }
            }
            Target::Trap(i) => {
                if let Some(t) = self.traps.get_mut(i as usize) {
                    if t.armed && t.kind == 1 {
                        t.armed = false;
                        let pos = t.pos;
                        self.emit(EV_DISARM, pos, 0);
                        self.noise(pos, 0.35);
                    }
                }
            }
            Target::FlareBox => {
                if held_kind == Some(CROWBAR) && !self.has(F_FLAREBOX) {
                    self.flags |= F_FLAREBOX;
                    let c = house.fix.flare_box;
                    self.emit(EV_PRY, c, 0);
                    self.noise(c, 0.6);
                }
            }
            Target::Clock | Target::Piano => {}
            Target::Dumbwaiter(end) => {
                let d = house.fix.dumb.add(v3(0.0, 3.0 * end as f32, 0.0));
                if end == 1 && !self.has(F_DUMB) {
                    if matches!(held_kind, Some(HAMMER) | Some(CROWBAR)) {
                        self.flags |= F_DUMB;
                        self.emit(EV_PRY, d, 0);
                        self.noise(d, 0.8);
                    }
                    return;
                }
                let here = if end == 0 {
                    self.dumb < 0.05
                } else {
                    self.dumb > 0.95
                };
                if here {
                    if let Some(h) = held {
                        let n = self
                            .items
                            .iter()
                            .filter(|it| it.holder == 0 && !it.gone && self.in_car(it.pos))
                            .count();
                        let slot = [-0.15f32, 0.15, 0.0][n.min(2)];
                        self.items[h].holder = 0;
                        self.items[h].pos = d.add(v3(0.0, 0.02, slot));
                        self.emit(EV_DROP, d, 0);
                        return;
                    }
                    self.dumb_up = end == 0;
                } else {
                    self.dumb_up = end == 1;
                }
                self.emit(EV_DUMB, d, self.dumb_up as i32);
                self.noise(d, 0.35);
            }
            Target::Cot => {
                if held_kind == Some(DOLL) && !self.has(F_DOLLBED) {
                    self.flags |= F_DOLLBED;
                    self.consume(held);
                    self.emit(EV_DOLLBED, house.fix.cot, 0);
                }
            }
            Target::Slab => {
                let me = self.players[(p - 1) as usize].pos;
                if self.slab_by == p {
                    self.slab_by = 0;
                } else if self.slab_by == 0 && flat_dist(me, house.fix.slab) < 2.0 {
                    self.slab_by = p;
                    self.slab_side = (me.z - house.fix.slab.z).signum();
                    self.emit(EV_SLAB_UP, house.fix.slab, p as i32);
                    self.noise(house.fix.slab, 0.4);
                }
            }
            Target::Lever(i) => {
                let i = i as usize;
                if self.has(F_LEVERS) || self.levers[i] > 0.0 {
                    return;
                }
                self.levers[i] = LEVER_WINDOW;
                let l = house.fix.levers[i];
                self.emit(EV_LEVER, l, i as i32);
                self.noise(l, 0.4);
                if self.levers[1 - i] > 0.0 {
                    self.flags |= F_LEVERS;
                    let d = D_CART as usize;
                    self.door_want[d] = true;
                    let c = house.doors[d].centre;
                    self.emit(EV_CART, c, 0);
                    self.emit(EV_DOOR_OPEN, c, d as i32);
                    self.noise(c, 0.9);
                } else {
                    // Its chain runs off under the lawn to the gate.
                    let c = house.doors[D_CART as usize].centre;
                    self.noise(c, 0.3);
                }
            }
            Target::Note(_) | Target::Hide(_) => {}
        }
    }

    // ---- what stops him -----------------------------------------------------------

    /// Where a line from `from` along `dir` first meets him, within `max`
    /// metres and not through a wall or a shut door.
    pub fn ray_keeper(&self, house: &House, from: V3, dir: V3, max: f32) -> Option<V3> {
        let k = &self.keeper;
        let a = k.pos.add(v3(0.0, 0.25, 0.0));
        let b = k.pos.add(v3(0.0, 2.2 - 0.9 * k.kneel, 0.0));
        let d = dir.norm();
        // Closest points between the line and his spine.
        let u = b.sub(a);
        let w = from.sub(a);
        let (aa, bb, cc, dd, ee) = (d.dot(d), d.dot(u), u.dot(u), d.dot(w), u.dot(w));
        let den = aa * cc - bb * bb;
        let (mut sc, mut tc) = if den.abs() < 1e-6 {
            (0.0, ee / cc)
        } else {
            ((bb * ee - cc * dd) / den, (aa * ee - bb * dd) / den)
        };
        tc = tc.clamp(0.0, 1.0);
        sc = sc.max(0.0);
        let on_ray = from.add(d.scale(sc));
        let on_him = a.add(u.scale(tc));
        if sc > max || on_ray.sub(on_him).len() > 0.38 {
            return None;
        }
        let doors = self.door_boxes(house);
        if house.blocked(from, on_ray, &doors) {
            return None;
        }
        Some(on_ray)
    }

    /// Where a flare that missed comes to rest: the first wall along the line.
    fn flare_lands(&self, house: &House, from: V3, dir: V3, max: f32) -> V3 {
        let doors = self.door_boxes(house);
        let d = dir.norm();
        let mut last = from;
        let mut s = 0.3;
        while s < max {
            let p = from.add(d.scale(s));
            if house.blocked(last, p, &doors) {
                break;
            }
            last = p;
            s += 0.3;
        }
        let floor = house
            .floor_at(last.x, last.z, last.y + 0.2, self.hatch_open > 0.5)
            .unwrap_or(last.y - 1.0);
        v3(last.x, floor + 0.03, last.z)
    }

    /// He stops: on the floor for the flare, clawing at his face for the
    /// spray. He is never killed; he gets up angrier and goes looking.
    fn stop_keeper(&mut self, state: KState, secs: f32, from: V3) {
        let k = &mut self.keeper;
        k.state = state;
        k.timer = 0.0;
        k.stop_for = secs;
        k.path.clear();
        k.path_i = 0;
        k.halt = 0.0;
        k.listen = 0.0;
        k.startle = 0.0;
        k.check = None;
        k.wake_to = Some(from);
        k.anger = (k.anger + 1).min(4);
        let at = k.pos;
        self.emit(EV_FELL, at, secs as i32);
    }

    /// Use what is in hand on him.
    fn fire(&mut self, house: &House, p: u8, from: V3, dir: V3) {
        let Some(i) = self.held_by(p) else {
            return;
        };
        let kind = self.items[i].kind;
        if !matches!(kind, FLARE_GUN | SPRAY | MUSIC_BOX) {
            return;
        }
        if self.items[i].charges == 0 {
            self.emit(EV_DRY, from, kind as i32);
            return;
        }
        self.items[i].charges -= 1;
        let dir = dir.norm();
        match kind {
            FLARE_GUN => {
                let hit = self.ray_keeper(house, from, dir, 18.0);
                self.emit(EV_FLARE, from, hit.is_some() as i32);
                // The bang wakes the house: he hears it from anywhere.
                self.noise(from, 1.8);
                let land = match hit {
                    Some(h) => {
                        let f = house
                            .floor_at(h.x, h.z, h.y + 0.2, self.hatch_open > 0.5)
                            .unwrap_or(h.y - 1.0);
                        v3(h.x, f + 0.03, h.z)
                    }
                    None => self.flare_lands(house, from, dir, 18.0),
                };
                self.flare_burn = Some((land, FLARE_DOWN));
                if hit.is_some() {
                    self.stop_keeper(KState::Down, FLARE_DOWN, from);
                }
            }
            SPRAY => {
                let k = &self.keeper;
                let face = k.pos.add(v3(0.0, 2.05 - 0.9 * k.kneel, 0.0));
                let to = face.sub(from);
                let doors = self.door_boxes(house);
                let hit = !matches!(k.state, KState::Down)
                    && to.len() < 1.9
                    && to.norm().dot(dir) > 0.82
                    && !house.blocked(from, face, &doors);
                self.emit(EV_SPRAY, from, hit as i32);
                self.noise(from, 0.3);
                if hit {
                    self.stop_keeper(KState::Reel, SPRAY_REEL, from);
                }
                if self.items[i].charges == 0 {
                    self.items[i].gone = true;
                    self.items[i].holder = 0;
                }
            }
            _ => {
                // Her tune. Wherever he is, he stops and listens; then he
                // comes to find who wound it.
                self.emit(EV_TUNE, from, p as i32);
                let k = &mut self.keeper;
                if !matches!(k.state, KState::Down | KState::Catch) {
                    k.listen = TUNE_LISTEN;
                    k.wake_to = Some(from);
                    k.head_want = clamp(wrap_angle(yaw_to(k.pos, from) - k.yaw), -1.5, 1.5);
                }
            }
        }
    }

    fn consume(&mut self, held: Option<usize>) {
        if let Some(i) = held {
            self.items[i].gone = true;
            self.items[i].holder = 0;
        }
    }

    pub fn escape(&mut self, p: u8) {
        let pi = (p - 1) as usize;
        if self.players[pi].escaped {
            return;
        }
        self.players[pi].escaped = true;
        if let Some(i) = self.held_by(p) {
            self.items[i].holder = 0;
            self.items[i].pos = self.players[pi].pos;
        }
        self.escaped_at = self.time;
        let pos = self.players[pi].pos;
        self.emit(EV_ESCAPED, pos, p as i32);
    }

    // ---- the host's step -----------------------------------------------------------

    /// Advance everything the host owns.
    pub fn step(&mut self, house: &House, dt: f32) {
        // The story first: the house holds its breath until it ends.
        if self.film >= 0.0 {
            self.film += dt;
            if self.film >= crate::film::length() {
                self.film = -1.0;
            }
            return;
        }
        self.time += dt;
        if self.phase != Phase::Playing {
            return;
        }
        let before = self.day_time;
        self.day_time += dt;
        if before < MIDNIGHT && self.day_time >= MIDNIGHT {
            // Twelve on a bell with no rope. If the map is whole, the chalk
            // wakes and shows everyone in the house, for a while.
            self.emit(EV_MIDNIGHT, v3(-4.6, 6.5, 5.0), self.map_pieces() as i32);
            if self.map_pieces() >= 3 {
                self.map_live = MAP_LIVE;
            }
        }
        if self.rest >= 0.0 {
            self.step_rest(house, dt);
            return;
        }
        self.since_contact += dt;
        for n in self.noises.iter_mut() {
            n.age += dt;
        }
        self.noises.retain(|n| n.age < 3.0);
        for p in self.players.iter_mut() {
            p.down = (p.down - dt).max(0.0);
        }
        self.animate(dt);
        self.step_items(house, dt);
        self.step_vases(house);
        self.step_traps(house, dt);
        self.learn(house);
        self.step_keeper(house, dt);
        self.step_pale(house, dt);
        self.director(house, dt);
        self.step_puzzles(house, dt);
        // Out through the cart gate, east into the fields.
        if self.door_open[D_CART as usize] > 0.6 {
            for q in 0..4 {
                let pl = &self.players[q];
                if pl.present && !pl.escaped && pl.pos.x > 36.4 && level_of(pl.pos.y + 0.2) == 1 {
                    self.escape(q as u8 + 1);
                }
            }
        }
        // Out through the gate and into the lane: away.
        if self.door_open[D_GATE as usize] > 0.6 {
            for q in 0..4 {
                let pl = &self.players[q];
                if pl.present && !pl.escaped && pl.pos.z > 30.6 && level_of(pl.pos.y + 0.2) == 1 {
                    self.escape(q as u8 + 1);
                }
            }
        }
    }

    /// The dumbwaiter's rope, the stone door someone holds aside, the cart
    /// gate's levers springing back.
    fn step_puzzles(&mut self, house: &House, dt: f32) {
        let want = if self.dumb_up { 1.0 } else { 0.0 };
        let d = clamp(want - self.dumb, -dt * 0.3, dt * 0.3);
        if d != 0.0 {
            let riders: Vec<usize> = (0..self.items.len())
                .filter(|i| {
                    let it = &self.items[*i];
                    it.holder == 0 && !it.gone && !it.flying && self.in_car(it.pos)
                })
                .collect();
            self.dumb += d;
            for i in riders {
                self.items[i].pos.y += d * 3.0;
            }
        }
        let sl = house.fix.slab;
        if self.slab_by != 0 {
            let pl = &self.players[(self.slab_by - 1) as usize];
            let dz = pl.pos.z - sl.z;
            let crossed = dz.abs() > 0.2 && dz.signum() != self.slab_side;
            if !pl.present || pl.escaped || pl.down > 0.0 || flat_dist(pl.pos, sl) > 2.3 || crossed
            {
                self.slab_by = 0;
            }
        }
        let k = self.keeper.pos;
        let keeper_near = flat_dist(k, sl) < 2.4 && (k.y - sl.y).abs() < 1.6;
        let ds = D_SLAB as usize;
        let open = self.slab_by != 0 || keeper_near;
        if self.door_want[ds] && !open {
            self.emit(EV_SLAB_DOWN, sl.add(v3(0.0, 1.0, 0.0)), 0);
            // He hears it fall when someone let it go, never when it drops
            // behind his own back (or he would come back for it all night).
            if self.slab_held_was {
                self.noise(sl, 0.6);
            }
        }
        self.slab_held_was = self.slab_by != 0;
        self.door_want[ds] = open;
        for i in 0..2 {
            if self.levers[i] > 0.0 {
                self.levers[i] -= dt;
                if self.levers[i] <= 0.0 {
                    self.levers[i] = 0.0;
                    if !self.has(F_LEVERS) {
                        let l = house.fix.levers[i];
                        self.emit(EV_LEVER_BACK, l, i as i32);
                    }
                }
            }
        }
    }

    /// She sleeps: the pale thing goes to her cot, he sits down where he
    /// stands, and after a little while the house lets everyone go.
    fn step_rest(&mut self, house: &House, dt: f32) {
        self.rest += dt;
        self.map_live = 0.0;
        let cot = house.fix.cot.add(v3(0.0, -0.55, 0.0));
        self.pale.pos = self.pale.pos.lerp(cot, (dt * 0.4).min(1.0));
        self.pale.moving = false;
        self.pale_goal = self.pale.pos;
        let k = &mut self.keeper;
        k.speed_now = 0.0;
        k.path.clear();
        if k.state != KState::Down {
            k.state = KState::Down;
        }
        k.goal = k.pos;
        if self.rest > 7.0 {
            for q in 0..4 {
                let pl = &self.players[q];
                if pl.present && !pl.escaped {
                    self.escape(q as u8 + 1);
                }
            }
        }
    }

    /// Doors swing, the garage door lifts, the hatch drops: on every machine.
    pub fn animate(&mut self, dt: f32) {
        for i in 0..self.door_open.len() {
            let want = if self.door_want[i] { 1.0 } else { 0.0 };
            let rate = if i == D_FRONT as usize || i == D_GATE as usize || i == D_CART as usize {
                0.6
            } else if i == D_SLAB as usize {
                // Stone: slow to heave aside, quick to fall back.
                if self.door_want[i] {
                    0.9
                } else {
                    2.6
                }
            } else {
                1.6
            };
            let d = want - self.door_open[i];
            self.door_open[i] += d.signum() * (dt * rate).min(d.abs());
        }
        let g = if self.has(F_GARAGE) { 1.0 } else { 0.0 };
        self.garage_lift += clamp(g - self.garage_lift, -dt * 0.25, dt * 0.25);
        let h = if self.has(F_HATCH) { 1.0 } else { 0.0 };
        self.hatch_open += clamp(h - self.hatch_open, -dt * 1.2, dt * 1.2);
        self.haunt.rock_t += dt;
        self.haunt.rock *= 1.0 - (dt * 0.15).min(1.0);
        self.haunt.flicker = (self.haunt.flicker - dt).max(0.0);
        let k = &mut self.keeper;
        let down = if k.state == KState::Down { 1.0 } else { 0.0 };
        let reel = if k.state == KState::Reel { 1.0 } else { 0.0 };
        k.fall += (down - k.fall) * (dt * if down > 0.5 { 3.2 } else { 1.1 }).min(1.0);
        k.reel_k += (reel - k.reel_k) * (dt * 4.0).min(1.0);
        self.map_live = (self.map_live - dt).max(0.0);
        if let Some((_, left)) = self.flare_burn.as_mut() {
            *left -= dt;
            if *left <= 0.0 {
                self.flare_burn = None;
            }
        }
    }

    fn step_items(&mut self, house: &House, dt: f32) {
        let doors = self.door_boxes(house);
        for i in 0..self.items.len() {
            if !self.items[i].flying {
                continue;
            }
            let it = self.items[i];
            let vel = it.vel.add(v3(0.0, -9.8 * dt, 0.0));
            let next = it.pos.add(vel.scale(dt));
            let hit = house
                .boxes
                .iter()
                .chain(doors.iter())
                .any(|b| b.hit(it.pos, next).is_some());
            let floor = house.floor_at(next.x, next.z, it.pos.y, self.hatch_open > 0.5);
            let landed = floor.map(|f| next.y <= f).unwrap_or(next.y < -3.5);
            if hit || landed {
                self.items[i].flying = false;
                if it.kind == BOTTLE {
                    self.items[i].gone = true;
                    self.emit(EV_SHATTER, it.pos, 0);
                    self.noise(it.pos, 0.9);
                } else {
                    let f = house
                        .floor_at(it.pos.x, it.pos.z, it.pos.y, self.hatch_open > 0.5)
                        .unwrap_or(it.pos.y);
                    self.items[i].pos = v3(it.pos.x, f, it.pos.z);
                    self.emit(EV_DROP, self.items[i].pos, 0);
                    self.noise(self.items[i].pos, 0.5);
                }
            } else {
                self.items[i].pos = next;
                self.items[i].vel = vel;
            }
        }
    }

    fn step_vases(&mut self, _house: &House) {
        for i in 0..self.vases.len() {
            if self.vases[i].1 {
                continue;
            }
            let v = self.vases[i].0;
            let knocked = self.players.iter().any(|p| {
                p.present
                    && p.hidden.is_none()
                    && !p.escaped
                    && (p.pos.y - (v.y - 0.8)).abs() < 1.0
                    && flat_dist(p.pos, v) < 0.42
                    && !p.crouch
            });
            if knocked {
                self.vases[i].1 = true;
                self.emit(EV_VASE, v, i as i32);
                self.noise(v, 0.85);
            }
        }
    }

    // ---- the Keeper ------------------------------------------------------------------

    fn edge_open(&self, e: &Edge) -> bool {
        if e.ladder {
            return self.hatch_open > 0.9;
        }
        match e.door {
            Some(D_BASEMENT) => self.has(F_CELLAR),
            Some(D_FRONT) => self.door_want[D_FRONT as usize],
            Some(D_GARAGE) => self.garage_lift > 0.7,
            Some(D_TUNNEL) => self.has(F_TUNNEL),
            // He heaves the stone aside himself.
            Some(D_SLAB) => true,
            Some(D_CART) => false,
            Some(D_BACKDOOR) => self.has(F_BACKBAR),
            // He never lets himself out.
            Some(D_GATE) => false,
            _ => true,
        }
    }

    /// Which nodes he can walk to from where he stands, through the doors
    /// that are open to him now.
    fn reachable(&self, house: &House) -> Vec<bool> {
        let k = self.keeper.pos;
        let lvl = level_of(k.y + 0.2);
        let start = house
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| level_of(n.y + 0.2) == lvl)
            .min_by(|a, b| {
                let (da, db) = (a.1.sub(k).len(), b.1.sub(k).len());
                da.partial_cmp(&db).unwrap_or(core::cmp::Ordering::Equal)
            })
            .map(|(i, _)| i)
            .unwrap_or(0);
        let mut seen = vec![false; house.nodes.len()];
        seen[start] = true;
        let mut grew = true;
        while grew {
            grew = false;
            for e in &house.edges {
                if seen[e.a] != seen[e.b] && self.edge_open(e) {
                    seen[e.a] = true;
                    seen[e.b] = true;
                    grew = true;
                }
            }
        }
        seen
    }

    fn plan_to(&mut self, house: &House, goal: V3) {
        let extra = self.door_boxes(house);
        let from = house.nearest_node(self.keeper.pos, &extra);
        let to = house.nearest_node(goal, &[]);
        let path = house.path(from, to, &|e: &Edge| self.edge_open(e));
        // Already part way along the first leg (half way down the stairs,
        // say): carry on to the second node instead of turning back to the
        // first, or a chase that replans every 0.4 s rocks him on the spot.
        let mut start = 0;
        if path.len() >= 2 {
            let (a, b) = (house.nodes[path[0]], house.nodes[path[1]]);
            let k = self.keeper.pos;
            if k.sub(b).len() < a.sub(b).len() && k.sub(a).len() > 0.3 {
                start = 1;
            }
        }
        self.keeper.path = path;
        self.keeper.path_i = start;
        self.keeper.goal = goal;
    }

    /// Whether the Keeper can see player q, and how plainly (0..1).
    fn sees(&self, house: &House, q: usize, extra: &[Aabb], lit: &dyn Fn(V3) -> bool) -> f32 {
        let p = &self.players[q];
        if !p.present || p.escaped || p.down > 0.0 {
            return 0.0;
        }
        let k = &self.keeper;
        let eye = k.pos.add(v3(0.0, 1.95, 0.0));
        let body = p.pos.add(v3(0.0, if p.crouch { 0.6 } else { 1.1 }, 0.0));
        let to = body.sub(eye);
        let d = to.len();
        if p.hidden.is_some() {
            return 0.0;
        }
        // Close enough to feel, whatever the light.
        if d < [1.0f32, 1.3, 1.5][self.difficulty.min(2) as usize]
            && (p.pos.y - k.pos.y).abs() < 1.2
        {
            return 1.0;
        }
        let chasing = k.state == KState::Chase;
        // In the dark, with no torch, he has to be close; on Normal closer.
        let dark = [0.22f32, 0.3, 0.36][self.difficulty.min(2) as usize];
        let mut vis: f32 = if p.light {
            1.0
        } else if lit(body) {
            0.55
        } else {
            dark
        };
        if p.crouch {
            vis *= [0.45f32, 0.6, 0.65][self.difficulty.min(2) as usize];
        }
        let range = if chasing { 18.0 } else { 15.0 * vis };
        if d > range {
            return 0.0;
        }
        let fwd = look_dir(k.yaw, 0.0);
        let cos = to.scale(1.0 / d.max(0.01)).dot(fwd);
        let cone = if chasing { 0.1 } else { 0.55 };
        if cos < cone {
            return 0.0;
        }
        if house.blocked(eye, body, extra) {
            return 0.0;
        }
        (1.0 - d / range).max(0.15)
    }

    fn step_keeper(&mut self, house: &House, dt: f32) {
        let extra = self.door_boxes(house);
        let lamps: Vec<(V3, f32, u8)> = house
            .lamps
            .iter()
            .filter(|l| {
                l.kind != LampKind::Moon
                    && !(l.kind == LampKind::Dying && self.has(F_LAMP_DEAD))
                    && !(l.kind == LampKind::Power && !self.has(F_POWER))
                    && l.kind != LampKind::Porch
            })
            .map(|l| (l.pos, l.radius, l.room))
            .collect();
        let lit = |p: V3| lamps.iter().any(|(lp, r, _)| lp.sub(p).len() < r * 0.7);
        self.keeper.grace = (self.keeper.grace - dt).max(0.0);
        self.keeper.halt = (self.keeper.halt - dt).max(0.0);
        self.keeper.alert = (self.keeper.alert - dt).max(0.0);
        // The head turns fast and stops dead; the body comes round slowly
        // behind it, and the head straightens as it does.
        let hw = self.keeper.head_want;
        let hd = hw - self.keeper.head;
        self.keeper.head += hd.signum() * (dt * 16.0).min(hd.abs());
        // Her tune: he stands quite still and listens, whatever he was
        // doing; when it ends he goes to find who wound it.
        let was_listening = self.keeper.listen > 0.0;
        self.keeper.listen = (self.keeper.listen - dt).max(0.0);
        let listening = self.keeper.listen > 0.0;
        if was_listening && !listening {
            let to = self.keeper.wake_to.take().unwrap_or(self.keeper.pos);
            self.keeper.state = KState::Investigate;
            self.keeper.timer = 0.0;
            self.keeper.heard = 1.0;
            self.keeper.alert = 15.0;
            self.plan_to(house, to);
        }
        let stopped = listening || matches!(self.keeper.state, KState::Down | KState::Reel);
        if self.keeper.halt <= 0.0 {
            self.keeper.head_want *= 1.0 - (dt * 1.5).min(1.0);
        }
        self.keeper.timer += dt;
        self.keeper.repath -= dt;
        for s in self.keeper.since_seen.iter_mut() {
            *s += dt;
        }

        // Look.
        let mut best: Option<(usize, f32)> = None;
        for q in 0..4 {
            let v = self.sees(house, q, &extra, &lit);
            if v > 0.0 {
                self.keeper.since_seen[q] = 0.0;
                self.keeper.seen[q] += dt * (0.8 + v * 3.0);
                if best.map(|b| v > b.1).unwrap_or(true) {
                    best = Some((q, v));
                }
            } else {
                self.keeper.seen[q] = (self.keeper.seen[q] - dt * 0.5).max(0.0);
            }
        }
        let st = self.keeper.state;
        let can_hunt =
            !matches!(st, KState::Stare | KState::Catch) && self.keeper.grace <= 0.0 && !stopped;
        if let Some((q, _)) = best {
            if can_hunt
                && self.keeper.seen[q] > [0.75f32, 0.5, 0.35][self.difficulty.min(2) as usize]
            {
                if st != KState::Chase {
                    let pos = self.players[q].pos;
                    self.emit(EV_SPOTTED, pos, q as i32 + 1);
                    self.keeper.state = KState::Chase;
                    self.keeper.repath = 0.0;
                    self.keeper.startle = [0.9f32, 0.45, 0.0][self.difficulty.min(2) as usize];
                    let kp = self.keeper.pos;
                    self.keeper.head_want =
                        clamp(wrap_angle(yaw_to(kp, pos) - self.keeper.yaw), -1.5, 1.5);
                }
                self.keeper.target = q as u8 + 1;
                self.keeper.last_seen = self.players[q].pos;
                self.keeper.lost = 0.0;
                self.since_contact = 0.0;
            }
        }

        // Listen (not while chasing someone he can see).
        if !stopped
            && !matches!(
                self.keeper.state,
                KState::Chase | KState::Stare | KState::Catch | KState::Check
            )
        {
            let k = self.keeper.pos;
            let mut loudest: Option<(V3, f32)> = None;
            for n in &self.noises {
                let floors =
                    (level_of(n.pos.y + 0.2) as i32 - level_of(k.y + 0.2) as i32).abs() as f32;
                let reach =
                    20.0 * rules(self.difficulty).hearing * (1.0 + (self.day as f32 - 1.0) * 0.06);
                let heard = n.loud - n.pos.sub(k).len() / reach - floors * 0.22 - n.age * 0.1;
                if heard > 0.06 && loudest.map(|l| heard > l.1).unwrap_or(true) {
                    loudest = Some((n.pos, heard));
                }
            }
            if let Some((pos, heard)) = loudest {
                if self.keeper.state != KState::Investigate || heard > self.keeper.heard + 0.05 {
                    // His head snaps toward it first; he stands dead still,
                    // listening; only then does the body turn and go.
                    let rel = wrap_angle(yaw_to(self.keeper.pos, pos) - self.keeper.yaw);
                    self.keeper.head_want = clamp(rel, -1.5, 1.5);
                    self.keeper.halt = 1.1 + self.rng.f() * 0.6;
                    self.keeper.alert = 12.0;
                    let head = self.keeper.pos.add(v3(0.0, 2.1, 0.0));
                    self.emit(EV_HEAD, head, 1);
                    self.last_heard = Some(pos);
                    self.keeper.state = KState::Investigate;
                    self.keeper.lost = 0.0;
                    self.keeper.heard = heard;
                    self.keeper.timer = 0.0;
                    self.plan_to(house, pos);
                    // Out of the "away" calm: the house is awake now.
                    self.away_for = 0.0;
                }
                self.noises.retain(|n| n.pos.sub(pos).len() > 0.5);
            }
        }

        match self.keeper.state {
            KState::Away | KState::Patrol => {
                if self.keeper.state == KState::Away && self.day_time > self.away_for {
                    self.keeper.state = KState::Patrol;
                }
                if self.keeper.path_i >= self.keeper.path.len() {
                    if self.keeper.timer > 2.5 + self.rng.f() * 3.0 {
                        let goal = self.patrol_goal(house);
                        self.plan_to(house, goal);
                        self.keeper.timer = 0.0;
                    }
                } else {
                    self.keeper.timer = 0.0;
                }
            }
            KState::Investigate => {
                if self.keeper.path_i >= self.keeper.path.len() && self.arrived(self.keeper.goal) {
                    // He stands where the sound was, and listens.
                    if self.keeper.timer > 3.5 {
                        self.keeper.state = KState::Search;
                        self.keeper.search_left = 2;
                        self.keeper.timer = 0.0;
                        self.keeper.heard = 0.0;
                    }
                } else if self.keeper.speed_now < 0.05 && self.keeper.door_wait <= 0.0 {
                    // No way there (a locked door, a shut hatch): he stands,
                    // listening, then gives up.
                    self.keeper.lost += dt;
                    if self.keeper.lost > 4.0 {
                        self.keeper.state = KState::Search;
                        self.keeper.search_left = 1;
                        self.keeper.lost = 0.0;
                        self.keeper.heard = 0.0;
                    }
                    self.keeper.timer = 0.0;
                } else {
                    self.keeper.lost = 0.0;
                    self.keeper.timer = 0.0;
                }
            }
            KState::Chase => {
                let q = (self.keeper.target.max(1) - 1) as usize;
                let pl = self.players[q].clone();
                let visible = self.keeper.since_seen[q] < 0.05;
                if !pl.present || pl.down > 0.0 || pl.escaped {
                    self.keeper.state = KState::Search;
                    self.keeper.search_left = 1;
                } else if let Some(h) = pl.hidden {
                    // Seen getting in: he knows.
                    if self.keeper.since_seen[q] < 1.2 {
                        if let Some(m) = self.hide_memory.get_mut(h as usize) {
                            *m = m.saturating_add(1);
                        }
                        self.keeper.state = KState::Check;
                        self.keeper.check = Some(h);
                        let at = house.hides[h as usize].exit;
                        self.plan_to(house, at);
                    } else {
                        self.keeper.state = KState::Search;
                        self.keeper.search_left = 3;
                        let ls = self.keeper.last_seen;
                        self.plan_to(house, ls);
                    }
                } else {
                    if !visible {
                        self.keeper.lost += dt;
                    }
                    if self.keeper.lost > [3.5, 4.5, 6.0][self.difficulty.min(2) as usize] {
                        self.keeper.state = KState::Search;
                        self.keeper.search_left = 3;
                        let ls = self.keeper.last_seen;
                        self.plan_to(house, ls);
                    } else if self.keeper.repath <= 0.0 {
                        let goal = if visible {
                            pl.pos
                        } else {
                            self.keeper.last_seen
                        };
                        self.plan_to(house, goal);
                        self.keeper.repath = 0.4;
                    }
                }
            }
            KState::Search => {
                if self.keeper.path_i >= self.keeper.path.len() && self.keeper.timer > 2.0 {
                    // Sometimes he bends and looks under the bed.
                    let room = house.room_at(self.keeper.pos.add(v3(0.0, 0.3, 0.0)));
                    // Where people hid before, he looks first.
                    let kp = self.keeper.pos;
                    let remembered: Vec<u8> = house
                        .hides
                        .iter()
                        .enumerate()
                        .filter(|(i, h)| {
                            self.hide_memory[*i] > 0
                                && level_of(h.exit.y + 0.2) == level_of(kp.y + 0.2)
                                && h.exit.sub(kp).len() < 11.0
                        })
                        .map(|(i, _)| i as u8)
                        .collect();
                    let spots: Vec<u8> = if !remembered.is_empty()
                        && self.rng.f() < [0.4f32, 0.7, 0.85][self.difficulty.min(2) as usize]
                    {
                        remembered
                    } else {
                        house
                            .hides
                            .iter()
                            .enumerate()
                            .filter(|(_, h)| h.room == room)
                            .map(|(i, _)| i as u8)
                            .collect()
                    };
                    let chance = [0.2f32, 0.3, 0.4][self.difficulty.min(2) as usize]
                        + if spots.iter().any(|h| self.hide_memory[*h as usize] > 0) {
                            [0.25f32, 0.45, 0.5][self.difficulty.min(2) as usize]
                        } else {
                            0.0
                        };
                    if !spots.is_empty() && self.rng.f() < chance {
                        let h = spots[self.rng.below(spots.len())];
                        self.keeper.state = KState::Check;
                        self.keeper.check = Some(h);
                        let at = house.hides[h as usize].exit;
                        self.plan_to(house, at);
                    } else if self.keeper.search_left == 0 {
                        self.keeper.state = KState::Patrol;
                        self.keeper.grace = 0.0;
                        self.keeper.timer = 0.0;
                    } else {
                        self.keeper.search_left -= 1;
                        let here = house.nearest_node(self.keeper.pos, &extra);
                        let near: Vec<usize> = house
                            .edges
                            .iter()
                            .filter(|e| (e.a == here || e.b == here) && self.edge_open(e))
                            .map(|e| if e.a == here { e.b } else { e.a })
                            .collect();
                        let goal = if near.is_empty() {
                            house.nodes[here]
                        } else {
                            house.nodes[near[self.rng.below(near.len())]]
                        };
                        self.plan_to(house, goal);
                    }
                    self.keeper.timer = 0.0;
                } else if self.keeper.path_i < self.keeper.path.len() {
                    self.keeper.timer = 0.0;
                }
            }
            KState::Check => {
                let h = self.keeper.check.unwrap_or(0);
                let hide = house.hides[h as usize];
                if self.keeper.path_i >= self.keeper.path.len() && self.arrived(hide.exit) {
                    self.keeper.yaw = yaw_to(self.keeper.pos, hide.eye);
                    if self.keeper.timer < 0.1 {
                        self.emit(EV_CHECK, hide.eye, h as i32);
                    }
                    if self.keeper.timer > 1.8 {
                        // Is anyone in there?
                        let inside = (0..4).find(|q| {
                            self.players[*q].present
                                && self.players[*q].hidden == Some(h)
                                && self.players[*q].down <= 0.0
                        });
                        if let Some(q) = inside {
                            self.emit(EV_PULLED_OUT, hide.eye, q as i32 + 1);
                            self.catch(house, q as u8 + 1);
                        } else {
                            self.keeper.state = KState::Search;
                            self.keeper.search_left = 1;
                            self.keeper.timer = 0.0;
                        }
                    }
                } else {
                    self.keeper.timer = 0.0;
                }
            }
            KState::Stare => {
                if self.keeper.timer > 2.6 {
                    if self.day >= 3 {
                        self.keeper.state = KState::Chase;
                        self.keeper.repath = 0.0;
                        self.keeper.lost = 0.0;
                    } else {
                        // He turns and walks away, and does not hunt for a moment.
                        self.keeper.state = KState::Patrol;
                        self.keeper.grace = 5.0;
                        let goal = self.patrol_goal(house);
                        self.plan_to(house, goal);
                    }
                    self.keeper.timer = 0.0;
                } else {
                    let q = (self.keeper.target.max(1) - 1) as usize;
                    let want = yaw_to(self.keeper.pos, self.players[q].pos);
                    self.keeper.yaw += wrap_angle(want - self.keeper.yaw) * (dt * 3.0).min(1.0);
                }
            }
            KState::Catch => {
                if self.keeper.timer > 2.0 {
                    self.start_day(house);
                }
            }
            KState::Down | KState::Reel => {
                if self.keeper.timer > self.keeper.stop_for {
                    // Up again, angrier, and straight to where it came from.
                    let anger = self.keeper.anger as i32;
                    let at = self.keeper.pos;
                    self.emit(EV_RISE, at, anger);
                    let to = self.keeper.wake_to.take().unwrap_or(at);
                    self.keeper.state = KState::Investigate;
                    self.keeper.timer = 0.0;
                    self.keeper.heard = 1.0;
                    self.keeper.alert = 20.0;
                    self.keeper.lost = 0.0;
                    self.plan_to(house, to);
                }
            }
        }

        // Move along the path.
        let st = self.keeper.state;
        // Walking the house he stops dead now and then to listen, his head
        // jerking to one side; he never glides: searching, his pace is stiff
        // and uneven; hunting, he lurches.
        if matches!(st, KState::Patrol | KState::Search | KState::Away)
            && !stopped
            && self.keeper.halt <= 0.0
            && self.rng.f() < dt * 0.13
        {
            self.keeper.halt = 1.4 + self.rng.f() * 2.2;
            self.keeper.head_want = self.rng.s() * 1.3;
            let head = self.keeper.pos.add(v3(0.0, 2.1, 0.0));
            self.emit(EV_HEAD, head, 0);
        }
        let gait = match st {
            KState::Chase => 0.75 + 0.5 * (self.keeper.stride * 0.5).sin().abs(),
            KState::Search | KState::Investigate => {
                0.55 + 0.6 * (self.keeper.stride * 0.5).sin().abs()
            }
            _ => 0.7 + 0.45 * (self.keeper.stride * 0.5).sin().abs(),
        };
        self.keeper.startle = (self.keeper.startle - dt).max(0.0);
        let halted = (self.keeper.halt > 0.0 && st != KState::Chase)
            || (st == KState::Chase && self.keeper.startle > 0.0);
        let speed = if matches!(st, KState::Stare | KState::Catch)
            || self.keeper.door_wait > 0.0
            || halted
            || stopped
        {
            0.0
        } else {
            self.speed(st) * gait
        };
        self.keeper.door_wait = (self.keeper.door_wait - dt).max(0.0);
        let mut moved = 0.0;
        let mut intent = false;
        if speed > 0.0 {
            let goal_point = if self.keeper.path_i < self.keeper.path.len() {
                Some(house.nodes[self.keeper.path[self.keeper.path_i]])
            } else if !self.arrived(self.keeper.goal)
                && level_of(self.keeper.goal.y + 0.2) == level_of(self.keeper.pos.y + 0.2)
            {
                Some(self.keeper.goal)
            } else {
                None
            };
            // In a chase with the player in plain sight on the same floor, he
            // comes straight at them.
            let direct = if st == KState::Chase {
                let q = (self.keeper.target.max(1) - 1) as usize;
                let pl = &self.players[q];
                if self.keeper.since_seen[q] < 0.1
                    && level_of(pl.pos.y + 0.2) == level_of(self.keeper.pos.y + 0.2)
                {
                    Some(pl.pos)
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(to) = direct.or(goal_point) {
                intent = flat_dist(to, self.keeper.pos) > 0.4;
                // A shut door on the way: he opens it.
                if direct.is_none()
                    && self.keeper.path_i > 0
                    && self.keeper.path_i < self.keeper.path.len()
                {
                    let a = self.keeper.path[self.keeper.path_i - 1];
                    let b = self.keeper.path[self.keeper.path_i];
                    if let Some(e) = house
                        .edges
                        .iter()
                        .find(|e| (e.a == a && e.b == b) || (e.a == b && e.b == a))
                    {
                        if let Some(d) = e.door {
                            let d = d as usize;
                            if !self.door_want[d]
                                && flat_dist(self.keeper.pos, house.doors[d].centre) < 1.4
                            {
                                self.door_want[d] = true;
                                self.keeper.door_wait =
                                    if st == KState::Chase { 0.25 } else { 0.7 };
                                let c = house.doors[d].centre;
                                self.emit(
                                    if st == KState::Chase {
                                        EV_DOOR_SLAM
                                    } else {
                                        EV_DOOR_OPEN
                                    },
                                    c,
                                    d as i32,
                                );
                            }
                        }
                    }
                }
                let flat = v3(to.x - self.keeper.pos.x, 0.0, to.z - self.keeper.pos.z);
                let d = flat.len();
                if d > 0.05 {
                    let step = (speed * dt).min(d);
                    let dir = flat.scale(1.0 / d);
                    let want_yaw = yaw_to(self.keeper.pos, to);
                    self.keeper.yaw += wrap_angle(want_yaw - self.keeper.yaw) * (dt * 6.0).min(1.0);
                    let mut next = self.keeper.pos.add(dir.scale(step));
                    if direct.is_some() {
                        let walls = &house.boxes[..house.walls_end];
                        let _ = walls;
                        next = house.collide(next, 0.3, 2.0, &extra);
                    }
                    let ladder = self.hatch_open > 0.9;
                    if let Some(f) = house.floor_at(next.x, next.z, self.keeper.pos.y + 0.3, ladder)
                    {
                        next.y = f;
                    } else {
                        // Toward a node on another floor: follow its height.
                        next.y += clamp(to.y - next.y, -dt * 3.0, dt * 3.0);
                    }
                    moved = next.sub(self.keeper.pos).len();
                    self.keeper.pos = next;
                }
                if direct.is_none()
                    && flat_dist(self.keeper.pos, to) < 0.35
                    && (to.y - self.keeper.pos.y).abs() < 1.5
                {
                    if self.keeper.path_i < self.keeper.path.len() {
                        self.keeper.path_i += 1;
                    }
                    if self.keeper.path_i >= self.keeper.path.len()
                        && level_of(to.y + 0.2) == level_of(self.keeper.pos.y + 0.2)
                    {
                        // Snap the height when a stair node is reached.
                        self.keeper.pos.y = house
                            .floor_at(
                                self.keeper.pos.x,
                                self.keeper.pos.z,
                                self.keeper.pos.y + 0.3,
                                self.hatch_open > 0.9,
                            )
                            .unwrap_or(self.keeper.pos.y);
                    }
                }
            }
        }
        self.keeper.speed_now = if dt > 0.0 { moved / dt } else { 0.0 };
        // Never stuck: if he means to move and has not for a few seconds
        // (a stair landing, a corner of furniture), he steps to the nearest
        // node and plans again.
        if intent && speed > 0.0 && moved < speed * dt * 0.2 {
            self.keeper.stuck += dt;
        } else {
            self.keeper.stuck = 0.0;
        }
        // And never lost in thought: twenty seconds in one spot outside a
        // catch or a stare, he picks somewhere new to walk. Rocking a step
        // back and forth on a stair counts as one spot.
        if self.keeper.pos.sub(self.keeper.watch.0).len() > 2.0 {
            self.keeper.watch = (self.keeper.pos, 0.0);
        } else {
            self.keeper.watch.1 += dt;
        }
        if self.keeper.watch.1 > 20.0 && !matches!(st, KState::Catch | KState::Stare) && !stopped {
            self.keeper.watch.1 = 0.0;
            self.keeper.state = KState::Patrol;
            self.keeper.check = None;
            self.keeper.kneel = 0.0;
            let goal = self.patrol_goal(house);
            self.plan_to(house, goal);
        }
        if self.keeper.stuck > 3.0 {
            self.keeper.stuck = 0.0;
            let n = house.nearest_node(self.keeper.pos, &[]);
            self.keeper.pos = house.nodes[n];
            self.keeper.path.clear();
            self.keeper.path_i = 0;
            self.keeper.repath = 0.0;
            let g = self.keeper.goal;
            self.plan_to(house, g);
        }
        self.keeper.stride += moved * 2.2;
        self.keeper.reach += ((if st == KState::Chase && !stopped {
            1.0
        } else {
            0.0
        }) - self.keeper.reach)
            * (dt * 3.0).min(1.0);
        // Looking under a bed, he gets down on his knees.
        let under = st == KState::Check
            && self
                .keeper
                .check
                .map(|h| house.hides[h as usize].kind == 0)
                .unwrap_or(false)
            && self.keeper.path_i >= self.keeper.path.len();
        self.keeper.kneel +=
            ((if under { 1.0 } else { 0.0 }) - self.keeper.kneel) * (dt * 2.5).min(1.0);

        // A catch.
        if st == KState::Chase && !stopped {
            let q = (self.keeper.target.max(1) - 1) as usize;
            let pl = &self.players[q];
            if pl.present
                && pl.down <= 0.0
                && pl.hidden.is_none()
                && !pl.escaped
                && flat_dist(pl.pos, self.keeper.pos) < 0.95
                && (pl.pos.y - self.keeper.pos.y).abs() < 1.2
            {
                self.catch(house, q as u8 + 1);
            }
        }
    }

    fn arrived(&self, p: V3) -> bool {
        flat_dist(self.keeper.pos, p) < 0.6 && (self.keeper.pos.y - p.y).abs() < 1.5
    }

    fn patrol_goal(&mut self, house: &House) -> V3 {
        let away = self.keeper.state == KState::Away;
        // What he learned: he goes back to where he last heard someone, and
        // keeps returning to a room where someone went for something.
        if !away {
            let r = self.rng.f();
            let guard_chance = 0.3 + 0.04 * self.day as f32 + 0.08 * self.difficulty as f32;
            if let Some(g) = self.guard {
                if r < guard_chance {
                    return g;
                }
            }
            if let Some(h) = self.last_heard {
                if r > 1.0 - 0.2 {
                    self.last_heard = None;
                    return h;
                }
            }
        }
        let here = level_of(self.keeper.pos.y + 0.2);
        // Who he is drawn to: the longer since he last met anyone, the more
        // he wanders to their floor.
        let present: Vec<V3> = self
            .players
            .iter()
            .filter(|p| p.present && !p.escaped && p.down <= 0.0)
            .map(|p| p.pos)
            .collect();
        let drawn = !away
            && !present.is_empty()
            && self.rng.f()
                < clamp(
                    self.since_contact / [200.0f32, 100.0, 70.0][self.difficulty.min(2) as usize],
                    [0.05f32, 0.12, 0.12][self.difficulty.min(2) as usize],
                    [0.25f32, 0.7, 0.85][self.difficulty.min(2) as usize],
                );
        let reach = self.reachable(house);
        let options: Vec<usize> = house
            .patrol
            .iter()
            .copied()
            .filter(|n| reach[*n])
            .filter(|n| {
                let p = house.nodes[*n];
                let lvl = level_of(p.y + 0.2);
                if away {
                    lvl == here
                } else if drawn {
                    present.iter().any(|q| level_of(q.y + 0.2) == lvl)
                } else {
                    true
                }
            })
            .filter(|n| {
                // Not into the cellar while it is locked, nor the attic while shut.
                let p = house.nodes[*n];
                let lvl = level_of(p.y + 0.2);
                !(lvl == 0 && !self.has(F_CELLAR) && here != 0)
                    && !(lvl == 3 && self.hatch_open < 0.9 && here != 3)
            })
            .filter(|n| {
                // A fair start each morning: on Normal he leaves the room you
                // wake in alone for the first minute.
                let p = house.nodes[*n];
                !(self.difficulty == 0
                    && self.day_time < 60.0
                    && p.sub(wake_point(1).0).len() < 7.0)
            })
            .collect();
        if options.is_empty() {
            return house.nodes[house.patrol[self.rng.below(house.patrol.len())]];
        }
        // The manor is his, all of it: half his walks go out of the old
        // house (the wing, and the chapel and grounds once a way is open),
        // so the old house is not watched every minute of the day.
        let (old, rest): (Vec<usize>, Vec<usize>) =
            options.iter().partition(|n| **n < house.old_nodes);
        let pool = if !old.is_empty() && !rest.is_empty() {
            if self.rng.f() < 0.5 {
                old
            } else {
                rest
            }
        } else {
            options
        };
        let n = pool[self.rng.below(pool.len())];
        house.nodes[n]
    }

    fn catch(&mut self, house: &House, p: u8) {
        let pi = (p - 1) as usize;
        let pos = self.players[pi].pos;
        // On Normal you wake still holding what you had; harder, it is left
        // where he took you.
        if let Some(i) = self.held_by(p).filter(|_| self.difficulty > 0) {
            let f = house
                .floor_at(pos.x, pos.z, pos.y + 0.3, self.hatch_open > 0.5)
                .unwrap_or(pos.y);
            self.items[i].holder = 0;
            self.items[i].pos = v3(pos.x, f, pos.z);
        }
        if let Some(h) = self.players[pi].hidden {
            if let Some(m) = self.hide_memory.get_mut(h as usize) {
                *m = m.saturating_add(1);
            }
        }
        self.players[pi].down = 8.0;
        self.players[pi].hidden = None;
        self.players[pi].trapped = 0.0;
        self.catches += 1;
        self.emit(EV_CAUGHT, pos, p as i32);
        self.keeper.state = KState::Catch;
        self.keeper.timer = 0.0;
        self.keeper.path.clear();
        if self.day >= rules(self.difficulty).days {
            self.phase = Phase::Lost;
            self.flags |= F_LOST;
            self.emit(EV_LOST, pos, p as i32);
        } else {
            self.day += 1;
            self.emit(EV_DAY, pos, self.day as i32);
        }
    }

    // ---- the director: silence, things in the dark, a figure down the hall -----------

    fn director(&mut self, house: &House, dt: f32) {
        let present: Vec<usize> = (0..4)
            .filter(|q| {
                self.players[*q].present
                    && !self.players[*q].escaped
                    && self.players[*q].down <= 0.0
            })
            .collect();
        if present.is_empty() {
            return;
        }
        let k = self.keeper.state;
        // The lamp on the landing dies on the first day, once someone is near.
        if !self.has(F_LAMP_DEAD) && self.day_time > 30.0 {
            if let Some(l) = house.lamps.iter().find(|l| l.kind == LampKind::Dying) {
                if present
                    .iter()
                    .any(|q| self.players[*q].pos.sub(l.pos).len() < 7.0)
                {
                    self.flags |= F_LAMP_DEAD;
                    self.emit(EV_LAMP_DIES, l.pos, 0);
                }
            }
        }
        // The first day opens the same way every time: you wake, it is
        // quiet, then a door slams downstairs; later something walks
        // across the attic over your head; then the house is left to you.
        if self.day == 1 {
            let wake = self.players[present[0]].pos;
            let beats: [(f32, u8); 3] = [
                (7.0, EV_DOOR_SLAM),
                (19.0, EV_STEPS_ABOVE),
                (33.0, EV_MUSIC_BOX),
            ];
            for (i, (at, kind)) in beats.iter().enumerate() {
                if self.day_time > *at && self.script & (1 << i) == 0 {
                    self.script |= 1 << i;
                    match *kind {
                        EV_DOOR_SLAM => {
                            let c = house.doors[1].centre;
                            self.door_want[1] = false;
                            self.emit(EV_DOOR_SLAM, c, 1);
                        }
                        EV_STEPS_ABOVE => {
                            let lvl = level_of(wake.y + 0.2);
                            let above = v3(wake.x + 1.5, LEVEL_Y[(lvl + 1).min(3)], wake.z - 1.0);
                            self.emit(EV_STEPS_ABOVE, above, 0);
                        }
                        _ => {
                            let at = v3(4.6, 3.6, 0.8);
                            self.emit(EV_MUSIC_BOX, at, 0);
                        }
                    }
                }
            }
        }
        if matches!(k, KState::Chase | KState::Catch | KState::Check) {
            self.next_haunt = self.next_haunt.max(12.0);
            return;
        }
        self.next_haunt -= dt;
        // Once a day, after the calm: he is there at the end of a corridor
        // or on the stairs, looking at you.
        if !self.stared_today
            && self.day_time > self.away_for + 15.0
            && matches!(k, KState::Patrol | KState::Away)
        {
            let q = present[self.rng.below(present.len())];
            if self.players[q].hidden.is_none() && self.try_stare(house, q) {
                self.stared_today = true;
                return;
            }
        }
        if self.next_haunt > 0.0 {
            return;
        }
        self.next_haunt = 14.0 + self.rng.f() * 22.0;
        let q = present[self.rng.below(present.len())];
        let pl = self.players[q].clone();
        let room = house.room_at(pl.pos.add(v3(0.0, 0.3, 0.0)));
        let roll = self.rng.below(9);
        match roll {
            0 | 1 => {
                self.haunt.flicker = 1.6;
                self.haunt.flicker_room = room;
                self.emit(EV_FLICKER, pl.pos, room as i32);
            }
            2 => {
                // A door somewhere near, out of sight, swings by itself.
                let mut options = Vec::new();
                for (i, d) in house.doors.iter().enumerate() {
                    if special_door(i) || d.centre.y < -50.0 {
                        continue;
                    }
                    let dist = d.centre.sub(pl.pos).len();
                    if dist > 3.0 && dist < 11.0 && !self.seen_by_anyone(house, d.centre) {
                        options.push(i);
                    }
                }
                if !options.is_empty() {
                    let i = options[self.rng.below(options.len())];
                    let open = !self.door_want[i];
                    self.door_want[i] = open;
                    let c = house.doors[i].centre;
                    self.emit(if open { EV_DOOR_OPEN } else { EV_DOOR_SLAM }, c, i as i32);
                }
            }
            3 => {
                // Footsteps on the floor above (or below), where nobody is.
                let lvl = level_of(pl.pos.y + 0.2);
                let other = if lvl < 3 { lvl + 1 } else { lvl - 1 };
                let at = v3(
                    pl.pos.x + self.rng.s() * 3.0,
                    LEVEL_Y[other],
                    pl.pos.z + self.rng.s() * 3.0,
                );
                self.emit(EV_STEPS_ABOVE, at, 0);
            }
            4 => {
                // Three knocks in the wall beside you.
                let at = pl.pos.add(v3(self.rng.s() * 2.0, 1.3, self.rng.s() * 2.0));
                self.emit(EV_KNOCK, at, 0);
            }
            5 => {
                let at = v3(4.6, 3.6, 0.8);
                self.emit(EV_MUSIC_BOX, at, 0);
                self.haunt.rock = 0.0;
            }
            6 => {
                // The doll turns to face whoever is nearest, when nobody is looking.
                let d = self.haunt.doll_pos;
                if !self.seen_by_anyone(house, d.add(v3(0.0, 0.2, 0.0))) {
                    self.haunt.doll_yaw = yaw_to(d, pl.pos) + PI;
                    let toward = pl.pos.sub(d);
                    if toward.len() > 1.5
                        && level_of(pl.pos.y + 0.2) == 2
                        && house.room_at(d.add(v3(0.0, 0.3, 0.0))) == NURSERY
                    {
                        let step = v3(toward.x, 0.0, toward.z).norm().scale(0.4);
                        let next = d.add(step);
                        if house.room_at(next.add(v3(0.0, 0.3, 0.0))) == NURSERY {
                            self.haunt.doll_pos = next;
                        }
                    }
                }
                // And the chair in the spare room rocks.
                self.haunt.rock = 1.0;
                self.haunt.rock_t = 0.0;
            }
            7 => {
                let at = pl.pos.add(v3(self.rng.s() * 1.5, 1.6, self.rng.s() * 1.5));
                self.emit(EV_WHISPER, at, 0);
            }
            _ => {
                if !self.has(F_TV) && level_of(pl.pos.y + 0.2) == 1 {
                    self.flags |= F_TV;
                    self.emit(EV_TV, house.fix.tv, 0);
                } else {
                    // The sheet in the attic is somewhere else now.
                    if !self.seen_by_anyone(house, self.haunt.sheet_pos.add(v3(0.0, 1.0, 0.0))) {
                        let spots = [
                            v3(3.2, 6.0, 4.8),
                            v3(13.0, 6.0, 4.0),
                            v3(8.6, 6.0, 4.2),
                            v3(5.5, 6.0, 8.0),
                        ];
                        self.haunt.sheet_pos = spots[self.rng.below(spots.len())];
                    }
                    self.emit(EV_CHIME, house.fix.clock.add(v3(0.0, 1.7, 0.0)), 0);
                }
            }
        }
    }

    fn seen_by_anyone(&self, house: &House, p: V3) -> bool {
        let extra = self.door_boxes(house);
        self.players.iter().any(|pl| {
            if !pl.present || pl.escaped {
                return false;
            }
            let eye = pl.eye();
            let to = p.sub(eye);
            let d = to.len();
            d < 14.0
                && to.scale(1.0 / d.max(0.01)).dot(look_dir(pl.yaw, pl.pitch)) > 0.45
                && !house.blocked(eye, p, &extra)
        })
    }

    /// Put the Keeper where player q will see him, far down a line of sight.
    fn try_stare(&mut self, house: &House, q: usize) -> bool {
        // Not if he is close already, or in sight.
        let pl = self.players[q].clone();
        if self.keeper.pos.sub(pl.pos).len() < 10.0
            || self.seen_by_anyone(house, self.keeper.pos.add(v3(0.0, 1.5, 0.0)))
        {
            return false;
        }
        let extra = self.door_boxes(house);
        let eye = pl.eye();
        let fwd = look_dir(pl.yaw, 0.0);
        let lvl = level_of(pl.pos.y + 0.2);
        let mut best: Option<(f32, V3)> = None;
        for n in &house.nodes {
            if level_of(n.y + 0.2) != lvl {
                continue;
            }
            let to = n.add(v3(0.0, 1.5, 0.0)).sub(eye);
            let d = to.len();
            if !(6.0..13.0).contains(&d) {
                continue;
            }
            let cos = to.scale(1.0 / d).dot(fwd);
            if cos < 0.8 {
                continue;
            }
            if house.blocked(eye, n.add(v3(0.0, 1.5, 0.0)), &extra) {
                continue;
            }
            if best.map(|b| cos > b.0).unwrap_or(true) {
                best = Some((cos, *n));
            }
        }
        if let Some((_, at)) = best {
            self.keeper.pos = at;
            self.keeper.yaw = yaw_to(at, pl.pos);
            self.keeper.state = KState::Stare;
            self.keeper.target = q as u8 + 1;
            self.keeper.timer = 0.0;
            self.keeper.path.clear();
            self.emit(EV_STARE, at, q as i32 + 1);
            self.away_for = 0.0;
            true
        } else {
            false
        }
    }

    // ---- the network form --------------------------------------------------------

    /// Everything a joining or watching machine needs, as text.
    pub fn snapshot(&self, seq: u32) -> String {
        let mut w = Wr(String::with_capacity(2048));
        w.s("S");
        w.u(seq);
        w.u(self.seed);
        w.u(self.day as u32);
        w.f(self.day_time);
        w.f(self.time);
        w.u(self.flags);
        w.u(if self.phase == Phase::Lost { 1 } else { 0 });
        let k = &self.keeper;
        w.f(k.pos.x);
        w.f(k.pos.y);
        w.f(k.pos.z);
        w.f(k.yaw);
        w.u(k.state.code() as u32);
        w.f(k.stride);
        w.u(k.target as u32);
        w.f(k.speed_now);
        w.f(k.reach);
        w.f(k.kneel);
        for c in self.keypad_code {
            w.u(c as u32);
        }
        for c in self.safe_code {
            w.u(c as u32);
        }
        for c in self.gate_code {
            w.u(c as u32);
        }
        w.u(self.items.len() as u32);
        for it in &self.items {
            w.f(it.pos.x);
            w.f(it.pos.y);
            w.f(it.pos.z);
            w.u(it.holder as u32
                | (it.gone as u32) << 3
                | (it.flying as u32) << 4
                | (it.in_safe as u32) << 5
                | (it.charges.min(7) as u32) << 6);
        }
        w.u(self.door_want.len() as u32);
        let mut bits = 0u32;
        for (i, d) in self.door_want.iter().enumerate() {
            if *d {
                bits |= 1 << i;
            }
        }
        w.u(bits);
        let mut vb = 0u32;
        for (i, v) in self.vases.iter().enumerate() {
            if v.1 {
                vb |= 1 << i;
            }
        }
        w.u(vb);
        w.f(self.haunt.doll_yaw);
        w.f(self.haunt.doll_pos.x);
        w.f(self.haunt.doll_pos.z);
        w.f(self.haunt.rock);
        w.f(self.haunt.sheet_pos.x);
        w.f(self.haunt.sheet_pos.z);
        w.f(self.haunt.flicker);
        w.u(self.haunt.flicker_room as u32);
        w.u(self.catches);
        w.f(self.escaped_at);
        for p in &self.players {
            w.u(p.escaped as u32 | ((p.down > 0.0) as u32) << 1);
            w.f(p.down);
        }
        w.u(self.notes.len() as u32);
        for n in &self.notes {
            w.u(*n as u32);
        }
        w.u(self.difficulty as u32);
        w.f(k.head);
        w.u((k.halt > 0.0) as u32 | ((k.alert > 0.0) as u32) << 1 | ((k.listen > 0.0) as u32) << 2);
        w.f(self.pale.pos.x);
        w.f(self.pale.pos.y);
        w.f(self.pale.pos.z);
        w.f(self.pale.yaw);
        w.u(self.pale.moving as u32);
        w.f(self.pale.crawl);
        for p in &self.players {
            w.f(p.trapped);
            w.f(p.hurt);
        }
        w.u(self.traps.len() as u32);
        for t in &self.traps {
            w.f(t.pos.x);
            w.f(t.pos.y);
            w.f(t.pos.z);
            w.u(t.kind as u32 | (t.armed as u32) << 2 | (t.door as u32) << 3);
        }
        match self.flare_burn {
            Some((p, left)) => {
                w.f(p.x);
                w.f(p.y);
                w.f(p.z);
                w.f(left);
            }
            None => {
                for _ in 0..4 {
                    w.f(0.0);
                }
            }
        }
        w.u(k.anger as u32);
        let recent: Vec<&Ev> = self.events.iter().rev().take(12).collect();
        w.u(recent.len() as u32);
        for e in recent.iter().rev() {
            w.u(e.id);
            w.u(e.kind as u32);
            w.f(e.pos.x);
            w.f(e.pos.y);
            w.f(e.pos.z);
            w.i(e.a);
        }
        // The host's own clock when it said this (seconds, to the ms), so a
        // joiner can place it in time whatever the network did on the way.
        w.s(&alloc::format!("{:.3}", self.sent_at));
        w.f(self.film);
        w.u(self.death_hour as u32);
        w.f(self.dumb);
        w.u(self.dumb_up as u32);
        w.u(self.slab_by as u32);
        w.f(self.levers[0]);
        w.f(self.levers[1]);
        w.f(self.map_live);
        w.f(self.rest);
        w.0
    }

    /// Take the host's word for everything it owns. Returns the events this
    /// machine has not seen yet (`after` is the last id it saw).
    pub fn apply_snapshot(&mut self, text: &str, after: u32) -> Option<(u32, Vec<Ev>)> {
        let mut r = Rd(text.split(' '));
        if r.word()? != "S" {
            return None;
        }
        let _seq = r.u()?;
        let _seed = r.u()?;
        self.day = r.u()? as u8;
        self.day_time = r.f()?;
        self.time = r.f()?;
        self.flags = r.u()?;
        self.phase = if r.u()? == 1 {
            Phase::Lost
        } else {
            Phase::Playing
        };
        let kp = v3(r.f()?, r.f()?, r.f()?);
        let kyaw = r.f()?;
        let kst = KState::from(r.u()? as u8);
        let stride = r.f()?;
        let target = r.u()? as u8;
        let speed = r.f()?;
        let reach = r.f()?;
        let kneel = r.f()?;
        // Big jumps (a reset, a stare) snap; small ones glide.
        let k = &mut self.keeper;
        if k.pos.sub(kp).len() > 2.5 {
            k.pos = kp;
        }
        k.goal = kp;
        k.yaw = kyaw;
        k.state = kst;
        k.stride = stride;
        k.target = target;
        k.speed_now = speed;
        k.reach = reach;
        k.kneel = kneel;
        for c in self.keypad_code.iter_mut() {
            *c = r.u()? as u8;
        }
        for c in self.safe_code.iter_mut() {
            *c = r.u()? as u8;
        }
        for c in self.gate_code.iter_mut() {
            *c = r.u()? as u8;
        }
        let n = r.u()? as usize;
        for i in 0..n {
            let pos = v3(r.f()?, r.f()?, r.f()?);
            let bits = r.u()?;
            if let Some(it) = self.items.get_mut(i) {
                it.pos = pos;
                it.holder = (bits & 7) as u8;
                it.gone = bits & 8 != 0;
                it.flying = bits & 16 != 0;
                it.in_safe = bits & 32 != 0;
                it.charges = ((bits >> 6) & 7) as u8;
            }
        }
        let nd = r.u()? as usize;
        let bits = r.u()?;
        for i in 0..nd.min(self.door_want.len()) {
            self.door_want[i] = bits & (1 << i) != 0;
        }
        let vb = r.u()?;
        for (i, v) in self.vases.iter_mut().enumerate() {
            v.1 = vb & (1 << i) != 0;
        }
        self.haunt.doll_yaw = r.f()?;
        self.haunt.doll_pos.x = r.f()?;
        self.haunt.doll_pos.z = r.f()?;
        self.haunt.rock = r.f()?;
        self.haunt.sheet_pos.x = r.f()?;
        self.haunt.sheet_pos.z = r.f()?;
        self.haunt.flicker = r.f()?;
        self.haunt.flicker_room = r.u()? as u8;
        self.catches = r.u()?;
        self.escaped_at = r.f()?;
        for p in self.players.iter_mut() {
            let b = r.u()?;
            p.escaped = b & 1 != 0;
            p.down = r.f()?;
        }
        let nn = r.u()? as usize;
        for i in 0..nn {
            let v = r.u()? as u8;
            if let Some(n) = self.notes.get_mut(i) {
                *n = v;
            }
        }
        self.difficulty = r.u()? as u8;
        self.keeper.head = r.f()?;
        let kb = r.u()?;
        self.keeper.halt = if kb & 1 != 0 { 0.5 } else { 0.0 };
        self.keeper.alert = if kb & 2 != 0 { 5.0 } else { 0.0 };
        self.keeper.listen = if kb & 4 != 0 { 0.5 } else { 0.0 };
        let pp = v3(r.f()?, r.f()?, r.f()?);
        if self.pale.pos.sub(pp).len() > 2.5 {
            self.pale.pos = pp;
        }
        self.pale_goal = pp;
        self.pale.yaw = r.f()?;
        self.pale.moving = r.u()? == 1;
        self.pale.crawl = r.f()?;
        for p in self.players.iter_mut() {
            p.trapped = r.f()?;
            p.hurt = r.f()?;
        }
        let nt = r.u()? as usize;
        self.traps.clear();
        for _ in 0..nt {
            let pos = v3(r.f()?, r.f()?, r.f()?);
            let b = r.u()?;
            self.traps.push(Trap {
                pos,
                kind: (b & 3) as u8,
                armed: b & 4 != 0,
                door: (b >> 3) as u8,
            });
        }
        let fp = v3(r.f()?, r.f()?, r.f()?);
        let left = r.f()?;
        self.flare_burn = if left > 0.0 { Some((fp, left)) } else { None };
        self.keeper.anger = r.u()? as u8;
        let ne = r.u()? as usize;
        let mut fresh = Vec::new();
        let mut last = after;
        for _ in 0..ne {
            let id = r.u()?;
            let kind = r.u()? as u8;
            let pos = v3(r.f()?, r.f()?, r.f()?);
            let a = r.i()?;
            if id > after {
                fresh.push(Ev { id, kind, pos, a });
                last = last.max(id);
            }
        }
        if let Some(e) = fresh.last() {
            self.next_ev = self.next_ev.max(e.id + 1);
        }
        // Older hosts send no clock: then 0, and the joiner uses arrival.
        self.sent_at = r.word().and_then(|w| w.parse::<f64>().ok()).unwrap_or(0.0);
        // Older hosts say nothing of the story: it is not playing.
        self.film = r.f().unwrap_or(-1.0);
        // Older hosts know no puzzles: keep what this machine has.
        if let Some(h) = r.u() {
            self.death_hour = h.clamp(1, 12) as u8;
            self.dumb = r.f().unwrap_or(self.dumb);
            self.dumb_up = r.u().map(|v| v != 0).unwrap_or(self.dumb_up);
            self.slab_by = r.u().unwrap_or(0) as u8;
            self.levers[0] = r.f().unwrap_or(0.0);
            self.levers[1] = r.f().unwrap_or(0.0);
            self.map_live = r.f().unwrap_or(0.0);
            self.rest = r.f().unwrap_or(-1.0);
        }
        Some((last, fresh))
    }

    /// A machine taking over as host continues the events after these ids.
    pub fn continue_events_after(&mut self, id: u32) {
        self.next_ev = self.next_ev.max(id + 1);
    }

    /// Smooth the Keeper toward where the host last said, between snapshots.
    pub fn glide_keeper(&mut self, dt: f32) {
        let k = &mut self.keeper;
        let to = k.goal;
        k.pos = k.pos.lerp(to, (dt * 10.0).min(1.0));
        let pg = self.pale_goal;
        self.pale.pos = self.pale.pos.lerp(pg, (dt * 10.0).min(1.0));
    }
}

// ---- tiny text format --------------------------------------------------------------

pub struct Wr(pub String);

impl Wr {
    pub fn s(&mut self, s: &str) {
        if !self.0.is_empty() {
            self.0.push(' ');
        }
        self.0.push_str(s);
    }
    pub fn u(&mut self, v: u32) {
        self.s(&alloc::format!("{}", v));
    }
    pub fn i(&mut self, v: i32) {
        self.s(&alloc::format!("{}", v));
    }
    pub fn f(&mut self, v: f32) {
        // Two decimals are a centimetre: plenty, and short.
        let r = (v * 100.0).round() as i64;
        let sign = if r < 0 { "-" } else { "" };
        let a = r.abs();
        self.s(&alloc::format!("{}{}.{:02}", sign, a / 100, a % 100));
    }
}

pub struct Rd<'a>(pub core::str::Split<'a, char>);

impl<'a> Rd<'a> {
    pub fn word(&mut self) -> Option<&'a str> {
        self.0.next()
    }
    pub fn u(&mut self) -> Option<u32> {
        self.0.next()?.parse().ok()
    }
    pub fn i(&mut self) -> Option<i32> {
        self.0.next()?.parse().ok()
    }
    pub fn f(&mut self) -> Option<f32> {
        self.0.next()?.parse().ok()
    }
}
