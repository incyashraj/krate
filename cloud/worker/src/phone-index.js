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

/// Put an app on the index, or take it off when it no longer passes. Keyed
/// by the app's own link, so a new version replaces its row.
export async function indexPut(env, { url, hash, meta, phone, icon }) {
  const row = phone.listed
    ? {
        url,
        hash,
        // The icon a Player shows beside the name (IC-1017): always an
        // address, the app's own or the Krate document icon.
        ...(icon || {}),
        name: String(meta.name || "Untitled app").slice(0, 80),
        summary: phone.listing.summary,
        category: phone.listing.category,
        age: phone.age,
        data: phone.listing.data,
        author: meta.author || "",
        published: meta.published || Math.floor(Date.now() / 1000),
      }
    : null;
  await index(env, "/put", { url, hash, row });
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
  const apps = (await index(env, "/list")).rows.filter(
    (r) =>
      (!category || r.category === category) &&
      !over(r.age) &&
      (!q || `${r.name} ${r.summary} ${r.author}`.toLowerCase().includes(q)),
  );
  return { apps: apps.slice(0, 500), categories: CATEGORIES };
}
