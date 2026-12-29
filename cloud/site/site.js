// krate.tech's code (IC-997). Every other byte is a plain static asset.
//
// 1. Markdown for agents: a request whose Accept header asks for
//    text/markdown gets the page's markdown (written next to each page at
//    build by scripts/build-agent-files.py), so an AI reads the page's words
//    rather than scraping its layout. Browsers never send that header and get
//    HTML exactly as before. The home page's markdown is llms.txt.
// 2. /page.html is served as itself, as GitHub Pages served it. Cloudflare's
//    static assets answer it with a redirect to /page, and every page names
//    its .html address as canonical.
//
// 3. Krate for Claude Desktop (IC-1005): krate.tech/claude/krate-mac.mcpb
//    and krate-windows.mcpb redirect to the hub's stable address, which
//    sends the newest release's file, or says it is coming.
//
// 4. Invite-only pages (invite.js): krate.tech/cofounders/ opens only from a
//    link the founder sent; without one it answers like any missing address.
//
// 5. An app's gallery page, /cloud/app/?id=<hash>: its own link card (the
//    name, a line, its best picture), from the hub, written into the head.
//
// 6. Pages that were taken down send people, and search engines, to the page
//    that answers the same question today (movedTo below).
//
// Only page addresses and those reach this code (run_worker_first in
// wrangler.toml).

import { checkInvite, unseal } from "./invite.js";
import { SEALED as COFOUNDERS } from "./cofounders.sealed.js";

const MOVED = {
  "/progress": "/docs/roadmap.html",
  "/progress.html": "/docs/roadmap.html",
  "/docs/vision.html": "/docs/",
  "/docs/build-log.html": "/docs/roadmap.html",
  "/docs/progress-for-everyone.html": "/docs/roadmap.html",
  "/docs/try-krate-notes.html": "/docs/quickstart.html",
  "/docs/blog/0001-announcing-krate.html": "/docs/",
  "/docs/blog/0008-make-a-desktop-app-without-being-a-programmer.html": "/docs/pages/make-an-app-with-ai.html",
  "/docs/pages/krate-explained.html": "/docs/",
  "/docs/pages/krate-live-proof.html": "/docs/",
  "/docs/pages/krate-scripted-demo.html": "/docs/",
  "/docs/phase1/threat-model.html": "/docs/threat-model.html",
  "/docs/phase2/threat-model-v0-2.html": "/docs/threat-model.html",
  "/docs/phase1/benchmarks.html": "/reports/",
  "/docs/phase2/benchmarks.html": "/reports/",
};

/// Where a page that was taken down went, or null for an address that is
/// served as usual. The build notes under /docs/phase... all moved together.
export function movedTo(pathname) {
  const path = pathname.length > 1 ? pathname.replace(/\/$/, "") : pathname;
  if (Object.hasOwn(MOVED, path)) return MOVED[path];
  if (/^\/docs\/(phases|phase[123])\/[^/]+\.html$/.test(path)) return "/docs/architecture.html";
  return null;
}

/// What any address that does not exist answers, so a private page is not
/// told apart from nothing.
async function notThere(env, url) {
  return env.ASSETS.fetch(new Request(new URL("/__not-a-page__/", url)));
}

/// The site build renames kit/site.css and kit/site.js to fingerprinted
/// names (scripts/fingerprint-css.py) and rewrites every built page. A sealed
/// page is not built, so it borrows the names the live home page uses.
export async function withLiveKit(env, url, html) {
  try {
    const home = await env.ASSETS.fetch(new Request(new URL("/", url)));
    if (home.status !== 200) return html;
    const text = await home.text();
    for (const ext of ["css", "js"]) {
      const live = new RegExp(`/kit/site\\.[0-9a-f]{6,}\\.${ext}`).exec(text);
      if (live) html = html.split(`/kit/site.${ext}"`).join(`${live[0]}"`);
    }
  } catch {}
  return html;
}

