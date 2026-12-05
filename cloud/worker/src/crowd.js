// A crowd room (IC-1006): one live match that everyone holding the link
// joins, hundreds at once, from a browser tab or the native Player.
//
// A two-player Room relays every message to the other player. That does not
// scale: with N players a relay sends N*N messages, and Cloudflare bills
// every message a socket RECEIVES (at 1/20 of a request each) against an
// account-wide daily allowance the rest of the hub needs too (free plan:
// 100,000 Durable Object requests a day, shared with Rooms, RateGate, Orgs
// and SyncAccount). So this room runs the match itself, in memory: each
// player sends only where their thumb points, at most a few times a second
// and only when it moved, and the room sends everyone the whole picture
// ten times a second. Outgoing messages are free, so the bill grows with
// how often people move their thumbs, not with how many watch.
//
// The game is Tides: four colours on one square map. Your dot walks to your
// thumb; the ground under a dot takes its colour, and where two crowds meet
// on a cell the thicker crowd wins it. Rounds of 90 seconds, a short pause
// that names the winner, a clean map, again.
//
// What a room never does: write KV, keep anything about a person, or
// inspect anything but the few bytes of a move. A day's message count is
// the only thing it stores, so a budget survives the object being evicted.

export const GRID = 40; // cells per side
export const POS_SCALE = 6; // position units per cell; 40 * 6 = 240 fits a byte
export const TEAMS = 4;
export const TICK_MS = 100;
export const ROUND_MS = 90_000;
export const PAUSE_MS = 6_000;
export const SPEED = 7; // cells per second
export const MAX_PLAYERS = 400; // per room; the app tries the next room when full
export const MAX_WATCHERS = 50;
export const MIN_MOVE_GAP_MS = 150; // the app sends at most every 250 ms
export const HEADER = 26;

// Incoming messages a room accepts in one UTC day before it rests until
// midnight. 400,000 messages bill as 20,000 requests: a fifth of the free
// plan's daily allowance, so a viral Reel can never starve sign-in,
// publishing and the other rooms. On Workers Paid, set CROWD_DAILY_MESSAGES
// higher (see Plan notes for the cost per hour).
export const DEFAULT_DAILY_MESSAGES = 400_000;

const HOMES = [
  [0, 0],
  [GRID - 4, 0],
  [0, GRID - 4],
  [GRID - 4, GRID - 4],
];

const utcDay = (now) => new Date(now).toISOString().slice(0, 10);

/// The pure match: no sockets, no clock of its own, so a test can drive it.
export class Match {
  constructor(now = Date.now()) {
    this.board = new Uint8Array(GRID * GRID); // 0 empty, 1..4 team
    this.players = new Map(); // id -> { id, team, x, y, tx, ty }
    this.round = 0;
    this.winner = 255;
    this.startRound(now);
  }

  startRound(now) {
    this.round += 1;
    this.phase = 0;
    this.phaseEnds = now + ROUND_MS;
    this.board.fill(0);
    HOMES.forEach(([hx, hy], team) => {
      for (let y = hy; y < hy + 4; y++) for (let x = hx; x < hx + 4; x++) this.board[y * GRID + x] = team + 1;
    });
    for (const p of this.players.values()) this.spawn(p);
  }

  spawn(p) {
    const [hx, hy] = HOMES[p.team];
    p.x = hx + 0.5 + Math.random() * 3;
    p.y = hy + 0.5 + Math.random() * 3;
    p.tx = p.x;
    p.ty = p.y;
  }

  teamSizes() {
    const sizes = [0, 0, 0, 0];
    for (const p of this.players.values()) sizes[p.team] += 1;
    return sizes;
  }

  add(id) {
    const sizes = this.teamSizes();
    const fewest = Math.min(...sizes);
    const open = sizes.map((n, t) => (n === fewest ? t : -1)).filter((t) => t >= 0);
    const team = open[Math.floor(Math.random() * open.length)];
    const p = { id, team, x: 0, y: 0, tx: 0, ty: 0 };
    this.spawn(p);
    this.players.set(id, p);
    return p;
  }

  remove(id) {
    this.players.delete(id);
  }

  /// A move: where this player's thumb points, in position units.
  aim(id, ux, uy) {
    const p = this.players.get(id);
    if (!p || this.phase !== 0) return;
    p.tx = Math.min(GRID - 0.01, Math.max(0, ux / POS_SCALE));
    p.ty = Math.min(GRID - 0.01, Math.max(0, uy / POS_SCALE));
  }

