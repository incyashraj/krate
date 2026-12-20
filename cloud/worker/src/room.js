// The game room behind wss://hub.krate.tech/play/<code>: a Durable Object,
// exported from index.js. It lives in its own module because a Worker's main
// module may export only handlers and classes (workerd refuses to start on a
// constant), and the tests import the helpers below.
//
// One live game room: two players by default, up to four for a game that
// asks, everything each one sends relayed to all the others.
//
// The room holds no game state and never inspects a message -- the players'
// machines own the game, the room owns only the pipe. That keeps it correct
// for any game an app invents, and keeps this code too small to be wrong.
//
// Seats: a joiner may ask for up to four with `?seats=4` (capped at 4; no
// ask means 2, so every two-player game behaves as it always has). Each
// joiner is let in while the room holds fewer people than the seats it asked
// for. Players are numbered 1 to 4, each newcomer taking the lowest number
// nobody holds, so someone who drops and comes back gets their seat again.
//
// Join only: a joiner may add `?join=1` to say "only if someone opened this
// room". Into an empty room the socket opens just long enough to say so --
// `{"t":"refused","why":"no-house"}`, then close code 4404 -- because a
// browser cannot read the status of a refused upgrade, and an app in a tab
// must be able to tell a mistyped code from a dropped line. Without the
// flag a connection opens the room as it always has, so a host coming back
// after a drop, and every game written before the flag, works unchanged.
export const ROOM_MAX_SEATS = 4;
export const ROOM_NO_HOUSE_CODE = 4404;

/// Whether this connection asked to join only an open room.
export function joinOnly(url) {
  try {
    const v = new URL(url).searchParams.get("join");
    return v === "1" || v === "true";
  } catch (e) {
    return false;
  }
}
export const ROOM_MESSAGE_CAP = 8192;

/// The seats a joiner asked for: 2 to 4, 2 when the ask is missing or junk.
export function roomSeats(url) {
  let asked = 2;
  try {
    asked = parseInt(new URL(url).searchParams.get("seats") || "2", 10);
  } catch (e) {}
  if (!Number.isFinite(asked)) asked = 2;
  return Math.min(ROOM_MAX_SEATS, Math.max(2, asked));
}


// ---------------------------------------------------------------------------
// The best-placed house (`?best=1`). A game that asks for it gets three more
// things from its room, all of them about the pipe and none about the game:
//
// 1. Round trips. The room pings each such player every two seconds
//    (`{"t":"hub-ping","n":7,"rtt":{"1":12,...}}`), the player answers
//    (`{"t":"hub-pong","n":7}`), and the room keeps each player's last few
//    round trips. Messages that start `{"t":"hub-` are the room's own and are
//    never relayed.
// 2. A host chosen by distance. When a player says `{"t":"hub-play"}`, the
//    room names the host for everyone at once: the player with the shortest
//    round trip to the room (`{"t":"host","p":3,...}`). Every later
//    `role`, `peer-joined` and `peer-gone` carries `host` too, so every
//    machine always agrees. When the host leaves, the next host is chosen
//    by the same rule, not by number, and named in the `peer-gone`.
// 3. A room placed for the group. A room cannot move once it exists, and
//    the first one sits wherever the person who opened it is. So at play the
//    room works out, from where each player connects from, the Cloudflare
//    region that keeps the farthest player's round trip to the host
//    shortest. If that beats staying by a margin worth a reconnect, it opens
//    a fresh room there and tells everyone `{"t":"move","to":<room>}`; they
//    reconnect to it keeping their numbers (`?seat=N`), it names the host
//    once all are in, and anyone who comes to the old code later is sent on.
//    A group all in one region stays where it is.
//
// Without `?best=1` nothing here happens: the room is the plain relay it
// always was, the lowest number is the host by the games' own rule.

export const ROOM_PING_MS = 2000;
export const ROOM_ELECT_PING_MS = 150;
export const ROOM_ELECT_MS = 3000;
/// A move costs everyone a reconnect; it must win at least this much.
export const ROOM_MOVE_GAIN = 15;
const MOVED_FOR_MS = 12 * 3600 * 1000;

