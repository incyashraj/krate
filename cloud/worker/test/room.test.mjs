// The game room (wss://hub.krate.tech/play/<code>): two seats by default,
// up to four on request, the lowest free number for each newcomer, every
// message relayed to all the others, joins and leaves named by number.
// Run with: node --test test/room.test.mjs
import test from "node:test";
import assert from "node:assert/strict";
import { Room, roomSeats, ROOM_MESSAGE_CAP } from "../src/room.js";

// A Workers WebSocketPair, in memory: the server end the Room holds, and
// what it sent, readable from the test.
class FakeSocket {
  constructor() {
    this.sent = [];
    this.listeners = {};
    this.accepted = false;
  }
  accept() {
    this.accepted = true;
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
// Node refuses a 101 Response; the Room only hands it back to the runtime.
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

const ask = (seats) => new Request(`https://hub.test/play/abcd${seats ? `?seats=${seats}` : ""}`, { headers: { Upgrade: "websocket" } });

async function join(room, seats) {
  lastServer = null;
  const res = await room.fetch(ask(seats));
  return { res, socket: lastServer };
}

const role = (s) => s.json().find((m) => m.t === "role");

test("the seats a joiner asks for: 2 by default, never more than 4", () => {
  assert.equal(roomSeats("https://h/play/x"), 2);
  assert.equal(roomSeats("https://h/play/x?seats=4"), 4);
  assert.equal(roomSeats("https://h/play/x?seats=3"), 3);
  assert.equal(roomSeats("https://h/play/x?seats=9"), 4);
  assert.equal(roomSeats("https://h/play/x?seats=1"), 2);
  assert.equal(roomSeats("https://h/play/x?seats=lots"), 2);
});

test("a two-player game behaves as it always has: 1, 2, then full", async () => {
  const room = new Room({});
  const a = await join(room);
  const b = await join(room);
  const c = await join(room);
  assert.equal(a.res.upgraded, true);
  assert.deepEqual(role(a.socket), { t: "role", p: 1, peers: 0, present: [], seats: 2 });
  assert.deepEqual(role(b.socket), { t: "role", p: 2, peers: 1, present: [1], seats: 2 });
  assert.equal(c.res.status, 409);
  assert.equal(await c.res.text(), "room is full");
  assert.deepEqual(a.socket.json().filter((m) => m.t === "peer-joined"), [{ t: "peer-joined", p: 2 }]);
});

test("four seats on request, numbered 1 to 4, and a fifth is turned away", async () => {
  const room = new Room({});
  const people = [];
  for (let i = 0; i < 4; i++) people.push(await join(room, 4));
  assert.deepEqual(people.map((p) => role(p.socket).p), [1, 2, 3, 4]);
  assert.deepEqual(role(people[3].socket).present, [1, 2, 3]);
  assert.equal(role(people[3].socket).peers, 3);
  const fifth = await join(room, 4);
  assert.equal(fifth.res.status, 409);
  // The first heard every newcomer, by number.
  assert.deepEqual(people[0].socket.json().filter((m) => m.t === "peer-joined").map((m) => m.p), [2, 3, 4]);
});

test("everything one sends reaches every other, never the sender", async () => {
  const room = new Room({});
  const people = [];
  for (let i = 0; i < 3; i++) people.push(await join(room, 4));
  people[1].socket.emit("message", "hello from two");
  assert.equal(people[0].socket.sent.at(-1), "hello from two");
  assert.equal(people[2].socket.sent.at(-1), "hello from two");
  assert.ok(!people[1].socket.sent.includes("hello from two"));
  const bin = new Uint8Array([1, 2, 3]).buffer;
  people[2].socket.emit("message", bin);
  assert.equal(people[0].socket.sent.at(-1), bin);
});

test("the 8 KB cap holds for text and for bytes", async () => {
  const room = new Room({});
  const a = await join(room, 4);
  const b = await join(room, 4);
  const before = a.socket.sent.length;
  b.socket.emit("message", "x".repeat(ROOM_MESSAGE_CAP + 1));
  b.socket.emit("message", new Uint8Array(ROOM_MESSAGE_CAP + 1).buffer);
  assert.equal(a.socket.sent.length, before);
  b.socket.emit("message", "x".repeat(ROOM_MESSAGE_CAP));
  assert.equal(a.socket.sent.length, before + 1);
});

test("a leaver is named once, and a rejoin gets the lowest free number", async () => {
  const room = new Room({});
  const people = [];
  for (let i = 0; i < 4; i++) people.push(await join(room, 4));
  people[1].socket.emit("close");
  people[1].socket.emit("error");
  const gone = people[0].socket.json().filter((m) => m.t === "peer-gone");
  assert.deepEqual(gone, [{ t: "peer-gone", p: 2 }]);
  assert.deepEqual(people[3].socket.json().filter((m) => m.t === "peer-gone"), [{ t: "peer-gone", p: 2 }]);
  // The seat is free again: the next one in is player 2, and is told who stayed.
  const back = await join(room, 4);
  assert.equal(role(back.socket).p, 2);
  assert.deepEqual(role(back.socket).present, [1, 3, 4]);
  // And the room is full once more.
  assert.equal((await join(room, 4)).res.status, 409);
  // The host leaving: everyone left hears it; 1 is free for the next one.
  people[0].socket.emit("close");
  assert.deepEqual(people[2].socket.json().filter((m) => m.t === "peer-gone").map((m) => m.p), [2, 1]);
  assert.equal(role((await join(room, 4)).socket).p, 1);
});

test("a joiner asking two seats is not let into a room already holding two", async () => {
  const room = new Room({});
  await join(room, 4);
  await join(room, 4);
  assert.equal((await join(room)).res.status, 409);
  assert.equal(role((await join(room, 4)).socket).p, 3);
});
