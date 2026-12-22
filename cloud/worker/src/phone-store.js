/// The Krate store on a phone (IC-1015): an app's pictures, its page, the
/// store front's shelves, search and a maker's page, all read from the
/// phones' index (phone-index.js).
///
/// Apple's guideline 4.7 for a store of mini apps shapes every answer here:
/// only apps that passed the hub's checks are on it, each has its age
/// rating, a way to report it and its maker's name to block, and nothing is
/// ranked by a chart or paid for. Shelves are curated picks and recency;
/// the one list ordered by opens is "You might also like", which is a
/// suggestion beside an app, never a ranking shown as one.
///
/// Pictures live in R2 beside the bundle: `shot:<hash>:<n>` for each, and
/// `shots:<hash>`, a small JSON list of them. Neither is a KV write, so a
/// publish with eight pictures and a backfill over every app cost nothing
/// of KV's 1,000 writes a day. The old single `shot:<hash>` stays what it
/// was, for every page that already shows it.

import { CATEGORIES, CATEGORY_WORDS, canDo, card, indexRows, indexShots, makerOrName, sizeWords } from "./phone-index.js";
import { REPORT_REASONS } from "./receive.js";

export const SHOTS_MAX = 8;
/// A phone picture is 1206x2622 pixels; a busy game's can pass 2 MiB.
export const SHOT_BYTES_MAX = 4 * 1024 * 1024;
export const SHOT_SIDE_MAX = 5000;
export const NOTES_MAX = 500;
export const PRIVACY_URL = "https://krate.tech/privacy/";
export const TERMS_URL = "https://krate.tech/terms/";
const SHELF = 12;
const HERO = 8;
const WEEK = 7 * 86400;

/// A PNG's width and height, from its header, or null for anything else.
export function pngSize(bytes) {
  if (!bytes || bytes.length < 24) return null;
  const sig = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
  if (!sig.every((b, i) => bytes[i] === b)) return null;
  if (String.fromCharCode(bytes[12], bytes[13], bytes[14], bytes[15]) !== "IHDR") return null;
  const dim = (at) => ((bytes[at] << 24) | (bytes[at + 1] << 16) | (bytes[at + 2] << 8) | bytes[at + 3]) >>> 0;
  const w = dim(16);
  const h = dim(20);
  return w > 0 && h > 0 ? { w, h } : null;
}

/// What a picture is for: what the maker said, else its shape. Taller
/// than wide is a phone's; anything else a computer's.
export function kindOf(asked, size) {
  if (asked === "phone" || asked === "desktop") return asked;
  return size.h > size.w ? "phone" : "desktop";
}

const EMPTY = () => ({ v: 1, list: [], legacy: null, copied: false });

/// The list of an app's pictures, as R2 keeps it.
export async function readShots(env, hash) {
  const object = await env.BUNDLES.get(`shots:${hash}`).catch(() => null);
  if (!object) return EMPTY();
  try {
    const m = JSON.parse(new TextDecoder().decode(await object.arrayBuffer()));
    return {
      v: 1,
      list: Array.isArray(m.list) ? m.list.filter((s) => Number.isInteger(s.n) && s.n >= 0 && s.n < SHOTS_MAX) : [],
      legacy: m.legacy && m.legacy.w ? { w: m.legacy.w, h: m.legacy.h } : null,
      copied: Boolean(m.copied),
    };
  } catch (_) {
    return EMPTY();
  }
}

async function writeShots(env, hash, m) {
  await env.BUNDLES.put(`shots:${hash}`, new TextEncoder().encode(JSON.stringify(m)), {
    httpMetadata: { contentType: "application/json" },
  });
}

/// The pictures as a Player reads them: phone ones first, then the
/// computer's, each in the order the maker gave. `shot` is the one picture
/// older pages show, the computer's when there is one.
export function shotsAnswer(base, hash, m) {
  const order = { phone: 0, desktop: 1 };
  const list = m.list.map((s) => ({ url: `${base}/shot/${hash}/${s.n}`, w: s.w, h: s.h, kind: s.kind, n: s.n }));
  // A picture from before there were several, kept as its own.
  if (m.legacy) list.push({ url: `${base}/shot/${hash}`, w: m.legacy.w, h: m.legacy.h, kind: kindOf(null, m.legacy), n: SHOTS_MAX });
  list.sort((a, b) => order[a.kind] - order[b.kind] || a.n - b.n);
  const shots = list.map(({ url, w, h, kind }) => ({ url, w, h, kind }));
  const legacyThere = m.legacy || m.copied;
  const desktop = shots.find((s) => s.kind === "desktop");
  return {
    shots,
    shot: legacyThere ? `${base}/shot/${hash}` : (desktop || shots[0] || {}).url || null,
  };
}

