// The best-placed house (room.js, `?best=1`): the room measures each
// player's round trip, names the nearest one host when play starts and
// again when a host leaves, and moves a spread-out group's house to the
// region that keeps the farthest player's round trip to the host shortest.
// Run with: node --test test/room-best.test.mjs
import test from "node:test";
import assert from "node:assert/strict";
import { Room, placeFor, nearestPlace, bestHost, ROOM_PLACES, whereOf } from "../src/room.js";

class FakeSocket {
  constructor() {
    this.sent = [];
    this.listeners = {};
  }
  accept() {}
  close(code, reason) {
    this.closed = { code, reason };
  }
  send(data) {
    if (this.closed) throw new Error("closed");
    this.sent.push(data);
  }
  addEventListener(kind, fn) {
    (this.listeners[kind] ||= []).push(fn);
  }
  emit(kind, data) {
    for (const fn of this.listeners[kind] || []) fn({ data });
  }
  json() {
    return this.sent.filter((d) => typeof d === "string" && d.startsWith("{")).map((d) => JSON.parse(d));
  }
}
let lastServer = null;
globalThis.WebSocketPair = class {
  constructor() {
    lastServer = new FakeSocket();
    this[0] = new FakeSocket();
    this[1] = lastServer;
  }
};
const RealResponse = globalThis.Response;
globalThis.Response = class extends RealResponse {
  constructor(body, init = {}) {
    if (init.status === 101) {
      super(null, { status: 200 });
      this.upgraded = true;
      return;
    }
    super(body, init);
  }
};

const LONDON = [51.5, -0.13];
const SINGAPORE = [1.35, 103.8];
const MUMBAI = [19.08, 72.88];
const NEW_YORK = [40.7, -74.0];
const PARIS = [48.86, 2.35];
const local = { PUBLIC_BASE: "http://127.0.0.1:8787" };

// A clock the test moves, so round trips are exact.
let clock = 1000;
function withClock(room) {
  room.now = () => clock;
  return room;
}
// The hub's rooms, in memory: each name its own Room, with the hint it was
// opened with.
function hub(env = { ...local }) {
  const rooms = {};
  env.ROOMS = {
    idFromName: (n) => n,
    get: (id, opts) => {
      if (!rooms[id]) {
        rooms[id] = withClock(new Room({}, env));
        rooms[id].hint = opts && opts.locationHint;
      }
      return { fetch: (url, init) => rooms[id].fetch(new Request(url, init)) };
    },
  };
  return { env, rooms };
}

async function join(room, name, { near, seat, best = true } = {}) {
  lastServer = null;
  const q = new URLSearchParams({ seats: "4" });
  if (best) q.set("best", "1");
  if (near) q.set("near", near.join(","));
  if (seat) q.set("seat", String(seat));
  const res = await room.fetch(new Request(`https://hub.test/play/${name}?${q}`, { headers: { Upgrade: "websocket" } }));
  return { res, socket: lastServer };
}

// Answer this socket's newest ping as if it took `ms` to come back.
function answer(socket, ms) {
  const ping = socket.json().filter((m) => m.t === "hub-ping").at(-1);
  if (!ping) return;
  const t0 = clock;
  clock = t0 + ms;
  socket.emit("message", JSON.stringify({ t: "hub-pong", n: ping.n }));
  clock = t0;
}
function measure(room, people, rtts, times = 3) {
  for (let i = 0; i < times; i++) {
    if (i > 0) for (const s of room.sessions) room.ping(s);
    people.forEach((p, k) => answer(p.socket, rtts[k]));
  }
}
const said = (s, t) => s.json().filter((m) => m.t === t);

test("where a group plays: the founder's four cities play in western Europe; one region stays put", () => {
  const four = [LONDON, SINGAPORE, MUMBAI, NEW_YORK];
  // Opened from India the room sits in Singapore; from New York in the east of the US.
  assert.equal(nearestPlace(MUMBAI), "apac");
  assert.equal(nearestPlace(NEW_YORK), "enam");
  const fromIndia = placeFor(four, ROOM_PLACES.apac);
  assert.equal(fromIndia.hint, "weur");
  assert.equal(fromIndia.move, true);
  assert.ok(fromIndia.cost < fromIndia.stay - 50, JSON.stringify(fromIndia));
  assert.equal(placeFor(four, ROOM_PLACES.enam).move, true);
  // Two in Europe stay in Europe; two in Asia stay in Asia; London and New
  // York gain too little to be worth a reconnect.
  assert.equal(placeFor([LONDON, PARIS], ROOM_PLACES.weur).move, false);
  assert.equal(placeFor([SINGAPORE, MUMBAI], ROOM_PLACES.apac).move, false);
  assert.equal(placeFor([LONDON, NEW_YORK], ROOM_PLACES.enam).move, false);
  // Nobody knows where the room is: it stays.
  assert.equal(placeFor(four, null).move, false);
});