/// The regions a room can be asked to open in (Durable Object location
/// hints), each at a city it is served from. Routes from Asia and the
/// Americas to eastern Europe mostly pass through the west first, so it
/// carries a few milliseconds more than its distance says. `me`, `afr` and
/// `sam` are left out: a room asked for there may open somewhere else.
export const ROOM_PLACES = {
  wnam: { at: [37.4, -121.9] },
  enam: { at: [39.0, -77.5] },
  weur: { at: [51.0, 4.5] },
  eeur: { at: [52.2, 21.0], extra: 10 },
  apac: { at: [1.35, 103.8] },
  oc: { at: [-33.9, 151.2] },
};

/// Where a Cloudflare data centre is, for the room's own place (its trace
/// names one) and for a player whose request carries no coordinates.
export const COLO_AT = {
  SIN: [1.35, 103.8], HKG: [22.3, 114.2], NRT: [35.8, 140.4], KIX: [34.4, 135.2], ICN: [37.5, 126.4],
  TPE: [25.1, 121.2], BOM: [19.1, 72.9], DEL: [28.6, 77.1], MAA: [13.0, 80.2], SYD: [-33.9, 151.2],
  MEL: [-37.7, 144.8], LHR: [51.5, -0.45], AMS: [52.3, 4.8], FRA: [50.0, 8.6], CDG: [49.0, 2.5],
  MAD: [40.5, -3.6], MXP: [45.6, 8.7], ZRH: [47.5, 8.6], WAW: [52.2, 21.0], ARN: [59.6, 17.9],
  VIE: [48.1, 16.6], DXB: [25.25, 55.36], IAD: [38.9, -77.5], EWR: [40.7, -74.2], ORD: [41.98, -87.9],
  ATL: [33.6, -84.4], DFW: [32.9, -97.0], MIA: [25.8, -80.3], SJC: [37.4, -121.9], LAX: [33.9, -118.4],
  SEA: [47.4, -122.3], YYZ: [43.7, -79.6], GRU: [-23.4, -46.5], JNB: [-26.1, 28.2],
};

/// A player with neither coordinates nor a known edge: their country, or
/// failing that their continent.
const COUNTRY_AT = {
  GB: [51.5, -0.1], IE: [53.3, -6.3], FR: [48.9, 2.35], DE: [50.1, 8.7], NL: [52.4, 4.9], ES: [40.4, -3.7],
  IT: [45.5, 9.2], CH: [47.4, 8.5], PL: [52.2, 21.0], SE: [59.3, 18.1], IN: [19.1, 72.9], SG: [1.35, 103.8],
  JP: [35.7, 139.7], KR: [37.6, 127.0], CN: [31.2, 121.5], HK: [22.3, 114.2], AU: [-33.9, 151.2],
  NZ: [-36.8, 174.8], US: [39.0, -95.0], CA: [43.7, -79.4], BR: [-23.5, -46.6], MX: [19.4, -99.1],
  AE: [25.2, 55.3], ZA: [-26.2, 28.0], ID: [-6.2, 106.8], PH: [14.6, 121.0], MY: [3.1, 101.7], TH: [13.8, 100.5],
};
const CONTINENT_AT = {
  EU: [50.0, 10.0], NA: [39.0, -95.0], SA: [-23.5, -46.6], AS: [20.0, 100.0], OC: [-33.9, 151.2], AF: [0.0, 20.0],
};

function km(a, b) {
  const r = Math.PI / 180;
  const dLat = (b[0] - a[0]) * r;
  const dLon = (b[1] - a[1]) * r;
  const h = Math.sin(dLat / 2) ** 2 + Math.cos(a[0] * r) * Math.cos(b[0] * r) * Math.sin(dLon / 2) ** 2;
  return 6371 * 2 * Math.asin(Math.min(1, Math.sqrt(h)));
}

