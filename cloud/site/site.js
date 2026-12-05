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
// Only page addresses and those reach this code (run_worker_first in
// wrangler.toml).

import { checkInvite, unseal } from "./invite.js";
import { SEALED as COFOUNDERS } from "./cofounders.sealed.js";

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
    if (url.pathname.endsWith(".html") && !url.pathname.endsWith("/index.html")) {
      const bare = new URL(url);
      bare.pathname = url.pathname.slice(0, -".html".length);
      const page = await env.ASSETS.fetch(new Request(bare, request));
      if (page.status === 200) return withVary(page);
    }
    return withVary(await env.ASSETS.fetch(request));
  },
};
