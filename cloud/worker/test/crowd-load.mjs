/* A crowd room under load (IC-1006): N simulated players in one Tides
 * match on a real Workers runtime (`wrangler dev`, workerd), each behaving
 * like a thumb, measured the way a player feels it.
 *
 * Not part of `node --test`: it needs the hub running locally:
 *
 *   cd cloud/worker
 *   npx wrangler dev --local --port 8787 --persist-to <scratch dir> \
 *     --var PUBLIC_BASE:http://127.0.0.1:8787
 *   node test/crowd-load.mjs [players=300] [seconds=60] [room=loadtest]
 *
 * Each bot joins, then for the whole run holds its "thumb" down about 70%
 * of the time, dragging toward a point that wanders, and lifts it for the
 * rest; it sends where the thumb is exactly as the app does (at most every
 * 250 ms, only when it moved a third of a cell) and pings every 10 s.
 *
 * It prints: join time; ping round trip (p50/p95/p99); aim-to-move (the
 * time from a bot sending a new aim to the first frame showing its dot
 * stepping toward it, which is what a thumb feels); frame gaps at the
 * players (10 Hz means 100 ms; overload shows as long gaps); bytes per
 * player per second; and the messages the room counted, from ?stats, as
 * a rate and as the cost of an hour at this crowd size.
 */
const HUB = process.env.HUB || "http://127.0.0.1:8787";
const N = Number(process.argv[2] || 300);
const SECONDS = Number(process.argv[3] || 60);
const ROOM = process.argv[4] || "loadtest";
const WS = HUB.replace(/^http/, "ws");
const GRID = 40;
const SCALE = 6;
const HEADER = 26;

const pct = (xs, p) => {
  if (!xs.length) return NaN;
  const s = [...xs].sort((a, b) => a - b);
  return s[Math.min(s.length - 1, Math.floor((p / 100) * s.length))];
};
const fmt = (xs) => `p50 ${pct(xs, 50).toFixed(0)} ms, p95 ${pct(xs, 95).toFixed(0)} ms, p99 ${pct(xs, 99).toFixed(0)} ms (n=${xs.length})`;

const stats = async () => (await fetch(`${HUB}/crowd/${ROOM}?stats`)).json();

const rtts = [];
const aimLag = [];
const gaps = [];
const joins = [];
let bytes = 0;
let sentMsgs = 0;
let failures = 0;
const refused = {};
const closes = {};
const bots = [];

function bot(index) {
  return new Promise((resolve) => {
    const t0 = performance.now();
    const ws = new WebSocket(`${WS}/crowd/${ROOM}`);
    ws.binaryType = "arraybuffer";
    const b = { ws, id: null, team: null, x: 0, y: 0, aim: null, aimAt: 0, aimFrom: null, lastSend: 0, sent: [0, 0], lastFrame: 0, holding: false, wander: [Math.random() * GRID, Math.random() * GRID] };
    ws.onopen = () => {};
    ws.onerror = () => {
      failures += 1;
      resolve(b);
    };
    ws.onmessage = (ev) => {
      if (typeof ev.data === "string") {
        const m = JSON.parse(ev.data);
        if (m.t === "full" || m.t === "rest") {
          refused[m.t] = (refused[m.t] || 0) + 1;
          resolve(b);
        }
        if (m.t === "hi") {
          b.id = m.id;
          b.team = m.team;
          joins.push(performance.now() - t0);
          resolve(b);
        }
        return;
      }
      const u = new Uint8Array(ev.data);
      bytes += u.length;
      if (u[0] === 0x51) {
        const sent = new DataView(ev.data).getFloat32(1, true);
        rtts.push((performance.now() % 1e6) - sent);
        return;
      }
      if (u[0] !== 0x53) return;
      const now = performance.now();
      if (b.lastFrame) gaps.push(now - b.lastFrame);
      b.lastFrame = now;
      const view = new DataView(ev.data);
      const n = view.getUint16(6, true);
      let o = HEADER + (GRID * GRID) / 2;
      for (let i = 0; i < n; i++, o += 4) {
        const id = u[o + 2] | ((u[o + 3] & 0x3f) << 8);
        if (id !== b.id) continue;
        const x = u[o] / SCALE;
        const y = u[o + 1] / SCALE;
        // The first frame after an aim where the dot moved toward it.
        if (b.aimFrom && b.aim) {
          const before = Math.hypot(b.aim[0] - b.aimFrom[0], b.aim[1] - b.aimFrom[1]);
          const after = Math.hypot(b.aim[0] - x, b.aim[1] - y);
          if (before > 1 && after < before - 0.2) {
            aimLag.push(now - b.aimAt);
            b.aimFrom = null;
          }
        }
        b.x = x;
        b.y = y;
        break;
      }
    };
    ws.onclose = (ev) => {
      closes[`${ev.code} ${ev.reason}`] = (closes[`${ev.code} ${ev.reason}`] || 0) + 1;
      resolve(b);
    };
  });
}