/// The one picture that stands for an app where there is room for one: a
/// gallery card, a link's preview in a chat. A computer's picture first,
/// since those places are wide; else the first phone one; null for none.
export function cardPicture(shots) {
  const list = Array.isArray(shots) ? shots : [];
  return list.find((s) => s.kind === "desktop") || list[0] || null;
}

/// An app's pictures, for /meta: the list, plus an old single picture the
/// list does not know about yet (an app published before this), measured
/// from its first bytes.
export async function shotsFor(env, base, hash) {
  const m = await readShots(env, hash);
  if (!m.legacy && !m.copied) {
    const head = await env.BUNDLES.get(`shot:${hash}`, { range: { offset: 0, length: 24 } }).catch(() => null);
    if (head) {
      const size = pngSize(new Uint8Array(await head.arrayBuffer()));
      if (size) m.legacy = size;
    }
  }
  return shotsAnswer(base, hash, m);
}

/// Take one picture: POST /shot/<hash>/<n>?kind=phone|desktop[&fresh=1].
/// `fresh` on the first of a set clears the pictures before it, so a
/// republish with fewer pictures leaves none of the old ones behind.
/// The caller has already checked that the sender may change this listing.
export async function putNumberedShot(env, base, hash, n, body, { kind: asked, fresh }) {
  if (!Number.isInteger(n) || n < 0 || n >= SHOTS_MAX) {
    return { status: 404, error: `a listing holds up to ${SHOTS_MAX} pictures, numbered 0 to ${SHOTS_MAX - 1}` };
  }
  if (body.length === 0 || body.length > SHOT_BYTES_MAX) {
    return { status: 413, error: `a picture must be a PNG under ${SHOT_BYTES_MAX / (1024 * 1024)} MiB` };
  }
  const size = pngSize(body);
  if (!size) return { status: 422, error: "that is not a PNG" };
  if (size.w > SHOT_SIDE_MAX || size.h > SHOT_SIDE_MAX) {
    return { status: 422, error: `a picture is at most ${SHOT_SIDE_MAX} pixels on a side` };
  }
  const kind = kindOf(asked, size);
  const m = await readShots(env, hash);
  if (fresh) {
    for (const s of m.list) if (s.n !== n) await env.BUNDLES.delete(`shot:${hash}:${s.n}`);
    if (m.copied) {
      await env.BUNDLES.delete(`shot:${hash}`);
      m.copied = false;
    }
    m.list = [];
  }
  await env.BUNDLES.put(`shot:${hash}:${n}`, body, { httpMetadata: { contentType: "image/png" } });
  m.list = [...m.list.filter((s) => s.n !== n), { n, w: size.w, h: size.h, kind }];
  // Every page from before shows `shot:<hash>`, a computer's picture: the
  // first computer picture of a set stands there when nothing else does.
  if (kind === "desktop" && !m.legacy && !m.copied) {
    const there = await env.BUNDLES.get(`shot:${hash}`, { range: { offset: 0, length: 24 } }).catch(() => null);
    const own = there ? pngSize(new Uint8Array(await there.arrayBuffer())) : null;
    if (own) {
      // A picture from before, which the list had not met: kept as its own.
      m.legacy = own;
    } else {
      await env.BUNDLES.put(`shot:${hash}`, body, { httpMetadata: { contentType: "image/png" } });
      m.copied = true;
    }
  }
  await writeShots(env, hash, m);
  const answer = shotsAnswer(base, hash, m);
  await indexShots(env, hash, answer).catch(() => 0);
  return { status: 200, ok: true, n, kind, w: size.w, h: size.h, ...answer };
}

/// The old single picture arrived (`POST /shot/<hash>`): the list knows it
/// as a picture of its own.
export async function notedLegacyShot(env, base, hash, body) {
  const size = pngSize(body);
  const m = await readShots(env, hash);
  m.legacy = size;
  m.copied = false;
  await writeShots(env, hash, m);
  const answer = shotsAnswer(base, hash, m);
  await indexShots(env, hash, answer).catch(() => 0);
  return answer;
}

export async function getNumberedShot(env, hash, n) {
  const object = await env.BUNDLES.get(`shot:${hash}:${n}`);
  if (!object) return null;
  return new Response(object.body, {
    headers: { "content-type": "image/png", "cache-control": "public, max-age=86400" },
  });
}

/// Every picture of an app goes with it: a takedown, an unpublish, an
/// account deleted.
export async function deleteShots(env, hash) {
  const m = await readShots(env, hash);
  for (const s of m.list) await env.BUNDLES.delete(`shot:${hash}:${s.n}`);
  await env.BUNDLES.delete(`shots:${hash}`);
}

// ---- reading the index ---------------------------------------------------

