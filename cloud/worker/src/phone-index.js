/// The phones' index (IC-1015): the plain list of apps the Krate Player
/// shows on an iPhone and in the Play build, with search and a few
/// categories, and an Open button. No charts, no ranks, nothing paid.
///
/// An app is on it once its declaration passes the check below, in the
/// publish request itself: the four age answers, a category, one line about
/// it and what it does with a person's data. The maker publishes these as
/// their own (Krate's AI fills them in; every publish screen shows them).
/// A report takes the app off the index at once while its link keeps
/// working; the desk puts it back by closing the report.
///
/// The same answers give Play's age rating and Data safety lines.

import { zipListing, zipEntry, bytesReader, asText } from "./code-changes.js";

export const LISTING_ENTRY = "ext/krate/listing/listing.json";
export const CATEGORIES = ["games", "productivity", "tools", "media", "learning", "apps"];
const SUMMARY_MAX = 140;
const DATA_LINES_MAX = 12;
const DATA_LINE_MAX = 160;
const INDEX_MAX = 5000;
const BUILDS_KEPT = 20;

/// The rating four answers give, or null while one is unanswered. The same
/// rule as crates/bundle/src/listing.rs Listing::rating.
export function ratingOf(age) {
  const a = age || {};
  const keys = ["scary", "adult", "strangers", "money"];
  if (!keys.every((k) => typeof a[k] === "boolean")) return null;
  if (a.money) return "18+";
  if (a.adult) return "16+";
  if (a.strangers) return "13+";
  if (a.scary) return "9+";
  return "4+";
}

/// Whether an app plays or talks with other people, from what it asks for:
/// Krate's rooms live on the hub, and a microphone that goes online is a
/// voice. The same rule as Listing::prefilled.
export function meetsOthers(caps) {
  const list = (caps || []).map((c) => String((c && c.cap) || c));
  const rooms = list.some((c) => c.startsWith("net.connect:hub.krate.tech"));
  const voice = list.some((c) => c.startsWith("audio.capture")) && list.some((c) => c.startsWith("net."));
  return rooms || voice;
}

const DATA_WORDS = [
  ["audio.capture", "Uses the microphone"],
  ["camera", "Uses the camera"],
  ["location", "Uses your location"],
  ["contacts", "Reads your contacts"],
  ["photos", "Uses your photos"],
  ["net.", "Sends data over the internet"],
  ["store.shared", "Shares data with the people you invite"],
  ["store.", "Keeps data on this device"],
  ["fs.", "Keeps data on this device"],
  ["ui.clipboard", "Uses the clipboard"],
];

/// What an app made by hand is prefilled with: what its permissions answer.
/// Unknowns stay unanswered, for the maker.
export function prefilled(listing, caps) {
  const out = { v: 1, ...(listing || {}) };
  out.age = { ...(out.age || {}) };
  if (typeof out.age.strangers !== "boolean" && meetsOthers(caps)) out.age.strangers = true;
  if (!Array.isArray(out.data) || out.data.length === 0) {
    out.data = (caps || [])
      .map((c) => {
        const cap = String((c && c.cap) || c);
        const hit = DATA_WORDS.find(([prefix]) => cap.startsWith(prefix));
        if (!hit) return null;
        const why = String((c && c.rationale) || "").trim().replace(/\.$/, "");
        return (why ? `${hit[1]}: ${why[0].toLowerCase()}${why.slice(1)}` : hit[1]).slice(0, DATA_LINE_MAX);
      })
      .filter(Boolean)
      .slice(0, DATA_LINES_MAX);
  }
  return out;
}

/// The declaration a publish carries: the one the maker confirmed on a
/// publish screen (a header), else the app's own from inside the bytes,
/// else nothing -- then prefilled from what the app asks for.
export async function declarationOf(headerJson, body, caps) {
  let listing = null;
  if (headerJson) {
    try {
      listing = JSON.parse(headerJson);
    } catch (_) {
      listing = null;
    }
  }
  if (!listing && body) {
    try {
      const reader = bytesReader(body);
      const entries = await zipListing(reader);
      const entry = entries && entries.find((e) => e.name === LISTING_ENTRY);
      if (entry) listing = JSON.parse(asText(await zipEntry(reader, entry, 64 * 1024)));
    } catch (_) {
      listing = null;
    }
  }
  if (!listing || typeof listing !== "object" || Array.isArray(listing)) listing = {};
  return prefilled(listing, caps);
}