/// A rough round trip in ms between two places: light in fibre covers about
/// 200 km a millisecond, real routes run about one and a half times the
/// straight line, and each end adds a few ms. London to Singapore comes out
/// at about 170, London to Amsterdam at about 10.
export function roundTrip(a, b) {
  return 5 + (km(a, b) * 2 * 1.5) / 200;
}

/// Whether this hub runs on this machine (a test hub). Only there may a
/// connection say where it is from (`?near=lat,lon`): the world proof puts
/// four players in four cities on one Mac.
export function hubIsLocal(env) {
  return /^http:\/\/(127\.0\.0\.1|localhost|\[::1\])(:\d+)?\/?$/.test(String((env && env.PUBLIC_BASE) || ""));
}

/// Where a connection comes from, as [latitude, longitude], or null.
export function whereOf(request, env) {
  if (hubIsLocal(env)) {
    try {
      const near = new URL(request.url).searchParams.get("near");
      if (near) {
        const [la, lo] = near.split(",").map(Number);
        if (Number.isFinite(la) && Number.isFinite(lo)) return [la, lo];
      }
    } catch (e) {}
  }
  const cf = request.cf || {};
  const la = parseFloat(cf.latitude);
  const lo = parseFloat(cf.longitude);
  if (Number.isFinite(la) && Number.isFinite(lo)) return [la, lo];
  return COLO_AT[cf.colo] || COUNTRY_AT[cf.country] || CONTINENT_AT[cf.continent] || null;
}

/// The region nearest a place (where a room opened by someone there lands).
export function nearestPlace(at) {
  let best = null;
  for (const [hint, place] of Object.entries(ROOM_PLACES)) {
    const r = roundTrip(at, place.at) + (place.extra || 0);
    if (!best || r < best.r) best = { hint, r };
  }
  return best && best.hint;
}

/// Where a group should play. Every message goes player -> room -> host, so
/// the worst round trip anyone has to the host is the farthest player's
/// round trip to the room plus the host's own (the host being the nearest).
/// Returns the best region, that cost, the cost of staying in `here`
/// ({at, extra}, or null when unknown), and whether moving is worth it.
export function placeFor(points, here) {
  const pts = points.filter(Boolean);
  if (pts.length === 0) return null;
  const cost = (at, extra) => {
    const r = pts.map((p) => roundTrip(p, at) + (extra || 0));
    return Math.max(...r) + Math.min(...r);
  };
  let best = null;
  for (const [hint, place] of Object.entries(ROOM_PLACES)) {
    const c = cost(place.at, place.extra);
    if (!best || c < best.cost) best = { hint, cost: c };
  }
  const stay = here ? cost(here.at, here.extra) : null;
  return {
    hint: best.hint,
    cost: Math.round(best.cost),
    stay: stay === null ? null : Math.round(stay),
    move: stay !== null && best.cost < stay - ROOM_MOVE_GAIN,
  };
}

/// The middle of a few round trips: one late answer does not move it.
export function typicalRtt(rtts) {
  if (!rtts || rtts.length === 0) return null;
  const s = [...rtts].sort((a, b) => a - b);
  return s[Math.floor(s.length / 2)];
}

/// The best-placed host among sessions: shortest round trip, ties to the
/// lower number, players never measured after everyone who was.
export function bestHost(sessions) {
  let best = null;
  for (const s of sessions) {
    const r = typicalRtt(s.rtts);
    const k = r === null ? Infinity : r;
    if (!best || k < best.k || (k === best.k && s.player < best.p)) best = { p: s.player, k };
  }
  return best ? best.p : null;
}

function later(fn, ms) {
  const t = setTimeout(fn, ms);
  if (t && typeof t.unref === "function") t.unref();
  return t;
}

export class Room {
  constructor(state, env) {
    this.state = state || {};
    this.env = env || {};
    this.sessions = [];
    // The best-placed house: who the room named host (null: the games' own
    // rule, the lowest number), whether play began, and where it went.
    this.lead = null;
    this.playing = false;
    this.primed = null;
    this.electing = null;
    this.moved = undefined;
    this.openerAt = null;
    this.timer = null;
    this.pingN = 0;
    this.now = () => Date.now();
  }

