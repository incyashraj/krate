// Sign in with Apple's refresh token, kept so deleting an account can end
// it at Apple (K-1497).
//
// Apple asks an app that offers Sign in with Apple to revoke the person's
// token through its REST API when they delete their account, so Krate
// drops out of their Apple ID's "Sign in with Apple" list at once. Revoking
// needs a token Apple issued to us, and the ID token a sign-in carries is
// not one: so at sign-in the hub swaps the authorization code that comes
// with it for a refresh token (POST /auth/token) and keeps it, and the
// deletion's `apple` step hands it back (POST /auth/revoke).
//
// Both calls authenticate with a client secret: a short ES256 JWT signed
// with the team's Sign in with Apple key. The hub holds
//   APPLE_TEAM_ID       the team (wrangler.toml, public)
//   APPLE_KEY_ID        the key's id (wrangler.toml, public)
//   APPLE_PRIVATE_KEY   the .p8 file's PEM text (a Worker secret)
// Without the key nothing here runs and sign-in works exactly as before:
// the swap is best effort and never stops anyone signing in.
//
// The token is kept by the Apple account's own id (`appletok:<sub>`), the
// same id the Krate account's Apple way holds, so a way added to an
// existing account is found the same way as one that made the account.

const APPLE = "https://appleid.apple.com";
const KEY = (sub) => `appletok:${sub}`;

export const appleTokensOn = (env) => Boolean(env.APPLE_PRIVATE_KEY && env.APPLE_KEY_ID && env.APPLE_TEAM_ID);

const b64url = (bytes) => {
  let s = "";
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
};
const b64json = (o) => b64url(new TextEncoder().encode(JSON.stringify(o)));

async function signingKey(pem) {
  const body = String(pem).replace(/-----[^-]+-----/g, "").replace(/\s+/g, "");
  const der = Uint8Array.from(atob(body), (c) => c.charCodeAt(0));
  return crypto.subtle.importKey("pkcs8", der, { name: "ECDSA", namedCurve: "P-256" }, false, ["sign"]);
}

/// The client secret Apple's token and revoke doors ask for: a JWT signed
/// with the team's key, for one client id (the Player's bundle id, or the
/// web's Services ID), good for five minutes.
export async function appleClientSecret(env, clientId, now = Math.floor(Date.now() / 1000)) {
  const head = b64json({ alg: "ES256", kid: String(env.APPLE_KEY_ID) });
  const claims = b64json({ iss: String(env.APPLE_TEAM_ID), iat: now, exp: now + 300, aud: APPLE, sub: String(clientId) });
  const key = await signingKey(env.APPLE_PRIVATE_KEY);
  // WebCrypto answers ECDSA as r || s, which is exactly JWS's ES256 form.
  const sig = new Uint8Array(await crypto.subtle.sign({ name: "ECDSA", hash: "SHA-256" }, key, new TextEncoder().encode(`${head}.${claims}`)));
  return `${head}.${claims}.${b64url(sig)}`;
}

const doFetch = (env) => env.__appleFetch || ((...a) => fetch(...a));

/// At sign-in: swap the authorization code for a refresh token and keep
/// it. `clientId` is whom the code was issued to; `redirectUri` only for
/// the web page's code. Answers true when a token was kept. Never throws.
export async function keepAppleToken(env, { sub, code, clientId, redirectUri }) {
  if (!appleTokensOn(env) || !sub || !code || !clientId) return false;
  try {
    const form = new URLSearchParams({
      client_id: clientId,
      client_secret: await appleClientSecret(env, clientId),
      code: String(code),
      grant_type: "authorization_code",
    });
    if (redirectUri) form.set("redirect_uri", redirectUri);
    const r = await doFetch(env)(`${APPLE}/auth/token`, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: form.toString(),
    });
    if (!r.ok) {
      console.log(`apple: token swap answered ${r.status}`);
      return false;
    }
    const got = await r.json().catch(() => ({}));
    if (!got.refresh_token) return false;
    await env.APPS.put(KEY(sub), JSON.stringify({ client_id: clientId, refresh_token: got.refresh_token, at: Date.now() }));
    return true;
  } catch (e) {
    console.log(`apple: token swap failed: ${e && e.message}`);
    return false;
  }
}

/// At deletion: end each Apple sign-in at Apple and forget its token.
/// `subs` are the Apple account ids on the Krate account's ways. Answers
/// {revoked, left}: `left` counts tokens Apple did not take back, kept so
/// the next run of the deletion tries again.
export async function revokeAppleTokens(env, subs) {
  const out = { revoked: 0, left: 0 };
  for (const sub of new Set((subs || []).filter(Boolean))) {
    const kept = JSON.parse((await env.APPS.get(KEY(sub))) || "null");
    if (!kept || !kept.refresh_token) continue;
    if (!appleTokensOn(env)) {
      out.left += 1;
      continue;
    }
    let ok = false;
    try {
      const form = new URLSearchParams({
        client_id: kept.client_id,
        client_secret: await appleClientSecret(env, kept.client_id),
        token: kept.refresh_token,
        token_type_hint: "refresh_token",
      });
      const r = await doFetch(env)(`${APPLE}/auth/revoke`, {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: form.toString(),
      });
      // Apple answers 200 for a token it ended, and for one already gone.
      ok = r.ok;
      if (!ok) console.log(`apple: revoke answered ${r.status}`);
    } catch (e) {
      console.log(`apple: revoke failed: ${e && e.message}`);
    }
    if (ok) {
      await env.APPS.delete(KEY(sub));
      out.revoked += 1;
    } else out.left += 1;
  }
  return out;
}