// Words a listing on a phone cannot carry: sexual content, hate, self-harm,
// gambling and links out of the store. Plain and short on purpose; the
// desk reads every report.
const BLOCKED = [
  /\bporn/i, /\bxxx\b/i, /\bnude/i, /\bnsfw\b/i, /\bsex(y|ual)?\b/i, /\bescort/i,
  /\bkill yourself\b/i, /\bkys\b/i, /\bsuicide\b/i,
  /\bnazi/i, /\bterroris/i,
  /\bcasino\b/i, /\bgambl/i, /\bbet(ting)?\b/i,
  /https?:\/\//i, /\bwww\./i,
];

/// The check, in seconds, at the publish door: the declaration's shape, its
/// words against the content rules, and its age against what the app does.
/// Answers `{ listed, age, why, listing }`; `why` says what to change, in
/// the words a publish screen shows.
export function judgeDeclaration(raw, { caps, name, unlisted }) {
  const listing = raw || {};
  const no = (why) => ({ listed: false, age: ratingOf(listing.age), why, listing });
  if (listing.v !== undefined && listing.v !== 1) return no("the declaration is a newer format than this hub reads.");
  if (unlisted) return no("it is published by link only. List it in the gallery to show it on phones.");
  const age = listing.age || {};
  const left = ["scary", "adult", "strangers", "money"].filter((k) => typeof age[k] !== "boolean");
  if (left.length) {
    const words = { scary: "scary or violent", adult: "adult themes", strangers: "chat with strangers", money: "real-money spending" };
    return no(`answer ${left.map((k) => words[k]).join(", ")} on the publish screen.`);
  }
  // Guidelines 4.7.1 and 3.1.1: anything an app on a phone's list sells
  // must go through the store's own payments, which Krate apps do not
  // have. So an app that takes real money stays off the phones' list; its
  // link still opens it in a browser, where it can.
  if (age.money === true) {
    return no("it takes real-money spending, which apps listed on phones cannot do. It still opens from its link in a browser.");
  }
  if (!CATEGORIES.includes(listing.category)) return no(`pick a category: ${CATEGORIES.join(", ")}.`);
  const summary = String(listing.summary || "").trim();
  if (!summary) return no("write one line about what it does.");
  if (Array.from(summary).length > SUMMARY_MAX) return no(`keep the one line under ${SUMMARY_MAX} characters.`);
  const data = Array.isArray(listing.data) ? listing.data.map((l) => String(l)) : [];
  if (data.length > DATA_LINES_MAX || data.some((l) => Array.from(l).length > DATA_LINE_MAX)) {
    return no("keep the data lines to twelve short lines.");
  }
  for (const words of [String(name || ""), summary, ...data]) {
    const hit = BLOCKED.find((re) => re.test(words));
    if (hit) return no(`"${words.slice(0, 60)}" breaks the phones' content rules. Change it and publish again.`);
  }
  if (meetsOthers(caps) && age.strangers !== true) {
    return no("it plays or talks with other people online, so chat with strangers is yes.");
  }
  return { listed: true, age: ratingOf(age), why: "", listing: { ...listing, summary, data } };
}

/// Made for bigger screens: the words a Player shows on the app's page.
export const BIGGER_SCREENS = "Made for bigger screens. Opens best on a computer";

/// The screen check (IC-1015, K-1455): check-app's own rule, read at the
/// publish door from the app's code by the validator (`krate_design`). An
/// app that pins a design is drawn at that size scaled to the phone; below
/// 75% on a 390-point-wide phone its text and controls are too small, so it
/// stays off the phones' list. It still opens from its link, as any app
/// does, and its page in the Player says it is made for bigger screens. An
/// app that pins no design lays itself out for the screen and passes; a
/// size the code works out while running is given the benefit of the doubt.
export function screenOf(design) {
  if (!design || !design.ok) return { fits: true, scale: null, size: null };
  const scale = typeof design.phone_scale === "number" ? design.phone_scale : null;
  const fit = (d) => Math.min(390 / d[0], 844 / d[1]);
  const pinned = (design.pinned || []).filter((d) => d[0] > 0 && d[1] > 0);
  const size = pinned.length ? pinned.reduce((worst, d) => (fit(d) < fit(worst) ? d : worst)) : null;
  return { fits: design.fits_phone !== false, scale, size: size ? [Math.round(size[0]), Math.round(size[1])] : null };
}

/// Why an app that does not read on a phone is off the phones' list.
export function biggerWhy(screen) {
  const [w, h] = screen.size || [0, 0];
  return `it is made for bigger screens: it draws at ${w}x${h}, which a phone shows at ${Math.round((screen.scale || 0) * 100)}%. Lay it out from the window (canvas_size) to list it on phones. It still opens from its link.`;
}