/// The person's own age setting in the Player: apps rated above it are not
/// shown to them anywhere in the store.
function ageLimit(url) {
  const n = parseInt(String(url.searchParams.get("age") || "18").replace("+", ""), 10);
  return Number.isFinite(n) ? n : 18;
}

async function rowsFor(env, url) {
  const limit = ageLimit(url);
  return (await indexRows(env)).filter((r) => !(parseInt(String(r.age), 10) > limit));
}

// ---- search --------------------------------------------------------------

function fold(s) {
  return String(s || "")
    .toLowerCase()
    .normalize("NFKD")
    .replace(/[\u0300-\u036f]/g, "");
}

function wordsOf(s) {
  return fold(s).split(/[^\p{L}\p{N}]+/u).filter(Boolean);
}

/// Edits from one word to another, giving up past `most`.
function edits(a, b, most) {
  if (Math.abs(a.length - b.length) > most) return most + 1;
  let prev = Array.from({ length: b.length + 1 }, (_, j) => j);
  for (let i = 1; i <= a.length; i += 1) {
    const cur = [i];
    let low = i;
    for (let j = 1; j <= b.length; j += 1) {
      cur[j] = Math.min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
      low = Math.min(low, cur[j]);
    }
    if (low > most) return most + 1;
    prev = cur;
  }
  return prev[b.length];
}

/// How well one searched word meets one field's words, 0 to 1: the whole
/// word, the start of one, inside one, or a slip of a finger or two (one
/// letter wrong in four, two in seven or more), whole or at the start.
export function wordMatch(q, words) {
  let best = 0;
  const most = q.length >= 7 ? 2 : q.length >= 4 ? 1 : 0;
  for (const w of words) {
    if (w === q) return 1;
    if (w.startsWith(q)) best = Math.max(best, 0.8);
    else if (q.length >= 3 && w.includes(q)) best = Math.max(best, 0.55);
    else if (most) {
      const whole = edits(q, w, most);
      const start = w.length > q.length ? edits(q, w.slice(0, q.length), most) : most + 1;
      if (whole <= most) best = Math.max(best, whole === 1 ? 0.6 : 0.45);
      else if (start <= most) best = Math.max(best, 0.4);
    }
  }
  return best;
}

/// A row's score for a search, or 0 when some searched word is nowhere in
/// it. A word in the name counts most, then the maker and the category,
/// then the one line.
export function searchScore(row, q) {
  const fields = [
    [4, wordsOf(row.name)],
    [2, wordsOf(row.maker ? `${row.maker.name} ${row.maker.id}` : row.author)],
    [2, wordsOf(`${row.category} ${CATEGORY_WORDS[row.category] || ""}`)],
    [1, wordsOf(row.summary)],
  ];
  const qs = wordsOf(q).slice(0, 8);
  if (!qs.length) return 0;
  let score = 0;
  for (const w of qs) {
    const best = Math.max(...fields.map(([weight, words]) => weight * wordMatch(w, words)));
    if (best <= 0) return 0;
    score += best;
  }
  if (qs.length > 1 && fold(row.name).includes(fold(q).trim())) score += 3;
  return score;
}

/// GET /phone/search?q=&age=: the apps that match, best first, then newest.
export async function phoneSearch(env, url) {
  const q = String(url.searchParams.get("q") || "").trim().slice(0, 80);
  if (!q) return { query: "", apps: [], total: 0 };
  const scored = (await rowsFor(env, url))
    .map((row) => ({ row, score: searchScore(row, q) }))
    .filter((r) => r.score > 0)
    .sort((a, b) => b.score - a.score || (b.row.published || 0) - (a.row.published || 0));
  return { query: q, apps: scored.slice(0, 60).map((r) => card(r.row)), total: scored.length };
}

// ---- the store front -----------------------------------------------------

/// The curated picks (GALLERY_PICKS, id prefixes in order), each found by
/// any build its app's row has stood for, so an update keeps its place.
function picksOf(env, rows) {
  return String(env.GALLERY_PICKS || "")
    .split(",")
    .map((p) => p.trim().toLowerCase())
    .filter((p) => /^[0-9a-f]{6,64}$/.test(p))
    .map((p) => rows.find((r) => (r.builds || [r.hash]).some((h) => String(h).startsWith(p))))
    .filter(Boolean)
    .filter((r, i, all) => all.indexOf(r) === i);
}

