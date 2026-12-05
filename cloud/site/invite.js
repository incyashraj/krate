// Invite-only pages on krate.tech (krate.tech/cofounders/).
//
// The founder sends a link like krate.tech/cofounders/?i=maya.Xk3...; that
// link opens the page as often as its holder likes. The same address without
// a valid invite answers exactly like an address that does not exist.
//
// Two things keep the page private, both from one Worker secret
// (COFOUNDERS_SECRET, never in the repository):
//   - an invite is "<name>.<signature>", the signature an HMAC of the name,
//     so only the founder can make one and each person's link is their own;
//   - the page itself is committed only as ciphertext (cofounders.sealed.js,
//     AES-GCM), because this repository is public: reading the source does
//     not show the page.
// One link is turned off by adding its name to INVITES_REVOKED.
//
// scripts/cofounders-page.mjs makes links and seals the page.

const enc = new TextEncoder();

async function hmac(keyBytes, message) {
  const key = await crypto.subtle.importKey("raw", keyBytes, { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  return new Uint8Array(await crypto.subtle.sign("HMAC", key, enc.encode(message)));
}

/// A sub-key for one purpose, so the invite and the page key never coincide.
function subKey(secret, purpose) {
  return hmac(enc.encode(String(secret)), purpose);
}

function b64url(bytes) {
  let s = "";
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function fromB64(text) {
  const bin = atob(String(text).replace(/-/g, "+").replace(/_/g, "/"));
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

function sameText(a, b) {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return diff === 0;
}

/// Names are plain labels the founder picks: lowercase letters, digits, dashes.
export const NAME = /^[a-z0-9][a-z0-9-]{0,39}$/;

/// The invite token for a name: "<name>.<22 characters of signature>".
export async function inviteFor(secret, name) {
  if (!NAME.test(name)) throw new Error(`an invite name is lowercase letters, digits and dashes: ${name}`);
  const sig = await hmac(await subKey(secret, "krate-invite-v1"), name);
  return `${name}.${b64url(sig).slice(0, 22)}`;
}

/// The name a token was made for, or null when it is not a live invite.
export async function checkInvite(secret, token, revoked = "") {
  if (!secret || typeof token !== "string" || token.length > 80) return null;
  const dot = token.indexOf(".");
  if (dot < 1) return null;
  const name = token.slice(0, dot);
  if (!NAME.test(name)) return null;
  const off = String(revoked || "").split(/[\s,]+/).filter(Boolean);
  if (off.includes(name)) return null;
  return sameText(await inviteFor(secret, name), token) ? name : null;
}

async function pageKey(secret, usage) {
  const raw = await subKey(secret, "krate-page-v1");
  return crypto.subtle.importKey("raw", raw, { name: "AES-GCM" }, false, [usage]);
}

/// The page sealed for the repository: base64 of a 12-byte nonce, then ciphertext.
export async function seal(secret, html) {
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const ct = new Uint8Array(await crypto.subtle.encrypt({ name: "AES-GCM", iv }, await pageKey(secret, "encrypt"), enc.encode(html)));
  const out = new Uint8Array(iv.length + ct.length);
  out.set(iv);
  out.set(ct, iv.length);
  return b64url(out);
}

/// The page's HTML, or throws when the secret does not match the sealed page.
export async function unseal(secret, sealed) {
  const all = fromB64(sealed);
  const plain = await crypto.subtle.decrypt({ name: "AES-GCM", iv: all.slice(0, 12) }, await pageKey(secret, "decrypt"), all.slice(12));
  return new TextDecoder().decode(plain);
}