export function withScreen(phone, design) {
  const screen = screenOf(design);
  if (screen.fits || !phone.listed) return { ...phone, screen };
  return { ...phone, listed: false, screen, why: biggerWhy(screen) };
}

// ---- the index itself: one Durable Object --------------------------------
//
// One SQLite-backed object ("phones") holds the rows, one per app link.
// Every publish and every report is its own statement there, run one at a
// time, so two publishes in the same second both land (K-1448: a single KV
// key, read and rewritten, dropped one of them), and a read after a write
// sees it at once (KV's edge cache could hide a new row for about 60 s).

const SCHEMA = [
  `CREATE TABLE IF NOT EXISTS apps (
     url TEXT PRIMARY KEY,
     hash TEXT NOT NULL,
     row TEXT NOT NULL,
     at INTEGER NOT NULL
   )`,
  "CREATE INDEX IF NOT EXISTS apps_hash ON apps(hash)",
  "CREATE INDEX IF NOT EXISTS apps_at ON apps(at)",
];

export class PhoneIndex {
  constructor(ctx, env) {
    this.ctx = ctx;
    this.env = env;
    this.sql = ctx.storage.sql;
    this.seq = 0;
    for (const statement of SCHEMA) this.sql.exec(statement);
  }

  // Newest first, ties broken by the order they came in.
  stamp() {
    const now = Date.now() * 1000;
    this.seq = Math.max(this.seq + 1, now);
    return this.seq;
  }

  async fetch(request) {
    const { pathname } = new URL(request.url);
    const body = request.method === "POST" ? await request.json() : {};
    let out;
    if (pathname === "/put") {
      const url = String(body.url || "");
      if (!url) return Response.json({ error: "no url" }, { status: 400 });
      if (body.row) {
        // The builds this row has stood for (IC-1015): a curated pick names
        // a build, and after an update the store front still finds its app.
        const was = this.sql.exec("SELECT row FROM apps WHERE url = ?", url).toArray()[0];
        const before = was ? JSON.parse(was.row) : null;
        const builds = [...new Set([...((before && before.builds) || (before ? [before.hash] : [])), String(body.hash || "")])]
          .filter(Boolean)
          .slice(-BUILDS_KEPT);
        // And when the app first came out: its first row's day, kept
        // through every update, beside the day of this one.
        const since = (before && (before.since || before.published)) || body.row.published;
        body.row = { ...body.row, builds, since };
        this.sql.exec(
          "INSERT INTO apps (url, hash, row, at) VALUES (?, ?, ?, ?) " +
            "ON CONFLICT(url) DO UPDATE SET hash = excluded.hash, row = excluded.row, at = excluded.at",
          url,
          String(body.hash || ""),
          JSON.stringify(body.row),
          this.stamp(),
        );
        const count = this.sql.exec("SELECT COUNT(*) AS n FROM apps").toArray()[0].n;
        if (count > INDEX_MAX) {
          this.sql.exec(
            "DELETE FROM apps WHERE url IN (SELECT url FROM apps ORDER BY at ASC LIMIT ?)",
            count - INDEX_MAX,
          );
        }
      } else {
        this.sql.exec("DELETE FROM apps WHERE url = ?", url);
      }
      out = { ok: true };
    } else if (pathname === "/shots") {
      // An app's pictures arrived after its publish (IC-1015): every row
      // standing for that build wears them.
      const hash = String(body.hash || "");
      let changed = 0;
      for (const r of this.sql.exec("SELECT url, row FROM apps WHERE hash = ?", hash).toArray()) {
        const row = { ...JSON.parse(r.row), shots: body.shots || [], shot: body.shot || null };
        this.sql.exec("UPDATE apps SET row = ? WHERE url = ?", JSON.stringify(row), r.url);
        changed += 1;
      }
      out = { changed };
    } else if (pathname === "/repair") {
      // A row rewritten from its app's stored record (phone/reindex, K-1464).
      // Only the row for the same build is touched, it keeps its place on
      // the list, its first day and the builds it stood for, and it is
      // written only when it changed, so a rerun costs reads.
      const url = String(body.url || "");
      const hash = String(body.hash || "");
      const was = this.sql.exec("SELECT hash, row FROM apps WHERE url = ?", url).toArray()[0];
      if (!was || !body.row || was.hash !== hash) {
        out = { changed: false, gone: !was, moved: Boolean(was) && was.hash !== hash };
      } else {
        const before = JSON.parse(was.row);
        const row = {
          ...body.row,
          builds: before.builds || [before.hash || hash].filter(Boolean),
          since: before.since || before.published || body.row.published,
        };
        const changed = canonical(row) !== canonical(before);
        if (changed) this.sql.exec("UPDATE apps SET row = ? WHERE url = ?", JSON.stringify(row), url);
        out = { changed };
      }
    } else if (pathname === "/hold") {
      const before = this.sql.exec("SELECT COUNT(*) AS n FROM apps WHERE hash = ?", String(body.hash || "")).toArray()[0].n;
      this.sql.exec("DELETE FROM apps WHERE hash = ?", String(body.hash || ""));
      out = { held: before };
    } else if (pathname === "/list") {
      out = {
        rows: this.sql
          .exec("SELECT row FROM apps ORDER BY at DESC")
          .toArray()
          .map((r) => JSON.parse(r.row)),
      };
    } else {
      return Response.json({ error: "not found" }, { status: 404 });
    }
    return Response.json(out);
  }
}