/// krate.tech/cofounders/: the page for a live invite, else not found.
export async function invitePage(request, env, url, sealed = COFOUNDERS) {
  const secret = env.COFOUNDERS_SECRET;
  const name = await checkInvite(secret, url.searchParams.get("i"), env.INVITES_REVOKED);
  if (!name || !sealed) return notThere(env, url);
  let html;
  try {
    html = await unseal(secret, sealed);
  } catch {
    return notThere(env, url);
  }
  html = await withLiveKit(env, url, html);
  return new Response(request.method === "HEAD" ? null : html, {
    status: 200,
    headers: {
      "content-type": "text/html; charset=utf-8",
      // Never cached where another person could be served it, never indexed,
      // and the invite in the address never leaves in a Referer.
      "cache-control": "private, no-store",
      "x-robots-tag": "noindex, nofollow, noarchive",
      "referrer-policy": "no-referrer",
    },
  });
}

/// The hub address a /claude/<file>.mcpb download goes to, or null.
export function desktopDownload(pathname) {
  const m = /^\/claude\/(krate-(?:mac|windows)\.mcpb)$/.exec(pathname);
  return m ? `https://hub.krate.tech/claude/${m[1]}` : null;
}

/// The markdown file beside a page address, or null when it is not a page.
export function markdownPath(pathname) {
  if (pathname.endsWith("/")) return pathname + "index.md";
  if (pathname.endsWith(".html")) return pathname.slice(0, -".html".length) + ".md";
  return null;
}

/// Whether the client asked for markdown in preference to HTML.
export function wantsMarkdown(accept) {
  const types = String(accept || "")
    .split(",")
    .map((part) => {
      const [type, ...params] = part.trim().toLowerCase().split(";");
      const q = params.map((p) => p.trim()).find((p) => p.startsWith("q="));
      return { type: type.trim(), q: q ? Number(q.slice(2)) : 1 };
    });
  const md = types.find((t) => t.type === "text/markdown");
  if (!md || !(md.q > 0)) return false;
  const html = types.find((t) => t.type === "text/html");
  return !html || md.q >= html.q;
}

const HUB = "https://hub.krate.tech";
const attr = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

/// A description that describes the app, or "" for the request that made
/// it ("make a weather app"), as the gallery page reads it (K-865).
function plainDescription(text) {
  const s = String(text || "").replace(/\s+/g, " ").trim();
  if (!s) return "";
  if (/^(?:(?:hey|hi|hello)\b[,!]?\s*)?(?:please\s+)?(?:can|could|would|will)\s+you\b/i.test(s)) return "";
  if (/^(?:please\s+)?(?:i\s+(?:want|need|would like)|i'd like|help me|give me|let'?s)\b/i.test(s)) return "";
  if (/^(?:please\s+)?(?:make|build|create|write|generate|code|design|develop)\s+(?:me\s+|us\s+)?(?:a|an|the|my|some|simple|small|basic)\b/i.test(s)) return "";
  return s.length > 200 ? `${s.slice(0, 197).replace(/\s+\S*$/, "")}...` : s;
}

/// The link card for one app's gallery page, /cloud/app/?id=<hash>
/// (IC-1015). The page draws itself in the browser, and a chat's previewer
/// runs no script, so without this every app's page shared in WhatsApp
/// showed the same nameless card. The app's name, its line, and its best
/// picture: a computer's wide, a phone's as a thumbnail.
export function appCardTags(id, record) {
  const m = (record && record.meta) || {};
  const name = String(m.name || "").replace(/\s+/g, " ").trim().slice(0, 80);
  if (!name) return null;
  const shots = (Array.isArray(record.shots) ? record.shots : [])
    .filter((s) => s && /^https:\/\/hub\.krate\.tech\/shot\/[0-9a-f]{64}(\/\d{1,2})?$/.test(String(s.url || "")));
  const pick = shots.find((s) => s.kind === "desktop") || shots[0] || null;
  const ownIcon = /^https:\/\/hub\.krate\.tech\/icon\/[0-9a-f]{64}$/.test(String(record.icon || "")) && record.icon_own;
  const image = pick
    ? { url: pick.url, w: pick.w, h: pick.h, wide: pick.kind !== "phone" }
    : ownIcon
      ? { url: record.icon, wide: false }
      : { url: `${HUB}/player/krate-card.png`, w: 1200, h: 630, wide: true };
  const description = plainDescription(m.description) || `${name}, an app in the Krate gallery. See what it asks for, then open it.`;
  const page = `https://krate.tech/cloud/app/?id=${id}`;
  return {
    title: `${name} | Krate gallery`,
    description,
    tags: [
      `<meta property="og:type" content="website">`,
      `<meta property="og:site_name" content="Krate">`,
      `<meta property="og:title" content="${attr(name)}">`,
      `<meta property="og:description" content="${attr(description)}">`,
      `<meta property="og:url" content="${attr(page)}">`,
      `<meta property="og:image" content="${attr(image.url)}">`,
      ...(image.w && image.h ? [`<meta property="og:image:width" content="${image.w}">`, `<meta property="og:image:height" content="${image.h}">`] : []),
      `<meta property="og:image:alt" content="${attr(`${name}, a Krate app`)}">`,
      `<meta name="twitter:card" content="${image.wide ? "summary_large_image" : "summary"}">`,
      `<meta name="twitter:title" content="${attr(name)}">`,
      `<meta name="twitter:description" content="${attr(description)}">`,
      `<meta name="twitter:image" content="${attr(image.url)}">`,
    ],
  };
}