  async fetch(request) {
    const url = new URL(request.url);
    if (!this.name) this.name = (url.pathname.match(/\/play\/([a-z0-9]+)/) || [])[1] || null;
    // GET /play/<code>?where: which Cloudflare place this room runs in
    // (its own trace) and which edge the asker came through, to tell a far
    // room from a slow network. Says nothing about who is in it.
    if (url.searchParams.has("where")) {
      const colo = await this.roomColo();
      return new Response(JSON.stringify({ room: colo, edge: (request.cf && request.cf.colo) || "unknown" }), {
        headers: { "content-type": "application/json", "cache-control": "no-store" },
      });
    }
    // From another room only (the Worker routes nothing but GET here): a
    // house moving in, and whether a house that moved here is still going.
    if (request.method === "POST" && url.searchParams.has("prime")) {
      const body = await request.json().catch(() => ({}));
      this.primed = { expect: (body.expect || []).filter((p) => p >= 1 && p <= ROOM_MAX_SEATS), at: this.now() };
      this.playing = true;
      this.lead = null;
      this.startElection(ROOM_ELECT_MS);
      return new Response(null, { status: 204 });
    }
    if (request.method === "POST" && url.searchParams.has("alive")) {
      return new Response(JSON.stringify({ people: this.sessions.length }), { headers: { "content-type": "application/json" } });
    }
    if (request.headers.get("Upgrade") !== "websocket") {
      return new Response("this endpoint speaks WebSocket", { status: 426 });
    }
    // A house that moved on: send whoever comes to the old code after it.
    const onward = await this.onward();
    if (onward) {
      const pair = new WebSocketPair();
      const [client, server] = Object.values(pair);
      server.accept();
      try {
        server.send(JSON.stringify({ t: "move", to: onward.to, hint: onward.hint }));
        server.close(1000, "the house moved");
      } catch (e) {}
      return new Response(null, { status: 101, webSocket: client });
    }
    const seats = roomSeats(request.url);
    if (this.sessions.length >= seats) {
      return new Response("room is full", { status: 409 });
    }
    const pair = new WebSocketPair();
    const [client, server] = Object.values(pair);
    server.accept();
    if (joinOnly(request.url) && this.sessions.length === 0) {
      try {
        server.send(JSON.stringify({ t: "refused", why: "no-house" }));
        server.close(ROOM_NO_HOUSE_CODE, "no room with that code");
      } catch (e) {}
      return new Response(null, { status: 101, webSocket: client });
    }
    // The seat asked for (a player moving in with their house, or back
    // from a drop), if nobody holds it; otherwise the lowest free number.
    const asked = parseInt(url.searchParams.get("seat") || "0", 10);
    let player = 1;
    if (asked >= 1 && asked <= ROOM_MAX_SEATS && !this.sessions.some((s) => s.player === asked)) {
      player = asked;
    } else {
      while (this.sessions.some((s) => s.player === player)) player += 1;
    }
    const best = url.searchParams.get("best") === "1";
    const session = { socket: server, player, gone: false, best, rtts: [], out: new Map(), where: best ? whereOf(request, this.env) : null };
    if (this.sessions.length === 0 && !this.primed && session.where) this.openerAt = session.where;
    const present = this.sessions.map((s) => s.player).sort((a, b) => a - b);
    this.sessions.push(session);

    // Tell the joiner who they are and who is here (`peers` stays the count
    // it always was), and everyone else who came in.
    const role = { t: "role", p: player, peers: present.length, present, seats };
    if (best) role.best = 1;
    if (this.lead !== null) role.host = this.lead;
    server.send(JSON.stringify(role));
    const joined = { t: "peer-joined", p: player };
    if (this.lead !== null) joined.host = this.lead;
    for (const other of this.sessions) {
      if (other !== session) {
        try {
          other.socket.send(JSON.stringify(joined));
        } catch (e) {}
      }
    }
    if (best) {
      this.ping(session);
      if (!this.timer) this.schedule(this.electing ? ROOM_ELECT_PING_MS : ROOM_PING_MS);
    }

    server.addEventListener("message", (event) => {
      // The room's own words, never relayed.
      if (typeof event.data === "string" && event.data.startsWith('{"t":"hub-')) {
        this.heard(session, event.data);
        return;
      }
      // Relay only; bounded so one player cannot balloon the others' memory.
      const size = typeof event.data === "string" ? event.data.length : event.data && event.data.byteLength;
      if (size > ROOM_MESSAGE_CAP) return;
      for (const other of this.sessions) {
        if (other !== session) {
          try {
            other.socket.send(event.data);
          } catch (e) {}
        }
      }
    });

    // Close and error can both arrive for one socket: tell the others once.
    const drop = () => {
      if (session.gone) return;
      session.gone = true;
      this.sessions = this.sessions.filter((s) => s !== session);
      if (this.sessions.length === 0) {
        // An empty room starts over: the next one in opens a new house.
        this.lead = null;
        this.playing = false;
        this.primed = null;
        this.electing = null;
        return;
      }
      // Everyone is on their way to the house's new room: no goodbyes.
      if (this.moved) return;
      const gone = { t: "peer-gone", p: player };
      const hostWas = this.lead !== null ? this.lead : Math.min(player, ...this.sessions.map((s) => s.player));
      if (hostWas === player && this.sessions.some((s) => s.best)) {
        this.lead = bestHost(this.sessions.filter((s) => s.best));
      }
      if (this.lead !== null) gone.host = this.lead;
      for (const other of this.sessions) {
        try {
          other.socket.send(JSON.stringify(gone));
        } catch (e) {}
      }
    };
    server.addEventListener("close", drop);
    server.addEventListener("error", drop);

    return new Response(null, { status: 101, webSocket: client });
  }

