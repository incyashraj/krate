/* Studio, in a browser tab.
 *
 * Studio's interface talks to its shell through exactly one function:
 *
 *   const invoke = (cmd, args) => tauri ? tauri.core.invoke(cmd, args) : ...
 *
 * Forty commands, one door. So the browser version is not a second UI --
 * it is a second implementation of that door. Studio's own HTML, CSS and
 * JavaScript are served unchanged, and this file answers what they ask.
 *
 * Why that matters beyond the time saved: the two surfaces cannot drift.
 * A fix to the build card or the send sheet lands on both at once, because
 * there is one copy of each.
 *
 * Where a browser genuinely cannot do what a desktop does, the answer is a
 * refusal in plain words -- never a silent pretence. Studio's UI already
 * handles a command failing; what it must never do is show someone a
 * button that quietly does nothing.
 */

const HUB = "https://hub.krate.tech";
const BUILDER = window.KRATE_BUILDER || "https://build.krate.tech";

const bridge = {
  token: null,
  me: null,
  job: null,          // the build in flight
  jobResult: null,    // its finished app
  poll: null,
};

/* The site's own session key. NOT a new one: /login/done already stores
 * the token here, and a second key would mean signing in twice for one
 * account. */
const TOKEN_KEY = "krate_tok";
/* What they were typing when the wall stopped them. */
const PENDING_KEY = "krate_pending_request";

try { bridge.token = localStorage.getItem(TOKEN_KEY); } catch (e) {}
// Signed in (or out) in another tab: this tab knows at once, so its next
// send does not ask again (the token was read once, at load).
try {
  window.addEventListener("storage", (e) => {
    if (e.key !== TOKEN_KEY) return;
    bridge.token = e.newValue || null;
    if (!bridge.token) bridge.me = null;
    try { if (typeof refreshAccountAndEnter === "function" && bridge.token) invoke("account_status").then((a) => { if (a && a.signed_in && typeof renderAccount === "function") { state.account = a; renderAccount(); } }).catch(() => {}); } catch (err) {}
  });
} catch (e) {}

/* Leave for the sign-in page, once.
 *
 * Every door that needs an account ends here: Make, Plan, a dead token
 * found at boot. Three of them used to navigate on their own, so an
 * expired session pressed Make and the page went to /app, /app, /app and
 * then /login (K-793). One flag, one navigation; whatever was typed rides
 * along in PENDING_KEY and is put back in the box on the way back.
 *
 * Returns a promise that never settles, because the page is leaving and
 * a caller that carried on would paint a screen nobody will see. */
function goSignIn(request) {
  if (bridge.leaving) return new Promise(() => {});
  bridge.leaving = true;
  const typed = String(request || composerText() || "").trim();
  try {
    // A request that was SENT carries on by itself after sign-in (F-307):
    // the person pressed send, so the send stands. Anything else -- words
    // in the box when a session died at boot -- is only put back.
    if (request && typed) localStorage.setItem(START_KEY, JSON.stringify({ text: typed, at: Date.now() }));
    else if (typed) localStorage.setItem(PENDING_KEY, typed);
  } catch (e) {}
  // The design's sign-in popup, right here over the Studio: GitHub and
  // Google go on through the sign-in page and come back; an email link is
  // sent from the popup, and the tab carries on when the link is opened.
  // Closed without signing in, the words go back in the box.
  if (request && typed && window.krSignIn) {
    window.krSignIn({
      why: "Making an app here needs an account. Your words are kept, and it starts as soon as you are signed in.",
      onClose: () => {
        try { localStorage.removeItem(START_KEY); localStorage.setItem(PENDING_KEY, typed); } catch (e) {}
        location.reload();
      },
    });
    return new Promise(() => {});
  }
  // Any other sign-in (the account menu, Port an app, a build whose sign-in
  // ran out) is the same popup, not a jump to the sign-in page.
  if (window.krSignIn) {
    window.krSignIn({
      why: "Sign in to carry on. Everything here is kept.",
      onClose: () => { bridge.leaving = false; },
    });
    return new Promise(() => {});
  }
  location.href = "/login/?next=studio";
  return new Promise(() => {});
}

/* Asked by Studio before a send makes a session (webSignInFirst).
 *
 * Signed out, the press opens the sign-in popup over the page it was made
 * on and nothing else happens: no session, no draft row, no reload. The
 * words stay where they were typed. A send from Home also carries on by
 * itself once the sign-in lands (F-307), the same handoff the front page
 * uses; closing the popup takes that back and leaves only the words. */
window.krNeedsSignIn = (text, opts = {}) => {
  if (bridge.token) return false;
  const typed = String(text || "").trim();
  try {
    if (typed && opts.start) localStorage.setItem(START_KEY, JSON.stringify({ text: typed, at: Date.now() }));
    else if (typed) localStorage.setItem(PENDING_KEY, typed);
  } catch (e) {}
  const forget = () => { try { localStorage.removeItem(START_KEY); localStorage.removeItem(PENDING_KEY); } catch (e) {} };
  if (window.krSignIn) {
    window.krSignIn({
      why: typed
        ? "Making an app needs a free account. Your words are kept, and it starts as soon as you are signed in."
        : "Making an app needs a free account. It takes a moment.",
      onClose: forget,
    });
  } else {
    location.href = "/login/?next=studio";
  }
  return true;
};

/* The build service said the session is over.
 *
 * Its 401 means exactly that: an outage reaching the hub is a 502 since
 * K-888. A session that expired while the tab was open used to reach
 * Studio as a bare "Sign in first." -- and from Plan, as "I'll skip the
 * questions this time and build right away" followed by the same line, the
 * contradiction K-776 removed for somebody who was never signed in. It is
 * the same door as that one now: forget the dead token, keep the sentence,
 * go to sign in once (K-793). Returns null for anything else. */
function sessionOver(err, request, sessionId) {
  if (!err || err.status !== 401) return null;
  bridge.token = null;
  try { localStorage.removeItem(TOKEN_KEY); } catch (e) {}
  dropUnbuilt(request, sessionId);
  return goSignIn(request);
}

/* Whatever is in the Home box right now, so a sign-in hop never costs a
 * sentence somebody was in the middle of. */
function composerText() {
  const box = document.getElementById("homePrompt");
  return box ? box.value : "";
}

/* A request that never built is a draft, not an app.
 *
 * Studio saves the session the moment a request is typed, before anything
 * is sent, so a signed-out Make left a row under Your apps ("Finish a tiny
 * timer...") and under Recent for an app that was never started (K-797).
 * The sentence itself is kept in PENDING_KEY and restored to the box after
 * sign-in, which is where a draft belongs. Only sessions with no result
 * are touched: an app that was made is never dropped from here. */
function dropUnbuilt(request, sessionId) {
  const want = String(request || "").trim();
  const list = localSessions();
  const keep = list.filter((s) => {
    if (s.result) return true;
    if (sessionId && s.id === sessionId) return false;
    const typed = (s.messages || []).some(
      (m) => m && m.who === "YOU" && String(m.body || "").trim() === want,
    );
    return !(want && typed);
  });
  if (keep.length !== list.length) saveLocalSessions(keep);
}

/* A browser has no traffic lights, so the drawer's two-row header is one
 * row of wasted space.
 *
 * Studio splits its sidebar header in two because macOS draws the window
 * buttons over the first strip at x:20..74 -- the toggle sits on that line
 * and the mark takes the row beneath, clear of anything the system paints.
 * In a tab nothing is painted there, so the mark sat in a pocket of empty
 * drawer below the toggle instead of beside it. This collapses the lights
 * row and lifts the mark onto the toggle's line, which is what the desktop
 * would do too if the system were not in the way.
 *
 * Web-only, injected here rather than added to Studio's stylesheet: on a
 * desktop the two rows are correct and must stay. */
const WEB_CSS = `
body.macos .side-top, body:not(.macos) .side-top {
  height: 0; margin: 0; padding: 0; overflow: visible;
}
body.macos .side-brandrow, body:not(.macos) .side-brandrow {
  height: 44px; margin-top: 0; margin-bottom: 4px;
  padding: 0 2px; justify-content: space-between; align-items: center;
}
body.macos .side-top .side-toggle, body:not(.macos) .side-top .side-toggle {
  position: absolute; top: 7px; right: 12px; z-index: 3;
}
/* No traffic lights in a browser, so no 84px reservation for them.
   Studio adds that padding on macOS and a Mac browser gets body.macos,
   which pushed the back arrow and the session title a third of the way
   across the screen. The nudge that goes with it (top: -6px, to sit the
   row on the lights' line) goes too. */
body.macos .titlebar { padding-left: 12px; }
body.macos .titlebar > * { top: 0; }

/* On a phone the drawer is an off-canvas overlay, so anything positioned
   against it travels off-screen with it. The drawer's own toggle sits in
   the flow instead, and each VIEW has its own toggle for opening it. */
@media (max-width: 760px) {
  body.macos .side-top .side-toggle, body:not(.macos) .side-top .side-toggle {
    position: static;
  }
  body.macos .side-top, body:not(.macos) .side-top {
    height: 44px; display: flex; align-items: center; justify-content: flex-end;
    padding-right: 8px;
  }
}
`;
/* The sign-in screen, hidden before it can ever be painted.
 *
 * `viewGate` is the one view in Studio's HTML that does not ship with
 * `hidden` on it, because on a desktop it IS the first screen. So the
 * browser painted it on every load, and Studio only swapped it for Home
 * once its script had booted and asked who was signed in -- which is the
 * two to three seconds of sign-in page a signed-in person saw on every
 * refresh, and the first thing somebody saw right after signing in.
 *
 * The token is in local storage and readable synchronously, right here,
 * before the document has been painted once. When it is there, the gate
 * is never shown rather than shown and taken away. Studio's own boot
 * still decides which view to reveal; this only stops the wrong one being
 * visible in the meantime.
 *
 * `visibility` rather than `display`: the rule is dropped again as soon as
 * Studio has chosen a view, and a hidden-then-shown flex column re-runs
 * its layout, which is a flash of its own.
 *
 * WHEN the rule is dropped is the whole trick, and the obvious answers are
 * both wrong. `window.load` fires when the page's own resources are in,
 * which is BEFORE app.js has booted and decided anything -- measured with
 * app.js arriving 1.8s late, the gate was visible for 1,801ms of it. A
 * timer is a guess that is too short on a slow connection and wasted time
 * on a fast one.
 *
 * So this watches for the thing it is actually waiting for: Studio marks
 * the gate `hidden` the moment it knows the person is signed in. The
 * observer lifts the rule then, and a fallback lifts it anyway after a few
 * seconds so a boot that never happens cannot leave a blank screen.
 */
/* While the gate is held back there is nothing else to look at yet, so the
 * page is a dark rectangle until app.js lands. That is already better than
 * a sign-in screen somebody has to watch disappear, but it reads as a
 * page that has stopped. The mark, quietly breathing, says it is coming.
 *
 * Drawn in CSS on a pseudo-element of the gate itself, so it costs no
 * markup and vanishes with the same rule. */
const GATE_CSS = `
  #viewGate { visibility: hidden; }
  #viewGate::after {
    visibility: visible;
    content: "";
    position: fixed;
    left: 50%; top: 50%;
    width: 44px; height: 44px;
    margin: -22px 0 0 -22px;
    border-radius: 12px;
    background: url("krate-logo.png") center / contain no-repeat;
    opacity: 0.55;
    animation: krate-wait 1.4s ease-in-out infinite;
  }
  @keyframes krate-wait {
    0%, 100% { opacity: 0.22; transform: scale(0.96); }
    50%      { opacity: 0.62; transform: scale(1); }
  }
  @media (prefers-reduced-motion: reduce) {
    #viewGate::after { animation: none; opacity: 0.45; }
  }
`;
try {
  const sheet = document.createElement("style");
  sheet.textContent = WEB_CSS;
  document.head.appendChild(sheet);
  if (bridge.token) {
    // Its own sheet, so lifting it later cannot disturb WEB_CSS.
    const gate = document.createElement("style");
    gate.textContent = GATE_CSS;
    document.head.appendChild(gate);
    const lift = () => { try { gate.remove(); } catch (e) {} };
    const watchGate = () => {
      const el = document.getElementById("viewGate");
      if (!el) return false;
      // Already decided (a fast boot beat this code to it).
      if (el.classList.contains("hidden")) { lift(); return true; }
      if (!window.MutationObserver) return false;
      const obs = new MutationObserver(() => {
        if (el.classList.contains("hidden")) { obs.disconnect(); lift(); }
      });
      obs.observe(el, { attributes: true, attributeFilter: ["class"] });
      return true;
    };
    if (!watchGate()) {
      document.addEventListener("DOMContentLoaded", watchGate, { once: true });
    }
    // The gate is the SIGNED-OUT screen and this rule hides it. If Studio
    // never boots -- a script that failed to load, an error on the way up
    // -- lifting it is the difference between a sign-in page and nothing
    // at all. Long enough that a slow connection is not cut short.
    setTimeout(lift, 8000);
  }
} catch (e) {}

/* A tab has no onboarding. Every question it asks is already answered here:
 * the agent is ours and the only one, there is nothing to install, and the
 * name comes from the account they signed in with.
 *
 * Studio now asks `onboarded_get` during boot and this bridge answers it
 * true (see COMMANDS below), so the onboarding view is never shown rather
 * than shown and dismissed. The flag is still written here as well: a
 * browser holding an older cached app.js reads localStorage directly, and
 * that copy must keep working until the cache turns over. */
try { localStorage.setItem("krate-onboarded", "1"); } catch (e) {}

async function hub(path, opts = {}) {
  const headers = { ...(opts.headers || {}) };
  if (bridge.token) headers.authorization = `Bearer ${bridge.token}`;
  if (opts.body && !headers["content-type"]) headers["content-type"] = "application/json";
  const res = await fetch(HUB + path, { ...opts, headers });
  if (!res.ok) throw withStatus(new Error((await res.text().catch(() => "")) || res.statusText), res.status);
  return (res.headers.get("content-type") || "").includes("json") ? res.json() : res.text();
}

/* The welcome, once per person (2026-10-06).
 *
 * It was remembered only in this browser, so a new browser, a private
 * window or cleared site data showed it again to someone who had seen it.
 * Signed in, the account remembers it too; redesign.js asks before showing
 * it and tells it once it closes. */
window.krAccountOnboarded = async () => {
  if (!bridge.token) return false;
  try {
    const me = await hub("/me");
    return Boolean(me && me.user && me.user.onboarded);
  } catch (e) {
    return false;
  }
};
window.krAccountMarkOnboarded = async () => {
  if (!bridge.token) return;
  try {
    await hub("/me/onboarded", { method: "POST", body: "{}" });
    try { localStorage.setItem("krate-welcome-acct", "1"); } catch (e) {}
  } catch (e) {}
};
// Seen here before signing in: the account learns it once, after sign-in.
setTimeout(() => {
  try {
    if (bridge.token && localStorage.getItem("krate-welcome-v3") === "1" && localStorage.getItem("krate-welcome-acct") !== "1") {
      window.krAccountMarkOnboarded();
    }
  } catch (e) {}
}, 3000);

/* Carry the HTTP status on the error.
 *
 * Without it every refusal is just a string, and two very different things
 * become indistinguishable downstream: 503 (we are switched off) and 402
 * (your allowance is spent) both surface as `wall: true`, so Studio told a
 * stranger who had built nothing that their free app was used up.
 */
function withStatus(err, status) {
  err.status = status;
  return err;
}

async function builder(path, opts = {}) {
  const headers = { ...(opts.headers || {}) };
  if (bridge.token) headers.authorization = `Bearer ${bridge.token}`;
  if (opts.body && !headers["content-type"]) headers["content-type"] = "application/json";
  const res = await fetch(BUILDER + path, { ...opts, headers });
  if (!res.ok) throw withStatus(new Error((await res.text().catch(() => "")) || res.statusText), res.status);
  return (res.headers.get("content-type") || "").includes("json") ? res.json() : res.text();
}

/* Is the build service switched on?
 *
 * Its /health answers `authoring: "on" | "off"` and names the agent it
 * runs. Before this the provider row said "ready" from a constant, and a
 * person read "ready", pressed Make, signed in, and met "Making is paused"
 * (K-780). Read once every half minute rather than on every paint: a
 * status is not a thing to poll on each click, and a stale half minute is
 * still truer than a constant. */
const HEALTH_TTL_MS = 30_000;
async function builderHealth() {
  const now = Date.now();
  if (bridge.health && now - (bridge.healthAt || 0) < HEALTH_TTL_MS) return bridge.health;
  try {
    bridge.health = await builder("/health");
  } catch (e) {
    bridge.health = { ok: false };
  }
  bridge.healthAt = now;
  return bridge.health;
}

/* The labels the hub uses for the two API vendors, for the row shown to
 * somebody who is not signed in yet (the hub's own list needs a token). */
const API_VENDOR_LABEL = { anthropic: "Anthropic (Claude)", openai: "OpenAI" };

/* A key pasted before signing in.
 *
 * The pane's field must work whether or not there is an account yet, or
 * the one-app wall's own advice ("add your own API key in Settings") is a
 * door with nothing behind it (K-781). The hub holds keys for an account,
 * so a key pasted signed out waits until the sign-in that every build
 * needs anyway, then moves to the hub. It is never sent anywhere but the
 * hub, and never while signed in.
 *
 * It waits in this tab only, and not for long (K-1542). It sat in
 * localStorage as plain text, on disk for anyone who used the browser
 * next, for as long as nobody signed in. Now it is in sessionStorage,
 * which survives the sign-in's trip to GitHub or Google and back in the
 * same tab and goes when the tab is closed; it is gone the moment it
 * reaches the account, when the person removes it or signs out, and after
 * KEY_STASH_MS whatever happens. A key an older page left in localStorage
 * is moved into this tab on load, so it leaves the disk without being
 * lost. */
const KEY_STASH = "krate_key_pending";
const KEY_STASH_MS = 30 * 60 * 1000;
function tabStore() {
  try { return window.sessionStorage || null; } catch (e) { return null; }
}
try {
  const old = localStorage.getItem(KEY_STASH);
  if (old !== null) {
    localStorage.removeItem(KEY_STASH);
    const rec = JSON.parse(old);
    const tab = tabStore();
    if (tab && rec && typeof rec.vendor === "string" && typeof rec.key === "string" && rec.key) {
      tab.setItem(KEY_STASH, JSON.stringify({ vendor: rec.vendor, key: rec.key, at: Date.now() }));
    }
  }
} catch (e) {}
function stashedKey() {
  const tab = tabStore();
  if (!tab) return null;
  try {
    const rec = JSON.parse(tab.getItem(KEY_STASH) || "null");
    if (!rec || typeof rec.vendor !== "string" || typeof rec.key !== "string" || !rec.key) return null;
    if (!(Date.now() - Number(rec.at || 0) < KEY_STASH_MS)) {
      tab.removeItem(KEY_STASH);
      return null;
    }
    return rec;
  } catch (e) {
    return null;
  }
}
function stashKey(vendor, key) {
  const tab = tabStore();
  try { if (tab) tab.setItem(KEY_STASH, JSON.stringify({ vendor, key, at: Date.now() })); } catch (e) {}
}
function clearStash() {
  const tab = tabStore();
  try { if (tab) tab.removeItem(KEY_STASH); } catch (e) {}
  try { localStorage.removeItem(KEY_STASH); } catch (e) {}
}
/* Move a waiting key to the account it now belongs to. Called once the hub
 * has confirmed the sign-in; a failure leaves the key where it was so the
 * next look in this tab tries again. */
async function flushStash() {
  const rec = stashedKey();
  if (!rec || !bridge.token) return;
  try {
    await hub("/keys", { method: "POST", body: JSON.stringify({ vendor: rec.vendor, key: rec.key }) });
    clearStash();
    bridge.ownKey = true;
  } catch (e) {}
}

/* What belongs to the person signed in, kept in this browser (K-1542).
 *
 * Signing out used to leave all of it behind for whoever used the browser
 * next: a copy of their conversations (which Studio paints before the hub
 * answers, signed in or not), the links to their running apps, their
 * support threads, the name and email they typed, a key they pasted. Now
 * signing out clears it. And when a different account signs in over it
 * -- a sign-in on the login page without signing out first -- the first
 * person's part is cleared before it can be shown as the second's.
 *
 * Kept on purpose: krate_device and krateMakes count the one free app for
 * this browser. Clearing them would make every sign-out a fresh free app
 * (the device id exists so a second email address cannot), and they say
 * nothing about who the person is. The theme and other looks are the
 * browser's, not the person's. */
const OWNER_KEY = "krate-owner";
// Which sign-in the hub last confirmed as that owner: its session id (the
// first 16 hex of the token's SHA-256, what the sessions list shows).
const OWNER_TOKEN_KEY = "krate-owner-tok";
// Theirs: cleared on sign-out and when another account signs in.
const PERSON_KEPT = ["krate-sessions", "krate.run.urls.v1", "krate.web.running.v1", "krateSupKeys", "krateMakeitEmail", "krate-name", OWNER_KEY, OWNER_TOKEN_KEY];
const PERSON_TAB = ["krate_return"];
// In flight from a sign-in: words typed and a key pasted while signed out,
// waiting for the account they are about to be. Cleared on sign-out, kept
// when an account signs in, since they are that account's.
const IN_FLIGHT_KEPT = [KEY_STASH, "krate_pending_request", "krate_start_request"];
const IN_FLIGHT_TAB = [KEY_STASH, "krate_org_pick", "krate_start_words", "krate_start_sheet"];
function forgetThePerson({ inFlight = true } = {}) {
  const tab = tabStore();
  for (const k of [...PERSON_KEPT, ...(inFlight ? IN_FLIGHT_KEPT : [])]) {
    try { localStorage.removeItem(k); } catch (e) {}
  }
  for (const k of [...PERSON_TAB, ...(inFlight ? IN_FLIGHT_TAB : [])]) {
    try { if (tab) tab.removeItem(k); } catch (e) {}
  }
}
/* The id the hub shows a sign-in by (account-sessions.js sessionId): the
 * first 16 hex of its token's SHA-256. It names the session and cannot be
 * turned back into the token. */