test("a connection may say where it is only on a hub on this machine", () => {
  const ask = new Request("https://hub.test/play/x?near=1.35,103.8");
  assert.deepEqual(whereOf(ask, local), [1.35, 103.8]);
  assert.equal(whereOf(ask, { PUBLIC_BASE: "https://hub.krate.tech" }), null);
  const real = new Request("https://hub.test/play/x?near=1.35,103.8");
  Object.defineProperty(real, "cf", { value: { latitude: "51.5", longitude: "-0.1", colo: "LHR" } });
  assert.deepEqual(whereOf(real, { PUBLIC_BASE: "https://hub.krate.tech" }), [51.5, -0.1]);
  const edgeOnly = new Request("https://hub.test/play/x");
  Object.defineProperty(edgeOnly, "cf", { value: { colo: "BOM" } });
  assert.deepEqual(whereOf(edgeOnly, {}), [19.1, 72.9]);
});

test("without ?best the room is the plain relay it was: no pings, no host, the room's words relayed", async () => {
  const room = withClock(new Room({}, { ...local }));
  const a = await join(room, "plain", { best: false });
  const b = await join(room, "plain", { best: false });
  assert.deepEqual(said(a.socket, "hub-ping"), []);
  assert.equal("best" in said(a.socket, "role")[0], false);
  b.socket.emit("message", "S 1 2 3");
  assert.equal(a.socket.sent.at(-1), "S 1 2 3");
  a.socket.emit("close");
  assert.deepEqual(said(b.socket, "peer-gone"), [{ t: "peer-gone", p: 1 }]);
});

test("the room measures each player and keeps its own words to itself", async () => {
  const room = withClock(new Room({}, { ...local }));
  const a = await join(room, "abcd");
  const b = await join(room, "abcd");
  assert.equal(said(a.socket, "role")[0].best, 1);
  assert.equal(said(b.socket, "hub-ping").length, 1);
  const before = a.socket.sent.length;
  answer(b.socket, 80);
  assert.equal(a.socket.sent.length, before, "a pong is not relayed");
  assert.deepEqual(room.sessions[1].rtts, [80]);
  // The next ping tells everyone the round trips so far.
  room.ping(room.sessions[0]);
  assert.deepEqual(said(a.socket, "hub-ping").at(-1).rtt, { 2: 80 });
  // A pong for a ping never sent counts for nothing.
  b.socket.emit("message", JSON.stringify({ t: "hub-pong", n: 999 }));
  assert.deepEqual(room.sessions[1].rtts, [80]);
});

test("at play the nearest player hosts, everyone is told the same, and a later joiner too", async () => {
  // All four on one machine: nobody says where they are, so nothing moves.
  const { env } = hub();
  const room = withClock(new Room({}, env));
  const people = [];
  for (let i = 0; i < 4; i++) people.push(await join(room, "lobby1"));
  measure(room, people, [230, 12, 50, 170]);
  people[0].socket.emit("message", JSON.stringify({ t: "hub-play" }));
  await new Promise((r) => setTimeout(r, 5));
  for (const p of people) assert.equal(said(p.socket, "host").at(-1).p, 2);
  assert.deepEqual(said(people[3].socket, "host")[0].present, [1, 2, 3, 4]);
  assert.equal(said(people[0].socket, "move").length, 0);
  // Someone back from a drop is told who hosts.
  people[2].socket.emit("close");
  assert.deepEqual(said(people[0].socket, "peer-gone").at(-1), { t: "peer-gone", p: 3, host: 2 });
  const back = await join(room, "lobby1", { seat: 3 });
  assert.equal(said(back.socket, "role")[0].p, 3);
  assert.equal(said(back.socket, "role")[0].host, 2);
});

