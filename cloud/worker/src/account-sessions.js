// Signed-in sessions, and signing out everywhere.
//
//   GET    /account/sessions                 {sessions: [{id, label, kind, created_at, current}]}
//   DELETE /account/sessions/<id>            {ok: true}
//   POST   /account/sessions/revoke-others   {revoked: n}
//
// What a session is, and why this costs no KV write per request:
//
// - A Krate session (Google, an email link, Apple, company sign-in) is a
//   `krs_` token: `session:ks-<hex>` names the account, and
//   `usess:<user>:ks-<hex>` indexes it per person (support's sign-out uses
//   it), `<hex>` being the token's SHA-256. That index entry holds what the
//   list shows -- the kind, a label read from the browser at sign-in
//   ("Chrome on Mac"), when -- in the SAME write, so a Krate sign-in costs
//   nothing more than before. Revoking deletes both.
//
//   Both used to be named by the token itself, `session:<token>` and
//   `usess:<user>:<token>`: anyone who could list the namespace's keys held
//   every working Krate sign-in (K-1549). A session of that old shape still
//   signs in: the lookup tries the hashed name, then the old one, and moves
//   it the one time it finds it there (same account, same expiry, its index
//   entry with it), so the only write a lookup ever adds is that move. The
//   nightly run moves the sessions nobody uses, a page a night, then lists
//   nothing more.
//
// - A GitHub sign-in hands the person GitHub's own token (read:user), not a
//   Krate session, because organisations know people as github:<login> only
//   when GitHub vouched for it. The hub kept no record of those, so a GitHub
//   sign-in writes ONE index entry, as a Krate one does. Revoking one asks
//   GitHub to revoke the token (the OAuth app's own revocation endpoint) and
//   drops the hub's six-hour identity cache, so every route that checks a
//   GitHub token refuses it from then on.
//
//   That entry is named by the token's SHA-256, `usess:<user>:gh-<hex>`,
//   and holds the token sealed with KEY_WRAP_SECRET (key-wrap.js), opened
//   only to ask GitHub to revoke it (K-1543). It used to be
//   `usess:<user>:<token>`: anyone who could list the namespace's keys held
//   working GitHub tokens. An entry of that old shape is moved the first
//   time it is read (the session list, a deletion's fresh-sign-in check)
//   and by the nightly run, a page a night; the sign-in it stands for keeps
//   working throughout, because no sign-in is checked against this index.
//
// Nothing is written per request: no last-used time. The list is one KV
// list call plus one read per Krate session (a session signed out another
// way is left off). `id` is the first 16 hex of the token's SHA-256: it
// names the session and cannot be turned back into the token. KV's list is
// eventually consistent, so a session made in the last minute may be
// missing from it: the session making the request is always shown, from
// its own token.

import { sealKey, openKey } from "./key-wrap.js";
import { sweepPage } from "./sweep.js";

export const SESSION_TTL_SECONDS = 90 * 24 * 3600;
/// A GitHub token does not expire; its index entry is dropped after a year.
export const GITHUB_INDEX_TTL_SECONDS = 365 * 24 * 3600;
const KINDS = new Set(["github", "google", "apple", "email", "company"]);