/// GET /phone/store?age=: the store front, in order. First "Start here",
/// the curated picks, drawn large; then what is new; then a shelf per
/// category. Newest first on every shelf: no charts, nothing paid for.
export async function phoneStore(env, url) {
  const rows = await rowsFor(env, url);
  const now = Math.floor(Date.now() / 1000);
  const sections = [];
  const picks = picksOf(env, rows);
  if (picks.length) {
    sections.push({ id: "start", kind: "hero", title: "Start here", subtitle: "Picked by Krate", apps: picks.slice(0, HERO).map(card) });
  }
  const fresh = rows.filter((r) => now - (r.since || r.published || 0) <= WEEK);
  if (fresh.length) {
    sections.push({ id: "new", kind: "shelf", title: "New this week", apps: fresh.slice(0, SHELF).map(card) });
  }
  for (const id of CATEGORIES) {
    const apps = rows.filter((r) => r.category === id);
    if (!apps.length) continue;
    sections.push({ id: `category:${id}`, kind: "shelf", category: id, title: CATEGORY_WORDS[id], apps: apps.slice(0, SHELF).map(card), more: apps.length > SHELF });
  }
  return {
    sections,
    categories: CATEGORIES.filter((id) => rows.some((r) => r.category === id)).map((id) => ({ id, title: CATEGORY_WORDS[id] })),
    total: rows.length,
    ranking: "curated picks, then newest first; nothing is ranked by charts or paid for",
  };
}

/// GET /phone/maker/<id>?age=: one maker and their apps on the phones,
/// newest first. Null when they have none listed.
export async function phoneMaker(env, url, id) {
  const want = String(id || "").toLowerCase();
  if (!want) return null;
  const apps = (await rowsFor(env, url)).filter((r) => r.maker && r.maker.id === want);
  if (!apps.length) return null;
  return { maker: apps[0].maker, apps: apps.map(card), total: apps.length };
}

// ---- one app's page ------------------------------------------------------

/// GET /phone/app/<ref>?age=: everything an app's page shows. `found` is
/// the hub's listing for the ref (index.js findListing); `extra` carries
/// what only the hub knows: its pictures, icon, version and the opens
/// "You might also like" is ordered by.
export async function phoneApp(env, url, found, { base, shots, icon, version, opens }) {
  const { hash, row: m } = found;
  const rows = await indexRows(env);
  const listed = rows.find((r) => r.hash === hash) || null;
  const limit = ageLimit(url);
  const allowed = (r) => !(parseInt(String(r.age), 10) > limit);
  const phone = m.phone || null;
  const category = (listed && listed.category) || (phone && phone.listing && phone.listing.category) || m.category || "apps";
  const caps = Array.isArray(m.capabilities) ? m.capabilities.filter((c) => c && c.asks !== false) : [];
  // A maker the index can find, or none: a row from before makerOf
  // (K-1464) names its maker but has no page to link to.
  const maker = listed && listed.maker && listed.maker.id ? listed.maker : null;
  const app = {
    id: hash,
    url: listed ? listed.url : m.line ? `${base}/a/${m.line}` : `${base}/a/${hash}`,
    name: m.name,
    summary: (listed && listed.summary) || (phone && phone.listing && phone.listing.summary) || m.description || "",
    description: m.description || "",
    category,
    category_words: CATEGORY_WORDS[category] || CATEGORY_WORDS.apps,
    age: (listed && listed.age) || (phone && phone.age) || null,
    ...icon,
    ...shots,
    size: m.size || 0,
    size_words: sizeWords(m.size),
    version: String(m.version || ""),
    version_n: (version && version.current) || m.version_n || 1,
    published: (listed && (listed.since || listed.published)) || m.published,
    updated: m.published,
    notes: String(m.notes || ""),
    maker: maker || makerOrName(null, { name: m.author, avatar_url: m.avatar_url, verified: Boolean(m.author_url) }),
    // Its own page says everything it may use (4.7.3), however long.
    can_do: canDo(caps, Infinity),
    data: (phone && phone.listing && phone.listing.data) || [],
    screen: m.screen ? { fits: m.screen.fits !== false } : null,
  };
  const others = rows.filter((r) => r.hash !== hash && allowed(r));
  const more = maker ? others.filter((r) => r.maker && r.maker.id === maker.id).slice(0, SHELF) : [];
  const counts = opens || new Map();
  const alike = others
    .filter((r) => r.category === category && !more.includes(r))
    .sort((a, b) => (counts.get(b.hash) || 0) - (counts.get(a.hash) || 0) || (b.published || 0) - (a.published || 0))
    .slice(0, SHELF);
  return {
    app,
    // On the phones' list: passed the hub's checks and not held by a
    // report. An app opened from its link has a page either way.
    listed: Boolean(listed),
    open: { label: "Open", url: app.url },
    more_from_maker: more.map(card),
    you_might_also_like: alike.map(card),
    links: {
      report: `${base}/report/app/${hash}`,
      // POST { why: one of these, note } with no account (receive.js).
      report_reasons: REPORT_REASONS,
      privacy: PRIVACY_URL,
      terms: TERMS_URL,
      maker: maker ? `${base}/phone/maker/${encodeURIComponent(maker.id)}` : null,
    },
  };
}