  /// Advance one tick: walk, then paint by pressure.
  step(now, dt = TICK_MS / 1000) {
    if (now >= this.phaseEnds) {
      if (this.phase === 0) {
        const counts = this.cellCounts();
        const best = Math.max(...counts);
        this.winner = counts.filter((c) => c === best).length === 1 ? counts.indexOf(best) : 255;
        this.phase = 1;
        this.phaseEnds = now + PAUSE_MS;
      } else {
        this.startRound(now);
      }
      return;
    }
    if (this.phase !== 0) return;
    const reach = SPEED * dt;
    // Pressure per touched cell: the cell under a dot counts 2, its four
    // neighbours 1. A lone dot paints a stripe three cells wide; where
    // colours meet, the side with more dots on the cell takes it.
    const pressure = new Map();
    const press = (cx, cy, team, w) => {
      if (cx < 0 || cy < 0 || cx >= GRID || cy >= GRID) return;
      const i = cy * GRID + cx;
      let row = pressure.get(i);
      if (!row) pressure.set(i, (row = [0, 0, 0, 0]));
      row[team] += w;
    };
    for (const p of this.players.values()) {
      const dx = p.tx - p.x;
      const dy = p.ty - p.y;
      const d = Math.hypot(dx, dy);
      if (d > reach) {
        p.x += (dx / d) * reach;
        p.y += (dy / d) * reach;
      } else {
        p.x = p.tx;
        p.y = p.ty;
      }
      const cx = Math.floor(p.x);
      const cy = Math.floor(p.y);
      press(cx, cy, p.team, 2);
      press(cx - 1, cy, p.team, 1);
      press(cx + 1, cy, p.team, 1);
      press(cx, cy - 1, p.team, 1);
      press(cx, cy + 1, p.team, 1);
    }
    for (const [i, row] of pressure) {
      const top = Math.max(...row);
      if (row.filter((v) => v === top).length === 1) this.board[i] = row.indexOf(top) + 1;
    }
  }

  cellCounts() {
    const counts = [0, 0, 0, 0];
    for (const c of this.board) if (c) counts[c - 1] += 1;
    return counts;
  }

  /// The picture everyone gets, as bytes (the app's draw reads the same
  /// layout; apps/krate-tides/src/lib.rs `Frame::parse`).
  frame(now) {
    const n = this.players.size;
    const out = new Uint8Array(HEADER + (GRID * GRID) / 2 + n * 4);
    const view = new DataView(out.buffer);
    out[0] = 0x53; // 'S'
    out[1] = this.phase;
    view.setUint16(2, Math.max(0, Math.ceil((this.phaseEnds - now) / 100)), true);
    view.setUint16(4, this.round & 0xffff, true);
    view.setUint16(6, n, true);
    const cells = this.cellCounts();
    const sizes = this.teamSizes();
    for (let t = 0; t < TEAMS; t++) {
      view.setUint16(8 + t * 2, cells[t], true);
      view.setUint16(16 + t * 2, sizes[t], true);
    }
    out[24] = this.winner;
    out[25] = 0;
    let o = HEADER;
    for (let i = 0; i < GRID * GRID; i += 2) out[o++] = this.board[i] | (this.board[i + 1] << 4);
    for (const p of this.players.values()) {
      out[o++] = Math.min(239, Math.round(p.x * POS_SCALE));
      out[o++] = Math.min(239, Math.round(p.y * POS_SCALE));
      out[o++] = p.id & 0xff;
      out[o++] = ((p.id >> 8) & 0x3f) | (p.team << 6);
    }
    return out;
  }
}

export class Crowd {
  constructor(state, env) {
    this.state = state;
    this.env = env || {};
    this.match = new Match();
    this.sockets = new Map(); // socket -> { id | null, lastMove, window, count }
    this.nextId = 1;
    this.timer = null;
    this.day = utcDay(Date.now());
    this.messages = 0; // incoming today, connections included
    this.loaded = false;
    this.dirty = false;
    this.lastSave = 0;
    this.sent = 0; // frames sent since the object woke, for the stats door
  }

  budget() {
    const n = Number(this.env.CROWD_DAILY_MESSAGES);
    return Number.isFinite(n) && n > 0 ? n : DEFAULT_DAILY_MESSAGES;
  }

  async load() {
    if (this.loaded) return;
    this.loaded = true;
    const kept = await this.state.storage.get("day");
    if (kept && kept.day === this.day) this.messages = kept.messages || 0;
  }

  /// Count one incoming message; false once the day's budget is spent.
  spend(now) {
    const day = utcDay(now);
    if (day !== this.day) {
      this.day = day;
      this.messages = 0;
    }
    this.messages += 1;
    this.dirty = true;
    return this.messages <= this.budget();
  }

  resting() {
    return this.messages > this.budget() && this.day === utcDay(Date.now());
  }