async function sha256HexOf(text) {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

/// The id a session is shown and revoked by.
export async function sessionId(token) {
  return (await sha256HexOf(String(token))).slice(0, 16);
}

/// What follows `usess:<user>:` for a GitHub sign-in: the token's hash.
const HASHED = "gh-";
const isHashed = (suffix) => suffix.startsWith(HASHED) && /^[0-9a-f]{64}$/.test(suffix.slice(HASHED.length));
/// What follows `session:` and `usess:<user>:` for a Krate session: the
/// token's hash (K-1549). Never a `krs_` token.
const KRATE_HASHED = "ks-";
const isKrateHashed = (suffix) => suffix.startsWith(KRATE_HASHED) && /^[0-9a-f]{64}$/.test(suffix.slice(KRATE_HASHED.length));
const sessionKeyOfHash = (hash) => `session:${KRATE_HASHED}${hash}`;

/// The KV key a Krate session (a `krs_` token) is kept under.
export async function sessionKey(token) {
  return sessionKeyOfHash(await sha256HexOf(String(token)));
}

/// One index entry, read from its key: a Krate session by hash, a Krate
/// session of the old shape (it names its `krs_` token), a GitHub sign-in
/// by hash, or a GitHub sign-in of the old shape, which names its token.
async function entryOf(key, prefix) {
  const suffix = key.slice(prefix.length);
  if (!suffix) return null;
  if (suffix.startsWith("krs_")) return { key, krate: true, token: suffix, hash: await sha256HexOf(suffix), legacy: true };
  if (isKrateHashed(suffix)) return { key, krate: true, token: null, hash: suffix.slice(KRATE_HASHED.length) };
  if (isHashed(suffix)) return { key, krate: false, token: null, hash: suffix.slice(HASHED.length) };
  return { key, krate: false, token: suffix, hash: await sha256HexOf(suffix), legacy: true };
}

/// The id a session is shown by, from what follows `usess:<user>:`.
export async function indexedSessionId(suffix) {
  const s = String(suffix || "");
  return isHashed(s) || isKrateHashed(s) ? s.slice(3, 19) : sessionId(s);
}

/// Whether the session an index entry stands for still signs anyone in, by
/// what follows `usess:<user>:`. A GitHub sign-in is GitHub's to say: true.
export async function indexedSessionLive(env, suffix) {
  const s = String(suffix || "");
  if (isKrateHashed(s)) return Boolean(await env.APPS.get(sessionKeyOfHash(s.slice(KRATE_HASHED.length))));
  if (s.startsWith("krs_")) return Boolean((await env.APPS.get(`session:${s}`)) || (await env.APPS.get(await sessionKey(s))));
  return true;
}

/// When a key KV holds expires, as a listing says it, or 0.
async function listedExpiration(env, name) {
  try {
    const listed = await env.APPS.list({ prefix: name, limit: 10 });
    const k = (listed.keys || []).find((x) => x.name === name);
    return (k && Number(k.expiration)) || 0;
  } catch {
    return 0;
  }
}

/// Move a Krate session of the old shape to its hashed names (K-1549):
/// `session:<token>` (when `owner`, its value, says it is still there) and
/// its index entry `usess:<user>:<token>` (when it exists; `indexRaw` is
/// its value when the caller has read it already). Each keeps its value and
/// the expiry it had: `expiration` when a listing gave it, else 90 days
/// from the sign-in the index entry records, else what KV's listing says.
/// At most two writes and two deletes, once per session.
async function moveKrate(env, token, hash, userId, { owner = null, indexRaw, expiration = null } = {}) {
  const oldIndex = `usess:${userId}:${token}`;
  const raw = indexRaw !== undefined ? indexRaw : await env.APPS.get(oldIndex);
  const meta = raw === null || raw === undefined ? null : parsedMeta(raw);
  const now = Math.floor(Date.now() / 1000);
  let until = Number(expiration) || 0;
  // 90 days from the sign-in, as newSession set it -- unless that has
  // passed, which a session KV still holds cannot have done: then KV's own.
  if (!until && meta && Number(meta.created_at) + SESSION_TTL_SECONDS > now + 120) until = Number(meta.created_at) + SESSION_TTL_SECONDS;
  if (!until && owner) until = await listedExpiration(env, `session:${token}`);
  if (!until) until = now + SESSION_TTL_SECONDS;
  // KV refuses an expiry under a minute away.
  if (until < now + 120) until = now + 120;
  if (owner) {
    await env.APPS.put(sessionKeyOfHash(hash), owner, { expiration: until });
    await env.APPS.delete(`session:${token}`);
  }
  if (raw !== null && raw !== undefined) {
    await env.APPS.put(`usess:${userId}:${KRATE_HASHED}${hash}`, raw, meta ? { expiration: until, metadata: meta } : { expiration: until });
    await env.APPS.delete(oldIndex);
  }
}

/// The account a Krate session (`krs_` token) signs in, or null. One KV
/// read, by the token's hash; a session of the old shape is found by its
/// token once and moved (K-1549), the one write this ever adds.
export async function sessionUser(env, token) {
  const t = String(token || "");
  if (!t.startsWith("krs_")) return null;
  const hash = await sha256HexOf(t);
  const found = await env.APPS.get(sessionKeyOfHash(hash));
  if (found) return found;
  const owner = await env.APPS.get(`session:${t}`);
  // Gone, or moved by another request a moment ago.
  if (!owner) return (await env.APPS.get(sessionKeyOfHash(hash))) || null;
  // A move that fails (KV's daily writes used up) still signs the person
  // in; the next lookup, or the nightly run, moves it.
  try {
    await moveKrate(env, t, hash, owner, { owner });
  } catch (e) {
    console.error(`session move: ${e && e.message ? e.message : e}`);
  }
  return owner;
}

/// Every Krate session of the old shape, moved to its hashed names a page a
/// night (K-1549): first `session:` (each with its index entry), then, once
/// that is done, the index entries left naming a token, which moves the
/// ones whose session lives and drops the ones whose session has ended. A
/// page is at most two writes and two deletes a session; once both are
/// done, two KV reads a night and no listing. Answers {done, moved, dropped}.
export async function moveLegacyKrateSessions(env, { page = Number(env && env.SESSION_SWEEP_PAGE) || 50 } = {}) {
  let moved = 0;
  let dropped = 0;
  const sessions = await sweepPage(env, "krate-sessions", "session:", page, async (k) => {
    const t = k.name.slice("session:".length);
    if (!t.startsWith("krs_")) return;
    const owner = await env.APPS.get(k.name);
    if (!owner) return;
    await moveKrate(env, t, await sha256HexOf(t), owner, { owner, expiration: k.expiration });
    moved += 1;
  });
  if (!sessions.done) return { done: false, moved, dropped };
  const index = await sweepPage(env, "krate-index", "usess:", page, async (k) => {
    const m = k.name.match(/^usess:([^:]+):(krs_.+)$/);
    if (!m) return;
    const raw = await env.APPS.get(k.name);
    if (raw === null || raw === undefined) return;
    const hash = await sha256HexOf(m[2]);
    const owner = await env.APPS.get(`session:${m[2]}`);
    if (!owner && !(await env.APPS.get(sessionKeyOfHash(hash)))) {
      await env.APPS.delete(k.name);
      dropped += 1;
      return;
    }
    await moveKrate(env, m[2], hash, m[1], { owner, indexRaw: raw, expiration: k.expiration });
    moved += 1;
  });
  return { done: index.done, moved, dropped };
}

/// Move a GitHub entry of the old shape (`usess:<user>:<token>`) to its
/// hashed name, sealing the token, and delete the old key. `raw` is the
/// old entry's value; `expiration` KV's, when a listing gave it. Answers
/// the entry as it now is.
async function moveLegacy(env, userId, entry, raw, expiration) {
  const meta = parsedMeta(raw) || {};
  const kept = {
    kind: "github",
    label: String(meta.label || "A browser").slice(0, 80),
    created_at: Number(meta.created_at) || null,
  };
  const key = `usess:${userId}:${HASHED}${entry.hash}`;
  const now = Math.floor(Date.now() / 1000);
  let until = Number(expiration) || (kept.created_at ? kept.created_at + GITHUB_INDEX_TTL_SECONDS : now + GITHUB_INDEX_TTL_SECONDS);
  if (until < now + 120) until = now + 120;
  const sealed = await sealKey(env, entry.token);
  await env.APPS.put(key, JSON.stringify(sealed ? { ...kept, sealed } : kept), { expiration: until, metadata: kept });
  await env.APPS.delete(entry.key);
  return { ...entry, key, legacy: false };
}

/// The GitHub token an entry stands for: the old shape names it, the new
/// one holds it sealed. Null when this hub cannot open it.
async function tokenOf(env, entry) {
  if (entry.token) return entry.token;
  const meta = parsedMeta(await env.APPS.get(entry.key));
  return meta && meta.sealed ? openKey(env, meta.sealed) : null;
}

/// What a sign-in's index entry says (kind, label, when), found by its
/// token. A GitHub entry of the old shape is moved to its hashed name on
/// the way. Null when there is none.
export async function sessionMeta(env, userId, token) {
  const t = String(token || "");
  if (!userId || !t) return null;
  const hash = await sha256HexOf(t);
  if (t.startsWith("krs_")) {
    // The hashed entry; the old one only until this session's first
    // lookup has moved it (sessionUser).
    return parsedMeta(await env.APPS.get(`usess:${userId}:${KRATE_HASHED}${hash}`)) || parsedMeta(await env.APPS.get(`usess:${userId}:${t}`));
  }
  const found = parsedMeta(await env.APPS.get(`usess:${userId}:${HASHED}${hash}`));
  if (found) return found;
  const oldKey = `usess:${userId}:${t}`;
  const raw = await env.APPS.get(oldKey);
  if (raw === null || raw === undefined) return null;
  await moveLegacy(env, userId, { key: oldKey, krate: false, token: t, hash, legacy: true }, raw, null);
  return parsedMeta(raw) || {};
}

/// Every GitHub index entry of the old shape, moved to its hashed name a
/// page a night (the nightly run), so tokens nobody's list ever read again
/// stop naming keys too. Answers {done, moved}.
// 50 a night, like the other one-time moves: together they share the free
// plan's 1,000 KV writes a day with publishes and sign-ins.
export async function moveLegacyGithubIndex(env, { page = 50 } = {}) {
  let moved = 0;
  const { done } = await sweepPage(env, "github-index", "usess:", page, async (k) => {
    const m = k.name.match(/^usess:([^:]+):(.+)$/);
    if (!m) return;
    const entry = await entryOf(k.name, `usess:${m[1]}:`);
    if (!entry || entry.krate || !entry.legacy) return;
    const raw = await env.APPS.get(k.name);
    if (raw === null || raw === undefined) return;
    await moveLegacy(env, m[1], entry, raw, k.expiration);
    moved += 1;
  });
  return { done, moved };
}

/// What a person reads for the device a sign-in came from: "Chrome on
/// Mac", "Safari on iPhone", "Krate on Windows". `from` is the sign-in's
/// start ("app" when it is handed to the desktop app).
export function sessionLabel(userAgent, from) {
  const ua = String(userAgent || "");
  const os = /iPhone/.test(ua)
    ? "iPhone"
    : /iPad/.test(ua)
      ? "iPad"
      : /Android/.test(ua)
        ? "Android"
        : /CrOS/.test(ua)
          ? "ChromeOS"
          : /Mac OS X|Macintosh|macOS|darwin/i.test(ua)
            ? "Mac"
            : /Windows/i.test(ua)
              ? "Windows"
              : /Linux/i.test(ua)
                ? "Linux"
                : "";
  const krate = from === "app" || from === "phone" || /^krate/i.test(ua) || /\bkrate\//i.test(ua) || /\bKratePlayer\//.test(ua);
  const browser = krate
    ? "Krate"
    : /Edg\//.test(ua)
      ? "Edge"
      : /OPR\/|Opera/.test(ua)
        ? "Opera"
        : /Firefox\/|FxiOS/.test(ua)
          ? "Firefox"
          : /Chrome\/|CriOS/.test(ua)
            ? "Chrome"
            : /Safari\//.test(ua)
              ? "Safari"
              : "";
  if (browser && os) return `${browser} on ${os}`;
  if (browser) return browser === "Krate" ? "Krate" : `${browser}`;
  if (os) return `A browser on ${os}`;
  return "A browser";
}

/// The index entry a sign-in writes, holding what the session list shows:
/// `usess:<user>:ks-<sha256 of the token>` for a Krate session (the write
/// that already happened), `usess:<user>:gh-<sha256 of the token>` for a
/// GitHub sign-in (the one write it adds), with the token sealed inside so
/// it can be revoked at GitHub. No key names a token (K-1543, K-1549).
export async function recordSession(env, userId, token, { kind, label, ttl } = {}) {
  const meta = {
    kind: KINDS.has(kind) ? kind : "email",
    label: String(label || "A browser").slice(0, 80),
    created_at: Math.floor(Date.now() / 1000),
  };
  const t = String(token);
  if (t.startsWith("krs_")) {
    await env.APPS.put(`usess:${userId}:${KRATE_HASHED}${await sha256HexOf(t)}`, JSON.stringify(meta), {
      expirationTtl: ttl || SESSION_TTL_SECONDS,
      metadata: meta,
    });
    return meta;
  }
  // Without KEY_WRAP_SECRET (a dev worker) the token is not kept at all:
  // the sign-in is listed, and only it can sign itself out.
  const sealed = await sealKey(env, t);
  await env.APPS.put(`usess:${userId}:${HASHED}${await sha256HexOf(t)}`, JSON.stringify(sealed ? { ...meta, sealed } : meta), {
    expirationTtl: ttl || SESSION_TTL_SECONDS,
    metadata: meta,
  });
  return meta;
}

function parsedMeta(raw) {
  try {
    const v = JSON.parse(raw);
    return v && typeof v === "object" ? v : null;
  } catch {
    return null;
  }
}

/// Ask GitHub to revoke one of the tokens this hub's OAuth app issued.
/// True once GitHub no longer honours it (revoked now, or already gone).
async function revokeAtGitHub(env, token, clientId) {
  if (!env.GITHUB_CLIENT_SECRET || !clientId) return false;
  try {
    const res = await fetch(`https://api.github.com/applications/${clientId}/token`, {
      method: "DELETE",
      headers: {
        authorization: `Basic ${btoa(`${clientId}:${env.GITHUB_CLIENT_SECRET}`)}`,
        accept: "application/vnd.github+json",
        "content-type": "application/json",
        "user-agent": "krate-hub",
      },
      body: JSON.stringify({ access_token: token }),
    });
    // 204: revoked. 404: GitHub does not know it any more (revoked already).
    return res.status === 204 || res.status === 404;
  } catch {
    return false;
  }
}

/// End one session (an entry from entryOf). True when it no longer signs
/// anyone in.
async function endSession(env, entry, clientId) {
  if (entry.krate) {
    await env.APPS.delete(sessionKeyOfHash(entry.hash));
    // An entry of the old shape: its session may still be too.
    if (entry.token) await env.APPS.delete(`session:${entry.token}`);
    for (const key of [entry.key, ...(entry.also || [])]) if (key) await env.APPS.delete(key);
    return true;
  }
  const token = await tokenOf(env, entry);
  if (!token || !(await revokeAtGitHub(env, token, clientId))) return false;
  try {
    await env.APPS.delete(`token:${entry.hash}`);
  } catch {}
  for (const key of [entry.key, ...(entry.also || [])]) if (key) await env.APPS.delete(key);
  return true;
}

/// Support's sign-out: every session the account's index names. Answers
/// how many ended.
export async function endEverySession(env, userId, clientId) {
  if (!userId) return 0;
  const prefix = `usess:${userId}:`;
  const listed = await env.APPS.list({ prefix, limit: 1000 });
  let ended = 0;
  for (const k of listed.keys || []) {
    const entry = await entryOf(k.name, prefix);
    if (entry && (await endSession(env, entry, clientId))) ended += 1;
  }
  return ended;
}

/// The sessions one way in made (IC-996), when that way is taken off the
/// account: each indexed session of that kind ends. Answers how many.
export async function endSessionsOfKind(env, userId, kind, clientId) {
  if (!userId || !KINDS.has(kind)) return 0;
  const prefix = `usess:${userId}:`;
  const listed = await env.APPS.list({ prefix, limit: 1000 });
  let ended = 0;
  for (const k of listed.keys || []) {
    let meta = null;
    try {
      meta = JSON.parse((await env.APPS.get(k.name)) || "null");
    } catch {
      meta = null;
    }
    if (!meta || meta.kind !== kind) continue;
    const entry = await entryOf(k.name, prefix);
    if (entry && (await endSession(env, entry, clientId))) ended += 1;
  }
  return ended;
}

/// Ask GitHub to revoke Krate's whole grant for the GitHub user a token
/// belongs to: every token the OAuth app ever issued them ends, including
/// ones the hub never indexed (a desktop sign-in made before the account
/// existed). True once GitHub no longer honours them.
async function revokeGrantAtGitHub(env, token, clientId) {
  if (!env.GITHUB_CLIENT_SECRET || !clientId) return false;
  try {
    const res = await fetch(`https://api.github.com/applications/${clientId}/grant`, {
      method: "DELETE",
      headers: {
        authorization: `Basic ${btoa(`${clientId}:${env.GITHUB_CLIENT_SECRET}`)}`,
        accept: "application/vnd.github+json",
        "content-type": "application/json",
        "user-agent": "krate-hub",
      },
      body: JSON.stringify({ access_token: token }),
    });
    // 204: revoked. 404: GitHub does not know the token (revoked already).
    return res.status === 204 || res.status === 404;
  } catch {
    return false;
  }
}

/// A deleted account's sign-ins, every one, for good (account-delete.js).
///
/// Unlike support's sign-out, the index entry goes even when GitHub would
/// not revoke a token: the account it names is being deleted, so nothing on
/// the hub may still point at it. A GitHub sign-in is ended by revoking
/// Krate's whole grant for that GitHub user, so tokens the hub never
/// indexed end too; `extraGithub` are GitHub tokens known another way (the
/// one the deletion request itself carried). Answers how many ended and how
/// many GitHub tokens GitHub would not revoke just then -- those stop
/// naming any Krate account, and the person can revoke Krate under GitHub
/// Settings, Applications.
export async function endForDeletion(env, userId, clientId, extraGithub = []) {
  const out = { krate: 0, github: 0, github_left: 0 };
  if (!userId) return out;
  const prefix = `usess:${userId}:`;
  const entries = [];
  let cursor;
  for (let page = 0; page < 50; page += 1) {
    const listed = await env.APPS.list({ prefix, limit: 1000, cursor });
    for (const k of listed.keys || []) entries.push(k.name);
    if (listed.list_complete || !listed.cursor) break;
    cursor = listed.cursor;
  }
  // GitHub sign-ins by the hash of their token: the token when it is
  // known (named by an old entry, opened from a sealed one, or the one the
  // request carried), null when this hub cannot open it.
  const github = new Map();
  for (const t of extraGithub) {
    if (t && !String(t).startsWith("krs_")) github.set(await sha256HexOf(String(t)), String(t));
  }
  for (const key of entries) {
    const entry = await entryOf(key, prefix);
    if (!entry) continue;
    if (entry.krate) {
      await env.APPS.delete(sessionKeyOfHash(entry.hash));
      if (entry.token) await env.APPS.delete(`session:${entry.token}`);
      await env.APPS.delete(key);
      out.krate += 1;
    } else {
      const token = await tokenOf(env, entry);
      if (token || !github.has(entry.hash)) github.set(entry.hash, token || null);
      await env.APPS.delete(key);
    }
  }
  for (const [hash, token] of github) {
    const ended = token ? (await revokeGrantAtGitHub(env, token, clientId)) || (await revokeAtGitHub(env, token, clientId)) : false;
    if (ended) out.github += 1;
    else out.github_left += 1;
    try {
      await env.APPS.delete(`token:${hash}`);
    } catch {}
  }
  return out;
}

const json = (body, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", "cache-control": "private, no-store" },
  });