async function sessionIdOf(token) {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(String(token)));
  return [...new Uint8Array(digest)].slice(0, 8).map((b) => b.toString(16).padStart(2, "0")).join("");
}
/* Signing out ends the sign-in on the hub, not only in this browser
 * (K-1552). Forgetting the token here left it working everywhere else: a
 * copy of it (a shared computer, an extension, a synced profile) still
 * signed in for the rest of its 90 days, though the privacy page says a
 * sign-in lasts until you sign out. This asks the hub to end the session
 * this token is, by its id, with the token itself as the proof. A GitHub
 * sign-in ends that one token at GitHub; the person's other GitHub
 * sign-ins, and Krate's place under their GitHub applications, stay.
 *
 * It never stands between the person and signing out: offline, a hub that
 * does not answer within END_SESSION_WAIT_MS, a session already ended, or
 * GitHub busy, and they are signed out here all the same, with nothing
 * said; the session then ends at its own expiry. */
const END_SESSION_WAIT_MS = 4000;
async function endThisSignIn() {
  if (!bridge.token) return;
  let timer = null;
  try {
    const id = await sessionIdOf(bridge.token);
    const stop = typeof AbortController === "function" ? new AbortController() : null;
    if (stop) timer = setTimeout(() => stop.abort(), END_SESSION_WAIT_MS);
    // keepalive: the page leaves for the front page right after.
    await hub(`/account/sessions/${id}`, { method: "DELETE", keepalive: true, ...(stop ? { signal: stop.signal } : {}) });
  } catch (e) {
    // Signed out here regardless.
  } finally {
    if (timer) clearTimeout(timer);
  }
}
/* Whose the browser's copy is: a SHA-256 of the account's login, never the
 * login itself. A different account clears what the first one left. */
async function claimForThisAccount(user) {
  const who = String((user && (user.login || user.email)) || "");
  if (!who) return;
  let mark = "";
  let signIn = "";
  try {
    const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(who));
    mark = [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
    if (bridge.token) signIn = await sessionIdOf(bridge.token);
  } catch (e) {
    return;
  }
  let was = null;
  try { was = localStorage.getItem(OWNER_KEY); } catch (e) {}
  if (was && was !== mark) forgetThePerson({ inFlight: false });
  try {
    localStorage.setItem(OWNER_KEY, mark);
    if (signIn) localStorage.setItem(OWNER_TOKEN_KEY, signIn);
    // This tab now writes for this account (personGone).
    bridge.owner = mark;
  } catch (e) {}
}
/* Whether the conversations kept in this browser may be painted in this
 * tab (K-1553). Studio paints them before the hub answers, which is what
 * makes Home instant -- and was how, signed in over another account, the
 * first person's list showed for a moment as the second's, or for good
 * when the hub did not answer and the owner check never ran.
 *
 * So the copy shows only when it is nobody's yet (drafts typed signed out
 * become the next account's, as before), or when the hub has confirmed
 * this very sign-in as its owner. That confirmation is kept by the
 * sign-in's id, so the owner's own list still paints instantly on the
 * next visit, offline too. A new sign-in, of anyone, waits for the hub;
 * signed out, a list someone left (a session that expired) is not shown. */
async function localListShown() {
  let owner = null;
  let confirmed = null;
  try {
    owner = localStorage.getItem(OWNER_KEY);
    confirmed = localStorage.getItem(OWNER_TOKEN_KEY);
  } catch (e) {
    return false;
  }
  if (!owner) return true;
  if (!bridge.token || !confirmed) return false;
  try {
    return confirmed === (await sessionIdOf(bridge.token));
  } catch (e) {
    return false;
  }
}
/* Signed out, or another account signed in, in another tab (K-1553).
 *
 * That tab cleared the person's things, and this one still held them in
 * memory -- an open conversation, a build in flight -- and wrote them back
 * the next time it saved. The owner mark going is the signal: both a
 * sign-out (here or on the account page) and a different account claiming
 * the browser remove it. This tab stops writing the person's list at once,
 * then leaves for the front page, or reloads as the account now signed in.
 * A session that only expired leaves the mark, so it does not move tabs. */
function onPersonForgotten(event) {
  if (!event || (event.key !== null && event.key !== OWNER_KEY)) return;
  if (event.key === OWNER_KEY && (event.newValue !== null || event.oldValue === null)) return;
  bridge.forgotten = true;
  let next = null;
  try { next = localStorage.getItem(TOKEN_KEY); } catch (e) {}
  bridge.token = next;
  bridge.me = null;
  try {
    if (next) window.location.reload();
    else window.location.replace("/");
  } catch (e) {}
}
try { if (window.addEventListener) window.addEventListener("storage", onPersonForgotten); } catch (e) {}
/* Whether this tab's person is gone: signed out, or another account
 * signed in, here or in another tab (K-1559). Every write of the person's
 * things asks first -- the conversations, the links to running apps, a
 * build in flight, and through personSet in app.js the name, support
 * threads and email -- and drops the write when they are gone.
 *
 * The storage event above comes late: a write queued in this tab before
 * it arrived (a build finishing, a name typed) landed after the other tab
 * had cleared everything, and put it back for whoever used the browser
 * next. So this also reads the owner mark itself, at the moment of the
 * write: if the mark this tab held is no longer the browser's, the person
 * this tab was writing for is gone. A tab that never held a mark (nobody
 * signed in yet) writes as before: what is typed signed out becomes the
 * next account's. */
try { bridge.owner = localStorage.getItem(OWNER_KEY); } catch (e) {}
function personGone() {
  if (bridge.forgotten) return true;
  if (!bridge.owner) return false;
  try {
    return localStorage.getItem(OWNER_KEY) !== bridge.owner;
  } catch (e) {
    return false;
  }
}

/* The browser's half of the second key.
 *
 * A browser has no hardware id, and must not be given a fingerprint: a
 * canvas or font probe would identify people across the whole web, which
 * is a far bigger thing than counting a funded first app and not a trade
 * we are willing to make.
 *
 * So this is a plain random id, stored once. A determined person can clear
 * it, and that is accepted. What it stops is the ordinary case -- a second
 * email address for another funded app -- because the id survives signing
 * out and signing in as someone else. The account key catches the rest.
 */
/* The files somebody attached, by the name Studio shows on the chip.
 *
 * Studio's attachment list is a list of STRINGS, because on a desktop
 * those are paths. A browser has no path to give it, so the string is the
 * file's own name and the bytes live here beside it. Keyed by the exact
 * string handed back from the picker, so removing a chip and re-adding a
 * file of the same name behave the way a person expects.
 */
const attached = new Map();

/// The most one attachment may be. Ten megabytes covers a screenshot, a
/// logo, a CSV or a source file with room to spare; past that the request
/// gets slow to send and the model cannot read it usefully anyway.
const MAX_ATTACH_BYTES = 10 * 1024 * 1024;

/// The longest request the build service will work from.
///
/// It refuses anything past this with "That is longer than we can work
/// from", and it does so in three places (build, plan, revise). Nothing
/// in the page stopped a long paste before now, so 50,000 characters
/// travelled all the way there to come back as a bare failure. Said here
/// instead, instantly, before anything is sent.
const MAX_REQUEST_CHARS = 2000;

/// Refuse a request that is too long, in words that say what to do.
function tooLong(text, what) {
  const n = String(text || "").length;
  if (n <= MAX_REQUEST_CHARS) return null;
  return refuse(
    `That ${what} is ${n.toLocaleString()} characters, and we can work from ` +
    `${MAX_REQUEST_CHARS.toLocaleString()}. Say the shape of what you want ` +
    `in a sentence or two; the AI asks for the rest.`,
  );
}

/* Open the browser's own file picker and read what was chosen.
 *
 * Returns the names, which is what Studio's UI renders. A file too big is
 * refused BY NAME, so a person who attached three things and one was too
 * large is told which one rather than losing all three silently.
 */
const PROJECT_SKIP = /\/(\.git|node_modules|target|dist|build|__pycache__|\.venv|venv)\/|\/\.[^/]*$/;
const PROJECT_FILE_MAX = 2 * 1024 * 1024;
const PROJECT_FILES_MAX = 600;
const PROJECT_BYTES_MAX = 16 * 1024 * 1024;

function fileBase64(file) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(",")[1] || "");
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(file);
  });
}

/* A folder picker: the browser's own, which hands back every file under
 * the folder with its relative path. Cancelling resolves to an empty list
 * the same way pickLocalFiles does. */
function pickLocalFolder() {
  return new Promise((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.webkitdirectory = true;
    input.style.display = "none";
    document.body.appendChild(input);
    let settled = false;
    const done = (value) => {
      if (settled) return;
      settled = true;
      try { input.remove(); } catch (e) {}
      resolve(value);
    };
    window.addEventListener("focus", () => { setTimeout(() => done([]), 600); }, { once: true });
    input.addEventListener("change", () => done([...(input.files || [])]));
    input.click();
  });
}

/* Phones and tablets cannot choose a folder: iOS and Android browsers
 * ignore webkitdirectory, so the picker either offers single files or
 * nothing at all -- and Choose a folder did nothing (Studio audit, 2026-11-07). They
 * can choose a .zip (GitHub's Code, then Download ZIP, or Files' Compress),
 * so that is what a port asks for there. iPadOS calls itself a Mac. */
function cannotPickFolders() {
  const ua = navigator.userAgent || "";
  if (/Android|iPhone|iPad|iPod/.test(ua)) return true;
  if (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1) return true;
  try { return matchMedia("(hover: none) and (pointer: coarse)").matches; } catch (e) { return false; }
}

function pickLocalZip() {
  return new Promise((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = ".zip,application/zip,application/x-zip-compressed";
    input.style.display = "none";
    document.body.appendChild(input);
    let settled = false;
    const done = (value) => {
      if (settled) return;
      settled = true;
      try { input.remove(); } catch (e) {}
      resolve(value);
    };
    window.addEventListener("focus", () => { setTimeout(() => done(null), 600); }, { once: true });
    input.addEventListener("change", () => done((input.files && input.files[0]) || null));
    input.click();
  });
}

function bytesBase64(bytes) {
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

const PROJECT_ZIP_MAX = 100 * 1024 * 1024;

/* A zipped project, as the same {name, files} a chosen folder gives: the
 * zip is read in the tab (zipEntries/zipRead below), the same files are
 * skipped, and the build service receives exactly what it gets from a
 * folder. A zip of a folder holds it under one top folder -- GitHub's
 * "repo-main/" -- and the project is what is inside it. */
async function projectFromZip(file) {
  if (file.size > PROJECT_ZIP_MAX) throw refusal(`${file.name} is over 100 MB. Zip the project without its build folders (node_modules, target, dist) and try again.`);
  const bytes = new Uint8Array(await file.arrayBuffer());
  const entries = zipEntries(bytes).filter((e) => !e.name.endsWith("/") && !/^__MACOSX\//.test(e.name));
  if (!entries.length) throw refusal(`${file.name} is not a zip Krate can open. Zip the project's folder and choose that.`);
  const tops = new Set(entries.map((e) => e.name.split("/")[0]));
  // Not when that one folder is itself one a port skips (a zip of only
  // node_modules is not a project inside node_modules).
  const only = [...tops][0];
  const under = tops.size === 1 && entries.every((e) => e.name.includes("/")) && !PROJECT_SKIP.test(`/${only}/`) ? `${only}/` : "";
  const name = ((under ? under.slice(0, -1) : file.name.replace(/\.zip$/i, "")).replace(/-(main|master)$/i, "")) || "project";
  const kept = [];
  let total = 0;
  for (const entry of entries) {
    const rel = entry.name.slice(under.length);
    if (!rel || PROJECT_SKIP.test("/" + rel)) continue;
    if (entry.size > PROJECT_FILE_MAX) continue;
    if (kept.length >= PROJECT_FILES_MAX || total + entry.size > PROJECT_BYTES_MAX) break;
    const data = await zipRead(bytes, entry).catch(() => null);
    if (!data) continue;
    total += data.length;
    kept.push({ path: rel, bytes: bytesBase64(data) });
  }
  if (!kept.length) throw refusal(`${name} has no files a port can read (source files, under 2 MB each).`);
  return { name, files: kept };
}

function pickLocalFiles({ accept, multiple }) {
  return new Promise((resolve, reject) => {
    const input = document.createElement("input");
    input.type = "file";
    if (accept) input.accept = accept;
    input.multiple = Boolean(multiple);
    input.style.display = "none";
    document.body.appendChild(input);

    // A picker that is cancelled must not hang the promise for ever:
    // Studio awaits this, and an await that never settles leaves the
    // composer waiting on a dialog the person already dismissed. There is
    // no reliable cancel event, so the window regaining focus is the
    // signal, one tick late so a real choice lands first.
    let settled = false;
    const done = (fn, value) => {
      if (settled) return;
      settled = true;
      try { input.remove(); } catch (e) {}
      fn(value);
    };
    window.addEventListener("focus", () => {
      setTimeout(() => done(resolve, []), 400);
    }, { once: true });

    input.addEventListener("change", async () => {
      const files = [...(input.files || [])];
      if (!files.length) return done(resolve, []);
      const names = [];
      for (const file of files) {
        if (file.size > MAX_ATTACH_BYTES) {
          // A REFUSAL, not a failure. Unflagged, Studio's wording called
          // this "The build failed. Press Details for the engine output"
          // -- on a page where no build had started and there is no
          // Details to press. refuse() exists for exactly this and its own
          // comment says so; these two sites were the ones still bypassing
          // it (K-810).
          return done(reject, refusal(
            `${file.name} is ${Math.round(file.size / 1024 / 1024)} MB. ` +
            `Attachments are up to ${MAX_ATTACH_BYTES / 1024 / 1024} MB each.`,
          ));
        }
        // Two files with the SAME NAME are two files. `attached` is keyed
        // by name, so attaching report.txt twice silently kept only the
        // second: the person saw one chip, and the app was built without
        // the file they attached first. Silent loss on work they pay for
        // (K-811). Numbered the way a download folder numbers them.
        let key = file.name;
        if (attached.has(key)) {
          const dot = file.name.lastIndexOf(".");
          const stem = dot > 0 ? file.name.slice(0, dot) : file.name;
          const ext = dot > 0 ? file.name.slice(dot) : "";
          let n = 2;
          while (attached.has(`${stem} (${n})${ext}`)) n += 1;
          key = `${stem} (${n})${ext}`;
        }
        try {
          attached.set(key, {
            name: key,
            type: file.type || "application/octet-stream",
            bytes: await fileToBase64(file),
          });
          names.push(key);
        } catch (err) {
          return done(reject, refusal(`${file.name} could not be read.`));
        }
      }
      done(resolve, names);
    });

    input.click();
  });
}

/// A file's bytes as base64, which is what JSON can carry.
function fileToBase64(file) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(reader.error || new Error("read failed"));
    reader.onload = () => {
      // `readAsDataURL` gives "data:<type>;base64,<payload>"; the payload
      // is what the build service wants, so the prefix is dropped here
      // rather than on the wire.
      const out = String(reader.result || "");
      const comma = out.indexOf(",");
      resolve(comma >= 0 ? out.slice(comma + 1) : "");
    };
    reader.readAsDataURL(file);
  });
}

/// The attachments named in a request, in the shape the build service
/// takes. Anything it does not recognise is dropped rather than sent as
/// an empty file.
function attachmentsFor(names) {
  return (names || [])
    .map((name) => attached.get(name))
    .filter(Boolean);
}