  /// Which Cloudflare place this room runs in, from its own trace (once).
  async roomColo() {
    if (!this.colo) {
      const trace = await fetch("https://www.cloudflare.com/cdn-cgi/trace").then((r) => r.text()).catch(() => "");
      this.colo = (trace.match(/^colo=(\w+)/m) || [])[1] || "unknown";
    }
    return this.colo;
  }

  /// Where this room is: its own data centre, or on a test hub (whose
  /// trace is this machine's) the region nearest whoever opened it.
  async here() {
    if (!hubIsLocal(this.env)) {
      const at = COLO_AT[await this.roomColo()];
      if (at) return { at };
    }
    if (!this.openerAt) return null;
    return ROOM_PLACES[nearestPlace(this.openerAt)];
  }

  /// The room a house moved on to, while anyone is still playing in it.
  async onward() {
    if (this.moved === undefined) {
      this.moved = (this.state.storage && (await this.state.storage.get("moved").catch(() => null))) || null;
    }
    if (!this.moved) return null;
    const age = this.now() - this.moved.at;
    // Just moved: the others may not be in yet.
    if (age < 30000) return this.moved;
    let alive = age < MOVED_FOR_MS && this.env.ROOMS;
    if (alive) {
      try {
        const stub = this.env.ROOMS.get(this.env.ROOMS.idFromName(this.moved.to));
        const r = await stub.fetch(`https://room.internal/play/${this.moved.to}?alive`, { method: "POST" });
        alive = ((await r.json()) || {}).people > 0;
      } catch (e) {
        alive = false;
      }
    }
    if (alive) return this.moved;
    // That house is over: this code opens a new one here.
    this.moved = null;
    if (this.state.storage) await this.state.storage.delete("moved").catch(() => {});
    return null;
  }

  heard(session, text) {
    let m;
    try {
      m = JSON.parse(text);
    } catch (e) {
      return;
    }
    if (m.t === "hub-pong") {
      const at = session.out.get(m.n);
      if (at === undefined) return;
      session.out.delete(m.n);
      session.rtts.push(Math.max(0, this.now() - at));
      if (session.rtts.length > 5) session.rtts.shift();
      if (this.electing && this.ready()) this.elect();
    } else if (m.t === "hub-play" && session.best) {
      this.play().catch(() => {});
    }
  }