/// /account/sessions... A Response, or null when the path is not one of
/// these. `deps`: verifyGitHub, testIdentity (KRATE_TEST_IDENTITIES), the
/// GitHub OAuth app's client id.
export async function accountSessionsRoute(request, url, env, deps) {
  const path = url.pathname.replace(/\/+$/, "");
  if (!path.startsWith("/account/sessions")) return null;
  const rest = path.slice("/account/sessions".length).split("/").filter(Boolean);
  const method = request.method;
  const known =
    (rest.length === 0 && method === "GET") ||
    (rest.length === 1 && rest[0] === "revoke-others" && method === "POST") ||
    (rest.length === 1 && rest[0] !== "revoke-others" && method === "DELETE");
  if (!known) return null;

  const bearer = (request.headers.get("authorization") || "").replace(/^Bearer\s+/i, "").trim();
  const identity = bearer ? await deps.verifyGitHub(request, env) : null;
  if (!identity) return json({ error: "not-signed-in", message: "sign in first, then try again" }, 401);
  const bearerHash = await sha256HexOf(bearer);
  const currentId = bearerHash.slice(0, 16);
  const kindNow = bearer.startsWith("krs_") ? null : "github";

  // A stubbed identity for a local proof (KRATE_TEST_IDENTITIES) is one
  // session and nothing else: there is nothing to list or revoke.
  if (deps.testIdentity(bearer, env)) {
    const synthetic = { id: currentId, label: sessionLabel(request.headers.get("user-agent")), kind: identity.github ? "github" : "email", created_at: null, current: true };
    if (method === "GET") return json({ sessions: [synthetic] });
    if (method === "POST") return json({ revoked: 0 });
    return json({ error: "not-revocable", message: "a test sign-in cannot be signed out from here" }, 409);
  }

  // Whose sessions: the account a Krate session belongs to, or the account
  // a GitHub sign-in reached (the ghlogin: record ensureUser keeps).
  let userId = identity.id || null;
  if (!userId && identity.github && identity.login) {
    try {
      userId = await env.APPS.get(`ghlogin:${String(identity.login).toLowerCase()}`);
    } catch {}
  }
  let user = null;
  if (userId) {
    try {
      user = JSON.parse((await env.APPS.get(`user:${userId}`)) || "null");
    } catch {}
  }
  const olderKind = user && Array.isArray(user.providers) && user.providers.includes("google") ? "google" : "email";

  const entries = [];
  if (userId) {
    const prefix = `usess:${userId}:`;
    const listed = await env.APPS.list({ prefix, limit: 1000 });
    for (const k of listed.keys || []) {
      let entry = await entryOf(k.name, prefix);
      if (!entry) continue;
      let meta = k.metadata && typeof k.metadata === "object" ? k.metadata : null;
      if (entry.krate && entry.legacy) {
        // An old entry names its Krate token: moved to its hashed name, with
        // its session, the first time it is read (K-1549). A session signed
        // out another way is gone: left off.
        const raw = await env.APPS.get(k.name);
        if (raw === null || raw === undefined) continue;
        const owner = await env.APPS.get(`session:${entry.token}`);
        if (!owner && !(await env.APPS.get(sessionKeyOfHash(entry.hash)))) continue;
        if (!meta) meta = parsedMeta(raw);
        // Listed either way: a move KV refuses (its daily writes used up)
        // waits for the next read or the nightly run.
        try {
          await moveKrate(env, entry.token, entry.hash, userId, { owner, indexRaw: raw, expiration: k.expiration });
          entry = { ...entry, key: `usess:${userId}:${KRATE_HASHED}${entry.hash}`, token: null, legacy: false };
        } catch (e) {
          console.error(`session move: ${e && e.message ? e.message : e}`);
        }
      } else if (entry.krate) {
        // A Krate session signed out another way is gone: leave it off.
        if (!(await env.APPS.get(sessionKeyOfHash(entry.hash)))) continue;
      } else if (entry.legacy) {
        // An old entry names its GitHub token: moved to its hashed name the
        // first time it is read (K-1543). Gone already: moved by another.
        const raw = await env.APPS.get(k.name);
        if (raw === null || raw === undefined) continue;
        if (!meta) meta = parsedMeta(raw);
        // Listed either way, like a Krate entry above: a move KV refuses
        // (its daily writes used up) must not turn the list into a 500.
        try {
          entry = await moveLegacy(env, userId, entry, raw, k.expiration);
        } catch (e) {
          console.error(`session move: ${e && e.message ? e.message : e}`);
        }
      }
      if (!meta) meta = parsedMeta(await env.APPS.get(entry.key));
      entries.push({
        ...entry,
        view: {
          id: entry.hash.slice(0, 16),
          label: (meta && meta.label) || "A browser",
          // Before sessions carried their kind, the index held "1".
          kind: meta && KINDS.has(meta.kind) ? meta.kind : entry.krate ? olderKind : "github",
          created_at: (meta && Number(meta.created_at)) || null,
          current: entry.hash === bearerHash,
        },
      });
    }
  }

  if (method === "GET") {
    const sessions = entries.map((e) => e.view);
    if (!sessions.some((s) => s.current)) {
      sessions.push({
        id: currentId,
        label: sessionLabel(request.headers.get("user-agent")),
        kind: kindNow || (identity.sso && identity.sso.length ? "company" : olderKind),
        created_at: null,
        current: true,
      });
    }
    sessions.sort((a, b) => Number(b.current) - Number(a.current) || (b.created_at || 0) - (a.created_at || 0));
    return json({ sessions });
  }

  if (method === "POST") {
    let revoked = 0;
    for (const e of entries) {
      if (e.hash === bearerHash) continue;
      if (await endSession(env, e, deps.githubClientId)) revoked += 1;
    }
    return json({ revoked });
  }

  // DELETE /account/sessions/<id>
  const id = String(rest[0] || "").toLowerCase();
  let entry = entries.find((e) => e.view.id === id);
  // This session, even before the index lists it.
  if (!entry && id === currentId) {
    entry = bearer.startsWith("krs_")
      ? { key: userId ? `usess:${userId}:${KRATE_HASHED}${bearerHash}` : null, also: userId ? [`usess:${userId}:${bearer}`] : [], krate: true, token: bearer, hash: bearerHash }
      : { key: userId ? `usess:${userId}:${HASHED}${bearerHash}` : null, also: userId ? [`usess:${userId}:${bearer}`] : [], krate: false, token: bearer, hash: bearerHash };
  }
  if (!entry) return json({ error: "no-such-session", message: "that session is not one of yours, or it has already ended" }, 404);
  // The session asking is signed out with the token it carries.
  if (entry.hash === bearerHash && !entry.krate) entry = { ...entry, token: bearer };
  if (!(await endSession(env, entry, deps.githubClientId))) {
    return json(
      { error: "not-revocable", message: "GitHub would not sign that session out just now -- try again in a minute, or revoke Krate under GitHub Settings, Applications" },
      502,
    );
  }
  return json({ ok: true });
}