test("the host leaving: the next host is the nearest of those left, not the next number", async () => {
  const { env } = hub();
  const room = withClock(new Room({}, env));
  const people = [];
  for (let i = 0; i < 4; i++) people.push(await join(room, "lobby2"));
  measure(room, people, [40, 12, 200, 60]);
  people[0].socket.emit("message", JSON.stringify({ t: "hub-play" }));
  await new Promise((r) => setTimeout(r, 5));
  assert.equal(said(people[0].socket, "host").at(-1).p, 2);
  people[1].socket.emit("close");
  for (const k of [0, 2, 3]) assert.deepEqual(said(people[k].socket, "peer-gone").at(-1), { t: "peer-gone", p: 2, host: 1 });
  people[0].socket.emit("close");
  for (const k of [2, 3]) assert.deepEqual(said(people[k].socket, "peer-gone").at(-1), { t: "peer-gone", p: 1, host: 4 });
  // Even before play: the opener leaving hands over by round trip too.
  const { env: env2 } = hub();
  const lobby = withClock(new Room({}, env2));
  const ps = [];
  for (let i = 0; i < 3; i++) ps.push(await join(lobby, "lobby3"));
  measure(lobby, ps, [10, 90, 30]);
  ps[0].socket.emit("close");
  assert.deepEqual(said(ps[1].socket, "peer-gone").at(-1), { t: "peer-gone", p: 1, host: 3 });
});

test("a spread-out group moves to a room in the middle, keeps its numbers, and the code still leads there", async () => {
  const { env, rooms } = hub();
  const lobby = withClock(new Room({}, env));
  rooms.hushabc = lobby;
  // Opened from India: the room is in Singapore.
  const people = [];
  for (const at of [MUMBAI, LONDON, SINGAPORE, NEW_YORK]) people.push(await join(lobby, "hushabc", { near: at }));
  measure(lobby, people, [50, 170, 6, 230]);
  people[0].socket.emit("message", JSON.stringify({ t: "hub-play" }));
  await new Promise((r) => setTimeout(r, 5));
  const moves = people.map((p) => said(p.socket, "move").at(-1));
  assert.ok(moves.every((m) => m && m.to === moves[0].to && m.hint === "weur"), JSON.stringify(moves));
  assert.deepEqual(moves.map((m) => m.seat), [1, 2, 3, 4]);
  assert.match(moves[0].to, /^hushabcw[a-z0-9]+$/);
  assert.ok(moves[0].to.length <= 32);
  const play = rooms[moves[0].to];
  assert.equal(play.hint, "weur");
  // Leaving the old room says no goodbyes.
  for (const p of people) p.socket.emit("close");
  assert.equal(said(people[3].socket, "peer-gone").length, 0);
  // They arrive in their own seats; the host is named once all are in and measured.
  const moved = [];
  for (const [k, at] of [[3, NEW_YORK], [0, MUMBAI], [1, LONDON], [2, SINGAPORE]]) {
    moved[k] = await join(play, moves[0].to, { near: at, seat: k + 1 });
    assert.equal(said(moved[k].socket, "role")[0].p, k + 1);
  }
  const inWeur = [55, 8, 80, 42];
  measure(play, moved, inWeur, 2);
  assert.equal(said(moved[0].socket, "host").length, 0, "not before everyone is measured three times");
  for (const s of play.sessions) play.ping(s);
  measure(play, moved, inWeur, 1);
  for (const m of moved) assert.equal(said(m.socket, "host").at(-1).p, 2);
  // Someone typing the code now is sent on to the house.
  const late = await join(lobby, "hushabc", { near: PARIS });
  assert.deepEqual(said(late.socket, "move"), [{ t: "move", to: moves[0].to, hint: "weur" }]);
  assert.equal(late.socket.closed.code, 1000);
});

test("a group all in one region stays where it opened", async () => {
  const { env } = hub();
  const lobby = withClock(new Room({}, env));
  const people = [];
  for (const at of [LONDON, PARIS, [52.5, 13.4]]) people.push(await join(lobby, "husheu", { near: at }));
  measure(lobby, people, [10, 14, 18]);
  people[0].socket.emit("message", JSON.stringify({ t: "hub-play" }));
  await new Promise((r) => setTimeout(r, 5));
  assert.equal(said(people[0].socket, "move").length, 0);
  assert.equal(said(people[2].socket, "host").at(-1).p, 1);
});

test("bestHost: shortest typical round trip, ties to the lower number, unmeasured last", () => {
  assert.equal(bestHost([{ player: 1, rtts: [90, 400, 95] }, { player: 2, rtts: [100, 100, 100] }]), 1);
  assert.equal(bestHost([{ player: 3, rtts: [20] }, { player: 2, rtts: [20] }]), 2);
  assert.equal(bestHost([{ player: 1, rtts: [] }, { player: 4, rtts: [300] }]), 4);
});