  ping(session) {
    this.pingN += 1;
    const n = this.pingN;
    session.out.set(n, this.now());
    if (session.out.size > 8) session.out.delete(session.out.keys().next().value);
    const rtt = {};
    for (const s of this.sessions) {
      const r = typicalRtt(s.rtts);
      if (r !== null) rtt[s.player] = Math.round(r);
    }
    try {
      session.socket.send(JSON.stringify({ t: "hub-ping", n, rtt }));
    } catch (e) {}
  }

  schedule(ms) {
    if (this.timer) clearTimeout(this.timer);
    this.timer = later(() => {
      this.timer = null;
      this.tick();
    }, ms);
  }

  tick() {
    const best = this.sessions.filter((s) => s.best);
    if (this.electing && this.now() >= this.electing.until) {
      // Nobody in yet: wait for them, a little longer.
      if (best.length === 0 && this.now() < this.electing.until + 10000) {
        // keep waiting
      } else {
        this.elect();
      }
    }
    if (best.length === 0) return;
    for (const s of best) this.ping(s);
    this.schedule(this.electing ? ROOM_ELECT_PING_MS : ROOM_PING_MS);
  }

  startElection(ms) {
    this.electing = { until: this.now() + ms };
    if (this.ready()) {
      this.elect();
      return;
    }
    this.tick();
  }

  /// Everyone expected is here and has been measured three times.
  ready() {
    const best = this.sessions.filter((s) => s.best);
    if (best.length === 0) return false;
    if (this.primed && this.primed.expect.some((p) => !this.sessions.some((s) => s.player === p))) return false;
    return best.every((s) => s.rtts.length >= 3);
  }

  elect() {
    this.electing = null;
    const best = this.sessions.filter((s) => s.best);
    if (best.length === 0) return;
    this.lead = bestHost(best);
    this.playing = true;
    const rtt = {};
    for (const s of this.sessions) {
      const r = typicalRtt(s.rtts);
      if (r !== null) rtt[s.player] = Math.round(r);
    }
    const msg = JSON.stringify({ t: "host", p: this.lead, present: this.sessions.map((s) => s.player).sort((a, b) => a - b), rtt });
    for (const s of this.sessions) {
      try {
        s.socket.send(msg);
      } catch (e) {}
    }
    if (!this.timer) this.schedule(ROOM_PING_MS);
  }

  /// Play begins: place the house for the group, then name the host.
  async play() {
    if (this.moved || this.electing) return;
    if (this.playing && this.lead !== null) {
      // Asked again: say it again.
      this.elect();
      return;
    }
    const best = this.sessions.filter((s) => s.best);
    if (!this.primed && best.length > 1 && this.env.ROOMS) {
      const place = placeFor(best.map((s) => s.where), await this.here());
      if (place && place.move && (await this.move(place))) return;
    }
    this.playing = true;
    this.startElection(best.length > 1 ? ROOM_ELECT_MS / 2 : 0);
  }

  /// Open the house's room in `place.hint` and send everyone to it.
  async move(place) {
    const base = (this.name || "room").slice(0, 22);
    const tail = (crypto.randomUUID ? crypto.randomUUID() : String(Math.random())).replace(/[^a-z0-9]/g, "").slice(0, 8);
    const to = `${base}w${tail}`;
    const expect = this.sessions.map((s) => s.player).sort((a, b) => a - b);
    try {
      const stub = this.env.ROOMS.get(this.env.ROOMS.idFromName(to), { locationHint: place.hint });
      const r = await stub.fetch(`https://room.internal/play/${to}?prime`, { method: "POST", body: JSON.stringify({ expect }) });
      if (!r.ok) return false;
    } catch (e) {
      return false;
    }
    this.moved = { to, hint: place.hint, at: this.now() };
    if (this.state.storage) await this.state.storage.put("moved", this.moved).catch(() => {});
    for (const s of this.sessions) {
      try {
        s.socket.send(JSON.stringify({ t: "move", to, hint: place.hint, seat: s.player, cost: place.cost, stay: place.stay }));
      } catch (e) {}
    }
    return true;
  }
}