/// A value as JSON with every object's keys in order, so two rows that say
/// the same thing compare equal however they were built.
function canonical(v) {
  if (Array.isArray(v)) return `[${v.map(canonical).join(",")}]`;
  if (v && typeof v === "object") {
    return `{${Object.keys(v)
      .filter((k) => v[k] !== undefined)
      .sort()
      .map((k) => `${JSON.stringify(k)}:${canonical(v[k])}`)
      .join(",")}}`;
  }
  return JSON.stringify(v);
}

async function index(env, path, body) {
  const ns = env.PHONE_INDEX;
  const stub = ns.get(ns.idFromName("phones"));
  const answer = await stub.fetch(`https://phone-index${path}`, {
    method: body ? "POST" : "GET",
    headers: body ? { "content-type": "application/json" } : {},
    body: body ? JSON.stringify(body) : undefined,
  });
  if (!answer.ok) throw new Error(`phone index ${path}: ${answer.status}`);
  return answer.json();
}

/// The words a person reads for a shelf id: the publish screen's own
/// (crates/bundle/src/publish-screen.json, held equal by a test).
export const CATEGORY_WORDS = {
  games: "Games",
  productivity: "Productivity",
  tools: "Tools",
  media: "Media",
  learning: "Learning",
  apps: "Other",
};

/// Who made an app, as the store shows them (IC-1015). `id` is what the
/// maker page is asked by: a GitHub-vouched maker's own login, which is
/// theirs alone, else a fixed id worked out from the account, which says
/// nothing about it. An email sign-in's login is only the part before the
/// @, which two people can share, so it never names a maker page.
export async function makerOf(meta) {
  const verified = Boolean(meta.author_url);
  const login = String(meta.author_login || "");
  let id = verified && login ? login.toLowerCase() : "";
  if (!id) {
    const owner = String(meta.owner || meta.author_login || meta.author || "");
    const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(`maker:${owner}`)));
    id = `k${[...digest.slice(0, 8)].map((b) => b.toString(16).padStart(2, "0")).join("")}`;
  }
  return { id, name: String(meta.author || login || "").slice(0, 80), avatar_url: String(meta.avatar_url || ""), verified };
}

/// What an app may do, in the validator's plain words: only what a person
/// is asked for, as /meta lists it.
export function canDo(capabilities, most = 16) {
  return (Array.isArray(capabilities) ? capabilities : [])
    .filter((c) => c && c.asks !== false)
    .map((c) => String(c.words || c.cap || "").trim())
    // Words kept from before 34322a9b6 said the web's usual port ("connect
    // to hub.krate.tech:443 over the network"); say them as the manifest
    // crate does now. Any other port is still said.
    .map((w) => w.replace(/^(connect to \S+?):443 /, "$1 "))
    .filter(Boolean)
    .filter((w, i, all) => all.indexOf(w) === i)
    .slice(0, most);
}

/// Put an app on the index, or take it off when it no longer passes. Keyed
/// by the app's own link, so a new version replaces its row. The row holds
/// everything the store shows for the app (IC-1015), so a shelf, a search
/// and an app page read one list and nothing else.
export async function indexPut(env, { url, hash, meta, phone, icon, shots }) {
  await index(env, "/put", { url, hash, row: await phoneRow({ url, hash, meta, phone, icon, shots }) });
}

/// Rewrite an app's row from its stored record, with the same inputs the
/// publish door gives indexPut (K-1464: rows written before makerOf had no
/// maker, so the store could not link one). The row keeps its place, its
/// first day and its builds; nothing is written when nothing changed, and
/// a row a newer build has replaced is left alone. Never takes a row off.
export async function indexRepair(env, { url, hash, meta, phone, icon, shots }) {
  const row = await phoneRow({ url, hash, meta, phone, icon, shots });
  if (!row) return { changed: false, unlisted: true };
  return index(env, "/repair", { url, hash, row });
}

