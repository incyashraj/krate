// The files a phone reads to let the Krate Player open hub links itself
// (IC-1014): without them a tapped https://hub.krate.tech/a/<id> opens in the
// browser on Android 12 and later, and always on an iPhone.
//
// Android: /.well-known/assetlinks.json names the app (tech.krate.player)
// and the SHA-256 fingerprints of the keys it is signed with --
// ANDROID_CERT_SHA256 in wrangler.toml, comma separated: the founder's
// upload key for the APK from krate.tech, and Play's app signing key once
// the Play build exists (Play Console > Setup > App signing).
//
// iPhone: /.well-known/apple-app-site-association names the app by team id
// (APPLE_TEAM_ID) for /a/* and /run/*, the universal links guideline 4.7.4
// asks of a mini-app index. A personal-team build cannot use it; the krate:
// scheme on the app page covers that.

const ANDROID_PACKAGE = "tech.krate.player";
const IOS_BUNDLE = "tech.krate.player";

function fingerprints(env) {
  return String(env.ANDROID_CERT_SHA256 || "")
    .split(",")
    .map((f) => f.trim().toUpperCase())
    .filter((f) => /^([0-9A-F]{2}:){31}[0-9A-F]{2}$/.test(f));
}

/// The Digital Asset Links statement, or null when no key is configured
/// (an empty statement would tell Android to trust nobody, the same as none).
export function assetLinks(env) {
  const keys = fingerprints(env);
  if (!keys.length) return null;
  return [
    {
      relation: ["delegate_permission/common.handle_all_urls"],
      target: { namespace: "android_app", package_name: ANDROID_PACKAGE, sha256_cert_fingerprints: keys },
    },
  ];
}

/// The apple-app-site-association document, or null with no team id.
export function appleAssociation(env) {
  const team = String(env.APPLE_TEAM_ID || "").trim();
  if (!/^[A-Z0-9]{10}$/.test(team)) return null;
  return {
    applinks: {
      details: [
        {
          appIDs: [`${team}.${IOS_BUNDLE}`],
          components: [
            { "/": "/a/*", comment: "a shared app" },
            { "/": "/run/*", comment: "an app opened from its page" },
          ],
        },
      ],
    },
  };
}

/// The route for either file: a Response, or null when `pathname` is neither.
export function appLinksRoute(pathname, env) {
  let body = null;
  if (pathname === "/.well-known/assetlinks.json") body = assetLinks(env);
  else if (pathname === "/.well-known/apple-app-site-association") body = appleAssociation(env);
  else return null;
  if (!body) return new Response("not found\n", { status: 404 });
  return new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", "cache-control": "public, max-age=3600" },
  });
}

/// The app page's link that opens the Krate app on the phone, whichever
/// browser the link landed in.
export function playerLink(hash) {
  return `krate://hub.krate.tech/a/${hash}`;
}