function thumb(b, now) {
  if (b.ws.readyState !== 1 || b.id === null) return;
  // Hold about 70% of the time, in spells of a second or two.
  if (Math.random() < 0.02) b.holding = !b.holding ? Math.random() < 0.85 : Math.random() < 0.6;
  if (!b.holding) return;
  b.wander[0] = Math.min(GRID - 0.1, Math.max(0, b.wander[0] + (Math.random() - 0.5) * 3));
  b.wander[1] = Math.min(GRID - 0.1, Math.max(0, b.wander[1] + (Math.random() - 0.5) * 3));
  const ux = Math.floor(b.wander[0] * SCALE);
  const uy = Math.floor(b.wander[1] * SCALE);
  const moved = Math.abs(ux - b.sent[0]) + Math.abs(uy - b.sent[1]);
  if (moved < 2 || now - b.lastSend < 250) return;
  b.ws.send(new Uint8Array([0x54, ux, uy]));
  sentMsgs += 1;
  b.sent = [ux, uy];
  b.lastSend = now;
  if (!b.aimFrom) {
    b.aim = [ux / SCALE, uy / SCALE];
    b.aimFrom = [b.x, b.y];
    b.aimAt = now;
  }
}

function ping(b) {
  if (b.ws.readyState !== 1) return;
  const m = new Uint8Array(5);
  m[0] = 0x50;
  new DataView(m.buffer).setFloat32(1, performance.now() % 1e6, true);
  b.ws.send(m);
  sentMsgs += 1;
}

const before = await stats();
console.log(`room ${ROOM}: ${before.players} players before, ${before.messagesToday} messages today`);
// Join in waves of 25 every 100 ms: a Reel's link tapped by a crowd.
for (let i = 0; i < N; i += 25) {
  const wave = [];
  for (let j = i; j < Math.min(N, i + 25); j++) wave.push(bot(j));
  bots.push(...(await Promise.all(wave)));
  await new Promise((r) => setTimeout(r, 100));
}
const joined = bots.filter((b) => b.id !== null).length;
console.log(`joined ${joined}/${N} (failed ${failures}, refused ${JSON.stringify(refused)}); join ${fmt(joins)}`);
const teams = [0, 0, 0, 0];
bots.forEach((b) => b.team !== null && (teams[b.team] += 1));
console.log(`teams ${teams.join(" / ")}`);

const startStats = await stats();
const start = performance.now();
const startBytes = bytes;
gaps.length = 0;
const thumbs = setInterval(() => {
  const now = performance.now();
  for (const b of bots) thumb(b, now);
}, 50);
const pings = bots.map((b, i) => setTimeout(() => {
  ping(b);
  b.pinger = setInterval(() => ping(b), 10000);
}, (i * 10000) / N));
await new Promise((r) => setTimeout(r, SECONDS * 1000));
clearInterval(thumbs);
pings.forEach(clearTimeout);
bots.forEach((b) => clearInterval(b.pinger));
const secs = (performance.now() - start) / 1000;
const endStats = await stats();

const still = bots.filter((b) => b.ws.readyState === 1).length;
const counted = endStats.messagesToday - startStats.messagesToday;
const perSec = counted / secs;
const billedPerHour = (perSec * 3600) / 20;
console.log(`ran ${secs.toFixed(1)} s with ${still} still connected; closes ${JSON.stringify(closes)}`);
console.log(`ping round trip: ${fmt(rtts)}`);
console.log(`aim to move:     ${fmt(aimLag)}`);
console.log(`frame gaps:      ${fmt(gaps)}`);
console.log(`down per player: ${((bytes - startBytes) / secs / joined / 1024).toFixed(1)} KB/s`);
console.log(`sent by bots:    ${sentMsgs} messages (${(sentMsgs / secs / joined).toFixed(2)} a player a second)`);
console.log(`room counted:    ${counted} incoming messages = ${perSec.toFixed(0)}/s`);
console.log(`an hour at this crowd: ${Math.round(perSec * 3600)} messages = ${Math.round(billedPerHour)} billed requests`);
console.log(`  free plan: ${(billedPerHour / 100000 * 100).toFixed(0)}% of the account's 100,000 a day; paid: $${(billedPerHour / 1e6 * 0.15).toFixed(4)} requests + $${(460.8 / 1e6 * 12.5).toFixed(4)} duration (one room, 128 MB, an hour)`);
console.log(JSON.stringify({ players: N, joined, still, secs, rtt: [pct(rtts, 50), pct(rtts, 95), pct(rtts, 99)], aim: [pct(aimLag, 50), pct(aimLag, 95), pct(aimLag, 99)], gaps: [pct(gaps, 50), pct(gaps, 95), pct(gaps, 99)], perSec, billedPerHour, endStats }));
bots.forEach((b) => b.ws.close());
setTimeout(() => process.exit(0), 500);