  async fetch(request) {
    await this.load();
    const url = new URL(request.url);
    if (request.headers.get("Upgrade") !== "websocket") {
      if (url.searchParams.has("stats")) {
        const watchers = [...this.sockets.values()].filter((s) => s.id === null).length;
        return Response.json({
          players: this.match.players.size,
          watchers,
          teams: this.match.teamSizes(),
          round: this.match.round,
          day: this.day,
          messagesToday: this.messages,
          budget: this.budget(),
          framesSent: this.sent,
        });
      }
      return new Response("this endpoint speaks WebSocket", { status: 426 });
    }
    const now = Date.now();
    const watch = url.searchParams.get("watch") === "1";
    const watchers = [...this.sockets.values()].filter((s) => s.id === null).length;
    const pair = new WebSocketPair();
    const [client, server] = Object.values(pair);
    server.accept();
    // Full or resting is said inside an accepted socket, then closed: a
    // browser tab never sees the HTTP status of a refused WebSocket, so a
    // 409 or 503 would look to a phone exactly like a dead network, and
    // the app could neither try the next room nor stop knocking.
    const refuse = (word, why) => {
      server.send(JSON.stringify({ t: word, until: word === "rest" ? "00:00 UTC" : undefined }));
      server.close(1013, why);
      return new Response(null, { status: 101, webSocket: client });
    };
    if (!this.spend(now) || this.resting()) return refuse("rest", "resting until 00:00 UTC");
    if (watch ? watchers >= MAX_WATCHERS : this.match.players.size >= MAX_PLAYERS) return refuse("full", "room is full");
    const session = { id: null, lastMove: 0, windowStart: now, windowCount: 0 };
    if (!watch) {
      const id = this.nextId;
      this.nextId = this.nextId >= 16383 ? 1 : this.nextId + 1;
      const p = this.match.add(id);
      session.id = id;
      server.send(JSON.stringify({ t: "hi", id, team: p.team, grid: GRID, scale: POS_SCALE, tick: TICK_MS }));
    } else {
      server.send(JSON.stringify({ t: "hi", id: 0, team: -1, grid: GRID, scale: POS_SCALE, tick: TICK_MS }));
    }
    this.sockets.set(server, session);
    this.ensureTicking();

    server.addEventListener("message", (event) => this.onMessage(server, session, event.data));
    const drop = () => {
      if (!this.sockets.has(server)) return;
      this.sockets.delete(server);
      if (session.id !== null) this.match.remove(session.id);
      if (this.sockets.size === 0) this.stopTicking();
    };
    server.addEventListener("close", drop);
    server.addEventListener("error", drop);
    return new Response(null, { status: 101, webSocket: client });
  }

  onMessage(socket, session, data) {
    const now = Date.now();
    if (!this.spend(now)) {
      this.rest();
      return;
    }
    // A sender past 20 messages a second is not a thumb: close it.
    if (now - session.windowStart > 1000) {
      session.windowStart = now;
      session.windowCount = 0;
    }
    session.windowCount += 1;
    if (session.windowCount > 20) {
      try {
        socket.close(1008, "too many messages");
      } catch {}
      return;
    }
    if (typeof data === "string" || data.byteLength > 16) return;
    const bytes = new Uint8Array(data);
    if (bytes[0] === 0x54 && bytes.length >= 3 && session.id !== null) {
      // 'T' x y: aim.
      if (now - session.lastMove < MIN_MOVE_GAP_MS) return;
      session.lastMove = now;
      this.match.aim(session.id, bytes[1], bytes[2]);
    } else if (bytes[0] === 0x50 && bytes.length >= 5) {
      // 'P' + 4 bytes: ping. Answered at once with 'Q' + the same bytes,
      // so the app can show the round trip it really has.
      const pong = new Uint8Array(bytes.length);
      pong.set(bytes);
      pong[0] = 0x51;
      try {
        socket.send(pong);
      } catch {}
    }
  }

  rest() {
    const note = JSON.stringify({ t: "rest", until: "00:00 UTC" });
    for (const socket of this.sockets.keys()) {
      try {
        socket.send(note);
        socket.close(1013, "resting until 00:00 UTC");
      } catch {}
    }
    this.sockets.clear();
    this.match.players.clear();
    this.stopTicking();
    this.save(true);
  }

  ensureTicking() {
    if (this.timer) return;
    this.timer = setInterval(() => this.tick(), TICK_MS);
  }

  stopTicking() {
    if (this.timer) clearInterval(this.timer);
    this.timer = null;
    this.save(true);
  }

  tick() {
    const now = Date.now();
    this.match.step(now);
    const frame = this.match.frame(now);
    for (const socket of this.sockets.keys()) {
      try {
        socket.send(frame);
        this.sent += 1;
      } catch {}
    }
    this.save(false);
  }

  /// Keep the day's count, at most every 30 seconds (2,880 writes a day at
  /// worst, into the object's own SQLite, never KV).
  save(force) {
    const now = Date.now();
    if (!this.dirty || (!force && now - this.lastSave < 30_000)) return;
    this.dirty = false;
    this.lastSave = now;
    this.state.storage.put("day", { day: this.day, messages: this.messages }).catch(() => {});
  }
}