/// The row the index holds for an app, or null when it is not on the list.
async function phoneRow({ url, hash, meta, phone, icon, shots }) {
  return phone && phone.listed
    ? {
        url,
        hash,
        // The icon a Player shows beside the name (IC-1017): always an
        // address, the app's own or the Krate document icon.
        ...(icon || {}),
        name: String(meta.name || "Untitled app").slice(0, 80),
        summary: phone.listing.summary,
        description: String(meta.description || "").slice(0, 400),
        category: phone.listing.category,
        age: phone.age,
        data: phone.listing.data,
        author: meta.author || "",
        maker: await makerOf(meta),
        can_do: canDo(meta.capabilities),
        size: Number(meta.size) || 0,
        version: String(meta.version || "").slice(0, 32),
        version_n: Number(meta.version_n) || 1,
        notes: String(meta.notes || "").slice(0, 500),
        published: meta.published || Math.floor(Date.now() / 1000),
        shots: (shots && shots.shots) || [],
        shot: (shots && shots.shot) || null,
      }
    : null;
}

/// Who made an app, as an answer carries it. A row from before makerOf
/// (K-1464) has only a name: its id is null, never "", so no maker page
/// is offered for a maker the index cannot find, and a Player shows the
/// name as words rather than a link that opens nothing.
export function makerOrName(maker, { name = "", avatar_url = "", verified = false } = {}) {
  if (maker && typeof maker === "object" && maker.id) return maker;
  return {
    id: null,
    name: String((maker && maker.name) || name || ""),
    avatar_url: String((maker && maker.avatar_url) || avatar_url || ""),
    verified: Boolean((maker && maker.verified) || verified),
  };
}

/// An app's pictures, on every row that stands for its build.
export async function indexShots(env, hash, { shots, shot }) {
  return (await index(env, "/shots", { hash, shots, shot })).changed;
}

/// Every row on the index, newest first.
export async function indexRows(env) {
  return (await index(env, "/list")).rows;
}

/// How big an app is, in the words a store page shows.
export function sizeWords(bytes) {
  const n = Number(bytes) || 0;
  if (n < 1024) return `${n} bytes`;
  if (n < 1024 * 1024) return `${Math.max(1, Math.round(n / 1024))} KB`;
  return `${(n / (1024 * 1024)).toFixed(1).replace(/\.0$/, "")} MB`;
}

/// One app as every store list shows it: a row on a shelf, a search
/// result, a maker's app. The same shape everywhere, so a Player draws one
/// kind of tile.
export function card(row) {
  const id = row.hash;
  const shots = Array.isArray(row.shots) ? row.shots : [];
  return {
    id,
    hash: id,
    url: row.url,
    name: row.name,
    summary: row.summary,
    category: row.category,
    category_words: CATEGORY_WORDS[row.category] || CATEGORY_WORDS.apps,
    age: row.age,
    icon: row.icon,
    icon_own: Boolean(row.icon_own),
    author: row.author || (row.maker && row.maker.name) || "",
    maker: makerOrName(row.maker, { name: row.author }),
    shot: row.shot || (shots[0] && shots[0].url) || null,
    shots,
    size: row.size || 0,
    size_words: sizeWords(row.size),
    version: row.version || "",
    published: row.since || row.published,
    updated: row.published,
    data: row.data || [],
  };
}

/// A report takes an app off the index at once. Its link keeps working.
export async function indexHold(env, hash) {
  return (await index(env, "/hold", { hash })).held;
}

/// GET /phone/apps?q=&category=&age=: the list, newest first. `age` is the
/// person's own setting in the Player; apps rated above it are left out.
export async function phoneIndex(env, url) {
  const q = String(url.searchParams.get("q") || "").trim().toLowerCase().slice(0, 80);
  const category = String(url.searchParams.get("category") || "");
  const limit = parseInt(String(url.searchParams.get("age") || "18").replace("+", ""), 10);
  const over = (age) => parseInt(String(age), 10) > (Number.isFinite(limit) ? limit : 18);
  const apps = (await indexRows(env)).filter(
    (r) =>
      (!category || r.category === category) &&
      !over(r.age) &&
      (!q || `${r.name} ${r.summary} ${r.author}`.toLowerCase().includes(q)),
  );
  return { apps: apps.slice(0, 500).map(card), categories: CATEGORIES };
}