function deviceId() {
  try {
    let id = localStorage.getItem("krate_device");
    if (!id) {
      const bytes = new Uint8Array(32);
      crypto.getRandomValues(bytes);
      id = [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("");
      localStorage.setItem("krate_device", id);
    }
    return id;
  } catch (e) {
    return "";
  }
}

/* Sessions live on the hub, keyed to the account, so a person's work
 * follows them between machines -- something the desktop cannot do. Held
 * in local storage as well so the page is not blank while the hub answers. */
/* Reports gathered in this tab, by the id report_collect handed out. */
const reportsInMemory = new Map();

function localSessions() {
  // Shape-checked, not just parse-checked.
  //
  // The catch caught bad JSON and nothing else, so anything that PARSED got
  // through: `null` (JSON.parse("null") is null, which defeats the `|| "[]"`
  // fallback), an object, a number, or an array with null members. Each one
  // reached the UI's `[...sessions].sort(...)` and threw
  // "sessions is not iterable" or "Cannot read properties of null" on every
  // paint -- the sidebar died, "My apps" stopped responding, and nothing
  // self-healed it because the bad value stayed in storage across reloads.
  //
  // Proved against the live site by writing each shape and reloading.
  //
  // Anything that is not a usable list is treated as no sessions, and the
  // members are filtered too: one null in the array was enough.
  try {
    const raw = JSON.parse(localStorage.getItem("krate-sessions") || "[]");
    if (!Array.isArray(raw)) return [];
    return raw.filter((s) => s && typeof s === "object" && s.id);
  } catch (e) {
    return [];
  }
}
function saveLocalSessions(list) {
  // Signed out in another tab: this tab's copy is not written back.
  if (personGone()) return;
  try { localStorage.setItem("krate-sessions", JSON.stringify(list.slice(0, 60))); } catch (e) {}
}

/* A refusal Studio's UI already knows how to show. The words matter more
 * than the mechanism: they must say what to do next, and never blame the
 * person for standing in a browser. */
/* "85 KB" back into bytes.
 *
 * The build service prettifies the size before sending it, and the Details
 * sheet divides what it is given by 1024. Handing it the string produced
 * "NaN KB". Only KB and MB exist (cloud/builder/src/server.js prettySize),
 * and anything unrecognised answers 0 rather than a guess. */
function bytesOfPretty(size) {
  if (typeof size === "number") return size;
  const m = /^([\d.]+)\s*(KB|MB)$/i.exec(String(size || "").trim());
  if (!m) return 0;
  const n = parseFloat(m[1]);
  if (!isFinite(n)) return 0;
  return Math.round(n * (m[2].toUpperCase() === "MB" ? 1024 * 1024 : 1024));
}

/* The error refuse() rejects with, for callers that must hand the error
 * to something else (the file picker's `done(reject, err)`) rather than
 * return a rejected promise. One flag, one meaning, two shapes. */
function refusal(message) {
  const err = new Error(message);
  err.refusal = true;
  return err;
}

function refuse(message) {
  const err = new Error(message);
  // Flagged so Studio's error wording knows this is a refusal and not a
  // failed build. `plainWords` classifies on provider vocabulary, and a
  // refusal matches none of it, so an unflagged one came out as "The build
  // failed. Press Details for the engine output" -- on sheets that have no
  // Details, about builds that never started.
  err.refusal = true;
  return Promise.reject(err);
}

/* Hand the finished app to the browser as a download.
 *
 * The build service reads the sign-in from a header, so a plain link to the
 * file answers 401 -- both surfaces used to set `location.href` to it and
 * nothing happened. The bytes are fetched with the token and handed over
 * as an object URL under the app's own file name. */
/* A file the build service would not hand over, in words: its own word
 * for a missing file is "not ready", which is not a sentence. */
async function fileFetchError(res) {
  const said = (await res.text().catch(() => "")).trim();
  const out = new Error(res.status === 404 || /^not ready$/i.test(said)
    ? "That file is not on the build service any more. Make it again to get a fresh one."
    : said || "The file could not be fetched just now. Try again in a moment.");
  out.refusal = true;
  return out;
}

async function downloadApp(url, fileName) {
  const headers = {};
  if (bridge.token) headers.authorization = `Bearer ${bridge.token}`;
  const res = await fetch(url, { headers });
  if (!res.ok) throw await fileFetchError(res);
  const blob = await res.blob();
  const link = document.createElement("a");
  link.href = URL.createObjectURL(blob);
  // Nothing a file name cannot hold on Windows: a name taken from the
  // request ("Small toolbox: generate") carried a colon (K-933).
  link.download = String(fileName || "app.krate").replace(/[\\/:*?"<>|]+/g, " ").replace(/\s+/g, " ").trim() || "app.krate";
  document.body.appendChild(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
}

/* The current app's URL and name, from the session Studio is showing or
 * the last build this page watched. */
/* Does this computer already have Krate?
 *
 * A tab cannot find out. There is no way to ask the operating system what
 * opens a .krate, and probing for it would be both unreliable and rude. So
 * the person is asked once and the answer is kept, per browser.
 *
 * Kept in localStorage rather than the account on purpose: this is a fact
 * about the COMPUTER, not about the person. The same account on a work
 * laptop and a home desktop needs two different answers, and an account
 * round-trip would make Run it wait on the network for something the tab
 * can settle instantly.
 */
const HAS_KRATE_KEY = "krate.has.player.v1";
function hasKrateAlready() {
  try {
    return localStorage.getItem(HAS_KRATE_KEY) === "1";
  } catch (e) {
    // Storage blocked. Asking every time is annoying but honest; assuming
    // they have it would send them back to the silent double-click.
    return false;
  }
}
function rememberHasKrate() {
  try { localStorage.setItem(HAS_KRATE_KEY, "1"); } catch (e) {}
}

/* Which computer this is, for the one sentence that differs per system.
 * Same test as krate.tech/open, which is where both branches send people. */
function thisSystem() {
  const ua = navigator.userAgent || "";
  if (/Android|iPhone|iPad|iPod/.test(ua)) return "phone";
  // An iPad says "Macintosh" (Safari asks for the desktop site); its touch
  // points give it away, as the Player itself checks.
  if (/Macintosh/.test(ua) && (navigator.maxTouchPoints || 0) > 1) return "phone";
  if (/Windows/.test(ua)) return "windows";
  if (/Linux|X11/.test(ua) && !/Mac/.test(ua)) return "linux";
  if (/Mac/.test(ua)) return "mac";
  return "";
}

/* Ask, once, before handing over a file that may not open.
 *
 * The sheet lives in Studio's own markup so it looks like every other
 * sheet; the bridge only fills it in and wires the two answers, because
 * whether a tab can open an app is a browser fact and not Studio's.
 */
function askFirstRun(app) {
  const sheet = document.getElementById("firstRunSheet");
  if (!sheet) {
    // No sheet in this shell. Fall back to the old behaviour rather than
    // swallowing the press.
    downloadApp(app.url, app.name).catch(() => {});
    return;
  }
  // A phone opens the app here and nowhere else: the native player is for
  // Mac, Windows and Linux, so the other two answers would only send it
  // round in a circle.
  const phone = thisSystem() === "phone";
  for (const id of ["frHaveBtn", "frNeedBtn"]) {
    const btn = document.getElementById(id);
    if (btn) btn.hidden = phone;
  }
  const sub = document.getElementById("frSub");
  if (sub) {
    sub.textContent = phone
      ? "Open it right here, on this phone."
      : "Open it right here, or run it natively on your computer.";
  }
  const note = document.getElementById("frNote");
  if (note) note.textContent = "";
  sheet.dataset.appUrl = app.url;
  sheet.dataset.appName = app.name || "app.krate";
  sheet.classList.remove("hidden");
}

function currentWebApp(path, version) {
  let url = String(path || (bridge.jobResult && `${BUILDER}${bridge.jobResult.download}`) || "");
  let name = (bridge.jobResult && bridge.jobResult.name) ? `${bridge.jobResult.name}.krate` : "";
  if (!/^https?:/.test(url)) {
    // Nothing in memory: this tab did not do the build, or it was
    // reloaded. The sessions carry the same URL, so an app that is on
    // screen is never refused as "not made here" (K-366).
    const saved = localSessions()
      .filter((s) => s && s.result && /^https?:/.test(String(s.result.path || "")))
      .sort((a, b) => (b.updated || 0) - (a.updated || 0))[0];
    if (!saved) return null;
    url = String(saved.result.path);
    name = name || String(saved.result.name || "");
  }
  // An older version gets the version in its filename.
  //
  // Downloading v1, v2 and v3 gave three files called "Shopping list.krate",
  // which the browser silently renamed to (1) and (2) -- so a person with
  // three copies in their downloads folder had no way to tell which was
  // which, and the one they double-clicked was a coin toss.
  //
  // Only when a version is named AND it is not the one the page is showing:
  // the common case is one app with one name, and putting "v3" on that
  // would be noise.
  // A reopened session's app keeps its name: the URL alone downloaded as
  // "app.krate".
  if (!name) {
    const mine = localSessions().find((s) => s && s.result && String(s.result.path || "") === url);
    if (mine) name = String(mine.result.name || (mine.title ? `${mine.title}.krate` : ""));
  }
  const base = name || "app.krate";
  if (version && version > 1) {
    const dot = base.lastIndexOf(".krate");
    const stem = dot > 0 ? base.slice(0, dot) : base;
    return { url, name: `${stem} v${version}.krate` };
  }
  return { url, name: base };
}

/* Run, on a phone (2026-11-23).
 *
 * A person on an iPhone pressed Run on her finished app and nothing useful
 * happened. Run asked "Open it here?" in a sheet with that one answer, and
 * the answer opened an empty tab first -- the pop-up rule wants a new tab
 * opened inside the tap -- then put the app online from the tab left
 * behind. On a phone that tab is backgrounded the moment the new one
 * opens, and Safari pauses a background tab's work: the new tab sat on
 * about:blank. Nothing a person can do with that.
 *
 * So on a phone Run does it in place: one tap, a line saying it is getting
 * ready, the app put online unlisted (the same bytes always get the same
 * address, and nobody is mailed), and then this tab goes to the Player.
 * The way back is the browser's Back, which lands on this session with the
 * app showing (krate_return below). An app already put online opens at
 * once: its address is remembered per file. */
const RUN_URLS_KEY = "krate.run.urls.v1";
const RETURN_KEY = "krate_return";
function savedRunUrl(fileUrl) {
  try { return (JSON.parse(localStorage.getItem(RUN_URLS_KEY) || "{}") || {})[fileUrl] || ""; } catch (e) { return ""; }
}
function saveRunUrl(fileUrl, runUrl) {
  // Signed out in another tab: their app links are not written back (K-1559).
  if (personGone()) return;
  try {
    const all = JSON.parse(localStorage.getItem(RUN_URLS_KEY) || "{}") || {};
    all[fileUrl] = runUrl;
    // The newest forty: an address per version is plenty to remember.
    const keys = Object.keys(all);
    for (const k of keys.slice(0, Math.max(0, keys.length - 40))) delete all[k];
    localStorage.setItem(RUN_URLS_KEY, JSON.stringify(all));
  } catch (e) {}
}
async function runOnPhone(app) {
  let run = savedRunUrl(app.url);
  if (!run) {
    if (typeof toastish === "function") toastish("Opening your app…");
    let out;
    try {
      out = await publishWebApp({ path: app.url, name: app.name.replace(/\.krate$/, ""), unlisted: true, quiet: true }, bridge.token);
    } catch (err) {
      return refuse(`It could not be opened here just now: ${String((err && err.message) || err).replace(/[.\s]+$/, "")}. Try Run again in a moment.`);
    }
    const hash = String((out && (out.full_url || out.url)) || "").split("/").pop().split("?")[0];
    if (!/^[0-9a-f]{64}$/.test(hash)) return refuse("It could not be opened here just now. Try Run again in a moment.");
    run = `${HUB}/run/${hash}?via=studio`;
    saveRunUrl(app.url, run);
  }
  // Coming back with Back reopens this session on its app.
  try {
    const st = typeof state === "object" && state && state.session;
    if (st && st.id) sessionStorage.setItem(RETURN_KEY, JSON.stringify({ session: st.id, at: Date.now() }));
  } catch (e) {}
  location.assign(run);
  return "opened";
}
/* Back from the Player: the session it was run from, on its app. Safari
 * usually restores the page itself (back-forward cache); when it reloads
 * instead, this puts the person where they were. */
(function backFromRun() {
  let rec = null;
  try { rec = JSON.parse(sessionStorage.getItem(RETURN_KEY) || "null"); sessionStorage.removeItem(RETURN_KEY); } catch (e) {}
  if (!rec || !rec.session || Date.now() - (rec.at || 0) > 6 * 3600 * 1000) return;
  let tries = 0;
  const wait = setInterval(() => {
    if (++tries > 100) { clearInterval(wait); return; }
    if (typeof window.openSession !== "function") return;
    clearInterval(wait);
    const session = localSessions().find((x) => x && x.id === rec.session);
    if (!session) return;
    try { window.openSession(session); } catch (e) { return; }
    const appSide = document.querySelector('#viewSession .mob-switch [data-mob="app"]');
    if (appSide) setTimeout(() => appSide.click(), 50);
  }, 100);
})();

/* Publish an app the build service holds: the same door `krate publish`
 * uses, fed the same way. The hub wants the bundle bytes as the body and
 * the listing's words in headers -- the bridge used to post a JSON object
 * of file paths, which the hub read as a bundle and refused. The bytes are
 * fetched from the build service with the sign-in, then posted. A picture
 * of the app (the build's own shot, a data URL) goes up beside it the way
 * the CLI's --shot does. Resolves with the hub's whole answer: `url` is
 * the app's own link (IC-976), `full_url` this build's 64-hex address. */
async function publishWebApp({ path, name, description, shot, unlisted, quiet, listing } = {}, token) {
  const app = currentWebApp(path);
  if (!app) throw new Error("This app is not on the build service; publish it from Studio on your computer.");
  const headers = {};
  if (token) headers.authorization = `Bearer ${token}`;
  const got = await fetch(app.url, { headers });
  if (!got.ok) throw await fileFetchError(got);
  const bytes = await got.arrayBuffer();
  const publishHeaders = { ...headers, "content-type": "application/octet-stream" };
  const title = String(name || app.name.replace(/\.krate$/, "") || "").trim();
  // Percent-encoded, and said so: a header cannot carry "Mom’s" or "番茄钟"
  // as typed, and the browser refused to send the request at all (K-891).
  publishHeaders["x-krate-encoding"] = "uri";
  if (title) publishHeaders["x-krate-name"] = encodeURIComponent(title);
  if (description) {
    publishHeaders["x-krate-description"] = encodeURIComponent(Array.from(String(description)).slice(0, 500).join(""));
  }
  if (unlisted) publishHeaders["x-krate-unlisted"] = "1";
  // The declaration the person confirmed on the sheet (IC-1015).
  if (listing && typeof listing === "object") {
    publishHeaders["x-krate-listing"] = encodeURIComponent(JSON.stringify(listing).slice(0, 16000));
  }
  // Quiet: a publish that only opens the app in a tab, so nobody is mailed
  // that it is live. A query, not a header, so no preflight is needed.
  const res = await fetch(`${HUB}/publish${quiet ? "?quiet=1" : ""}`, { method: "POST", headers: publishHeaders, body: bytes });
  if (!res.ok) throw new Error((await res.text().catch(() => "")) || res.statusText);
  const out = await res.json();
  // The picture is a courtesy: a listing without one is still published.
  if (out.id && shot && /^data:image\/png;base64,/.test(String(shot))) {
    try {
      const png = Uint8Array.from(atob(String(shot).split(",")[1]), (c) => c.charCodeAt(0));
      await fetch(`${HUB}/shot/${out.id}`, { method: "POST", headers: { ...headers, "content-type": "image/png" }, body: png });
    } catch (e) {}
  }
  return out;
}

/* ---- an app's versions (IC-976) ---------------------------------------
 *
 * Publishing the same app again is its next version, behind one link. To
 * say "Publish update (v3)" before anything goes up, Studio asks the hub
 * for this person's app with the same manifest id, and which of its
 * versions this very file is. The id is the [app] table's own `id` line;
 * the file's sha256 is the number the hub files a version under. */
function manifestAppId(text) {
  let inApp = false;
  for (const raw of String(text || "").split(/\r?\n/)) {
    const t = raw.trim();
    if (t.startsWith("[")) { inApp = t === "[app]"; continue; }
    if (!inApp) continue;
    const m = t.match(/^id\s*=\s*"([^"]+)"/);
    if (m) return m[1].trim();
  }
  return null;
}

/* What the hub said about the app, with which version this file is
 * (`this_version`, null when it is not published yet) and the number a
 * publish would make it (`next`). The same shape the desktop answers. */
function withThisVersion(view, hash) {
  const history = Array.isArray(view && view.history) ? view.history : [];
  const mine = history.find((v) => v && v.hash === hash);
  const last = history.reduce((m, v) => Math.max(m, Number(v && v.n) || 0), 0);
  return { ...view, this_version: mine ? mine.n : null, next: last + 1 };
}

async function webAppVersions(path) {
  if (!bridge.token) return null;
  const app = currentWebApp(path);
  if (!app) return null;
  const got = await fetch(app.url, { headers: { authorization: `Bearer ${bridge.token}` } });
  if (!got.ok) return null;
  const bytes = new Uint8Array(await got.arrayBuffer());
  const entry = zipEntries(bytes).find((e) => e.name === "manifest.toml");
  const body = entry ? await zipRead(bytes, entry) : null;
  const id = body ? manifestAppId(new TextDecoder().decode(body)) : null;
  if (!id) return null;
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  const hash = [...digest].map((b) => b.toString(16).padStart(2, "0")).join("");
  try {
    return withThisVersion(await hub(`/lines?app=${encodeURIComponent(id)}`), hash);
  } catch (err) {
    // Not published yet, or a sign-in the hub no longer knows: no update.
    if (err && (err.status === 404 || err.status === 401)) return null;
    throw err;
  }
}

/* ---- the source, handed over ------------------------------------------
 *
 * Every .krate carries the Cargo project that made it -- Cargo.toml,
 * Cargo.lock, manifest.toml, src/ -- because a Krate app is meant to be
 * something you can keep and change, not a black box. On a desktop the
 * Source button opens that folder. In a browser it refused, which for a
 * developer audience is the difference between a toy and a tool.
 *
 * There is nothing to add server-side: the bytes are already on the build
 * service and the source is already inside them. This reads the archive in
 * the tab, pulls out the `source/` entries, and hands back a plain folder
 * as a zip.
 *
 * Enough of the zip format to list the central directory and inflate one
 * entry, mirroring cloud/worker/src/index.js so there is one shape to
 * learn. Deflate uses the browser's own DecompressionStream -- no library,
 * nothing to keep up to date.
 */
/* The publish screen (IC-1015): studio/ui/publish-screen.json, which the
 * sheet reads too; asked once. */
let publishScreenAsked = null;
function publishScreen() {
  if (!publishScreenAsked) {
    publishScreenAsked = fetch("publish-screen.json")
      .then((r) => (r.ok ? r.json() : Promise.reject(new Error(String(r.status)))))
      .catch((err) => { publishScreenAsked = null; throw err; });
  }
  return publishScreenAsked;
}
/* A permission's data line from the screen's table: the longest key that
 * matches wins, null means it touches no data, and one the table does not
 * know yet still reads as something ("Uses teleport.self"). */
function dataWords(screen, cap) {
  let best = null;
  for (const [key, line] of screen.data) {
    const hit = cap === key || (key.endsWith(".") && cap.startsWith(key)) || cap.startsWith(key + ":");
    if (hit && (!best || key.length > best[0].length)) best = [key, line];
  }
  if (best) return best[1];
  return screen.data_fallback.replace("{capability}", cap.split(":")[0]);
}

function zipU16(b, i) { return b[i] | (b[i + 1] << 8); }
function zipU32(b, i) { return (b[i] | (b[i + 1] << 8) | (b[i + 2] << 16) | (b[i + 3] << 24)) >>> 0; }

function zipEntries(bytes) {
  // EOCD: signature 06054b50, at least 22 bytes, comment up to 65535.
  const floor = Math.max(0, bytes.length - 22 - 65535);
  let eocd = -1;
  for (let i = bytes.length - 22; i >= floor; i -= 1) {
    if (bytes[i] === 0x50 && bytes[i + 1] === 0x4b && bytes[i + 2] === 0x05 && bytes[i + 3] === 0x06) {
      eocd = i;
      break;
    }
  }
  if (eocd < 0) return [];
  const count = zipU16(bytes, eocd + 10);
  let at = zipU32(bytes, eocd + 16);
  const out = [];
  const dec = new TextDecoder();
  for (let n = 0; n < count && at + 46 <= bytes.length; n += 1) {
    if (zipU32(bytes, at) !== 0x02014b50) break;
    const method = zipU16(bytes, at + 10);
    const compressed = zipU32(bytes, at + 20);
    const size = zipU32(bytes, at + 24);
    const nameLen = zipU16(bytes, at + 28);
    const extraLen = zipU16(bytes, at + 30);
    const commentLen = zipU16(bytes, at + 32);
    const local = zipU32(bytes, at + 42);
    out.push({
      name: dec.decode(bytes.subarray(at + 46, at + 46 + nameLen)),
      method, compressed, size, local,
    });
    at += 46 + nameLen + extraLen + commentLen;
  }
  return out;
}

/// The bytes of one entry, inflated when it is deflated. Returns null for
/// anything this reader does not understand rather than guessing.
async function zipRead(bytes, entry) {
  if (entry.local + 30 > bytes.length) return null;
  if (zipU32(bytes, entry.local) !== 0x04034b50) return null;
  const nameLen = zipU16(bytes, entry.local + 26);
  const extraLen = zipU16(bytes, entry.local + 28);
  const from = entry.local + 30 + nameLen + extraLen;
  const raw = bytes.subarray(from, from + (entry.method === 0 ? entry.size : entry.compressed));
  if (entry.method === 0) return raw;
  if (entry.method !== 8) return null;
  const stream = new Blob([raw]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
  return new Uint8Array(await new Response(stream).arrayBuffer());
}

/// A minimal STORED zip, written by hand.
///
/// Stored, not deflated: source files are small, the saving is irrelevant
/// next to the .krate they came from, and a compressor here would be a
/// second implementation of something the platform only gives us one
/// direction of.
function zipWrite(files) {
  const enc = new TextEncoder();
  const chunks = [];
  const central = [];
  let offset = 0;
  // CRC-32, the one piece a zip cannot be written without.
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n += 1) {
    let c = n;
    for (let k = 0; k < 8; k += 1) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    table[n] = c >>> 0;
  }
  const crc32 = (buf) => {
    let c = 0xffffffff;
    for (let i = 0; i < buf.length; i += 1) c = table[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const put32 = (view, at, v) => { view.setUint32(at, v, true); };
  const put16 = (view, at, v) => { view.setUint16(at, v, true); };

  for (const [name, body] of files) {
    const nameBytes = enc.encode(name);
    const crc = crc32(body);
    const local = new Uint8Array(30 + nameBytes.length);
    const lv = new DataView(local.buffer);
    put32(lv, 0, 0x04034b50);
    put16(lv, 4, 20);          // version needed
    put16(lv, 8, 0);           // stored
    put32(lv, 14, crc);
    put32(lv, 18, body.length);
    put32(lv, 22, body.length);
    put16(lv, 26, nameBytes.length);
    local.set(nameBytes, 30);
    chunks.push(local, body);

    const dir = new Uint8Array(46 + nameBytes.length);
    const dv = new DataView(dir.buffer);
    put32(dv, 0, 0x02014b50);
    put16(dv, 4, 20);
    put16(dv, 6, 20);
    put16(dv, 10, 0);
    put32(dv, 16, crc);
    put32(dv, 20, body.length);
    put32(dv, 24, body.length);
    put16(dv, 28, nameBytes.length);
    put32(dv, 42, offset);
    dir.set(nameBytes, 46);
    central.push(dir);
    offset += local.length + body.length;
  }

  let centralSize = 0;
  for (const d of central) centralSize += d.length;
  const end = new Uint8Array(22);
  const ev = new DataView(end.buffer);
  put32(ev, 0, 0x06054b50);
  put16(ev, 8, central.length);
  put16(ev, 10, central.length);
  put32(ev, 12, centralSize);
  put32(ev, 16, offset);
  return new Blob([...chunks, ...central, end], { type: "application/zip" });
}

/* The Cargo project inside an app, as a download. */
async function downloadSource(path, appName) {
  const app = currentWebApp(path);
  if (!app) throw new Error("This app was not made here, so its source is not here either.");
  const headers = {};
  if (bridge.token) headers.authorization = `Bearer ${bridge.token}`;
  const res = await fetch(app.url, { headers });
  if (!res.ok) throw await fileFetchError(res);
  const bytes = new Uint8Array(await res.arrayBuffer());

  const wanted = zipEntries(bytes).filter((e) => e.name.startsWith("source/") && !e.name.endsWith("/"));
  if (!wanted.length) throw new Error("this app does not carry its source");
  const files = [];
  for (const entry of wanted) {
    const body = await zipRead(bytes, entry);
    // An entry this reader cannot inflate is skipped, not guessed at: a
    // source folder missing one file is worth having and saying so; a
    // folder with one corrupt file in it is not.
    if (body) files.push([entry.name.slice("source/".length), body]);
  }
  if (!files.length) throw new Error("this app's source could not be read");

  const stem = (appName || "app").replace(/\.krate$/, "").replace(/[^a-z0-9]+/gi, "-").toLowerCase();
  const link = document.createElement("a");
  link.href = URL.createObjectURL(zipWrite(files));
  link.download = `${stem}-source.zip`;
  document.body.appendChild(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
  return files.length;
}

/* What a .krate holds, for Studio's Files and Code tabs: every entry with
 * its size, and the text of the source files. The same answer the desktop
 * gives, read from the same zip. */
const CONTENTS_TEXT_LIMIT = 512 * 1024;
async function appContentsOf(path) {
  const app = currentWebApp(path);
  if (!app) throw new Error("This app was not made here, so its files are not here either.");
  const headers = {};
  if (bridge.token) headers.authorization = `Bearer ${bridge.token}`;
  const res = await fetch(app.url, { headers });
  if (!res.ok) throw await fileFetchError(res);
  const bytes = new Uint8Array(await res.arrayBuffer());
  const dec = new TextDecoder("utf-8", { fatal: true });
  const out = [];
  for (const entry of zipEntries(bytes)) {
    const item = { name: entry.name, size: entry.size };
    if (entry.name.startsWith("source/") && !entry.name.endsWith("/") && entry.size <= CONTENTS_TEXT_LIMIT) {
      const body = await zipRead(bytes, entry);
      // Text only: a file that is not UTF-8 is listed, never shown as noise.
      if (body) { try { item.text = dec.decode(body); } catch (e) {} }
    }
    out.push(item);
  }
  return out;
}

/* What this browser keeps of Studio's settings: only "Make an icon for new
 * apps" (IC-1017), on unless turned off. */
function webSettings() {
  let v = null;
  try { v = localStorage.getItem("krate-ai-icon"); } catch (e) {}
  return { ai_icon: v !== "0" };
}

/* Icons changed on this page, by build id, so a card drawn before the
 * session saves shows the new one. */
const webIcons = new Map();

/* Ask the build service to change an app's icon, and answer as the desktop
 * does: { own, icon }. */
async function webIcon(path, body) {
  const id = jobIdOf(path);
  if (!id) return refuse("This app was not made on this page, so its icon is changed in Studio on your computer.");
  const answer = await builder(`/build/${id}/icon`, { method: "POST", body: JSON.stringify(body) });
  const icon = answer && answer.own ? String(answer.icon || "") : "";
  webIcons.set(id, icon);
  return { own: Boolean(icon), icon };
}

/* The build id inside an app's URL, `${BUILDER}/build/<id>/file`. */
function jobIdOf(path) {
  const m = String(path || "").match(/\/build\/([0-9a-f]{32})\/file$/);
  return m ? m[1] : null;
}

/* Watch one job on the build service until it ends, feeding Studio's own
 * build card as it goes and resolving with the shape `create_app` returns
 * on a desktop. Studio's UI drives its stages by reading the engine's
 * lines (`onEngineLine`, the same handler the desktop feeds from its
 * "engine-line" event), so feeding it those lines makes the same card
 * move the same way; the shot goes through the door the desktop's
 * "build-shot" event uses. */
/* The build this tab is watching, written down.
 *
 * `bridge.job` is memory, so a refresh lost it -- and with it the only
 * handle on a build that was still running on the service. The person came
 * back to Home with an empty thread, no "making now" bar, and no way to
 * reach the app they had waited for. It was still being built and still
 * counted against their allowance; they simply could not see it.
 *
 * Stored per session so reopening the right one picks it back up, and
 * cleared the moment the job settles.
 */
const RUNNING_KEY = "krate.web.running.v1";
function rememberRunningJob(jobId, sessionId, request) {
  // Signed out in another tab: their build is not written back (K-1559).
  if (personGone()) return;
  try {
    localStorage.setItem(RUNNING_KEY, JSON.stringify({
      job: jobId, session: sessionId || "", request: request || "", at: Date.now(),
    }));
  } catch (e) {}
}
function forgetRunningJob() {
  try { localStorage.removeItem(RUNNING_KEY); } catch (e) {}
}
function runningJob() {
  try {
    const raw = localStorage.getItem(RUNNING_KEY);
    if (!raw) return null;
    const rec = JSON.parse(raw);
    // The job id must be a STRING. An object here became
    // `/build/[object Object]` in a real request; the builder answers 404,
    // so it cost a wasted round trip on every page load rather than
    // anything worse, but a request built from a shape nobody checked is
    // not a request worth sending.
    if (!rec || typeof rec.job !== "string" || !rec.job) return null;
    // A build that cannot still be running is not worth reattaching to. The
    // service drops a job long before this; the point is only to stop an
    // ancient record making the page chase something that is gone.
    //
    // `at` is validated as a NUMBER first, because Number("yesterday") is
    // NaN and every NaN comparison is false -- so a non-numeric timestamp
    // made the record immortal and the page chased it forever, on every
    // load, with no way to clear it.
    const at = Number(rec.at);
    if (!Number.isFinite(at) || at <= 0) {
      forgetRunningJob();
      return null;
    }
    if (Date.now() - at > 60 * 60 * 1000) {
      forgetRunningJob();
      return null;
    }
    return rec;
  } catch (e) {
    return null;
  }
}

/* A finished job, in the desktop's own result shape. */
function resultFromJob(job) {
  return {
    path: `${BUILDER}${job.result.download}`,
    name: `${job.result.name}.krate`,
    size: job.result.size,
    asks: job.result.asks || [],
    shot: job.result.shot || "",
    // The app's own icon (IC-1017); empty when it wears the Krate icon.
    icon: job.result.icon_own ? job.result.icon || "" : "",
    // The build service's request verdict, in the desktop's own
    // field names, so the one done card reads both.
    verdict: job.result.verdict || null,
    verdict_detail: job.result.verdict_detail || null,
    // Made on the web: the desktop fetches the file from this URL
    // with the same sign-in before it opens or changes the app.
    web: true,
  };
}

/* Session times are SECONDS, as Studio writes them (app.js persistSession).
 * This file wrote milliseconds in two places, so a session it touched
 * looked a thousand times newer than any other: it sat at the top of the
 * list forever, "just now" forever, and -- because the list keeps whichever
 * copy is newer -- every later save of it from Studio lost to the stale
 * copy, so a rename or a new message vanished on the next refresh (K-938).
 * Written in seconds now, and anything already stored in milliseconds is
 * read as seconds. */
function nowSecs() { return Math.floor(Date.now() / 1000); }
function toSecs(v) {
  const n = Number(v) || 0;
  return n > 1e11 ? Math.floor(n / 1000) : n;
}
function inSeconds(s) {
  if (!s || typeof s !== "object") return s;
  return { ...s, updated: toSecs(s.updated), created: toSecs(s.created) };
}

/* Put a finished app into its session, so the wall's promise ("this
 * session is waiting in Studio") is kept with the file, not only the
 * sentence they typed. Updated in place: what Studio's UI wrote there
 * (messages, the build count, the plan) stays, and only the result is new. */
function saveResultToSession(sessionId, request, result) {
  if (!sessionId) return;
  const existing = localSessions().find((s) => s && s.id === sessionId);
  const saved = existing
    ? { ...existing, updated: nowSecs(), result }
    : {
      id: sessionId,
      title: Array.from(request || "").slice(0, 80).join(""),
      created: nowSecs(),
      updated: nowSecs(),
      messages: [
        { who: "YOU", body: request || "" },
        { who: "KRATE", body: `Made ${result.name} (${result.size}).` },
      ],
      result,
    };
  COMMANDS.session_save({ session: saved }).catch(() => {});
}

/* Is this failure the build's answer, or only the way to it?
 *
 * 401/403/404 are the service saying no -- the job is not yours or not
 * there -- and nothing will change by asking again. Everything else (no
 * network, a 502 from the proxy, a 429, a restart in progress) is the road,
 * not the destination. The build carries on on the server regardless, so
 * giving up on a blip used to lose an app that was made and counted: the
 * free one, with "Try again" then refusing it as already made (K-886). */
function isFinalPollError(err) {
  return err && (err.status === 401 || err.status === 403 || err.status === 404);
}
/* How long to keep reconnecting before saying so. The record is kept even
 * then, so reopening the page still picks the build up. */
const POLL_GIVE_UP_MS = 10 * 60 * 1000;

function watchJob(jobId, request, sessionId) {
  bridge.job = jobId;
  bridge.jobResult = null;
  rememberRunningJob(jobId, sessionId, request);
  let lastLine = "";
  let lastShot = "";
  let inFlight = false;
  let failingSince = 0;
  return new Promise((resolve, reject) => {
    // Stop settles this promise too. It only cleared the poll, so the build
    // that was stopped stayed pending for ever, and anything waiting on it
    // waited with it (K-996).
    bridge.stopWatch = () => { clearInterval(bridge.poll); forgetRunningJob(); reject(new Error("stopped")); };
    const tick = async () => {
      // One question at a time: on a hanging network, ticks every 1.5 s
      // would otherwise pile up behind each other.
      if (inFlight) return;
      inFlight = true;
      let job;
      try {
        job = await builder(`/build/${jobId}`);
      } catch (err) {
        inFlight = false;
        // The sign-in ran out while the build kept going on the service: the
        // job is kept, so signing in again picks it back up where it is.
        // It said "Your AI is not signed in" and offered no sign-in.
        if (err && err.status === 401) {
          clearInterval(bridge.poll);
          // Kept on purpose: the record is how the build is picked up again.
          bridge.token = null;
          try { localStorage.removeItem(TOKEN_KEY); } catch (e) {}
          try { goSignIn(""); } catch (e) {}
          const out = new Error("Your sign-in ran out. Sign in again and this build carries on where it is.");
          out.refusal = true;
          return reject(out);
        }
        if (isFinalPollError(err)) {
          clearInterval(bridge.poll);
          forgetRunningJob();
          if (err && err.status === 404) {
            const gone = new Error("The build service no longer has this build. Press Try again to make it again.");
            gone.plain = true;
            return reject(gone);
          }
          return reject(err);
        }
        if (!failingSince) {
          failingSince = Date.now();
          if (typeof window.onEngineLine === "function") {
            window.onEngineLine("The connection to the build dropped. It is still being made; reconnecting...");
          }
        }
        if (Date.now() - failingSince > POLL_GIVE_UP_MS) {
          clearInterval(bridge.poll);
          // Kept on purpose: reopening the page reattaches to it.
          return reject(withStatus(new Error(
            "Lost touch with the build service. Your app may still finish: reopen this page and it picks the build back up."), 0));
        }
        return;
      }
      inFlight = false;
      failingSince = 0;
      if (job.line && job.line !== lastLine && typeof window.onEngineLine === "function") {
        lastLine = job.line;
        window.onEngineLine(job.line);
      }
      if (job.shot && job.shot !== lastShot && typeof window.onBuildShot === "function") {
        lastShot = job.shot;
        window.onBuildShot(job.shot);
      }
      if (job.state === "done") {
        clearInterval(bridge.poll);
        forgetRunningJob();
        bridge.jobResult = job.result;
        const result = resultFromJob(job);
        saveResultToSession(sessionId, request, result);
        return resolve(result);
      }
      if (job.state === "failed" || job.state === "stopped" || job.state === "expired") {
        clearInterval(bridge.poll);
        forgetRunningJob();
        // A failed build carries the engine's log, which Studio reads. A
        // build the SERVICE ended says so in its own sentence, kept whole.
        if (job.state === "failed") {
          const failed = new Error(job.error || "that build stopped");
          // The service's last readable lines, for Details (K-1535): this
          // tab heard only the ones its polls happened to catch.
          if (Array.isArray(job.tail)) failed.tail = job.tail.filter((l) => typeof l === "string");
          return reject(failed);
        }
        const said = new Error(job.error || (job.state === "expired"
          ? "The build service ended this build before it finished. Press Try again to make it again."
          : "The build service stopped this build. Press Try again to make it again."));
        said.plain = true;
        return reject(said);
      }
    };
    bridge.poll = setInterval(tick, 1500);
    tick();
  });
}


/* ---- an organisation's apps, made here (G5 and G6) -----------------------
 *
 * /app/?org=<slug> is the console's New app page opening Studio for one
 * organisation. The slug is kept for this tab (it survives the sign-in
 * round trip) and only ever ORDERS things: the Send menu offers that
 * organisation first, and a spreadsheet start keeps its records as that
 * organisation's team data. It never sends, builds or signs anything by
 * itself -- nothing a link says starts work (K-885). /app/?start=sheet
 * opens "Start from a spreadsheet" once, with nothing chosen yet.
 */
const ORG_PICK_KEY = "krate_org_pick";
const SHEET_START_KEY = "krate_start_sheet";
/// Who may send an app to an organisation: the hub's role matrix,
/// `candidate.publish` (cloud/worker/src/org.js, docs/landing/kit/org.js).
const ORG_SENDERS = ["owner", "developer"];
try {
  const asked = new URLSearchParams(location.search);
  const pick = String(asked.get("org") || "").trim().toLowerCase();
  if (/^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/.test(pick)) sessionStorage.setItem(ORG_PICK_KEY, pick);
  if (asked.get("start") === "sheet") sessionStorage.setItem(SHEET_START_KEY, "1");
} catch (e) {}
/// #like=<app name> or #idea=<words>, from a shared app's Make your own on
/// hub.krate.tech: Home's box starts with them and nothing is sent until
/// the person presses go (K-885). In the fragment so the words never reach
/// a server log; kept for this tab, read once, and taken off the address.
const START_WORDS_KEY = "krate_start_words";
try {
  const frag = new URLSearchParams(location.hash.slice(1));
  if (frag.has("like") || frag.has("idea")) {
    const clean = (v, most) => String(v || "").replace(/[\u0000-\u001f\u007f]+/g, " ").replace(/\s+/g, " ").trim().slice(0, most);
    const idea = clean(frag.get("idea"), 400);
    const like = clean(frag.get("like"), 60);
    const words = idea || (like ? `An app like ${like} that ` : "");
    if (words) sessionStorage.setItem(START_WORDS_KEY, words);
    history.replaceState(history.state, "", location.pathname + location.search);
  }
} catch (e) {}
window.krStartWords = () => {
  try {
    const words = sessionStorage.getItem(START_WORDS_KEY) || "";
    sessionStorage.removeItem(START_WORDS_KEY);
    return words;
  } catch (e) { return ""; }
};
window.krOrgPick = () => {
  try { return sessionStorage.getItem(ORG_PICK_KEY) || null; } catch (e) { return null; }
};
window.krStartSheet = () => {
  try {
    const due = sessionStorage.getItem(SHEET_START_KEY) === "1";
    if (due) sessionStorage.removeItem(SHEET_START_KEY);
    return due;
  } catch (e) { return false; }
};

/// One of the site's own scripts (/kit/...), loaded the first time a
/// command needs it: the organisation's signing in this tab, and the
/// spreadsheet reader. Same origin, nothing from anywhere else.
const siteKits = {};
function loadSiteKit(file, global) {
  if (window[global]) return Promise.resolve(window[global]);
  if (!siteKits[file]) {
    siteKits[file] = new Promise((resolve, reject) => {
      const tag = document.createElement("script");
      tag.src = `/kit/${file}`;
      tag.async = true;
      tag.onload = () => (window[global] ? resolve(window[global]) : reject(refusal("This part of Studio did not load. Reload the page and try again.")));
      tag.onerror = () => {
        delete siteKits[file];
        reject(refusal("This part of Studio did not load. Check the connection and try again."));
      };
      document.head.appendChild(tag);
    });
  }
  return siteKits[file];
}

/// "Alice", "Alice or Bob", "Alice and 2 others".
function orgNames(list) {
  const names = (list || []).map(String).filter(Boolean);
  if (!names.length) return "";
  if (names.length === 1) return names[0];
  if (names.length === 2) return `${names[0]} or ${names[1]}`;
  return `${names[0]} and ${names.length - 1} others`;
}
function sentence(text) {
  const t = String(text || "").trim().replace(/[.\s]+$/, "");
  return t ? t[0].toUpperCase() + t.slice(1) + "." : "";
}

/// What Studio shows for an answer from KrateOrgDevice.publish, in the
/// shape the desktop's send_to_org gives: {org, state, words, digest, url,
/// waiting_url}. A developer's console has My apps, an owner's Approvals.
function orgSendAnswer(out, slug, orgName, role) {
  const consoleAt = (tab) => `https://krate.tech/org/?o=${encodeURIComponent(slug)}&tab=${tab}`;
  if (out.state === "waiting-for-publisher") {
    const p = out.publisher || {};
    const can = orgNames(p.can_sign);
    // Whole sentences: Studio says them alone, then adds its own.
    const words = p.by_hand && p.state === "waiting"
      ? `${orgName} approves new publishers by hand: an owner or admin says yes once, in People.`
      : can
        ? `Waiting for ${can} to approve you as a publisher. It happens by itself when one of them opens Krate or the ${orgName} console.`
        : `Waiting for an owner of ${orgName} to open Krate or the ${orgName} console, which approves you as a publisher by itself.`;
    return { org: slug, state: "waiting-for-publisher", words, waiting_url: consoleAt("home") };
  }
  if (out.state === "released") {
    return { org: slug, state: "released", words: `Released. Everyone in ${orgName} can use it now`, digest: out.digest, url: out.url || null, waiting_url: consoleAt(role === "developer" ? "myapps" : "releases") };
  }
  return { org: slug, state: "waiting-for-approval", words: "It waits for a second person to approve it", digest: out.digest, waiting_url: consoleAt(role === "developer" ? "myapps" : "waiting") };
}

/// A refusal on the way to the organisation, in words that say what to do.
function orgSendWords(err, orgName, appName) {
  const reason = err && err.reason;
  if (reason === "offline") return "Could not reach Krate, so nothing was sent. Check the connection and send it again.";
  if (reason === "role-cannot") return `You cannot send apps to ${orgName}. An owner of ${orgName} can make you a developer in People.`;
  if (reason === "removed" || reason === "not-a-member") return `You are not in ${orgName} any more, so nothing was sent.`;
  if (err && (err.status === 401 || reason === "not-signed-in")) return "Your sign-in ran out, so nothing was sent. Sign in again and send it.";
  if (err && err.status === 413) return `${appName || "This app"} is larger than ${orgName} takes from a browser. Send it from Krate Studio on your computer.`;
  return sentence(err && err.message) || `${orgName} did not take it. Try again in a minute.`;
}

/* The spreadsheet chosen in this tab: its sheets, which one is in use, and
 * the whole table, kept here. Studio gets the columns and the first rows;
 * the full sheet only ever leaves as the app's asset (an attachment). */
const sheetChosen = { file: "", sheets: [], index: 0, table: null };
const SHEET_SAMPLE = 5;

/// One file from the browser's picker, or null when it was cancelled.
function pickOneFile(accept) {
  return new Promise((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = accept;
    input.style.display = "none";
    document.body.appendChild(input);
    let settled = false;
    const done = (file) => {
      if (settled) return;
      settled = true;
      try { input.remove(); } catch (e) {}
      resolve(file);
    };
    window.addEventListener("focus", () => { setTimeout(() => done(null), 400); }, { once: true });
    input.addEventListener("change", () => done((input.files && input.files[0]) || null));
    input.click();
  });
}

/// What Studio draws for the sheet in use: its columns with their kinds,
/// the first rows, how many there are, and the refusal when it is not one
/// Krate starts from.
function sheetSummary(K) {
  const sheet = sheetChosen.sheets[sheetChosen.index] || { name: "", rows: [] };
  const t = K.table(sheet.rows);
  sheetChosen.table = t;
  const problem = K.check(t, sheetChosen.sheets.length > 1 ? `The sheet "${sheet.name}"` : sheetChosen.file);
  const stem = sheetChosen.file.replace(/\.[^.]+$/, "").replace(/[_-]+/g, " ").trim();
  return {
    file: sheetChosen.file,
    sheets: sheetChosen.sheets.map((s) => s.name),
    sheet: sheetChosen.index,
    rows: t.rows.length,
    columns: t.columns,
    sample: t.rows.slice(0, SHEET_SAMPLE),
    problem: problem ? problem.message : null,
    name: stem ? stem[0].toUpperCase() + stem.slice(1) : "",
  };
}

function utf8Base64(text) {
  const bytes = new TextEncoder().encode(text);
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

/* The company connections a request names (SMART-FIXES 4). A developer
 * who asks for "an app that lists our open jira tickets" in an
 * organisation with a `jira` connection gets that connection handed to the
 * build as a file: how to declare it, its address, what it allows, and the
 * operations its API's description lists, so the AI writes calls against
 * the real API instead of guessing. Read from the hub by whoever may see
 * connections (the role matrix's connection.view); a request naming none,
 * or someone in no organisation, sends nothing extra. The list is kept
 * five minutes; each connection's API is read fresh for the build. */
const CONNECTION_VIEWERS = ["owner", "admin", "developer", "reviewer"];
const CONNECTION_FILES = 3;
/// The build service takes at most this many attachments (cloud/builder).
const BUILD_ATTACHMENTS = 6;
const knownConnections = { at: 0, list: null };
async function connectionsNamed(text) {
  if (!bridge.token || !text) return [];
  if (!knownConnections.list || Date.now() - knownConnections.at > 5 * 60 * 1000) {
    let orgs = [];
    try {
      const l = await hub("/orgs");
      orgs = (Array.isArray(l) ? l : (l && Array.isArray(l.orgs) ? l.orgs : []))
        .filter((o) => o && o.slug && CONNECTION_VIEWERS.includes(o.role));
    } catch (e) {
      return [];
    }
    const found = [];
    for (const o of orgs.slice(0, 10)) {
      try {
        const r = await hub(`/orgs/${encodeURIComponent(o.slug)}/connections`);
        for (const c of (r && r.connections) || []) found.push({ slug: String(o.slug), org: String(o.name || o.slug), name: String(c.name) });
      } catch (e) {}
    }
    knownConnections.list = found;
    knownConnections.at = Date.now();
  }
  const words = String(text).toLowerCase();
  return knownConnections.list
    .filter((c) => /^[a-z][a-z0-9-]{1,38}$/.test(c.name) && new RegExp(`(^|[^a-z0-9-])${c.name}([^a-z0-9-]|$)`).test(words))
    .slice(0, CONNECTION_FILES);
}
/// The attachments a build sends, with a file for each connection named.
async function withConnections(text, names) {
  const out = (names || []).slice();
  let named = [];
  try { named = await connectionsNamed(text); } catch (e) { return out; }
  if (!named.length) return out;
  let C;
  try { C = await loadSiteKit("connect.js", "KrateConnect"); } catch (e) { return out; }
  for (const c of named) {
    if (out.length >= BUILD_ATTACHMENTS) break;
    try {
      const full = await hub(`/orgs/${encodeURIComponent(c.slug)}/connections/${encodeURIComponent(c.name)}/api`);
      const file = `connection-${c.name}.md`;
      attached.set(file, { name: file, type: "text/markdown", bytes: utf8Base64(C.contextText(full, c.org)) });
      if (!out.includes(file)) out.push(file);
    } catch (e) {}
  }
  return out;
}

const COMMANDS = {
  /* ---- who they are ---------------------------------------------------- */

  async account_status() {
    if (!bridge.token) return { signed_in: false };
    try {
      bridge.me = await hub("/me");
    } catch (e) {
      // Only a refusal means the session is over. A hub that did not
      // answer at all used to sign the person out too, so a slow
      // connection cost them their account for no reason.
      if (e && (e.status === 401 || e.status === 403)) {
        bridge.token = null;
        try { localStorage.removeItem(TOKEN_KEY); } catch (e2) {}
        // Signed out now, quietly: the sign-in comes right after the first
        // send (F-307), as the popup over the Studio, with the words kept.
        // It used to leave for the sign-in page before anything was asked.
        return { signed_in: false };
      }
      return { signed_in: false, offline: true };
    }
    // A key pasted before signing in now has an account to live in.
    await flushStash();
    const u = bridge.me.user || {};
    await claimForThisAccount(u);
    // free_apps: one, unless the desk gave this person more (a counted grant).
    return { signed_in: true, login: u.login, name: u.name, avatar_url: u.avatar_url, email: u.email, free_apps: Number(bridge.me.free_apps) || 1 };
  },

  /* ---- your own AI ------------------------------------------------------
   *
   * Studio's key sheet is already built and already speaks these three
   * commands; on a desktop they reach the OS keychain. A browser has no
   * keychain, so the hub holds the key instead -- encrypted, and never
   * handed back to this page. What comes back is whether a key is set and
   * its last four characters, which is enough to recognise it.
   *
   * The bargain: Krate pays for the first app in a tab. After that, bring a
   * key and keep building here, or move to Studio where your own AI is
   * already installed.
   */
  async api_keys() {
    if (!bridge.token) {
      // No account yet, so no list from the hub -- but the pane still
      // needs a field, or "Paste a key" is a heading over nothing (K-781).
      // The row is the vendor the build service runs on.
      const h = await builderHealth();
      const vendor = API_VENDOR_LABEL[h && h.agent] ? h.agent : "anthropic";
      const stash = stashedKey();
      const kept = Boolean(stash && stash.vendor === vendor);
      bridge.ownKey = kept;
      return [{
        vendor,
        label: API_VENDOR_LABEL[vendor],
        set: kept,
        where_kept: kept
          ? `kept in this tab until you sign in, ends ${stash.key.slice(-4)}`
          : "",
        from_env: false,
      }];
    }
    const out = await hub("/keys");
    // Builds here run on the build service's one AI (its /health names it),
    // and only that vendor's key is ever asked for. The hub lists every
    // vendor it can keep, so an OpenAI key could be pasted here and was
    // answered "Your builds here now run on your key" while every build
    // still ran on ours, and counted against the free app (K-1544). Only
    // the build service's vendor is offered; another vendor's key already
    // saved stays listed, to be removed, saying it is not used here.
    const h = await builderHealth();
    const runsOn = API_VENDOR_LABEL[h && h.agent] ? h.agent : "anthropic";
    const keys = (out.keys || [])
      .filter((k) => k.vendor === runsOn || k.set)
      .map((k) => ({
        vendor: k.vendor,
        label: k.label,
        set: Boolean(k.set),
        // Studio shows this where the desktop shows "macOS keychain".
        where_kept: !k.set ? ""
          : k.vendor === runsOn ? `saved to your account${k.tail ? `, ends ${k.tail}` : ""}`
          : `saved, not used here: builds on krate.tech run on ${API_VENDOR_LABEL[runsOn]}`,
        from_env: false,
      }));
    bridge.ownKey = keys.some((k) => k.set && k.vendor === runsOn);
    return keys;
  },

  async api_key_set({ vendor, key } = {}) {
    // Shaped like a key, before it is kept anywhere.
    //
    // Any string at all was accepted -- "not-a-real-key-123" was stored
    // and reported as saved -- and the person only found out when a build
    // failed on the paid path, minutes later, with the vendor's own error.
    // A typo caught here costs a sentence; caught there it costs a build
    // (K-812). Only the prefix and a plausible length are checked: the
    // vendor is the judge of whether a key is real, and a client that
    // guesses harder than this would reject good keys on the day a vendor
    // changes its format.
    const raw = String(key || "").trim();
    const shape = { anthropic: "sk-ant-", openai: "sk-" }[vendor];
    if (!raw) return refuse("Paste the key first.");
    if (shape && !raw.startsWith(shape)) {
      return refuse(
        `An ${vendor === "anthropic" ? "Anthropic" : "OpenAI"} key starts with ` +
        `"${shape}". Check you copied the whole thing.`,
      );
    }
    if (raw.length < 20) return refuse("That looks too short to be a key. Copy the whole thing.");
    // Only the key builds here spend is kept: another vendor's would be
    // saved and never used (K-1544).
    const h = await builderHealth();
    const runsOn = API_VENDOR_LABEL[h && h.agent] ? h.agent : "anthropic";
    if (vendor !== runsOn) {
      return refuse(
        `Builds on krate.tech run on ${API_VENDOR_LABEL[runsOn]}, so only that key is used here. ` +
        `Krate Studio on your computer works with ${API_VENDOR_LABEL[vendor] || "other"} keys.`,
      );
    }
    key = raw;
    if (!bridge.token) {
      // Held in this tab until the sign-in every build needs;
      // account_status moves it to the hub then. Never sent anywhere else.
      stashKey(vendor, key);
      bridge.ownKey = true;
      return "Kept in this tab. Sign in, and your builds here run on your key.";
    }
    await hub("/keys", { method: "POST", body: JSON.stringify({ vendor, key }) });
    bridge.ownKey = true;
    return "Saved. Your builds here now run on your key.";
  },

  async api_key_forget({ vendor } = {}) {
    if (!bridge.token) {
      clearStash();
      bridge.ownKey = false;
      return "Removed.";
    }
    await hub("/keys/forget", { method: "POST", body: JSON.stringify({ vendor }) });
    bridge.ownKey = false;
    return "Removed.";
  },

  /* What the builds have cost, from the engine's own token counts. Two
   * buckets because they are different money: what Krate funded, and what
   * came off your own key. */
  async spend_report() {
    if (!bridge.token) return { builds: 0, total: { own: 0, krate: 0 }, recent: [] };
    return hub("/spend");
  },

  async me_info() {
    if (!bridge.me) await COMMANDS.account_status();
    return bridge.me || {};
  },

  /* Ways to sign in (IC-996): the account's GitHub, Google, Apple and
   * email sign-ins. Adding one happens on the account page, where the
   * provider comes back to; this lists and removes. */
  async sign_ins() {
    if (!bridge.token) throw new Error("Sign in first.");
    return hub("/me/sign-ins");
  },

  async sign_in_remove({ kind, id } = {}) {
    try {
      return await hub(`/me/sign-ins/${encodeURIComponent(kind)}/${encodeURIComponent(id || "-")}`, { method: "DELETE" });
    } catch (err) {
      let words = String((err && err.message) || err || "");
      try { words = JSON.parse(words).message || words; } catch (e) {}
      throw new Error(words || "That did not remove it. Try again.");
    }
  },

  login_browser() {
    // The site's own sign-in, which knows how to come back here: /login
    // remembers `next` and /login/done honours it. Whatever is in the box
    // goes along and comes back.
    return goSignIn();
  },

  account_login() {
    return COMMANDS.login_browser();
  },

  async account_logout() {
    // The hub first, while the token is still known (K-1552).
    await endThisSignIn();
    bridge.token = null;
    bridge.me = null;
    try { localStorage.removeItem(TOKEN_KEY); } catch (e) {}
    // Their conversations, a key they pasted and the rest go with them
    // (K-1542); the free-app count for this browser stays.
    forgetThePerson();
  },

  /* ---- the free app ----------------------------------------------------- */

  async plan_makes() {
    try {
      const out = await hub("/plan/get", {
        method: "POST",
        body: JSON.stringify({ device: deviceId() }),
      });
      // A record, not a bare number. This returned `out.n || 0`, and the
      // desktop returned {month, n} -- two shells answering one command in
      // two shapes, which has already cost one bug (the UI read `rec.n` on
      // a number, got undefined, and wrote a zero over a real count).
      //
      // The record is what carries `machine`: how much of the count belongs
      // to this device rather than this person, which is the only thing
      // that can explain a free app spent before they made anything
      // (K-807). A bare number cannot say it, and this is the web path,
      // where the device wall actually bites.
      return { n: Number(out && out.n) || 0, machine: Number(out && out.machine) || 0 };
    } catch (e) { return { n: 0, machine: 0 }; }
  },

  async plan_count_make() {
    // Counting is the builder's job, not the browser's -- a page that
    // counts its own makes is a page anyone can edit. This only reads back
    // what the server already recorded.
    return COMMANDS.plan_makes();
  },

  /* ---- making ----------------------------------------------------------
   * The one command that needed a service behind it. Everything the build
   * card shows -- stage, line, the app's own first frame -- comes from the
   * builder, which parses the same engine output Studio parses locally.
   */

  async create_app({ request, session, starterShape, attachments } = {}) {
    // Plan mode means plan mode. Studio's chat has an escape hatch -- typing
    // "build it" during planning starts the build -- and on a desktop that
    // is right, because the person chose to plan in that moment. Here they
    // chose a MODE, before typing, and a mode that sometimes builds is not
    // a mode. The refusal says how to change it.
    if (webMode() === "plan") {
      // Flagged so Studio offers the switch as a button rather than telling
      // them where to find it. Plan is remembered across visits, so somebody
      // who tried it once meets this on every build afterwards -- and
      // "switch to Build in the box below" is a instruction to go and do the
      // thing they thought they had just done.
      const err = new Error(
        "You are in Plan mode, so nothing was built. Switch to Build and I will make this app.",
      );
      err.refusal = true;
      err.planMode = true;
      return Promise.reject(err);
    }
    const overCreate = tooLong(request, "request");
    if (overCreate) return overCreate;
    // Nobody makes an app without an account: it is how the funded first
    // app is counted, and how the work belongs to someone. But the
    // sentence they just typed must survive the round trip -- being asked
    // to remember and retype it is the moment a person decides the
    // product is careless.
    if (!bridge.token) {
      // The sentence travels as a draft, so the session Studio already
      // saved for it must not stay behind as an app to "finish" (K-797).
      dropUnbuilt(request, session);
      return goSignIn(request);  // the page is navigating away
    }
    // The session is saved BEFORE the build starts, so the wall below has
    // something true to point at. Being told "your session is waiting in
    // Studio" and then finding nothing there is worse than no wall at all.
    // Studio's UI names the session it is building in (`session`), and
    // that record is the one that counts: it already holds the plan, the
    // messages and the build count. The bridge used to write a second
    // record of its own beside it, so every web build left a duplicate
    // "Draft" in the sidebar, and a change made on the duplicate started
    // its numbering again at v1.
    const sessionId = session || `web-${Date.now()}`;
    if (!localSessions().some((s) => s.id === sessionId)) {
      await COMMANDS.session_save({
        session: {
          id: sessionId,
          title: (request || "").slice(0, 80),
          created: nowSecs(),
          updated: nowSecs(),
          messages: [{ who: "YOU", body: request || "" }],
          result: null,
        },
      }).catch(() => {});
    }

    bridge.stopAsked = false;
    // A company connection the request names goes with what they attached.
    attachments = await withConnections(request, attachments);
    let started;
    try {
      started = await builder("/build", {
        method: "POST",
        body: JSON.stringify({
          request,
          device: deviceId(),
          shape: starterShape || "",
          // The bytes, not the names: the build service writes them back
          // to disk and hands the engine `--attach <file>` for each.
          attachments: attachmentsFor(attachments),
          // "Make an icon for new apps" (IC-1017), from this browser.
          // Read in place: some tests lift this method out on its own.
          ...((() => { try { return localStorage.getItem("krate-ai-icon") === "0"; } catch (e) { return false; } })() ? { icon: false } : {}),
        }),
      });
    } catch (err) {
      // The one-app wall. The builder answers with `download: true` when the
      // right next step is the desktop (there is nothing to pay for), and Studio's UI
      // reads `err.download` to offer that instead of a plain failure card.
      const text = String((err && err.message) || err || "");
      let parsed = null;
      try { parsed = JSON.parse(text); } catch (_) {}
      if (parsed && parsed.wall) {
        const wall = new Error(parsed.message || "You have made your app.");
        wall.wall = true;
        wall.download = Boolean(parsed.download);
        // The shared daily pot is empty (not this person's allowance): Studio
        // shows the popup that says so and offers the ways on.
        wall.pool = Boolean(parsed.pool);
        // The STATUS travels too. 503 is the build service being switched
        // off and 402 is the allowance being spent, and both arrive here as
        // `wall: true` -- so without this the UI cannot tell "we are paused"
        // from "you used your free app", and told a stranger who had built
        // nothing that their first app was on us.
        if (err && err.status) wall.status = err.status;
        throw wall;
      }
      const over = sessionOver(err, request, sessionId);
      if (over) return over;  // the page is navigating away
      throw err;
    }
    if (bridge.stopAsked) {
      bridge.stopAsked = false;
      await builder(`/build/${started.id}/stop`, { method: "POST" }).catch(() => {});
      throw new Error("stopped");
    }
    return watchJob(started.id, request, sessionId);
  },

  /* A change to the app they made, in the same funded case: the build
   * service runs `krate revise` on the file it made, exactly as Studio on
   * a desktop runs it on the file in your folder. The app's URL names the
   * build it came from; the service checks that build is theirs. */
  async revise_app({ path, change, attachments } = {}) {
    if (!bridge.token) return refuse("Sign in to change your app.");
    const overChange = tooLong(change, "change");
    if (overChange) return overChange;
    const id = jobIdOf(path);
    if (!id) return refuse("This app was not made here, so it cannot be changed here. Open it in Studio on your computer.");
    attachments = await withConnections(change, attachments);
    let started;
    try {
      started = await builder(`/build/${id}/revise`, {
        method: "POST",
        body: JSON.stringify({ change, device: deviceId(), attachments: attachmentsFor(attachments) }),
      });
    } catch (err) {
      const text = String((err && err.message) || err || "");
      let parsed = null;
      try { parsed = JSON.parse(text); } catch (_) {}
      if (parsed && parsed.wall) {
        const wall = new Error(parsed.message || "You have made your app.");
        wall.wall = true;
        wall.download = Boolean(parsed.download);
        // The shared daily pot is empty (not this person's allowance): Studio
        // shows the popup that says so and offers the ways on.
        wall.pool = Boolean(parsed.pool);
        // The STATUS travels too. 503 is the build service being switched
        // off and 402 is the allowance being spent, and both arrive here as
        // `wall: true` -- so without this the UI cannot tell "we are paused"
        // from "you used your free app", and told a stranger who had built
        // nothing that their first app was on us.
        if (err && err.status) wall.status = err.status;
        throw wall;
      }
      throw err;
    }
    return watchJob(started.id, change, null);
  },

  /* The conversation before a build: the engine's own `plan` step, on the
   * build service, so the questions and the plan are the same ones Studio
   * asks on a desktop. Attachments go with it, because `krate plan` takes
   * them: the questions can then be about the file rather than only the
   * sentence. */
  async plan_request({ request, attachments } = {}) {
    // Signed out, a plan is the same door as a build: keep the sentence
    // and go to sign in. This used to refuse with "Sign in first.", which
    // Studio's plan step reads as a broken planner -- so it said "I'll
    // skip the questions this time and build right away", tried to build,
    // and was told it was in Plan mode. Four lines, nothing done, and no
    // sign-in ever offered (K-776).
    if (!bridge.token) {
      dropUnbuilt(request);
      return goSignIn(request);  // the page is navigating away
    }
    const overPlan = tooLong(request, "request");
    if (overPlan) return overPlan;
    // A refusal from the plan step must arrive as a refusal, not as a raw
    // body with no fields.
    //
    // This had NO catch at all, so a 503 -- the build service being
    // switched off -- propagated with `message` set to the whole JSON
    // envelope and no `wall` flag. Studio's runPlan then took its
    // last-resort branch and told the person "I'll skip the questions this
    // time and build right away", built into the SAME switched-off service,
    // and finally showed the wall. Two wrong messages in a row before the
    // true one.
    let answer;
    try {
      answer = await builder("/plan", {
        method: "POST",
        body: JSON.stringify({
          request,
          device: deviceId(),
          attachments: attachmentsFor(attachments),
        }),
      });
    } catch (err) {
      const text = String((err && err.message) || err || "");
      let parsed = null;
      try { parsed = JSON.parse(text); } catch (_) {}
      if (parsed && parsed.wall) {
        const wall = new Error(parsed.message || "Making apps in the browser is paused.");
        wall.wall = true;
        wall.download = Boolean(parsed.download);
        // The shared daily pot is empty (not this person's allowance): Studio
        // shows the popup that says so and offers the ways on.
        wall.pool = Boolean(parsed.pool);
        if (err && err.status) wall.status = err.status;
        throw wall;
      }
      const over = sessionOver(err, request);
      if (over) return over;  // the page is navigating away
      throw err;
    }
    // Studio's UI expects the engine's JSON as text, exactly as the
    // desktop hands it over.
    return typeof answer === "string" ? answer : JSON.stringify(answer);
  },


  async build_alive() {
    return Boolean(bridge.job);
  },

  async stop_build() {
    // Pressed while the build is still being asked for: remembered, and the
    // build is stopped the moment the service names it (it ran on, and
    // counted against the free app, behind a card that said Stopped).
    if (!bridge.job) { bridge.stopAsked = true; return; }
    clearInterval(bridge.poll);
    forgetRunningJob();
    const settle = bridge.stopWatch; bridge.stopWatch = null;
    if (settle) settle();
    // Somebody who stopped a build must not be offered it again on their
    // next visit. Every other exit from the poll forgets it; this one was
    // missed, and the test that counts them is what found it.
    forgetRunningJob();
    await builder(`/build/${bridge.job}/stop`, { method: "POST" }).catch(() => {});
    bridge.job = null;
  },

  /* ---- their work ------------------------------------------------------- */

  /* Sessions live on the hub when there is an account, and in localStorage
   * when there is not.
   *
   * The point of the hub copy is the hand-off: somebody makes an app here,
   * downloads Studio, signs in, and the conversation is waiting -- editable,
   * not a read-only receipt. localStorage cannot do that, and it is also
   * one cleared cache away from losing the work.
   *
   * Local stays as the cache and the signed-out path, and the two are merged
   * on read by `updated` so a session made before signing in is not lost the
   * moment an account appears.
   */
  /* The list this tab already holds, with no network at all.
   *
   * Studio paints the sidebar from `sessions_list`, and on a desktop that
   * reads local disk in milliseconds. In a tab it was a hub round trip
   * that the paint waited on, so pressing Back sat on the old screen for
   * seconds before Home appeared -- with the answer already in local
   * storage the whole time. Home now paints from this and refreshes from
   * the hub behind it. */
  async sessions_local() {
    // Not until this sign-in is confirmed as the copy's owner (K-1553).
    return (await localListShown()) ? localSessions() : [];
  },

  async sessions_list() {
    const shown = await localListShown();
    const local = shown ? localSessions().map(inSeconds) : [];
    if (!bridge.token) return local;
    let remote = [];
    try {
      remote = (await hub("/sessions")).sessions || [];
    } catch (e) {
      // Offline, or the hub is down. Their local copy is still their work.
      return local;
    }
    // The hub's list for this sign-in, without touching a copy that may
    // be someone else's: account_status sorts that out.
    if (!shown) return remote.map(inSeconds).sort((a, b) => (b.updated || 0) - (a.updated || 0));
    const byId = new Map();
    for (const s of [...local, ...remote.map(inSeconds)]) {
      const seen = byId.get(s.id);
      if (!seen || (s.updated || 0) > (seen.updated || 0)) byId.set(s.id, s);
    }
    const merged = [...byId.values()].sort((a, b) => (b.updated || 0) - (a.updated || 0));
    saveLocalSessions(merged);
    return merged;
  },

  async session_save({ session } = {}) {
    // Local first, always. The hub write can fail -- no signal, expired
    // token -- and losing what somebody just typed because a network call
    // did not land is the one outcome worth ruling out entirely.
    const list = localSessions().filter((s) => s.id !== session.id);
    list.unshift(session);
    saveLocalSessions(list);
    if (!bridge.token) return;
    try {
      await hub("/sessions", { method: "POST", body: JSON.stringify(session) });
    } catch (e) {
      // Kept locally; the next successful list merges it up.
    }
  },

  async session_delete({ id } = {}) {
    saveLocalSessions(localSessions().filter((s) => s.id !== id));
    if (!bridge.token) return;
    try {
      await hub(`/sessions/${encodeURIComponent(id)}`, { method: "DELETE" });
    } catch (e) {}
  },

  async session_shot({ id } = {}) {
    const found = localSessions().find((s) => s.id === id);
    return (found && found.result && found.result.shot) || "";
  },

  /* ---- sharing ---------------------------------------------------------- */

  async publish(args = {}) {
    if (!bridge.token) return refuse("Sign in to publish.");
    // Studio hands over the picture it chose as a path; on the web that
    // path is the build's own shot (a data URL) or nothing.
    const shot = args.shot || (bridge.jobResult && bridge.jobResult.shot) || "";
    const out = await publishWebApp({ ...args, shot }, bridge.token);
    // The desktop's shape (IC-976): the app's link to share, which version
    // this publish became, and whether it replaced an earlier one.
    return {
      url: out.url || out.full_url,
      version: Number.isFinite(out.version) ? out.version : null,
      updated: out.updated === true,
      version_url: out.version_url || null,
    };
  },

  /* The declaration a publish sheet shows prefilled (IC-1015): what the app
   * says about itself (ext/krate/listing/listing.json inside the bundle,
   * written by Krate's AI), filled from what it asks for -- the same rule
   * as `krate publish --declaration` on a computer. */
  async publish_declaration({ path } = {}) {
    let listing = {};
    const app = currentWebApp(path);
    if (app) {
      try {
        const headers = bridge.token ? { authorization: `Bearer ${bridge.token}` } : {};
        const got = await fetch(app.url, { headers });
        if (got.ok) {
          const bytes = new Uint8Array(await got.arrayBuffer());
          const entry = zipEntries(bytes).find((e) => e.name === "ext/krate/listing/listing.json");
          const raw = entry && (await zipRead(bytes, entry));
          if (raw) listing = JSON.parse(new TextDecoder().decode(raw)) || {};
        }
      } catch (e) {
        listing = {};
      }
    }
    const asks = ((bridge.jobResult && bridge.jobResult.asks) || []).map(String);
    const age = { ...(listing.age || {}) };
    const rooms = asks.some((c) => c.startsWith("net.connect:hub.krate.tech"));
    const voice = asks.some((c) => c.startsWith("audio.capture")) && asks.some((c) => c.startsWith("net."));
    if (typeof age.strangers !== "boolean" && (rooms || voice)) age.strangers = true;
    // Taking real money needs the internet; an app with no network cannot.
    if (typeof age.money !== "boolean" && !asks.some((c) => c.startsWith("net."))) age.money = false;
    // The one table from a permission to its data line, the same file the
    // sheet and the CLI read (studio/ui/publish-screen.json, here beside
    // this page as /app/publish-screen.json).
    const screen = await publishScreen();
    const data = Array.isArray(listing.data) && listing.data.length
      ? listing.data
      : [...new Set(asks.map((c) => dataWords(screen, c)).filter(Boolean))].slice(0, 12);
    return {
      listing: { v: 1, ...listing, age, data },
      source: Object.keys(listing).length ? "app" : "prefilled",
      asks,
    };
  },

  /* An app's published versions, when this person has published it. */
  async app_versions({ path } = {}) {
    return webAppVersions(path);
  },

  /* Make one of an app's versions the one its link opens. */
  async app_make_current({ line, version } = {}) {
    if (!bridge.token) return refuse("Sign in first.");
    if (!/^v[0-9a-f]{11}$/.test(String(line || ""))) return refuse("That is not one of your apps.");
    try {
      return await hub(`/lines/${line}/current`, { method: "POST", body: JSON.stringify({ version: Number(version) }) });
    } catch (err) {
      let words = String((err && err.message) || err || "");
      try { words = JSON.parse(words).error || words; } catch (e) {}
      return refuse(words || "That did not work just now. Try again in a moment.");
    }
  },

  async open_external({ url } = {}) {
    window.open(url, "_blank", "noopener");
  },

  /* ---- what a tab cannot do --------------------------------------------
   * Each of these refuses in words that say what to do instead. A browser
   * cannot open a native window, reach a folder, or install a command --
   * and a person hearing that plainly is better served than one clicking a
   * button that does nothing.
   */

  /* Opening, on the web, is downloading: the file is the product, and it
   * opens on the person's own computer.
   *
   * It used to download and then say "Double-click the file". For somebody
   * who has never installed Krate, double-clicking does NOTHING -- no
   * handler, no window, no error saying why. That is the first thing a
   * person does after waiting minutes for their app, and it dead-ended in
   * silence.
   *
   * A tab cannot tell whether this computer has Krate, so it does not
   * guess. It asks once, remembers the answer, and after that Run it goes
   * straight to the download. */
  async open_app({ path, version } = {}) {
    const app = currentWebApp(path, version);
    if (!app) return refuse("A browser cannot open the app itself. Download the file. It opens on your Mac, Windows or Linux.");
    // A phone or a tablet runs it here, in the Player, with one tap.
    if (thisSystem() === "phone") return runOnPhone(app);
    if (!hasKrateAlready()) {
      askFirstRun(app);
      // Not a refusal: the sheet is now asking, and a red line under the
      // share row while a dialog is open reads as two things going wrong.
      return "asking";
    }
    await downloadApp(app.url, app.name);
    return refuse("Downloaded. Double-click the file on your Mac, Windows or Linux. That is where the app really runs.");
  },
  async open_krate({ path } = {}) {
    return COMMANDS.open_app({ path });
  },
  /* The company's apps (IC-953), the shape `krate org apps --json` gives
   * the desktop: each organisation's apps this person may open now, from
   * the hub's own list (their audience, nothing withdrawn). A tab keeps
   * nothing ready offline, so none says it works offline. */
  async org_apps() {
    if (!bridge.token) return { v: 1, signed_in: false, policy_org: null, orgs: [] };
    let orgs = [];
    try {
      const list = await hub("/orgs");
      orgs = Array.isArray(list) ? list : (list && Array.isArray(list.orgs) ? list.orgs : []);
    } catch (e) {
      return { v: 1, signed_in: true, policy_org: null, orgs: [] };
    }
    const out = [];
    for (const org of orgs) {
      try {
        const answer = await hub(`/orgs/${encodeURIComponent(org.slug)}/apps`);
        const apps = (answer && Array.isArray(answer.apps) ? answer.apps : []).filter((a) => typeof a.current === "string");
        out.push({ slug: org.slug, name: org.name, role: org.role, first: false, from: "hub", apps });
      } catch (e) { /* refused or unreachable: that organisation shows nothing */ }
    }
    return { v: 1, signed_in: true, policy_org: null, offline: false, orgs: out };
  },
  /* Open one in a new tab: the app's own address on the hub, which runs it
   * there (IC-956) and opens the version the team has on now, so an update
   * or a rollback reaches it with nothing to download (K-1166). The tab asks
   * its own sign-in, with the company's own door first (K-1165). */
  async org_app_open({ slug, appId } = {}) {
    if (!bridge.token) return refuse("Sign in first: company apps are only for the people they were made for.");
    if (!/^[a-z][a-z0-9-]{1,38}$/.test(slug || "") || !/^[a-z0-9][a-z0-9._-]{0,127}$/.test(appId || "")) {
      return refuse("That app's address is not one Krate opens.");
    }
    window.open(`${HUB}/run/org/${slug}/${appId}`, "_blank", "noopener");
  },
  /* The desktop's test hook (KRATE_STUDIO_AUTORUN): Studio types whatever
   * this returns into the box and starts a build. A tab has no such hook,
   * so the answer is always nothing. It used to borrow open_app, whose
   * status word "asking" Studio then built -- on every page load, and on a
   * bring-your-own-key account at the person's expense (K-885). */
  async autorun() {
    return null;
  },
  // Desktop-only answers a tab gives quietly, so a load and a build do not
  // each print "no browser answer" in the console: the hub already merges
  // sessions here, and there is no local AI conversation to resume.
  async sessions_pull() {
    return 0;
  },
  async agent_session_tag() {
    return "";
  },
  pick_folder() {
    return refuse("A browser chooses where downloads go, not this page.");
  },
  /* Porting, in a tab.
   *
   * A desktop picker answers with a folder PATH and the engine reads it
   * there. A browser has no paths: it has the files the person chose with
   * a folder picker, and the bytes must travel. So the page keeps the
   * project (name, relative paths, bytes) and hands Studio's UI the folder
   * name as the "source"; the build service writes the files back to disk
   * and runs the same `krate port` the desktop runs. What is skipped
   * before upload: anything under .git, node_modules, target, dist or
   * build, dotfiles, and files past 2 MB -- none of which a port reads. */
  async pick_source_folder() {
    if (!bridge.token) return goSignIn("");
    if (cannotPickFolders()) {
      const zip = await pickLocalZip();
      if (!zip) return null;
      bridge.project = await projectFromZip(zip);
      return bridge.project.name;
    }
    const files = await pickLocalFolder();
    if (!files.length) return null;
    const name = (files[0].webkitRelativePath || "").split("/")[0] || "project";
    const kept = [];
    let total = 0;
    for (const file of files) {
      const rel = (file.webkitRelativePath || file.name).split("/").slice(1).join("/");
      if (!rel || PROJECT_SKIP.test("/" + rel)) continue;
      if (file.size > PROJECT_FILE_MAX) continue;
      if (kept.length >= PROJECT_FILES_MAX || total + file.size > PROJECT_BYTES_MAX) break;
      total += file.size;
      kept.push({ path: rel, bytes: await fileBase64(file) });
    }
    if (!kept.length) throw refusal(`${name} has no files a port can read (source files, under 2 MB each).`);
    bridge.project = { name, files: kept };
    return name;
  },
  /* The engine's read-only plan for the uploaded project, as its own JSON.
   * No model runs and nothing is counted: asking what it would take is
   * not porting. */
  async port_plan({ source } = {}) {
    if (!bridge.token) return goSignIn("");
    if (!bridge.project || bridge.project.name !== source) return refuse("Pick the project folder first.");
    const text = await builder("/port/plan", { method: "POST", body: JSON.stringify({ project: bridge.project }) });
    return typeof text === "string" ? text : JSON.stringify(text);
  },
  /* The port itself: the same door and the same wall as a build, because
   * on the ledger a port is an app made. */
  async port_app({ source, session } = {}) {
    if (!bridge.token) return goSignIn("");
    if (!bridge.project || bridge.project.name !== source) return refuse("Pick the project folder first.");
    const request = `Port ${source}`;
    const sessionId = session || `web-${Date.now()}`;
    if (!localSessions().some((s) => s.id === sessionId)) {
      await COMMANDS.session_save({
        session: { id: sessionId, title: request, created: nowSecs(), updated: nowSecs(), messages: [{ who: "YOU", body: request }], result: null },
      }).catch(() => {});
    }
    let started;
    try {
      started = await builder("/port", { method: "POST", body: JSON.stringify({ device: deviceId(), project: bridge.project }) });
    } catch (err) {
      const text = String((err && err.message) || err || "");
      let parsed = null;
      try { parsed = JSON.parse(text); } catch (_) {}
      if (parsed && parsed.wall) {
        const wall = new Error(parsed.message || "You have made your app.");
        wall.wall = true;
        wall.download = Boolean(parsed.download);
        // The shared daily pot is empty (not this person's allowance): Studio
        // shows the popup that says so and offers the ways on.
        wall.pool = Boolean(parsed.pool);
        if (err && err.status) wall.status = err.status;
        throw wall;
      }
      const over = sessionOver(err, request, sessionId);
      if (over) return over;
      throw err;
    }
    return watchJob(started.id, request, sessionId);
  },
  /* Attaching a file, in a tab.
   *
   * A desktop picker answers with PATHS, and everything downstream --
   * the chips, the engine's `--attach` -- is written against a path. A
   * browser has no paths: it has a File the person chose, and bytes we
   * must carry ourselves.
   *
   * So the browser keeps both. `bridge.attached` maps a name to its
   * bytes, and the name alone is what Studio's own UI sees, so the chips
   * and the remove button work unchanged. The bytes ride with the build
   * request and are written back to disk on the build service, which is
   * where `--attach` can reach them.
   */
  pick_files() {
    return pickLocalFiles({ accept: "", multiple: true });
  },
  pick_image() {
    return pickLocalFiles({ accept: "image/*", multiple: false });
  },
  install_agent() {
    return refuse("The web version uses our AI, so there is nothing to install.");
  },
  link_terminal_tool() {
    return refuse("That is a desktop thing. Download Studio if you want the terminal command.");
  },
  /* "For someone new to Krate": the build service makes the gift from the
   * app it built -- the app plus the Krate player for the friend's system
   * (cloud/builder/src/gift.js) -- and it arrives as a download. Mac and
   * Linux; Windows waits for signed Windows builds. */
  async make_wrap({ path, target } = {}) {
    const id = jobIdOf(path);
    if (!id) return refuse("This app was not made here, so its gift is made in Studio on your computer.");
    if (target === "windows") {
      return refuse("A gift for Windows is not ready yet. Send them the link: they get Krate once from krate.tech, then the app opens.");
    }
    if (!bridge.token) return goSignIn("");
    const health = await builderHealth();
    if (!health || !health.gifts) return refuse("Gifts from the browser arrive with the next Krate release. Send the link for now.");
    const res = await fetch(`${BUILDER}/build/${id}/gift?for=${encodeURIComponent(target || "")}`, {
      headers: { authorization: `Bearer ${bridge.token}` },
    });
    if (!res.ok) {
      if (res.status === 404) throw await fileFetchError(res);
      return refuse((await res.text().catch(() => "")).trim() || "The gift could not be made just now. Try again in a moment.");
    }
    const named = /filename="([^"]+)"/.exec(res.headers.get("content-disposition") || "");
    const name = named ? named[1] : `gift-for-${target}`;
    const link = document.createElement("a");
    link.href = URL.createObjectURL(await res.blob());
    link.download = name;
    document.body.appendChild(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
    return name;
  },
  make_card() {
    return refuse("The card is made in Studio on your computer. Download the file and open it there. Send a link works from here.");
  },
  share_file() {
    return refuse("Download the file; sharing it from this page is not built yet.");
  },
  async read_image({ path } = {}) {
    // A picture that is already a URL is its own data.
    if (/^(https?:|data:)/.test(String(path || ""))) return path;
    return refuse("That picture lives on your computer, not on this page.");
  },
  /* Studio asks for a folder to reveal; a browser has no folders, so the
   * honest equivalent is the project itself, handed over. Returning a
   * non-empty string keeps the UI's Source button enabled -- it checks for
   * one before offering the button -- and `reveal` below does the work. */
  async app_contents({ path } = {}) {
    return appContentsOf(path);
  },
  async session_source_dir() {
    return currentWebApp(null) ? "source" : "";
  },
  // A desktop keeps a failed build's whole log on disk and Details offers
  // it (K-962). The build service keeps its copy for us, not for the page:
  // a tab's Details shows the lines this tab heard and the service's
  // sentence, both on the session, and no file.
  async failed_log() { return null; },
  async reveal({ path } = {}) {
    // Studio's Source button reveals the folder session_source_dir gave it.
    // In a tab that is the marker above, and revealing it means handing the
    // Cargo project over.
    if (path === "source") {
      const name = (bridge.jobResult && bridge.jobResult.name) || "app";
      const n = await downloadSource(null, name);
      return refuse(`Downloaded the project: ${n} file${n === 1 ? "" : "s"}. Open the folder with cargo, or in Studio on your computer.`);
    }
    const app = currentWebApp(path);
    if (!app) return refuse("Check your downloads folder.");
    await downloadApp(app.url, app.name);
    return refuse("Downloaded. Check your downloads folder.");
  },

  /* ---- the quiet ones ---------------------------------------------------
   * Commands whose honest browser answer is simply "nothing to do". These
   * must NOT refuse: a rejection here would surface an error over a
   * courtesy the person never asked for.
   */

  async agents() {
    // One AI, ours. Whether it is READY is the build service's to say,
    // not a constant here (K-780): "paused" when authoring is switched off
    // and the person has no key of their own, "not answering" when the
    // service cannot be reached, "ready" otherwise. Studio paints the
    // `paused` state as a warning with these words and no fix button,
    // because there is nothing a person can do about it from here.
    const h = await builderHealth();
    const paused = {
      name: "krate", label: "Krate AI", state: "paused", remedy: null,
      detail: "paused right now: making apps in the browser is switched off, so nothing can be made here until it is back on",
    };
    if (!h || !h.ok) {
      return [{ ...paused, detail: "not answering right now. Try again in a minute." }];
    }
    if (h.authoring === "off" && !bridge.ownKey) return [paused];
    return [{ name: "krate", label: "Krate AI", state: "working", detail: "", remedy: null }];
  },
  async refresh_agents() { return COMMANDS.agents(); },
  async settings_get() { return { out_dir: "", agent: "krate", ...webSettings() }; },
  async settings_set({ settings } = {}) {
    // Only what a browser can keep: "Make an icon for new apps" (IC-1017).
    if (settings && typeof settings.ai_icon === "boolean") {
      try { localStorage.setItem("krate-ai-icon", settings.ai_icon ? "1" : "0"); } catch (e) {}
    }
  },
  /* The app's icon (IC-1017). The build service changes the file in place
   * and signs it again as the account; the page gets back the new icon. */
  async app_icon({ path } = {}) {
    const id = jobIdOf(path);
    const own = id ? webIcons.get(id) : "";
    return { own: Boolean(own), icon: own || "" };
  },
  async icon_remake({ path } = {}) { return webIcon(path, { remake: true }); },
  async icon_use({ path, picture } = {}) { return webIcon(path, { picture }); },
  async icon_clear({ path } = {}) { return webIcon(path, { clear: true }); },
  // A tab has no ~/.krate and no first run to remember: there is nothing
  // to install, no agent to choose, and the name comes from the account.
  // So the answer is a constant, and marking it is a no-op.
  async onboarded_get() { return true; },
  async onboarded_set() {},
  async studio_version() { return "web"; },
  // The engine is the build service's, and the service is never older than
  // the page that was deployed with it.
  async engine_status() { return { path: BUILDER, version: "web", studio_version: "web", lags: false }; },
  async build_progress() {},
  async dbg_log() {},
  async usage_flush() {},
  async win_minimize() {},
  async win_toggle_max() {},
  async win_close() {},
  async latest_release() { return null; },
  async install_update() {},
  async restart_for_update() {},
  // A tab is always the newest Studio, so no update was ever rolled back.
  async update_outcome() { return null; },
  async first_run_setup() {},

  /* ---- the gallery ------------------------------------------------------
   *
   * Apps other people published. This is a hub listing and needs nothing
   * from a desktop, but the bridge had no answer for it -- so the Shared
   * screen showed "That part of Studio needs the app on your computer"
   * over a feature that works perfectly in a tab.
   *
   * Studio hands the JSON straight to its own renderer, so this returns
   * the hub's body as text exactly as the desktop command does.
   */
  async cloud_apps({ q, cat } = {}) {
    const params = new URLSearchParams();
    if (q) params.set("q", q);
    if (cat) params.set("cat", cat);
    const query = params.toString();
    const out = await hub(`/apps${query ? `?${query}` : ""}`);
    return typeof out === "string" ? out : JSON.stringify(out);
  },

  /* Opening one: a browser cannot run a .krate, so this hands over the
   * app's page, where it can be downloaded and read about. */
  async cloud_run({ url } = {}) {
    if (!url) return refuse("That app has no link yet.");
    window.open(url, "_blank", "noopener");
  },

  /* The Details sheet on a finished app.
   *
   * A desktop reads this out of the .krate on disk. A browser has no disk,
   * but it does not need one: the build service already reported what the
   * app asks for and how big it is, and that is everything this sheet
   * shows. Without an answer the sheet's headline trust line read
   * `Error: That part of Studio needs the app on your computer.`
   *
   * Two shape conversions, because the build service and this sheet do not
   * speak the same dialect:
   *   - `asks` arrives as capability strings and the sheet wants
   *     {cap, words} rows.
   *   - `size` arrives ALREADY pretty ("85 KB") and the sheet divides it by
   *     1024, which on a string is NaN. So it is parsed back to bytes.
   */
  async app_info({ path } = {}) {
    const words = (cap) =>
      typeof window.friendlyAsk === "function" ? window.friendlyAsk(cap) || cap : cap;
    const shape = (caps, size) => ({
      size,
      asks: (caps || []).map((cap) => ({ cap, words: words(cap) })),
      capabilities: caps || [],
    });

    // An app somebody else published, opened from the gallery. It was
    // never built in this tab, so there is nothing in `jobResult` to read
    // -- and the permission list is the whole point of that page, because
    // it is what a stranger decides on before downloading anything. The
    // hub records it at publish time and serves it from /meta/<id>.
    //
    // Without this the detail page said "Could not read this app right
    // now" under the heading "WHAT IT IS ALLOWED TO DO", which is the
    // least reassuring possible answer to "should I trust this".
    const id = String(path || "").match(/\/a\/([A-Za-z0-9_-]+)/);
    if (id) {
      try {
        const out = await hub(`/meta/${id[1]}`);
        const m = (out && out.meta) || {};
        // A null list means "published before we recorded them", which is
        // not the same as "asks for nothing". Refusing here lets the page
        // say so rather than claim an empty list.
        if (!Array.isArray(m.capabilities)) {
          return refuse("This app was published before Krate recorded what apps ask for.");
        }
        return shape(m.capabilities, Number(m.size) || 0);
      } catch (err) {
        if (err && err.refusal) throw err;
        return refuse("Could not read what this app asks for just now.");
      }
    }

    const r = bridge.jobResult;
    if (r) return shape(r.asks || [], bytesOfPretty(r.size));

    // `jobResult` is this TAB's memory of the build it ran, so a reload
    // empties it -- and Details then said "There is no app to read yet" on
    // a finished app that was still on screen, with its permissions listed
    // right there on the done card. The sessions carry the same `asks` and
    // `size`, saved when the build finished, so an app that is showing is
    // never refused as "not made here" (the K-366 cure, applied to the one
    // path that still had not learned it).
    const withAsks = localSessions().filter(
      (s) => s && s.result && Array.isArray(s.result.asks),
    );
    // Matched on the path the caller passed, not on whichever session is
    // newest: somebody reading the details of an app they made last week
    // must not be shown this morning's permissions. Newest is the fallback
    // for the caller that passes nothing, which is the done card asking
    // about the app it is already showing.
    const wanted = String(path || "");
    const saved =
      (wanted && withAsks.find((s) => String(s.result.path || "") === wanted)) ||
      (!wanted && withAsks.sort((a, b) => (b.updated || 0) - (a.updated || 0))[0]);
    if (saved) return shape(saved.result.asks, bytesOfPretty(saved.result.size));
    return refuse("There is no app to read yet.");
  },

  /* The failed request, sent to us so the tool improves.
   *
   * A plain hub POST with nothing desktop about it, and the field names
   * already match, so this passes straight through. Unbridged, the
   * "Send the request" button on the failure card wrote
   * `Error: That part of Studio needs the app on your computer.` into the
   * sheet -- on the one screen somebody reaches only after a build has
   * already let them down.
   */
  async make_for_me({ email, request, answers, agent, why } = {}) {
    return hub("/makeit", {
      method: "POST",
      body: JSON.stringify({
        email: email || "",
        request: request || "",
        answers: answers || "",
        agent: agent || "",
        why: why || "",
      }),
    });
  },

  /* ---- support: the same desk, from a tab -------------------------------
   *
   * Three hub endpoints that need nothing from a desktop, and had no
   * browser answer -- so "Contact support" in a tab wrote
   * `Error: That part of Studio needs the app on your computer.` into the
   * sheet, which is the worst possible reply to somebody who came to that
   * sheet because something was already wrong.
   *
   * The desktop renames one field on its way out (`message` -> `text`);
   * that rename lives here too, because the hub's contract is the hub's.
   */
  async support_new({ subject, message, email, session } = {}) {
    // The session travels as its own field as well as in the words, so the
    // desk can open the conversation beside the ticket.
    return hub("/support/new", {
      method: "POST",
      body: JSON.stringify({ subject: subject || "", text: message || "", email: email || "", session: session || "" }),
    });
  },
  /* ---- a report, from a tab --------------------------------------------
   * The desktop packs the local build workspace. A tab has no workspace,
   * but it has everything that matters for finding a fault: the
   * conversation, the build's own record on the service, the app's
   * manifest and source (inside the .krate it was handed), and what this
   * browser is. Packed as a stored zip -- the same writer the source
   * download uses -- and kept in memory until report_send posts it. */
  async report_collect({ session } = {}) {
    const enc = new TextEncoder();
    const files = [];
    const s = localSessions().find((x) => x.id === session) || null;
    const about = [
      "Krate Studio, in a browser",
      `page: ${location.href}`,
      `browser: ${navigator.userAgent}`,
      `platform: ${navigator.platform || ""}`,
      `account: ${(bridge.me && bridge.me.user && bridge.me.user.login) || "signed out"}`,
      `time: ${new Date().toISOString()}`,
      `builder: ${BUILDER}`,
      `hub: ${HUB}`,
    ].join("\n") + "\n";
    files.push(["about.txt", enc.encode(about)]);
    if (s) files.push(["session.json", enc.encode(JSON.stringify(s, null, 1))]);
    // The build service's own record of the job, when this session has one.
    const jobId = (s && s.result && jobIdOf(s.result.path)) || bridge.job || null;
    if (jobId) {
      try {
        const job = await builder(`/build/${jobId}`);
        files.push(["build.json", enc.encode(JSON.stringify({ id: jobId, ...job, shot: job && job.shot ? "(image omitted)" : null }, null, 1))]);
      } catch (e) {
        files.push(["build.json", enc.encode(JSON.stringify({ id: jobId, error: String((e && e.message) || e) }, null, 1))]);
      }
    }
    // What the app declares and what it was built from, out of the .krate.
    if (s && s.result && s.result.path) {
      try {
        const list = await appContentsOf(s.result.path);
        for (const e of list) {
          if (typeof e.text !== "string") continue;
          if (e.name === "source/manifest.toml" || e.name === "source/Cargo.toml" || e.name === "source/src/lib.rs") {
            files.push(["workspace/" + e.name.slice("source/".length), enc.encode(e.text)]);
          }
        }
      } catch (e) {
        files.push(["workspace/README.txt", enc.encode("the app's files could not be read: " + String((e && e.message) || e) + "\n")]);
      }
    }
    const blob = zipWrite(files);
    const id = "report-" + Math.random().toString(36).slice(2, 10);
    reportsInMemory.set(id, blob);
    return { path: id, size: blob.size, files: files.map(([n]) => n) };
  },

  async report_send({ path, session, note } = {}) {
    const blob = reportsInMemory.get(path);
    if (!blob) throw new Error("Gather the report first.");
    const headers = {
      "content-type": "application/zip",
      "x-krate-session": String(session || ""),
      "x-krate-version": "studio-web",
      "x-krate-os": String(navigator.platform || "web"),
      "x-krate-note": encodeURIComponent(String(note || "").slice(0, 400)),
    };
    if (bridge.token) headers.authorization = `Bearer ${bridge.token}`;
    const res = await fetch(`${HUB}/report`, { method: "POST", headers, body: blob });
    if (!res.ok) throw new Error((await res.text().catch(() => "")) || `the report was not accepted (${res.status})`);
    const out = await res.json().catch(() => ({}));
    reportsInMemory.delete(path);
    // The reply secret rides on its own line, as the desktop's engine
    // prints it; app.js keeps it for the inbox and never shows it.
    return `report ${out.id || "sent"}` + (out.key ? `\nreply key ${out.key}` : "");
  },

  async support_list({ keys } = {}) {
    return hub("/support/list", {
      method: "POST",
      body: JSON.stringify({ keys: keys || [] }),
    });
  },
  async support_reply({ id, key, message } = {}) {
    return hub("/support/reply", {
      method: "POST",
      body: JSON.stringify({ id, key: key || "", text: message || "" }),
    });
  },

  /* ---- the inbox: what Krate wrote, read signed in or not (inbox.js) ---
   * Signed in, the hub knows whose it is; signed out, the report secrets
   * this browser holds read their replies. POST, so a secret is never in
   * a URL. */
  async inbox_list({ reports, read } = {}) {
    return hub("/inbox", {
      method: "POST",
      body: JSON.stringify({ reports: Array.isArray(reports) ? reports : [], read: Number(read) || 0 }),
    });
  },
  async inbox_read({ at } = {}) {
    return hub("/inbox/read", { method: "POST", body: JSON.stringify({ at: Number(at) || 0 }) });
  },
  async inbox_answer({ report, key, text } = {}) {
    return hub("/inbox/answer", {
      method: "POST",
      body: JSON.stringify({ report: report || "", key: key || "", text: text || "" }),
    });
  },

  /* The organisations this person may send an app to for approval (G5),
   * the shape the desktop's `krate org list --json` gives: an owner or a
   * developer, by the hub's role matrix. Signed out, none. */
  async org_targets() {
    if (!bridge.token) return [];
    let list;
    try {
      list = await hub("/orgs");
    } catch (e) {
      return [];
    }
    const orgs = (Array.isArray(list) ? list : (list && Array.isArray(list.orgs) ? list.orgs : []))
      .filter((o) => o && o.slug && ORG_SENDERS.includes(o.role))
      .map((o) => ({ slug: String(o.slug), name: String(o.name || o.slug), role: o.role }));
    bridge.orgTargets = orgs;
    return orgs;
  },

  /* "Send to <org> for approval" (G5): what `krate publish --org` does on
   * a computer, done in this tab. The app's bytes come from the build
   * service; KrateOrgDevice (/kit/org-device.js) marks them as the
   * organisation's private app and signs them -- as the organisation when
   * this browser holds its signing key, otherwise with this browser's own
   * release key, which the organisation approves in the background -- and
   * sends them with the release note. Answers the desktop's shape. */
  async send_to_org({ path, slug, name, note } = {}) {
    if (!bridge.token) return goSignIn();
    const targets = bridge.orgTargets || await COMMANDS.org_targets();
    const org = targets.find((o) => o.slug === slug);
    if (!org) return refuse(`You cannot send apps to ${slug || "that organisation"}. An owner there can make you a developer in People.`);
    if (String(note || "").trim().length > 1000) return refuse("A release note is up to 1,000 characters. Say what changed in a line or two.");
    const app = currentWebApp(path);
    if (!app) return refuse("This app is not on the build service. Send it from Krate Studio on your computer.");
    const got = await fetch(app.url, { headers: { authorization: `Bearer ${bridge.token}` } });
    if (!got.ok) throw await fileFetchError(got);
    const bytes = new Uint8Array(await got.arrayBuffer());
    const device = await loadSiteKit("org-device.js", "KrateOrgDevice");
    if (!bridge.orgDeviceReady) {
      device.configure({ hub: HUB, token: () => bridge.token });
      bridge.orgDeviceReady = true;
    }
    const appName = String(name || app.name || "").replace(/\.krate$/i, "").replace(/ v\d+$/, "").trim();
    let out;
    try {
      out = await device.publish(slug, bytes, { name: appName, note: String(note || "").trim(), role: org.role });
    } catch (err) {
      throw refusal(orgSendWords(err, org.name, appName));
    }
    return orgSendAnswer(out, slug, org.name, org.role);
  },

  /* "Start from a spreadsheet" (G6): one .csv or .xlsx from the browser's
   * picker, read here. Over 5 MB it is refused before a byte is read; over
   * 20,000 rows, or with nothing under its header, the summary carries the
   * refusal so the person can pick another sheet or file. */
  async sheet_pick() {
    const K = await loadSiteKit("sheet.js", "KrateSheet");
    const file = await pickOneFile(".csv,.tsv,.xlsx,text/csv,text/tab-separated-values,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet");
    if (!file) return null;
    const early = K.fileProblem(file.name, file.size);
    if (early) throw refusal(early.message);
    let read;
    try {
      read = await K.read(file.name, new Uint8Array(await file.arrayBuffer()));
    } catch (err) {
      throw refusal(err.message || `${file.name} could not be read.`);
    }
    sheetChosen.file = file.name;
    sheetChosen.sheets = read.sheets;
    // The first sheet with something in it.
    const first = read.sheets.findIndex((s) => K.table(s.rows).rows.length > 0);
    sheetChosen.index = first >= 0 ? first : 0;
    return sheetSummary(K);
  },
  async sheet_use({ sheet } = {}) {
    const K = await loadSiteKit("sheet.js", "KrateSheet");
    if (!sheetChosen.sheets.length) return refuse("Choose a spreadsheet first.");
    const i = Number(sheet);
    if (!(i >= 0 && i < sheetChosen.sheets.length)) return refuse("That sheet is not in this file.");
    sheetChosen.index = i;
    return sheetSummary(K);
  },
  /* The request a build starts from, and the whole sheet as the app's
   * asset: the asset waits here as an attachment, the way a picked file
   * does, and is sent with the build; the request carries the columns and
   * a sample of rows only. `org` is a slug this person may send to. */
  async sheet_request({ name, purpose, org } = {}) {
    const K = await loadSiteKit("sheet.js", "KrateSheet");
    const t = sheetChosen.table;
    if (!t) return refuse("Choose a spreadsheet first.");
    const problem = K.check(t, sheetChosen.file);
    if (problem) return refuse(problem.message);
    if (!String(name || "").trim()) return refuse("Give the app a name.");
    let forOrg = null;
    if (org) {
      const targets = bridge.orgTargets || await COMMANDS.org_targets();
      const found = targets.find((o) => o.slug === org);
      if (!found) return refuse(`You cannot make apps for ${org}. An owner there can make you a developer in People.`);
      forOrg = { slug: found.slug, name: found.name };
    }
    const out = K.request({ app: name, purpose, org: forOrg, table: t, file: sheetChosen.file });
    attached.set(out.asset.name, { name: out.asset.name, type: "text/csv", bytes: utf8Base64(out.asset.text) });
    return { request: out.request, attachment: out.asset.name, rows: t.rows.length };
  },
};

/* The door itself. Anything not named above is a command the browser has
 * no answer for; saying so is better than a silent undefined that shows up
 * three screens later as an empty panel. */
window.__KRATE_BRIDGE__ = async function bridgeInvoke(cmd, args) {
  const fn = COMMANDS[cmd];
  if (!fn) {
    console.warn(`krate: no browser answer for "${cmd}"`);
    return refuse("That part of Studio needs the app on your computer.");
  }
  return fn(args || {});
};

/* The handful of sentences that are true on a desktop and wrong in a tab.
 *
 * Studio says "an AI you already have", because on a desktop it drives the
 * Claude or Codex the person installed. Here it is ours, and telling
 * someone to bring their own AI to a website they are already using would
 * be the one confusing moment in an otherwise honest flow.
 *
 * Kept to a short, explicit list rather than a rewrite: anything not named
 * here is Studio's own copy, unchanged, which is the point of reusing it.
 */
/* The sentence they typed before signing in, put back in the box.
 *
 * Restored rather than auto-submitted: they are landing on a screen they
 * have not seen before, and a build starting by itself would take the
 * decision away at the exact moment they are getting their bearings. The
 * words are there, the cursor is at the end, and the next move is theirs.
 */
function restorePending() {
  let pending = "";
  try {
    pending = localStorage.getItem(PENDING_KEY) || "";
    localStorage.removeItem(PENDING_KEY);
  } catch (e) {}
  if (!pending) return;
  const box = document.getElementById("homePrompt");
  if (!box) return;
  box.value = pending;
  box.dispatchEvent(new Event("input"));
  box.focus();
  // Size it once the box is actually on screen. Measuring a hidden element
  // gives a scrollHeight that is not the text's, and the box ends up
  // wearing its full 132px cap for one short line -- which looks broken in
  // a way that is hard to trace back to a restore that otherwise worked.
  requestAnimationFrame(() => {
    box.style.height = "auto";
    box.style.height = Math.min(box.scrollHeight, 132) + "px";
    try { box.setSelectionRange(box.value.length, box.value.length); } catch (e) {}
  });
  try { box.setSelectionRange(box.value.length, box.value.length); } catch (e) {}
}

/* The homepage's prompt bar, started (krate.tech/#start).
 *
 * Different from restorePending on purpose. That one puts words back after
 * an interruption and leaves the next move to the person; this one is a
 * request they just made on the front page by pressing Enter, so it starts
 * -- the same as pressing send here. It is written only by that bar, into
 * this site's own storage, never read from the URL: no link from anywhere
 * else can start a build at somebody's expense (K-885). Used once, and
 * ignored after ten minutes so a stale sentence never fires days later.
 */
const START_KEY = "krate_start_request";
function startFromFrontPage() {
  let handoff = null;
  try {
    handoff = JSON.parse(localStorage.getItem(START_KEY) || "null");
  } catch (e) {}
  if (!handoff || typeof handoff.text !== "string" || !handoff.text.trim()) return;
  // Thirty minutes: an email sign-in link alone lasts fifteen.
  if (!(Date.now() - Number(handoff.at || 0) < 30 * 60 * 1000)) {
    try { localStorage.removeItem(START_KEY); } catch (e) {}
    return;
  }
  // Not signed in: leave it for after sign-in, which returns here.
  if (!bridge.token) return;
  try { localStorage.removeItem(START_KEY); } catch (e) {}
  // The homepage already said what the welcome sheet says.
  try { localStorage.setItem("krate.welcome.seen.v1", "1"); } catch (e) {}
  document.getElementById("welcomeSheet")?.classList.add("hidden");

  let tries = 0;
  (function go() {
    const box = document.getElementById("homePrompt");
    const sendBtn = document.getElementById("homeSend");
    const home = document.getElementById("viewHome");
    const ready = box && sendBtn && home && !home.classList.contains("hidden");
    if (!ready) {
      if (++tries < 40) setTimeout(go, 150);
      return;
    }
    box.value = handoff.text.trim();
    box.dispatchEvent(new Event("input"));
    sendBtn.click();
  })();
}

/* ---- what you have spent ------------------------------------------------
 *
 * Anybody paying for their own inference is owed the number, per build, not
 * a monthly total they cannot check. The engine prices every run from the
 * API's own token counts; the hub keeps the ledger; this draws it.
 *
 * Two columns because it is two different pockets: what Krate funded, and
 * what came off the person's own key. A single total would hide exactly the
 * thing somebody with a key wants to see.
 *
 * Built here rather than in Studio's HTML because only the browser has this
 * problem: on a desktop the key is in the keychain and the spend is on the
 * person's own API bill, where their provider already shows it.
 */
const SPEND_CSS = `
.web-spend { margin-top: 22px; }
.web-spend h3 { font-size: 13px; font-weight: 600; margin: 0 0 4px; }
.web-spend .set-sub { margin-bottom: 12px; }
.web-spend-cards { display: flex; gap: 10px; flex-wrap: wrap; margin-bottom: 14px; }
.web-spend-card {
  flex: 1 1 130px; padding: 11px 13px; border-radius: 11px;
  border: 1px solid var(--line); background: var(--film);
}
.web-spend-card .n { font-size: 19px; font-weight: 600; font-variant-numeric: tabular-nums; }
.web-spend-card .k { font-size: 11px; color: var(--muted); margin-top: 2px; }
.web-spend-rows { border-top: 1px solid var(--line); }
.web-spend-row {
  display: flex; align-items: baseline; gap: 10px;
  padding: 7px 2px; border-bottom: 1px solid var(--line); font-size: 12px;
}
.web-spend-row .app { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.web-spend-row .who { font-size: 10.5px; color: var(--muted); }
.web-spend-row .usd { font-variant-numeric: tabular-nums; }
.web-spend-empty { font-size: 12px; color: var(--muted); padding: 10px 0; }
`;

function money(n) {
  const v = Number(n) || 0;
  // Under a cent is still a number somebody can check, and "$0.00" next to
  // a real build reads as broken rather than cheap.
  if (v > 0 && v < 0.01) return "<$0.01";
  return `$${v.toFixed(2)}`;
}

async function paintSpend() {
  const pane = document.querySelector('.ai-pane[data-ai="keys"]');
  if (!pane) return;
  let box = document.getElementById("webSpend");
  if (!box) {
    box = document.createElement("div");
    box.className = "web-spend";
    box.id = "webSpend";
    pane.appendChild(box);
  }
  let report;
  try {
    report = await COMMANDS.spend_report();
  } catch (e) {
    box.innerHTML = '<p class="web-spend-empty">Could not read your usage just now.</p>';
    return;
  }
  const rows = (report.recent || []).map((r) => {
    const when = r.at ? new Date(r.at * 1000).toLocaleDateString() : "";
    const who = r.paid_by === "own" ? "your key" : "on Krate";
    const app = (r.app || "an app").replace(/[<>]/g, "");
    const model = (r.model || "").replace(/[<>]/g, "");
    return `<div class="web-spend-row">
      <span class="app">${app}</span>
      <span class="who">${who}${model ? `, ${model}` : ""}${r.rounds ? `, ${r.rounds} rounds` : ""}</span>
      <span class="who">${when}</span>
      <span class="usd">${money(r.usd)}</span>
    </div>`;
  }).join("");
  const t = report.total || { own: 0, krate: 0 };
  const m = report.month || { own: 0, krate: 0 };
  // Nothing spent, nothing to show. Four "$0.00" cards and "Krate paid for
  // your first app" were shown to somebody who had made nothing (K-781).
  const spent = (Number(report.builds) || 0) > 0 || t.own > 0 || t.krate > 0 || rows.length > 0;
  if (!spent) {
    box.remove();
    return;
  }
  box.innerHTML = `
    <h3>What you have spent</h3>
    <p class="set-sub">Priced from the model's own token counts, per build.
    ${t.krate > 0 ? "Krate paid for your first app. " : ""}Anything on your key
    is billed by your provider, not by us.</p>
    <div class="web-spend-cards">
      <div class="web-spend-card"><div class="n">${money(t.own)}</div><div class="k">your key, all time</div></div>
      <div class="web-spend-card"><div class="n">${money(m.own)}</div><div class="k">your key, 30 days</div></div>
      <div class="web-spend-card"><div class="n">${money(t.krate)}</div><div class="k">funded by Krate</div></div>
      <div class="web-spend-card"><div class="n">${report.builds || 0}</div><div class="k">builds</div></div>
    </div>
    ${rows
      ? `<div class="web-spend-rows">${rows}</div>`
      : '<p class="web-spend-empty">Nothing yet. Your first build will show up here with what it cost.</p>'}
  `;
}

/* ---- Plan or Build, chosen before you type ------------------------------
 *
 * Studio's desktop flow always plans first: the request is looked at, a
 * question or a plan comes back, and the build starts after that. Good for
 * somebody who has used it before; on the web it means a new person types a
 * sentence and gets a conversation when they expected an app.
 *
 * So the browser asks once, in the composer, before anything is typed:
 *
 *   Build  -- the default. Up to three questions when the answer would
 *             change what gets built, then it builds. (Today's behaviour.)
 *   Plan   -- a plan and nothing else. No build, no file, no spend beyond
 *             the one short answer.
 *
 * Plan mode is a promise: choosing it must never produce an app. That is
 * enforced in `create_app` below, not only in the UI, because a stray
 * "build it" in the chat would otherwise walk straight past the choice.
 */
const MODE_KEY = "krate_web_mode";
function webMode() {
  try { return localStorage.getItem(MODE_KEY) === "plan" ? "plan" : "build"; } catch (e) { return "build"; }
}
/* The switch itself -- drawn in every prompt bar, remembered under
 * MODE_KEY -- lives in Studio (app.js), because the desktop has it too.
 * What stays here is the promise, enforced in create_app above. */

/* ---- what a tab must not be offered -------------------------------------
 *
 * Studio's settings are written for a computer: a folder apps are written
 * to, a terminal to install a command into, a command of your own to author
 * with. In a browser every one of those is either a refusal dressed as a
 * button or, worse, a control that looks live and does nothing.
 *
 * A refusal in plain words is right when somebody ASKED for the thing (Run
 * it, Reveal). It is wrong for a settings row, which nobody asked for and
 * which is read as a list of what this product can do. So these are
 * removed, not disabled: a greyed-out row still says "this exists, but not
 * for you", and that is not true either -- it exists on the desktop, which
 * is one download away and is named in the rows that stay.
 *
 * Removed by the label the person reads, not by an id: a row that gets
 * renamed should stop matching and be re-judged, rather than silently keep
 * hiding the wrong thing.
 */
const DESKTOP_ONLY_ROWS = [
  "Output folder",       // no folder to write to
  "Where your apps are", // the browser's downloads folder is the OS's business
  "Your own command",    // no processes to run
];

function trimDesktopOnly() {
  document.querySelectorAll(".set-row").forEach((row) => {
    const label = row.querySelector(".lab");
    if (label && DESKTOP_ONLY_ROWS.includes(label.textContent.trim())) row.remove();
  });
  // The terminal group ships hidden and is unhidden on a desktop; make sure
  // nothing here ever shows it.
  const term = document.getElementById("setTerminalGroup");
  if (term) term.remove();
  // Refreshing the AI list asks which coding tools are installed on this
  // machine. In a tab the answer is always the same one AI, so the button
  // is a control that cannot change anything.
  const aiRefresh = document.getElementById("aiRefresh");
  if (aiRefresh) aiRefresh.closest(".ai-actions")?.remove();
  // "Open a file" runs a .krate from this computer, and a tab runs nothing:
  // it fell through to the run sheet for the latest app, which is not what
  // anybody pressing it asked for.
  document.getElementById("openKrateBtn")?.remove();
  // A settings group whose every row has gone should go too, or the sheet
  // grows headings standing over nothing.
  document.querySelectorAll(".set-group, .set-panel").forEach((group) => {
    if (!group.querySelector(".set-row")) group.remove();
  });
}

/* Wording that is true on a desktop and false in a tab.
 *
 * Studio says "on this computer" because that is where a desktop Studio
 * keeps things. In a browser the apps live in the account, reachable from
 * any machine the person signs in on -- which is the whole reason the web
 * Studio exists. Leaving the desktop sentence in place tells somebody
 * their work is stuck on the device they happen to be holding.
 *
 * Rewritten rather than removed: each of these sentences is doing a job,
 * and a blank where an explanation was is its own defect. Matched on the
 * exact desktop string so a future edit to the copy fails loudly here
 * (the sentence simply stays) instead of silently rewriting something
 * else. */
const WEB_WORDING = [
  [
    "Everything you have made on this computer. Open one to change it or send it on.",
    "Everything you have made. Open one to change it or send it on.",
  ],
  ["all together, on this computer", "all together"],
  ["Your apps stay on this computer", "Your apps stay in your account"],
  ["How Krate looks on this computer.", "How Krate looks for you."],
  // The session log is the local build workspace: the agent's transcript,
  // the generated lib.rs, the Cargo.toml. A browser build happens on the
  // build service and leaves none of that here, so the desktop sentence
  // promises an attachment that cannot be made. The ticket itself works;
  // only the promise about what rides with it is wrong.
  [
    "Goes to us with the session log attached; replies land in this window",
    "Goes to us, and replies land in this window",
  ],
  // The AI panel, which on a desktop lists the coding tools the person has
  // installed and how to fix each one. In a tab there is one AI, ours, and
  // nothing to install, pick, refresh or sign into -- so every sentence in
  // this panel was false at once: "Installed tools" over a list of one,
  // "the AI you already have" when it is ours, a Refresh button for a list
  // that cannot change, and a pointer to a Terminal fold a browser has no
  // way to open.
  ["Installed tools", "The AI that builds your app"],
  // The two long sentences in this panel wrap across lines in the HTML, so
  // their text nodes carry the source's newlines and indentation. This
  // table matches whole text nodes exactly, which a wrapped sentence
  // cannot survive -- they are rewritten in `speakWebAi` instead, on
  // collapsed whitespace.
];

/* The composer's hints are written for a keyboard and a wide screen. On a
 * touch screen the first is untrue -- there is no Return key to press --
 * and the second is 74 characters, which wrapped to two right-aligned
 * lines and left the word "edits" sitting alone against the edge.
 *
 * Applied only under `pointer: coarse`, so a laptop keeps the longer
 * sentence, and re-applied on a timer because Studio rewrites this line
 * itself when a build finishes (setRevisePlaceholders). */
const TOUCH_WORDING = [
  ["↩ to make it · shift-↩ for a new line", "Describe it in a sentence"],
  ["Building · the square stops it", "Building · tap ■ to stop"],
];

/* The placeholders have the same problem for the same reason. The session
 * one was "Want it different? Say what to change…", which needed 252px in a
 * 249px phone field; it is now short enough everywhere, desktop included,
 * so only the home one is swapped here. */
const TOUCH_PLACEHOLDERS = [
  ["Describe the app you want…", "Describe your app…"],
];

function speakTouchWording() {
  // Width as well as touch. A touchscreen laptop reports `pointer: coarse`
  // at 1440px, where the composer has all the room the long sentence needs
  // -- shortening it there would be a downgrade for no reason. The
  // breakpoint matches the stylesheet's own phone rules.
  if (!window.matchMedia) return;
  if (!matchMedia("(pointer: coarse)").matches) return;
  if (!matchMedia("(max-width: 860px)").matches) return;
  const hint = document.getElementById("composerHint");
  if (hint) {
    const text = hint.textContent.trim();
    for (const [wide, touch] of TOUCH_WORDING) {
      if (text === wide) { hint.textContent = touch; break; }
    }
  }
  const box = document.getElementById("prompt");
  if (box) {
    for (const [wide, touch] of TOUCH_PLACEHOLDERS) {
      if (box.placeholder === wide) { box.placeholder = touch; break; }
    }
  }
}

/* The Details sheet's source row, which no static rewrite can reach.
 *
 * `session_source_dir` answers "source" -- a sentinel `reveal` matches on
 * to hand over the Cargo project as a download. Studio prints whatever it
 * is given as a file path, so the sheet showed the bare word "source"
 * where a path belongs, over buttons reading "Open the folder" and "Copy
 * the path". Both work -- they download the project -- but neither says
 * so, and the path they name does not exist.
 *
 * Written after the sheet is filled rather than rewritten from the table
 * above, because `showInfo` sets these nodes itself when the sheet opens:
 * a boot-time pass would be overwritten by the next click.
 */
function speakWebSource() {
  const line = document.getElementById("infoSourcePath");
  if (line && line.textContent.trim() === "source") {
    line.textContent = "The app's Rust project, ready to download.";
  }
  const open = document.getElementById("infoOpenSource");
  if (open && open.textContent.trim() === "Open the folder") {
    open.textContent = "Download the project";
  }
  // There is no path to put on a clipboard in a tab.
  const copy = document.getElementById("infoCopySource");
  if (copy) copy.remove();
  // The terminal line names the AI that made the app, and on the web that
  // is ours -- but `--agent krate` is not a thing the CLI accepts, so
  // copying the line gave somebody a command that cannot run. On their own
  // machine the AI is theirs, and the placeholder says so.
  const cmd = document.getElementById("infoCmd");
  if (cmd && cmd.textContent.includes("--agent krate")) {
    cmd.textContent = cmd.textContent.replace("--agent krate", "--agent <your-ai>");
  }
}

/* The AI panel's two wrapped sentences.
 *
 * On a desktop this panel lists the coding tools the person has installed
 * and the one-line fix for each. In a tab there is one AI, ours, and
 * nothing to install, pick or sign into -- so both sentences were false,
 * and one of them pointed at a Terminal fold a browser cannot open.
 *
 * Matched on collapsed whitespace rather than through WEB_WORDING, because
 * both wrap across several lines in the HTML: their text nodes carry the
 * source's newlines and indentation, and the table compares whole nodes.
 */
const WEB_AI_WORDING = [
  // Settings > Your AI. "Never holds their keys" is a desktop fact.
  [
    /^Who writes your apps\. Krate works with the AI tools you already have, and never holds their keys\.$/,
    "Who writes your apps. Here in the browser, Krate's own AI builds them; on your own machine, Krate Studio drives the AI you already have.",
  ],
  [
    /^Krate works with the AI you already have\. Pick one\s+that is ready, or follow its one-line fix\. Its sign-in stays with\s+that tool, and Krate never holds its keys\.$/,
    "Krate's own AI builds your app here. Nothing to install, and no key of yours is ever held.",
  ],
  [
    /^Signed in somewhere else just now\? Press Refresh\.\s+Prefer a terminal\? Each fix's exact command is under its Terminal fold\.$/,
    "On your own machine, Krate Studio drives the AI you already have instead.",
  ],
];

function speakWebAi() {
  for (const el of document.querySelectorAll(".set-sub, .ai-note")) {
    const text = el.textContent.trim();
    for (const [desktop, web] of WEB_AI_WORDING) {
      if (desktop.test(text)) { el.textContent = web; break; }
    }
  }
}

function speakWebWording() {
  // Text nodes only: rewriting innerHTML would drop the handlers Studio
  // has already bound to the buttons inside these blocks.
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  const hits = [];
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    const text = n.nodeValue.trim();
    if (!text) continue;
    for (const [desktop, web] of WEB_WORDING) {
      if (text === desktop) hits.push([n, n.nodeValue.replace(desktop, web)]);
    }
  }
  for (const [node, value] of hits) node.nodeValue = value;
  return hits.length;
}

/* Port, where no folder can be chosen: the same door, asking for what
 * works there (see cannotPickFolders). */
function speakWebPort() {
  if (!cannotPickFolders()) return;
  const title = document.querySelector("#homePortDrop .kr-ta2 b");
  const sub = document.querySelector("#homePortDrop .kr-ta2 small");
  if (title) title.textContent = "Choose a .zip of an app you already have";
  if (sub) sub.textContent = "Electron, Tauri or a web app, zipped. On GitHub: Code, then Download ZIP. Krate shows the plan first.";
  const link = document.getElementById("homePort");
  if (link) link.textContent = "Have an app already? Choose its .zip and I'll port it.";
  const go1 = document.querySelector("#homePortDrop .kr-portgo");
  if (go1) go1.textContent = "Choose a .zip";
  const choose = document.getElementById("homePortChoose");
  if (choose && choose.lastChild && choose.lastChild.nodeType === 3) choose.lastChild.nodeValue = "Choose a .zip";
  const go = document.getElementById("homePortGo");
  if (go) go.title = "Choose a .zip";
}

function speakWeb() {
  // Nothing to swap in onboarding: a tab never shows it (see the
  // krate-onboarded flag at the top). The desktop's wording is its own.
  // On a desktop, a failed build can be retried with a different AI --
  // that is the point of Studio driving the one you already have. Here
  // there is only ours, so the button would lead to a picker with one
  // entry and no answer. Offering it would be a dead end dressed as help.
  const switchAi = document.getElementById("switchAiBtn");
  if (switchAi) switchAi.remove();
  // The report sheet's promise, true of a tab: the account is whatever
  // they signed in with (GitHub, Google or an email), and a tab reads
  // nothing of the device at all -- "this computer" read wrong on a phone.
  const repFine = document.querySelector("#reportSheet .rep-fine");
  if (repFine) {
    repFine.textContent = "Your account name goes with it so we can reply. Nothing else is read: no other apps, no files you did not attach, no keys. You can open the file yourself first.";
  }
  // Studio checks GitHub for a newer desktop release and offers the
  // download; in a tab there is nothing to update, and "Update to v0.3.0"
  // on a website is a lie about a file that does not exist here. The check
  // itself runs in Studio's code; the chip is simply never shown.
  for (const id of ["updateChip", "dockBadge"]) {
    const el = document.getElementById(id);
    if (el) el.remove();
  }
  try {
    const sheet = document.createElement("style");
    sheet.textContent = SPEND_CSS;
    document.head.appendChild(sheet);
  } catch (e) {}
  // Studio paints its home a beat after boot, so the composer may not
  // exist yet when this first runs.
  trimDesktopOnly();
  speakWebWording();
  speakTouchWording();
  speakWebPort();
  // Studio rewrites the composer's hint itself when a build finishes, so
  // a one-shot pass at boot would be undone a minute later. Watching the
  // one element is cheaper and more honest than re-scanning on a timer.
  const hintEl = document.getElementById("composerHint");
  const promptEl = document.getElementById("prompt");
  if (window.MutationObserver) {
    const watch = new MutationObserver(speakTouchWording);
    if (hintEl) watch.observe(hintEl, { childList: true, characterData: true, subtree: true });
    // The placeholder is an attribute, not a text node, so it needs its
    // own filter -- the hint's childList watch would never see it change.
    if (promptEl) watch.observe(promptEl, { attributes: true, attributeFilter: ["placeholder"] });
  }
  // Crossing the breakpoint the other way needs Studio's own longer text
  // back, which only it knows -- so ask for it rather than keeping a copy:
  // the screen that owns this line repaints it.
  if (window.matchMedia) {
    matchMedia("(max-width: 860px)").addEventListener?.("change", (e) => {
      if (!e.matches && typeof window.setRevisePlaceholders === "function") {
        try { window.setRevisePlaceholders(); } catch (err) {}
      }
      speakTouchWording();
    });
  }
  // The settings sheet is in the page from the start, but a pane can be
  // painted later; trim again when one is opened.
  document.addEventListener("click", () => setTimeout(() => {
    trimDesktopOnly();
    speakWebWording();
    speakWebSource();
    speakWebAi();
  }, 50), true);
  // Drawn when the AI settings open, because that is where the key lives
  // and the two questions -- whose key, and what has it cost -- are one
  // question. Re-read every time rather than cached: a number about money
  // that is quietly stale is worse than no number.
  document.addEventListener("click", (event) => {
    const opener = event.target.closest('[data-ai], #aiBtn, [data-sheet="ai"]');
    if (opener) setTimeout(paintSpend, 60);
  }, true);

  // Studio paints its home a beat after boot, so the box may not exist
  // yet when this first runs.
  restorePending();
  setTimeout(restorePending, 900);
  // After the restore above has run, so a sentence from the front page is
  // the one in the box when send is pressed.
  setTimeout(startFromFrontPage, 950);
}
if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", speakWeb);
} else {
  speakWeb();
}

/* Sign in after the first send, not before the Studio (F-307).
 *
 * Every build in a browser runs on our machine, so an account is required
 * to make anything -- but a person arriving signed out sees the Studio
 * first and is asked at the moment they send their first prompt: Plan and
 * Make go to goSignIn with the request, which keeps it (START_KEY) and
 * sends it by itself once they are back. This used to send everyone to
 * /login before the Studio had drawn.
 *
 * /login itself must never bounce: it shows its card when there is no
 * token, so a failed sign-in cannot ping-pong between the two pages. */
function requireSignIn() {
  // Nothing to do at arrival: the ask is at the first send.
}
requireSignIn();

/* Two tabs, one account.
 *
 * People leave tabs open. Somebody builds in one and switches back to
 * the other, and that tab was showing the world as it was before: no new
 * app in the list, and a composer still offering to make the first one.
 * With one free app that reads as the app having vanished.
 *
 * The money was never at risk -- the wall is counted on the hub against
 * the account and the device, so a second tab cannot get a second free
 * app. This is only the display, and `storage` fires in every OTHER tab
 * whenever one of them writes, so the fix is to repaint on it.
 *
 * Guarded against a repaint storm: a burst of writes during one build
 * settles into a single repaint.
 */
(function keepTabsInStep() {
  if (!window.addEventListener) return;
  let due = null;
  window.addEventListener("storage", (event) => {
    // Sessions AND the make counter.
    //
    // This watched "krate-sessions" alone, so the other tab repainted its
    // app list and kept a stale free-app count beside it -- which is the
    // second half of the very confusion the comment above describes: the
    // composer still offering a free app that was already used. Both keys
    // are written when a build finishes, and both are display.
    if (event.key !== "krate-sessions" && event.key !== "krateMakes") return;
    clearTimeout(due);
    due = setTimeout(() => {
      // Studio owns its own painting; ask it to redraw rather than
      // reaching into its DOM from here.
      if (typeof window.renderSessions === "function") {
        localListShown().then((ok) => window.renderSessions(ok ? localSessions() : [])).catch(() => {});
      }
      if (typeof window.renderShelf === "function") {
        try { window.renderShelf(); } catch (e) {}
      }
      // The counter has its own painter. Without this the chip in the
      // other tab keeps the number it had when that tab was opened.
      if (typeof window.renderFreeCount === "function") {
        try { window.renderFreeCount(); } catch (e) {}
      }
    }, 250);
  });
})();

console.info("krate: studio bridge ready (hub + builder)");

/* The browser's own back button, and the phone's back swipe.
 *
 * Studio swaps screens by class: showView hides one and shows another, and
 * nothing was ever written to the browser's history. So back from a session
 * did not go up one screen -- it LEFT Studio, because the previous history
 * entry was whatever page the person was on before they arrived. On a phone
 * that is the edge swipe, which people do constantly and without thinking.
 *
 * Fixed here rather than in app.js because it is a browser fact: the desktop
 * shell has no browser back button and no history to keep in step.
 *
 * The screen is kept in history.state rather than the URL. A ?view= would be
 * shareable, which sounds better until somebody sends a friend a link to a
 * session that only exists in their browser.
 */
(function keepBrowserBackHonest() {
  if (!window.history || !window.history.pushState) return;
  if (typeof window.showView !== "function") {
    // app.js has not booted yet. It declares showView at the top level of a
    // classic script, so it lands on window -- wait for it rather than
    // guessing at load order.
    let tries = 0;
    const wait = setInterval(() => {
      if (typeof window.showView === "function" || ++tries > 200) {
        clearInterval(wait);
        if (typeof window.showView === "function") keepBrowserBackHonest();
      }
    }, 50);
    return;
  }

  const real = window.showView;
  // Where back goes from each screen. A screen missing from this map is a
  // screen back should leave alone.
  const UP = {
    session: "home",
    apps: "home",
    cloud: "home",
    appDetail: "cloud",
  };
  // The gate and onboarding are not places to go back INTO: a person who has
  // signed in should not land on the sign-in screen by pressing back.
  const NO_ENTRY = new Set(["gate", "onboard"]);

  let current = null;
  let restoring = false;

  window.showView = function (name) {
    real(name);
    if (restoring) return;
    if (name === current) return;
    current = name;
    try {
      if (NO_ENTRY.has(name)) {
        history.replaceState({ krateView: name }, "");
      } else {
        history.pushState({ krateView: name }, "");
      }
    } catch (e) {
      // A history that refuses to be written is not worth breaking the
      // screen change over.
    }
  };

  window.addEventListener("popstate", (event) => {
    const want = event.state && event.state.krateView;
    if (!want) {
      // Popped past Studio's own entries: send them to the screen back
      // would have gone to, rather than letting the page sit on whatever
      // was showing. Leaving Studio needs one more press than that.
      const up = UP[current];
      if (!up) return;
      restoring = true;
      try { real(up); current = up; } finally { restoring = false; }
      try { history.replaceState({ krateView: up }, ""); } catch (e) {}
      return;
    }
    restoring = true;
    try { real(want); current = want; } finally { restoring = false; }
  });

  // Whatever is showing when this runs is the first entry, so the first
  // back press has somewhere to land.
  try {
    const showing = ["home", "session", "apps", "cloud", "appDetail", "gate", "onboard"]
      .find((n) => {
        const el = document.getElementById({
          home: "viewHome", session: "viewSession", apps: "viewApps",
          cloud: "viewCloud", appDetail: "viewApp", gate: "viewGate",
          onboard: "viewOnboard",
        }[n]);
        return el && !el.classList.contains("hidden");
      });
    if (showing) {
      current = showing;
      history.replaceState({ krateView: showing }, "");
    }
  } catch (e) {}
})();

/* The two answers to "do you have Krate?".
 *
 * Wired here rather than in app.js because the question only exists in a
 * browser: the desktop Studio opens the app itself and never asks.
 */
(function wireFirstRun() {
  const sheet = document.getElementById("firstRunSheet");
  if (!sheet) return;
  const note = document.getElementById("frNote");
  const app = () => ({
    url: sheet.dataset.appUrl || "",
    name: sheet.dataset.appName || "app.krate",
  });

  // Open it here: the app goes up unlisted -- the same bytes always get
  // the same id, and an app already in the gallery keeps its listing --
  // and the tab Player runs it. The new tab is opened inside the press,
  // before anything is awaited, or a browser treats it as a pop-up.
  document.getElementById("frHereBtn")?.addEventListener("click", async () => {
    const { url, name } = app();
    const tab = window.open("about:blank", "_blank");
    if (note) note.textContent = "Getting it ready…";
    try {
      const out = await publishWebApp({ path: url, name: name.replace(/\.krate$/, ""), unlisted: true, quiet: true }, bridge.token);
      const hash = String((out && (out.full_url || out.url)) || "").split("/").pop().split("?")[0];
      if (!/^[0-9a-f]{64}$/.test(hash)) throw new Error("The app could not be put online to open here.");
      const run = `${HUB}/run/${hash}?via=studio`;
      if (tab) {
        tab.opener = null;
        tab.location.href = run;
      } else {
        location.assign(run);
      }
      if (note) note.textContent = "";
      sheet.classList.add("hidden");
    } catch (err) {
      if (tab) tab.close();
      if (note) note.textContent = String((err && err.message) || err);
    }
  });

  document.getElementById("frHaveBtn")?.addEventListener("click", async () => {
    // Taking them at their word is the whole point of asking. If they were
    // wrong, the download still sits in their downloads folder and the
    // Ship it sheet still offers the gift, so nothing is lost.
    rememberHasKrate();
    sheet.classList.add("hidden");
    const { url, name } = app();
    try {
      await downloadApp(url, name);
    } catch (err) {
      if (note) note.textContent = String((err && err.message) || err);
      sheet.classList.remove("hidden");
    }
  });

  document.getElementById("frNeedBtn")?.addEventListener("click", async () => {
    const { url, name } = app();
    // Their app first, then the player. In this order the file is already
    // waiting when the install finishes, so the last thing they do is open
    // their own app rather than hunt for it.
    //
    // A phone gets no download at all: nothing there can open it, and a
    // file that cannot open is worse than a sentence saying so.
    if (thisSystem() !== "phone") {
      try {
        await downloadApp(url, name);
      } catch (e) {
        // The player page is still worth reaching even if this failed.
      }
    }
    sheet.classList.add("hidden");
    window.open("https://krate.tech/open/", "_blank", "noopener");
  });
})();

/* "Send the file", in a tab.
 *
 * On a desktop it makes a card -- a picture of the app with the app inside
 * -- and that needs the engine, which a tab does not have. So the option
 * was offered here and then refused ("The card is made in Studio on your
 * computer"). The app file itself can be emailed or messaged like any
 * other, so in a tab this option hands it over, and says what it does.
 * Captured before Studio's own handler so the refusal never runs.
 */
(function sendTheFileFromATab() {
  const btn = document.getElementById("sendCardBtn");
  if (!btn) return;
  const line = btn.querySelector("span");
  if (line) {
    line.textContent =
      "Download the app, then email or message it like any file. "
      + "Whoever gets it opens it with Krate.";
  }
  btn.addEventListener("click", async (event) => {
    event.preventDefault();
    event.stopImmediatePropagation();
    const app = currentWebApp(null);
    if (!app) return;
    try {
      await downloadApp(app.url, app.name);
      document.getElementById("sendSheet")?.classList.add("hidden");
      if (typeof say === "function") {
        say("KRATE", `Downloaded ${app.name}. Attach it to an email or a message; whoever gets it double-clicks it to open it with Krate.`, null, { variant: "note" });
      }
    } catch (err) {
      const note = document.getElementById("sendCardNote");
      if (note) note.textContent = String((err && err.message) || err);
    }
  }, true);
})();


/* Pick a build back up after a refresh.
 *
 * The job id is now written down when a build starts, so a tab that comes
 * back can reattach to a build still running on the service. Without this
 * the person landed on Home with an empty thread and no way to reach the
 * app they had waited minutes for -- while it went on being built, and went
 * on counting against their allowance.
 *
 * Reattaches when the job is still going. A job that finished while the
 * tab was away has its result written into the session here -- the tab
 * that would have written it was closed (K-886).
 */
(function pickTheBuildBackUp() {
  const rec = runningJob();
  if (!rec) return;
  let tries = 0;
  const wait = setInterval(async () => {
    if (++tries > 100) { clearInterval(wait); return; }
    if (typeof window.openSession !== "function") return;
    clearInterval(wait);
    let job;
    try {
      job = await builder(`/build/${rec.job}`);
    } catch (e) {
      // Only a definite "not there / not yours" drops the record. A network
      // failure keeps it, so the next load tries again (K-886).
      if (isFinalPollError(e)) forgetRunningJob();
      return;
    }
    // Finished while the tab was away: the result was NOT written anywhere
    // (the tab that would have written it was closed), so write it now and
    // show it. Discarding it here lost made apps (K-886).
    if (job && job.state === "done" && job.result) {
      forgetRunningJob();
      const result = resultFromJob(job);
      saveResultToSession(rec.session, rec.request, result);
      const session = localSessions().find((s) => s && s.id === rec.session);
      if (session && typeof window.openSession === "function") {
        try { window.openSession({ ...session, result }); } catch (e) {}
      }
      return;
    }
    if (!job || job.state !== "working") {
      forgetRunningJob();
      return;
    }
    const session = localSessions().find((s) => s && s.id === rec.session);
    if (session && typeof window.openSession === "function") {
      try { window.openSession(session); } catch (e) {}
    }
    // Re-enter the same polling loop the build started with, so the card
    // moves again from wherever the build has got to, and hand the promise
    // to Studio so it puts the build card back rather than sitting on
    // whatever stage the restored session happened to show.
    const again = watchJob(rec.job, rec.request, rec.session);
    if (typeof window.resumeRunningBuild === "function") {
      window.resumeRunningBuild(rec.request, again);
    } else {
      again.catch(() => {});
    }
  }, 100);
})();