/// The gallery page with its app's card written into its head, or the
/// page as it was when the hub does not answer in time.
export async function appPage(request, env, url, fetcher = fetch) {
  const page = await env.ASSETS.fetch(request);
  const id = url.searchParams.get("id") || "";
  if (request.method !== "GET" || page.status !== 200 || !/^[0-9a-f]{64}$/.test(id)) return page;
  let record = null;
  try {
    const res = await fetcher(`${HUB}/meta/${id}`, { cf: { cacheTtl: 300, cacheEverything: true }, signal: AbortSignal.timeout(1200) });
    if (res.status === 200) record = await res.json();
  } catch {}
  const card = record ? appCardTags(id, record) : null;
  if (!card) return page;
  let html = await page.text();
  html = html
    .replace(/<title>[^<]*<\/title>/, `<title>${attr(card.title)}</title>`)
    .replace(/<meta name="description" content="[^"]*"\s*\/?>/, `<meta name="description" content="${attr(card.description)}" />`)
    .replace("</head>", `${card.tags.join("\n")}\n</head>`);
  const headers = new Headers(page.headers);
  headers.delete("content-length");
  headers.delete("etag");
  return new Response(html, { status: 200, headers });
}

function withVary(response) {
  const out = new Response(response.body, response);
  const vary = out.headers.get("vary");
  if (!vary || !/\baccept\b/i.test(vary)) out.headers.set("vary", vary ? `${vary}, Accept` : "Accept");
  return out;
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.pathname === "/cofounders" || url.pathname === "/cofounders/") {
      return invitePage(request, env, url);
    }
    const moved = movedTo(url.pathname);
    if (moved) {
      return new Response(null, { status: 301, headers: { location: moved, "cache-control": "public, max-age=3600" } });
    }
    const download = desktopDownload(url.pathname);
    if (download) {
      return new Response(null, { status: 302, headers: { location: download, "cache-control": "public, max-age=300" } });
    }
    if ((request.method === "GET" || request.method === "HEAD") && wantsMarkdown(request.headers.get("accept"))) {
      const path = markdownPath(url.pathname);
      if (path) {
        const md = await env.ASSETS.fetch(new Request(new URL(path, url), { method: request.method }));
        if (md.status === 200) {
          const body = request.method === "HEAD" ? null : await md.text();
          const headers = new Headers({
            "content-type": "text/markdown; charset=utf-8",
            vary: "Accept",
            "cache-control": md.headers.get("cache-control") || "public, max-age=0, must-revalidate",
            "access-control-allow-origin": "*",
            // The page this text represents, for a reader that wants to cite it.
            link: `<${url.origin}${url.pathname}>; rel="canonical"`,
          });
          // A rough size for an agent budgeting its context (Cloudflare's header).
          if (body) headers.set("x-markdown-tokens", String(Math.ceil(body.length / 4)));
          return new Response(body, { status: 200, headers });
        }
      }
    }
    if (url.pathname === "/cloud/app/") {
      return withVary(await appPage(request, env, url));
    }
    if (url.pathname.endsWith(".html") && !url.pathname.endsWith("/index.html")) {
      const bare = new URL(url);
      bare.pathname = url.pathname.slice(0, -".html".length);
      const page = await env.ASSETS.fetch(new Request(bare, request));
      if (page.status === 200) return withVary(page);
    }
    return withVary(await env.ASSETS.fetch(request));
  },
};
