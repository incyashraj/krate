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

export class Room {
  constructor(state) {
    this.state = state;
    this.sessions = [];
  }

  async fetch(request) {
    // GET /play/<code>?where: which Cloudflare place this room runs in
    // (its own trace) and which edge the asker came through, to tell a far
    // room from a slow network. Says nothing about who is in it.
    if (new URL(request.url).searchParams.has("where")) {
      if (!this.colo) {
        const trace = await fetch("https://www.cloudflare.com/cdn-cgi/trace").then((r) => r.text()).catch(() => "");
        this.colo = (trace.match(/^colo=(\w+)/m) || [])[1] || "unknown";
      }
      return new Response(JSON.stringify({ room: this.colo, edge: (request.cf && request.cf.colo) || "unknown" }), {
        headers: { "content-type": "application/json", "cache-control": "no-store" },
      });
    }
    if (request.headers.get("Upgrade") !== "websocket") {
      return new Response("this endpoint speaks WebSocket", { status: 426 });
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
    let player = 1;
    while (this.sessions.some((s) => s.player === player)) player += 1;
    const session = { socket: server, player, gone: false };
    const present = this.sessions.map((s) => s.player).sort((a, b) => a - b);
    this.sessions.push(session);

    // Tell the joiner who they are and who is here (`peers` stays the count
    // it always was), and everyone else who came in.
    server.send(JSON.stringify({ t: "role", p: player, peers: present.length, present, seats }));
    for (const other of this.sessions) {
      if (other !== session) {
        try {
          other.socket.send(JSON.stringify({ t: "peer-joined", p: player }));
        } catch (e) {}
      }
    }

    server.addEventListener("message", (event) => {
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
      for (const other of this.sessions) {
        try {
          other.socket.send(JSON.stringify({ t: "peer-gone", p: player }));
        } catch (e) {}
      }
    };
    server.addEventListener("close", drop);
    server.addEventListener("error", drop);

    return new Response(null, { status: 101, webSocket: client });
  }
}
