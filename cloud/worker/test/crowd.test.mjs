// The Tides match (IC-1006), without sockets: teams stay even, a thicker
// crowd wins contested ground, rounds end and wipe, and the frame the app
// reads has the layout apps/krate-tides/src/lib.rs `Frame::parse` expects.
// The room itself (sockets, the cap, the daily budget) is exercised on a
// real Workers runtime by test/crowd-load.mjs.
import test from "node:test";
import assert from "node:assert/strict";
import { Match, GRID, HEADER, POS_SCALE, ROUND_MS, PAUSE_MS, TICK_MS } from "../src/crowd.js";

test("teams fill evenly as people join and leave", () => {
  const m = new Match(0);
  for (let id = 1; id <= 40; id++) m.add(id);
  assert.deepEqual(m.teamSizes(), [10, 10, 10, 10]);
  for (let id = 1; id <= 40; id += 4) m.remove(id); // ten from whichever teams
  m.add(100);
  const sizes = m.teamSizes();
  assert.equal(Math.max(...sizes) - Math.min(...sizes) <= 10, true);
  // The newcomer went to a smallest team.
  const before = [...sizes];
  before[m.players.get(100).team] -= 1;
  assert.equal(before[m.players.get(100).team], Math.min(...before));
});

test("a dot walks to its aim and paints the ground under it", () => {
  const m = new Match(0);
  const p = m.add(1);
  m.aim(1, 20 * POS_SCALE, 20 * POS_SCALE);
  for (let t = 1; t <= 60; t++) m.step(t * TICK_MS);
  assert.ok(Math.abs(p.x - 20) < 0.01 && Math.abs(p.y - 20) < 0.01, `at ${p.x},${p.y}`);
  assert.equal(m.board[20 * GRID + 20], p.team + 1);
});

test("where two crowds stand on one cell, the bigger crowd takes it", () => {
  const m = new Match(0);
  const a = [m.add(1), m.add(2), m.add(3), m.add(4)];
  const team0 = a[0].team;
  const team1 = a[1].team;
  // Two of team0 against one of team1 at the same cell.
  const crowd = [...m.players.values()];
  for (const p of crowd) {
    p.x = p.tx = 30.5;
    p.y = p.ty = 30.5;
  }
  m.remove(a[2].id);
  m.remove(a[3].id);
  const extra = m.add(5);
  extra.team = team0;
  extra.x = extra.tx = 30.5;
  extra.y = extra.ty = 30.5;
  m.step(TICK_MS);
  assert.equal(m.board[30 * GRID + 30], team0 + 1, `team ${team0} has 2 dots, team ${team1} has 1`);
});

test("an even standoff leaves the cell as it was", () => {
  const m = new Match(0);
  const p = m.add(1);
  const q = m.add(2);
  for (const d of [p, q]) {
    d.x = d.tx = 25.5;
    d.y = d.ty = 25.5;
  }
  m.board[25 * GRID + 25] = 0;
  m.step(TICK_MS);
  assert.equal(m.board[25 * GRID + 25], 0);
});

test("a round ends, names the winner, pauses, then wipes and sends everyone home", () => {
  const m = new Match(0);
  const p = m.add(1);
  m.board.fill(0);
  for (let i = 0; i < 100; i++) m.board[i] = p.team + 1;
  m.step(ROUND_MS);
  assert.equal(m.phase, 1);
  assert.equal(m.winner, p.team);
  m.aim(1, 0, 0); // ignored during the pause
  m.step(ROUND_MS + PAUSE_MS);
  assert.equal(m.phase, 0);
  assert.equal(m.round, 2);
  assert.equal(m.cellCounts().reduce((a, b) => a + b), 4 * 16, "only the four homes are painted");
});

test("the frame has the layout the app reads", () => {
  const m = new Match(0);
  const p = m.add(300);
  p.x = 12.5;
  p.y = 7;
  const f = m.frame(1000);
  assert.equal(f.length, HEADER + (GRID * GRID) / 2 + 4);
  const v = new DataView(f.buffer);
  assert.equal(f[0], 0x53);
  assert.equal(v.getUint16(6, true), 1);
  const o = HEADER + (GRID * GRID) / 2;
  assert.equal(f[o], Math.round(12.5 * POS_SCALE));
  assert.equal(f[o + 1], 7 * POS_SCALE);
  assert.equal(f[o + 2] | ((f[o + 3] & 0x3f) << 8), 300);
  assert.equal(f[o + 3] >> 6, p.team);
  assert.equal(v.getUint16(16 + p.team * 2, true), 1);
});
