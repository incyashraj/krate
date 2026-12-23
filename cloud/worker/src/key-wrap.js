// Sealing a secret the hub has to keep: AES-GCM under a key derived from
// the KEY_WRAP_SECRET Worker secret.
//
// KV is not a secret store: anything with read access to the namespace
// sees every value in plain text. A sealed value is useless on its own;
// it is opened only in the moment it is needed (a build using an API key,
// a sign-out asking GitHub to revoke a token, a deletion handing Apple its
// token back).
//
// One helper for every sealed thing (API keys, the web build's signing
// seed, GitHub sign-in tokens, Apple refresh tokens), so there is one
// place to read how it is done. It moved here from index.js when the
// session and Apple modules needed it too (K-1543).

/// The wrapping key, derived from a server secret. Absent in a dev worker
/// with no secret set; callers then refuse, or keep nothing, rather than
/// store something they cannot protect.
export async function wrappingKey(env) {
  const secret = (env && env.KEY_WRAP_SECRET) || "";
  if (!secret) return null;
  const material = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(secret));
  return crypto.subtle.importKey("raw", material, { name: "AES-GCM" }, false, ["encrypt", "decrypt"]);
}

/// `{iv, body}`, both base64, or null when the hub has no KEY_WRAP_SECRET.
export async function sealKey(env, plaintext) {
  const wrap = await wrappingKey(env);
  if (!wrap) return null;
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const sealed = await crypto.subtle.encrypt({ name: "AES-GCM", iv }, wrap, new TextEncoder().encode(plaintext));
  const b64 = (bytes) => btoa(String.fromCharCode(...new Uint8Array(bytes)));
  return { iv: b64(iv), body: b64(sealed) };
}

/// The plaintext of one sealed record, or null (no secret, or it was
/// sealed under another one).
export async function openKey(env, record) {
  const wrap = await wrappingKey(env);
  if (!wrap || !record || !record.body) return null;
  const bytes = (b64) => Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
  try {
    const out = await crypto.subtle.decrypt({ name: "AES-GCM", iv: bytes(record.iv) }, wrap, bytes(record.body));
    return new TextDecoder().decode(out);
  } catch (e) {
    return null;
  }
}
