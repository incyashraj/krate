/* Is `a` a newer release than `b`? (IC-865)
 *
 * This was `localeCompare(..., {numeric: true})`, which is string ordering
 * with the digits grouped -- close enough to look right and wrong in three
 * ways that were each reproduced:
 *
 *   0.3.0-rc.1  vs  0.3.0        said the candidate was newer than the final
 *   0.3.0       vs  0.3.0-rc.1   said the final was NOT newer than the rc
 *   1.0.0+build.2 vs 1.0.0+build.1  ranked build metadata, which SemVer says
 *                                   must not affect precedence
 *
 * The middle one is the one that hurts: somebody on a release candidate is
 * never offered the finished release, and never finds out why.
 *
 * So this follows the SemVer rule instead: compare the numbers, and a
 * version WITH a pre-release is older than the same version without one.
 * Build metadata is ignored entirely, because the specification says so.
 */
function isNewerVersion(a, b) {
  const parse = (text) => {
    // Build metadata after `+` never affects precedence.
    const [core, pre] = String(text).replace(/\+.*$/, "").split("-", 2);
    const numbers = core.split(".").map((n) => parseInt(n, 10) || 0);
    while (numbers.length < 3) numbers.push(0);
    return { numbers, pre: pre || null };
  };
  const left = parse(a);
  const right = parse(b);

  for (let i = 0; i < 3; i++) {
    if (left.numbers[i] !== right.numbers[i]) return left.numbers[i] > right.numbers[i];
  }

  // Same numbers. A pre-release is older than the release it precedes.
  if (left.pre === null && right.pre !== null) return true;
  if (left.pre !== null && right.pre === null) return false;
  if (left.pre === null && right.pre === null) return false;

  // Both pre-releases: compare dot-separated identifiers, numbers
  // numerically and anything else as text, per the specification.
  const lp = left.pre.split(".");
  const rp = right.pre.split(".");
  for (let i = 0; i < Math.max(lp.length, rp.length); i++) {
    const x = lp[i];
    const y = rp[i];
    if (x === undefined) return false;
    if (y === undefined) return true;
    const bothNumeric = /^\d+$/.test(x) && /^\d+$/.test(y);
    if (bothNumeric) {
      if (+x !== +y) return +x > +y;
    } else if (x !== y) {
      return x > y;
    }
  }
  return false;
}

/* Krate Studio, the front of it.
 *
 * Three views -- gate, home, session -- and one build state machine:
 * idle -> building -> done | failed. The backend is the krate engine spawned
 * by the Tauri shell; every line it prints streams in as an event. In a
 * plain browser (no Tauri) a mock backend stands in, so the design can be
 * seen and judged without building the shell.
 *
 * Sessions are whole conversations saved as JSON through the shell. Coming
 * back to one restores the thread and the finished app, and the next
 * message revises that same app -- the "someone told me my timer needs a
 * reset button, let me go fix that" path.
 */

"use strict";

const tauri = window.__TAURI__ || null;
const $ = (id) => document.getElementById(id);

/* Storage that cannot take the page down with it.
 *
 * `localStorage` does not merely return null when site data is blocked --
 * the ACCESSOR THROWS. In a private window, or with third-party data
 * blocked, `localStorage.getItem(...)` raises SecurityError before it
 * returns anything.
 *
 * Nine reads and writes in this file were unguarded, and one of them was
 * fatal: `setupDivider()` reads "krate.railWidth" and is called on the line
 * before `boot()`. So in a private window the throw escaped, boot never
 * ran, and the whole Studio was a blank page -- no error the person could
 * see, no Studio. Measured, with a negative control: the shipped function
 * against a throwing store gives SecurityError; the same code against a
 * working store runs to the end.
 *
 * `bridge.js` guards all 18 of its accesses. This file guarded some and not
 * others, which is what a per-call-site rule always decays into, so the
 * rule is now a function: nothing in here touches localStorage directly.
 * A read returns null when storage is unavailable, a write is a no-op, and
 * losing a remembered rail width is not worth a blank screen.
 */
function lsGet(key) {
  try {
    return localStorage.getItem(key);
  } catch (e) {
    return null;
  }
}
function lsSet(key, value) {
  try {
    localStorage.setItem(key, value);
    return true;
  } catch (e) {
    return false;
  }
}
function lsRemove(key) {
  try {
    localStorage.removeItem(key);
  } catch (e) {}
}
/* The person's own things -- the name they gave, their support threads,
 * the email Make-it-for-me remembers -- are cleared when they sign out,
 * and another tab still holding them used to write them back for whoever
 * used the browser next (K-1559). On the web the bridge knows when this
 * tab's person is gone (personGone, in bridge.js: signed out or another
 * account signed in, here or in another tab); then the write is dropped.
 * The desktop has no bridge and writes as before. */
function personSet(key, value) {
  try {
    if (typeof personGone === "function" && personGone()) return false;
  } catch (e) {}
  return lsSet(key, value);
}

/* One door to the shell, and three things that can be behind it.
 *
 * On a desktop it is Tauri. In a browser it is the bridge, which answers
 * the same commands against the hub and the build service -- that is what
 * lets this exact interface be Studio in a tab rather than a second UI
 * written to look like one. And with neither, the design-time mock, so
 * the interface can be worked on with no backend at all.
 *
 * Nothing else in this file knows or cares which. */
const rawInvoke = (cmd, args) =>
  tauri
    ? tauri.core.invoke(cmd, args)
    : window.__KRATE_BRIDGE__
      ? window.__KRATE_BRIDGE__(cmd, args)
      : mockInvoke(cmd, args);

/* A session is data from disk and from the account's sync, so it is read
 * the way data is read: every message an object with text, and anything
 * else dropped. One `null` in one session's messages threw inside the Home
 * render and blanked all of Home -- the app list, the shelf, the AI row
 * (K-898). Normalised here, where sessions come in, so no reader has to. */
function normalSession(s) {
  if (!s || typeof s !== "object" || Array.isArray(s)) return null;
  const messages = Array.isArray(s.messages)
    ? s.messages
      .filter((m) => m && typeof m === "object" && !Array.isArray(m))
      .map((m) => ({ ...m, who: typeof m.who === "string" ? m.who : "KRATE", body: typeof m.body === "string" ? m.body : String(m.body ?? "") }))
    : [];
  return { ...s, messages };
}
const SESSION_LISTS = new Set(["sessions_list", "sessions_local"]);
const invoke = async (cmd, args) => {
  const out = await rawInvoke(cmd, args);
  if (SESSION_LISTS.has(cmd) && Array.isArray(out)) {
    return out.map(normalSession).filter(Boolean);
  }
  return out;
};

/* A newer Krate: ask, once per version, the way an app people like asks.
 *
 * When a newer release is out, Studio puts up "Install and restart" or
 * "Later". Later (or closing it) asks again the next day, never sooner;
 * installing downloads the verified installer (install_update) and
 * restarts into it. The chip in the bar stays as the way back to the same
 * question. Checked at start and every six hours for a Studio left open.
 * Never in a browser (the tab is always current) and never on a computer
 * whose organisation manages updates (IC-949): the shell answers those
 * with "Your organisation ..." and the question is not asked. */
const UPDATE_PROMPT_KEY = "krate.update.prompt";
const UPDATE_REASK_MS = 24 * 3600 * 1000;

function updatePromptDue(latest) {
  try {
    const seen = JSON.parse(localStorage.getItem(UPDATE_PROMPT_KEY) || "null");
    return !(seen && seen.v === latest && Date.now() < Number(seen.until || 0));
  } catch (e) { return true; }
}

function snoozeUpdatePrompt(latest) {
  try {
    localStorage.setItem(UPDATE_PROMPT_KEY, JSON.stringify({ v: latest, until: Date.now() + UPDATE_REASK_MS }));
  } catch (e) { /* storage refused: it may ask again next start, which is still right */ }
}

/// What a release changed, in lines a person reads: the changelog's own
/// bullets, each cut to its headline ("Make an app in a Claude chat"),
/// never GitHub's generated list of pull requests. A release made before the
/// changelog led its notes falls back to that list with the developer
/// machinery taken out (handles, links, "test(bundle):" prefixes).
function releaseNoteLines(body) {
  const text = String(body || "");
  const human = text.split(/^## What'?s Changed/m)[0];
  const headline = (b) => {
    // Code names and asides in brackets are for developers: "Serial ports
    // (device.serial), printers ..." reads as "Serial ports, printers ...".
    const clean = b.replace(/`/g, "").replace(/\s*\([^)]*\)/g, "").replace(/\s+([,.;:])/g, "$1").trim();
    const colon = clean.indexOf(": ");
    let t = colon > 0 && colon < 70 ? clean.slice(0, colon) : clean.split(/(?<=[.!?])\s/)[0];
    if (t.length > 84) t = t.slice(0, 82).replace(/[\s,;:]+\S*$/, "") + "\u2026";
    return t.replace(/[.:;,]$/, "");
  };
  const bullets = human.split("\n").filter((l) => /^\s*[-*]\s+\S/.test(l)).map((l) => headline(l.replace(/^\s*[-*]\s+/, "")));
  if (bullets.length) return bullets.slice(0, 5);
  const MACHINERY = /https?:\/\/|@[\w-]+|\(#\d+\)|#\d+\b|full changelog|^v?\d+\.\d+|^[a-z]+(\([^)]*\))?!?:\s/i;
  return text
    .split("\n")
    .map((l) => l.replace(/^[-*]\s*/, "").trim())
    .map((l) => l.replace(/\s+by\s+@[\w-]+.*$/i, "").trim())
    .filter((l) => l && !l.startsWith("#") && l.length < 120)
    .filter((l) => !MACHINERY.test(l))
    .slice(0, 4);
}

/// Download and check the newer Krate (install_update), telling `onStep`
/// what is happening as it goes: "Downloading Krate 0.6.1: 41 of 96 MB",
/// then the check. The share done is 0..1, or null when the size is unknown.
/// Before this the button sat frozen for the whole download (IC-1001).
async function installKrateUpdate(latest, onStep) {
  const mb = (n) => Math.max(1, Math.round(Number(n || 0) / 1048576));
  let off = null;
  try {
    off = await tauri.event.listen("update-progress", (e) => {
      const p = e.payload || {};
      if (p.phase === "verify") onStep("Checking it is the genuine Krate…", 1);
      else if (p.total) onStep(`Downloading Krate ${latest}: ${mb(p.done)} of ${mb(p.total)} MB`, p.done / p.total);
      else onStep(`Downloading Krate ${latest}: ${mb(p.done)} MB`, null);
    });
  } catch (e) { /* no progress events: the words below still say what is happening */ }
  onStep(`Downloading Krate ${latest}…`, 0);
  try {
    await invoke("install_update", { version: latest });
  } finally {
    if (off) off();
  }
}

/// The screen while Krate replaces itself, so the last thing a person sees
/// is "Installing Krate 0.6.1" and not a window that froze and vanished. The
/// next start says "Krate is now 0.6.1" (noteUpdatedKrate).
async function restartIntoUpdate(latest, mine, onFail) {
  const el = document.createElement("div");
  el.id = "krUpdating";
  el.className = "kr-updating";
  el.setAttribute("role", "status");
  el.setAttribute("aria-live", "polite");
  el.innerHTML = `<div class="kr-updating-card"><span class="kr-spin" aria-hidden="true"></span><h2>Installing Krate ${escapeHtml(latest)}</h2><p>This takes a few seconds.</p></div>`;
  document.body.appendChild(el);
  requestAnimationFrame(() => el.classList.add("on"));
  if (!mine) mine = String(await invoke("studio_version").catch(() => "")).replace(/^v/, "");
  try { localStorage.setItem("krate.update.from", JSON.stringify({ from: mine || "", to: latest, at: Date.now() })); } catch (e) { /* only the welcome-back line is lost */ }
  try {
    const how = await invoke("restart_for_update");
    el.querySelector("p").textContent = how === "installer"
      ? "The installer is opening. Follow it, and Krate opens with your apps and sessions as they were."
      : "Krate closes and opens again by itself. Your apps and sessions stay as they are.";
  } catch (err) {
    el.remove();
    try { localStorage.removeItem("krate.update.from"); } catch (e) { /* nothing to undo */ }
    onFail(String(err && err.message ? err.message : err).replace(/^error:\s*/i, ""));
  }
}

/// First start after an update that did not take: say why, once. The
/// installer step put the old version back and wrote the reason down.
async function noteFailedUpdate() {
  let out = null;
  try { out = await invoke("update_outcome"); } catch (e) { return; }
  if (!out || !out.version) return;
  const bar = document.createElement("div");
  bar.className = "kr-toast";
  bar.setAttribute("role", "status");
  bar.innerHTML = `<span>${escapeHtml(out.reason || `Krate ${out.version} was not installed.`)}</span>`;
  document.body.appendChild(bar);
  requestAnimationFrame(() => bar.classList.add("on"));
  setTimeout(() => { bar.classList.remove("on"); setTimeout(() => bar.remove(), 400); }, 9000);
}

/// First start after an update: say it worked, once.
function noteUpdatedKrate(version) {
  let rec = null;
  try {
    rec = JSON.parse(localStorage.getItem("krate.update.from") || "null");
    localStorage.removeItem("krate.update.from");
  } catch (e) { return; }
  if (!rec || Date.now() - Number(rec.at || 0) > 7 * 24 * 3600 * 1000) return;
  if (!isNewerVersion(version, rec.from || "0")) return;
  const bar = document.createElement("div");
  bar.className = "kr-toast";
  bar.setAttribute("role", "status");
  bar.innerHTML = `<i><svg viewBox="0 0 12 12" fill="none"><path d="M2.5 6.2 5 8.6l4.6-5" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg></i><span>Krate is now ${escapeHtml(version)}</span>`;
  document.body.appendChild(bar);
  requestAnimationFrame(() => bar.classList.add("on"));
  setTimeout(() => { bar.classList.remove("on"); setTimeout(() => bar.remove(), 400); }, 5000);
}

function openUpdatePrompt(latest, mine, notes) {
  const sheet = $("updSheet");
  if (!sheet) return;
  // Asked now: the next ask is tomorrow at the soonest, whatever happens.
  snoozeUpdatePrompt(latest);
  $("updSheetT").textContent = `Krate ${latest} is ready`;
  $("updSheetS").textContent = mine ? `You have ${mine}. Your apps and sessions stay as they are.` : "Your apps and sessions stay as they are.";
  const lines = releaseNoteLines(notes);
  $("updSheetList").innerHTML = (lines.length ? lines : ["Fixes and improvements"]).map((l) => `<li>${escapeHtml(l)}</li>`).join("");
  const now = $("updSheetNow");
  const later = $("updSheetLater");
  const note = $("updSheetNote");
  note.textContent = "";
  now.disabled = false;
  now.textContent = "Install and restart";
  later.disabled = false;
  $("updSheetBar").parentElement.classList.add("hidden");
  const close = () => sheet.classList.add("hidden");
  later.onclick = close;
  now.onclick = async () => {
    now.disabled = true;
    later.disabled = true;
    now.textContent = "Installing…";
    const bar = $("updSheetBar");
    bar.parentElement.classList.remove("hidden");
    bar.style.width = "0%";
    try {
      await installKrateUpdate(latest, (words, share) => {
        note.textContent = words;
        bar.style.width = share == null ? "" : `${Math.round(share * 100)}%`;
        bar.parentElement.classList.toggle("indet", share == null);
      });
    } catch (err) {
      bar.parentElement.classList.add("hidden");
      now.textContent = "Install and restart";
      const words = String(err && err.message ? err.message : err).replace(/^error:\s*/i, "");
      note.textContent = /^Your organisation/.test(words) ? words : `It did not download: ${words}. Try again, or later from Settings.`;
      now.disabled = false;
      later.disabled = false;
      return;
    }
    // A restart in the middle of a build would throw the build away: wait
    // for it, and say so.
    let waited = false;
    for (;;) {
      let busy = false;
      try { busy = await invoke("build_alive"); } catch (e) { busy = false; }
      if (!busy) break;
      if (!waited) note.textContent = "Downloaded. A build is running: Krate restarts as soon as it finishes.";
      waited = true;
      await new Promise((r) => setTimeout(r, 5000));
    }
    close();
    restartIntoUpdate(latest, mine, (words) => {
      sheet.classList.remove("hidden");
      bar.parentElement.classList.add("hidden");
      now.textContent = "Try again";
      now.disabled = false;
      note.textContent = words;
      later.disabled = false;
    });
  };
  sheet.onclick = (e) => { if (e.target === sheet && !now.disabled) close(); };
  sheet.classList.remove("hidden");
}

async function checkForNewerKrate() {
  if (!tauri) return;
  try {
    const mine = String(await invoke("studio_version")).replace(/^v/, "");
    noteUpdatedKrate(mine);
    noteFailedUpdate();
    // Through the shell, as Settings does: the window's CSP blocks a direct
    // fetch, so a check from here never once saw a newer release (K-994).
    const rel = await invoke("latest_release");
    const latest = String((rel && (rel.tag || rel.tag_name)) || "").replace(/^v/, "");
    if (!latest || latest === mine || !isNewerVersion(latest, mine)) return;
    const chip = $("updateChip");
    chip.textContent = `Update to v${latest}`;
    chip.classList.remove("hidden");
    // And the bell says there is something to read.
    $("sideBellDot")?.classList.remove("hidden");
    chip.onclick = () => openUpdatePrompt(latest, mine, rel.body);
    // The inbox, which the bell opens, leads with it.
    window.krInboxUpdate = { label: `Krate v${latest} is ready`, run: () => openUpdatePrompt(latest, mine, rel.body) };
    if (!updatePromptDue(latest)) return;
    // Never on top of another sheet (the welcome, a plan): wait for a clear screen.
    const ask = () => {
      // The welcome (#krOb) is not a sheet-wrap and once sat under this question.
      const open = [...document.querySelectorAll(".sheet-wrap")].some((s) => !s.classList.contains("hidden"))
        || !!document.querySelector("#krOb.on");
      if (open) { setTimeout(ask, 30000); return; }
      if (updatePromptDue(latest)) openUpdatePrompt(latest, mine, rel.body);
    };
    setTimeout(ask, 4000);
  } catch (e) { /* the check is a courtesy, never a failure */ }
}
checkForNewerKrate();
setInterval(checkForNewerKrate, 6 * 3600 * 1000);

/* The OS shapes the chrome: macOS keeps its traffic lights (the bar reserves
 * their run), Windows loses the native frame and gets our three buttons,
 * Linux keeps its native frame but has no lights to clear. */
(function () {
  // The desktop app's window only. In a browser tab there are no traffic
  // lights to clear and no frameless window to give buttons to: the web
  // Studio on a Mac reserved an empty corner and a wider rail, and on
  // Windows it drew minimise and close buttons inside the page (2026-10-06).
  if (!tauri) return;
  const ua = navigator.userAgent;
  // macOS is the only platform that overlays traffic lights on our
  // content, so it is the only one that should give up the top-left
  // corner for them. Marking it explicitly means the corner is reserved
  // where the lights exist and reclaimed everywhere else, instead of
  // every platform paying a macOS cost.
  if (ua.includes("Mac")) document.body.classList.add("macos");
  if (ua.includes("Windows")) {
    document.body.classList.add("windows");
    $("winControls").classList.remove("hidden");
    $("winMin").addEventListener("click", () => invoke("win_minimize").catch(() => {}));
    $("winMax").addEventListener("click", () => invoke("win_toggle_max").catch(() => {}));
    $("winClose").addEventListener("click", () => invoke("win_close").catch(() => {}));
  } else if (ua.includes("Linux")) {
    document.body.classList.add("linux");
  }
})();

/* The stages, shaped to where the time ACTUALLY goes.
 *
 * Measured across every real build (traces in ~/.krate/studio/builds):
 *
 *   reading Krate's API before the first line of code   272-696s  (5-11 min)
 *   writing + checking, the real loop                   the middle
 *   build + pack + permission wall, all three together    0-55s
 *
 * The old five stages lied in both directions. "Writing the code" lit up on the
 * engine's very first line and then sat there for ten minutes while the AI was
 * really READING -- so the longest, most opaque part of a build was labelled as
 * something else, and it read as frozen. Meanwhile three of the five stages
 * covered the last forty seconds and flickered past together.
 *
 * So: name the reading, because it is most of the wait and a person deserves to
 * know that is what is happening; keep writing and testing separate, because
 * they alternate and seeing which one is live is the useful signal; and merge
 * build/pack/wall into one "finishing" step, because to a person they are one
 * moment at the end.
 */
/* How many log lines a build keeps in state. The pane shows the tail, and a
 * long build prints thousands, so holding all of them would grow unbounded
 * for no benefit. */
const BUILD_LOG_LINES = 400;

const STAGES = [
  { key: "read",  label: "Reading Krate's API" },
  { key: "write", label: "Writing the code" },
  { key: "test",  label: "Testing it" },
  { key: "done",  label: "Finishing up" },
];

const state = {
  phase: "idle",
  session: null,        // { id, title, created, updated, messages, result }
  attachments: [],      // absolute paths staged for the next message
  planning: null,       // the pre-build conversation (K-123): request, qa, files
  watchdog: null,       // proves a build is alive, never just spinning (K-131)
  sawEngineLine: false, // has the engine said anything at all this build?
  lastRequest: null,    // what to retry if the watchdog ends a dead build
  cloud: [],            // apps read from Krate Cloud
  cloudCat: "all",      // which category chip is selected
  cloudApp: null,       // the published app being looked at
  agents: [],
  agent: "claude",
  outDir: "",
  account: null,
  startedAt: 0,
  timer: null,
  stageIndex: -1,
  lastFailed: null,     // the message to retry
  /* The live build's progress, held in STATE and not only in the DOM.
   *
   * Leaving the session view (to Cloud, say) and coming back used to show an
   * empty progress pane: the stage list, the log and the current line were
   * written straight into #stateBuilding and nothing kept a copy, so
   * re-entering un-hid a card whose content had been wiped. The build was
   * still running -- the person could see it was active -- and the right-hand
   * side said "you'll see the app preview here" (K-152).
   *
   * Keyed by session id so more than one build can be in flight at once and
   * each keeps its own progress. */
  builds: new Map(),    // sessionId -> { lines, stageIndex, nowLine, title, expect, startedAt }
};

/* ---- the profile picture, which is allowed to not load -------------------
 *
 * Every avatar is a REMOTE image on githubusercontent.com, and there are
 * ordinary reasons it never arrives: the machine is offline, a corporate
 * network blocks that host, the person deleted their photo, GitHub is rate
 * limiting. In all of those the <img> stays in the layout as a broken box,
 * and because the code hid the initial the moment it set a src, there was
 * nothing behind it -- an empty square where a face should be. That is the
 * "broken profile picture" people were seeing, and it was in four places.
 *
 * The rule: the initial is the truth and the photo is an enhancement. Show
 * the initial, ask for the photo, and only swap once it has actually
 * decoded. If it never does, nothing changes and nobody sees a failure.
 */
/* The avatar for someone with no name yet: a person outline. */
const ANON_AVATAR = '<svg viewBox="0 0 16 16" width="15" height="15" fill="none" aria-hidden="true"><circle cx="8" cy="5.6" r="2.6" stroke="currentColor" stroke-width="1.4"/><path d="M3.2 13.4c.7-2.3 2.6-3.6 4.8-3.6s4.1 1.3 4.8 3.6" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>';

function setAvatar(img, initialEl, url) {
  const showInitial = () => {
    if (img) {
      img.classList.add("hidden");
      img.removeAttribute("src");
    }
    if (initialEl) initialEl.classList.remove("hidden");
  };

  if (!img || !url) {
    showInitial();
    return;
  }

  // Start from the initial, not from a blank box: if the photo takes two
  // seconds the button should read as a person for those two seconds.
  showInitial();

  const probe = new Image();
  probe.onload = () => {
    // naturalWidth guards the case where a host answers 200 with an error
    // page -- onload fires, but there are no pixels.
    if (!probe.naturalWidth) return;
    img.src = url;
    img.classList.remove("hidden");
    if (initialEl) initialEl.classList.add("hidden");
  };
  probe.onerror = showInitial;   // stay as we are
  probe.src = url;
}

/* The progress record for a session, created on demand. */
function buildRecord(id) {
  if (!id) return null;
  let rec = state.builds.get(id);
  if (!rec) {
    rec = { lines: [], stageIndex: -1, nowLine: "", title: "", expect: "", startedAt: 0, shot: "" };
    state.builds.set(id, rec);
  }
  return rec;
}

/* The record for whichever build is running right now. */
function liveRecord() {
  return state.buildingSession ? buildRecord(state.buildingSession.id) : null;
}

/* ---- views ------------------------------------------------------------ */

/* The shelf's tabs describe what the shelf is showing. Examples navigates
 * away to the gallery, so coming back to home with Examples still lit
 * claimed the tray held examples while it held your apps. Home resets it. */
function resetShelfTab() {
  const mine = $("tabMine"), examples = $("tabExamples");
  if (!mine || !examples) return;
  mine.classList.add("on");
  mine.setAttribute("aria-selected", "true");
  examples.classList.remove("on");
  examples.setAttribute("aria-selected", "false");
}

function showView(name) {
  // Sessions are the one split-screen workspace in Studio. Its aurora is
  // contained behind the app object on the right instead of washing across
  // the conversation rail; every other page keeps the shared horizon.
  document.body.classList.toggle("session-view", name === "session");
  if (name === "home") resetShelfTab();
  for (const id of [
    "viewGate", "viewHome", "viewSession", "viewCloud", "viewApp",
    "viewApps", "viewOnboard", "viewIde",
  ]) {
    $(id).classList.add("hidden");
  }
  const view = $({
    gate: "viewGate", home: "viewHome", session: "viewSession",
    cloud: "viewCloud", appDetail: "viewApp", apps: "viewApps",
    onboard: "viewOnboard", ide: "viewIde",
  }[name]);
  view.classList.remove("hidden");
  revealIn(view);
  syncDock(name);
  syncRail(name);
  maybeWelcome(name);
}

/* The one-time "your first app is free" note.
 *
 * Shown on the maker, once ever, to somebody who has not made an app. A
 * person lands on a page that will write them software and nothing on it
 * says what that costs -- so the commonest first thought is "what is this
 * going to charge me", and the commonest first action is to leave.
 *
 * Conditions, all of them:
 *   - the HOME page, which is where making starts. Not the session view,
 *     where they are already making and a modal is in the way.
 *   - never shown before on this browser.
 *   - they have made nothing. Somebody returning to a made app does not
 *     need to be told their first one is free.
 *
 * localStorage rather than the account, deliberately: this is a nicety, and
 * a person who clears their browser seeing it twice costs nothing, while an
 * account round-trip would either delay it or show it late.
 */
const WELCOME_SEEN = "krate.welcome.seen.v1";

function maybeWelcome(name) {
  if (name !== "home") return;
  // The WEB only. Every sentence in this sheet is about the web version:
  // "nothing to install", one free app, and then an advert for Krate Studio
  // on your own machine.
  //
  // On the desktop all three are wrong at once. There is nothing to
  // install because they already installed it; nothing is "on us" because
  // their builds run on their own machine with their own AI and cost us
  // nothing to give; and the closing line recommends the product they are
  // currently looking at. The founder opened the PC version and was
  // offered a free first build he did not need and we were not giving.
  //
  // `tauri` is the shell test the rest of this file already uses, so the
  // desktop is the case that returns rather than the web being the case
  // that opts in -- a future third shell should have to say what it wants
  // here rather than inheriting the web's pricing story by default.
  if (tauri) return;
  // The welcome card (redesign.js) says this now, once per person: on a
  // first visit this note opened as a second popup on top of it. The card
  // marks this key when it closes, so an older cached page agrees.
  if (typeof window.krAccountOnboarded === "function") return;
  let seen = false;
  try {
    seen = localStorage.getItem(WELCOME_SEEN) === "1";
  } catch (e) {
    // Private windows and blocked site data throw here. Treat that as
    // "seen": a popup that cannot remember being dismissed would come back
    // on every navigation, which is worse than never showing it.
    seen = true;
  }
  if (seen) return;
  if (madeAnythingAlready()) return;
  const sheet = $("welcomeSheet");
  if (!sheet) return;
  sheet.classList.remove("hidden");
  try {
    localStorage.setItem(WELCOME_SEEN, "1");
  } catch (e) {
    // Nothing to do: it showed once this session, which is the intent.
  }
}

/* Whether this person has already made something.
 *
 * Read from whatever the page already knows rather than asking the hub: this
 * decides a greeting, and a greeting must not wait on the network.
 */
function madeAnythingAlready() {
  try {
    const shelf = document.querySelectorAll("#viewHome .card, #viewHome [data-app]");
    if (shelf && shelf.length) return true;
  } catch (e) {}
  return false;
}

/* Mark the rail row for the page actually showing.
 *
 * The rail used to mark itself on click and nowhere else, so every other
 * way into a page left it lying: the dock, the back button, a card in the
 * shelf, opening Settings from the bell. With the drawer closing on every
 * click that was invisible; keeping it open puts a wrong highlight on
 * screen the whole time you are reading the page it is wrong about.
 *
 * Driven from showView for the same reason syncDock is -- one place decides
 * which page is current, and both navigations read it rather than each
 * keeping its own idea. */
const RAIL_PAGES = { home: "home", apps: "all", cloud: "discover", ide: "ide" };

function syncRail(view) {
  const rows = document.querySelectorAll("#side .side-row");
  if (!rows.length) return;
  const wanted = RAIL_PAGES[view];
  for (const row of rows) row.classList.toggle("on", row.dataset.side === wanted);
  // Settings and Profile are rows in the drawer's foot, not the nav list.
  $("sideSettings")?.classList.toggle("on", view === "settings");
}

/* ---- the dock ----------------------------------------------------------
 * One element for the whole app, so switching pages never moves it. It
 * shows on the pages a person navigates between and hides during a build,
 * where the only way out is the session's own back button.
 *
 * The sliding pill is measured, not guessed: a label's width changes with
 * its text, so the highlight reads offsetLeft/offsetWidth of whatever is
 * selected rather than assuming equal buttons. */
/* Settings left this list when it became an overlay: the dock highlights
   the page you are ON, and an overlay does not change that -- the page
   behind it is still where you are. */
const DOCK_PAGES = { home: "home", apps: "apps", cloud: "cloud" };

function syncDock(view) {
  const wrap = $("dockwrap");
  if (!wrap) return;
  const shown = view === "home" || view === "apps" || view === "cloud"
    || view === "settings" || view === "profile";
  // Onboarding is a single path with its own buttons; a nav bar there
  // invites people to wander out of the one flow that explains the app.
  wrap.classList.toggle("hidden", !shown);
  if (!shown) return;

  const buttons = [...document.querySelectorAll("#dock button[data-page]")];
  const profile = $("dockProfile");
  buttons.forEach((b) => b.classList.remove("on"));
  profile.classList.toggle("on", view === "profile");

  const match = buttons.find((b) => DOCK_PAGES[b.dataset.page] === view);
  if (match) {
    match.classList.add("on");
    moveGlide(match);
  } else {
    // profile: the pill has nothing to sit under, so it collapses away
    $("dockGlide").style.width = "0px";
  }
  document.body.classList.remove("scrolled");
}

function moveGlide(button) {
  const glide = $("dockGlide");
  if (!glide || !button) return;
  glide.style.width = `${button.offsetWidth}px`;
  glide.style.transform = `translateX(${button.offsetLeft - 5}px)`;
}

/* The site's one motion idiom: translateY(14px) + opacity over 0.5s, on a
 * stagger. The site drives it from scroll position; a desktop app swaps
 * views instead, so each view replays its own stagger when it appears.
 * 60ms apart is enough to read as a sequence without anyone waiting. */
function revealIn(root) {
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
    root.querySelectorAll(".reveal").forEach((el) => el.classList.add("in"));
    return;
  }
  const items = [...root.querySelectorAll(".reveal")];
  // Inline, so nothing in the cascade can strand an element invisible.
  items.forEach((el) => {
    el.style.opacity = "0";
    el.style.transform = "translateY(14px)";
  });
  const showAll = () =>
    items.forEach((el) => {
      el.style.opacity = "1";
      el.style.transform = "none";
    });
  // A safety net, because the failure mode here is a blank screen.
  //
  // It has to be a TIMER, and it must not depend on a frame ever
  // arriving. macOS throttles requestAnimationFrame to nothing for a
  // window that is occluded or on a background display -- so the two
  // nested rAFs below never ran, the inline `opacity: 0` set above was
  // never undone, and the whole page stayed invisible while the
  // accessibility tree reported every element present at normal
  // coordinates. Measured by walking away from a live build and back: the
  // window painted only its background glow and did not recover until the
  // build finished minutes later (K-838).
  //
  // The old guard could not save it. `clearTimeout(root._revealGuard)`
  // ran on EVERY call, so each navigation disarmed the previous net, and
  // the replacement was itself waiting on the same starved timeline. Now
  // the timer is the floor: whatever happens to the frames, everything is
  // visible by then.
  clearTimeout(root._revealGuard);
  root._revealGuard = setTimeout(showAll, items.length * 60 + 900);
  // If the document is already hidden there is no animation to play and
  // no frame coming. Show it now rather than animating into a void.
  if (document.hidden) {
    showAll();
    return;
  }
  // And if the window is hidden BETWEEN now and the frames arriving, show
  // everything the moment it comes back rather than leaving the person
  // looking at a blank page until the timer expires. One-shot.
  const onVisible = () => {
    if (document.hidden) return;
    document.removeEventListener("visibilitychange", onVisible);
    showAll();
  };
  document.addEventListener("visibilitychange", onVisible);
  setTimeout(() => document.removeEventListener("visibilitychange", onVisible), 4000);
  // Two frames: the first paints the from-state, the second starts the
  // transition. One frame is not enough and the element simply appears.
  requestAnimationFrame(() =>
    requestAnimationFrame(() => {
      items.forEach((el, i) =>
        setTimeout(() => {
          el.style.opacity = "1";
          el.style.transform = "none";
        }, i * 60),
      );
    }),
  );
}

/* ---- the gate --------------------------------------------------------- */

async function boot() {
  try {
    const account = await invoke("account_status");
    if (account && account.signed_in) {
      state.account = account;
      // Signed in, but possibly never onboarded -- somebody who signed in
      // on an older build has an account and has still never been told
      // what a .krate is.
      if (await needsOnboarding()) {
        showView("onboard");
        obGo(1);
        return;
      }
      enterHome();
      return;
    }
    // Not signed in. That is no longer a wall: nothing but publishing
    // needs an account, so a first run goes to onboarding and everyone
    // else goes straight to the prompt box. The sign-in door is inside
    // onboarding (skippable) and on the profile page.
    if (await needsOnboarding()) {
      showView("onboard");
      obGo(1);
      return;
    }
    enterHome();
    return;
  } catch (err) {
    // A missing engine shows on the gate too -- there is nowhere better,
    // and a person facing a broken install needs the real reason rather
    // than a sign-in button that can never work. Never the build words
    // here: nothing was being built, and the raw reason goes to the log.
    invoke("dbg_log", { line: "boot failed: " + clip(err, 400) }).catch(() => {});
    $("gateError").textContent =
      "Krate's engine did not answer" + (String(err || "").trim() ? ": " + clip(err, 200) : ".") +
      " Reinstalling Krate usually fixes this.";
    $("gateError").classList.remove("hidden");
    $("loginBtn").disabled = true;
  }
  showView("gate");
  // One action on the first screen. The code path is the fallback for a
  // browser hand-off that is not going to arrive; it appears when the wait
  // says so, or the moment the browser path errors -- not as a second
  // button competing with the first before anything has gone wrong.
  clearTimeout(state.gateFallback);
  state.gateFallback = setTimeout(() => $("loginBtn").classList.remove("hidden"), 15000);
}

async function login() {
  $("loginBtn").disabled = true;
  $("gateError").classList.add("hidden");
  try {
    // This IS the "Use a code instead" fallback, so the device code is
    // right here. The primary button (loginBrowserBtn) opens the browser,
    // where all three doors are.
    await invoke("account_login");
    // The "done" step handler flips us in; this resolves after it.
  } catch (err) {
    $("gateStart").classList.remove("hidden");
    $("gateCode").classList.add("hidden");
    $("gateError").textContent = signInWords(err);
    $("gateError").classList.remove("hidden");
  } finally {
    $("loginBtn").disabled = false;
  }
}

/* Every door into the browser sign-in goes through here (K-971). The
 * krate:// hand-off is the fast path, but on Windows and Linux it lands in a
 * second process, and a door other than the gate or Publish never looked
 * again -- a sign-in finished in the browser showed up only after a
 * restart. So whichever door started it, Studio looks at the account every
 * few seconds for ten minutes and takes the person on as soon as it is
 * there. */
function beginBrowserSignIn(provider) {
  watchSignIn();
  return invoke("login_browser", provider ? { provider } : {});
}
function watchSignIn() {
  state.signInSince = Date.now();
  clearInterval(state.signInWatch);
  state.signInWatch = setInterval(async () => {
    if (!state.signInSince || Date.now() - state.signInSince > 10 * 60 * 1000) {
      clearInterval(state.signInWatch);
      const was = state.signInSince;
      state.signInSince = 0;
      if (was && window.krLoginStale) window.krLoginStale();
      // The popup still open: keep looking, every 15 s, until it closes. A
      // sign-in finished after ten minutes never landed on Windows and
      // Linux, where no krate:// event arrives.
      if (was && document.body.classList.contains("kr-lgopen")) {
        state.signInWatch = setInterval(async () => {
          if (!document.body.classList.contains("kr-lgopen")) { clearInterval(state.signInWatch); return; }
          try { const a = await invoke("account_status"); if (a && a.signed_in) signedInFromBrowser(a); } catch {}
        }, 15000);
      }
      return;
    }
    try {
      const a = await invoke("account_status");
      if (a && a.signed_in) signedInFromBrowser(a);
    } catch {}
  }, 3000);
}
function signedInFromBrowser(a) {
  clearInterval(state.signInWatch);
  state.signInSince = 0;
  state.account = a;
  renderAccount();
  // Signed in now: the company's apps are theirs to see.
  refreshCompanyApps(true);
  // The sign-in popup (redesign.js) says "you're in" and carries on itself.
  if (state.loginSurface === "popup" && window.krLoginDone) { window.krLoginDone(a); return; }
  if (state.loginSurface === "publish") {
    if (!$("pubSignin").classList.contains("hidden")) pubSigninDone();
    return;
  }
  if (!$("viewGate").classList.contains("hidden")) enterHome();
}
const HANDOFF_FAILED =
  "That sign-in did not reach Krate. Press Sign in again; the browser page from before will not work now.";

function onLoginStep(step) {
  // Sign-in can start from the gate OR from mid-app (the publish sheet).
  // The code and the outcome go to whichever surface asked; before this,
  // a publish-time sign-in rendered its code into the hidden gate view --
  // the browser opened on GitHub's code page while the code itself was
  // invisible. (K-210)
  if (state.loginSurface === "publish") { onPublishLoginStep(step); return; }
  if (state.loginSurface === "popup" && window.krLoginStep) { window.krLoginStep(step); return; }
  if (step.step === "code") {
    $("gateStart").classList.add("hidden");
    $("gateCode").classList.remove("hidden");
    $("gateCodeValue").textContent = step.code;
    // One click puts the code on the clipboard: on Windows the code was
    // half-buried and not selectable, and eight characters you cannot copy
    // is eight chances to mistype.
    $("gateCodeValue").onclick = async () => {
      try {
        await navigator.clipboard.writeText(step.code);
        $("gateCodeValue").classList.add("copied");
        setTimeout(() => $("gateCodeValue").classList.remove("copied"), 1200);
      } catch {}
    };
    $("gateUrl").textContent = step.url;
  } else if (step.step === "adopted") {
    // The identity was stored by the engine (browser hand-off); read it
    // back rather than trusting the URL's own fields.
    // Home only from the sign-in page: a sign-in that lands while the
    // person is somewhere else (Your apps, a session) leaves them there.
    if (!$("viewGate").classList.contains("hidden")) refreshAccountAndEnter();
    else invoke("account_status").then((a) => { if (a && a.signed_in) { state.account = a; renderAccount(); } }).catch(() => {});
  } else if (step.step === "done") {
    state.account = { signed_in: true, login: step.login, name: step.name, avatar_url: step.avatar_url };
    renderAccount();
    if (!$("viewGate").classList.contains("hidden")) enterHome();
  } else if (step.step === "error" || step.step === "handoff-failed") {
    $("gateStart").classList.remove("hidden");
    $("gateCode").classList.add("hidden");
    $("gateError").textContent = step.step === "handoff-failed" ? HANDOFF_FAILED : step.why;
    $("gateError").classList.remove("hidden");
  }
}

/* ---- home ------------------------------------------------------------- */

async function enterHome() {
  // Home shows no conversation, so none is current. The last one opened
  // stayed current, and whatever Studio said on Home -- "Connect an AI
  // first", "X is not ready, so I am using Y" -- was written into that
  // unrelated session and saved there (K-899). A running build is tracked
  // by state.buildingSession, not this.
  state.session = null;
  paintGreeting();
  showView("home");
  renderAccount();
  // The company's apps (IC-953): on launch, and again on coming back
  // after a minute; the clock below keeps them fresh while Studio is open.
  refreshCompanyApps();
  // Settings FIRST, then agents.
  //
  // These two lines were once the other way round, so a request submitted
  // before the async agent probe returned used the default "claude", and when
  // the probe did return, the settings load overwrote its choice. The chip
  // painted "Codex" while state.agent said "claude", and the build failed
  // naming an agent the user never picked. Settings load first, always.
  // Defaults if this ever fails. Nine places call `enterHome` without
  // awaiting it, and none catches, so a rejection here would abandon the
  // whole function: no sessions, no shelf, no agents, a blank Home with
  // nothing on screen saying why. Settings are a preference, not a
  // precondition, so they must never be the thing that stops Home
  // painting.
  let settings = {};
  try {
    settings = (await invoke("settings_get")) || {};
  } catch (e) { /* defaults below */ }
  state.outDir = settings.out_dir;
  state.agent = settings.agent || "claude";
  // The person's apps come from local disk in milliseconds; the agent probe
  // runs real tools and can take seconds (twenty, on a machine with one
  // broken provider). Awaiting the probe here meant every launch stared at a
  // home screen with no apps on it for that long. Paint the apps NOW; the
  // chip says "checking…" until the probe lands and updates it. A request
  // submitted before then is safe: runPlan awaits ensureUsableAgent, which
  // finishes the same probe before any agent is asked to work.
  // The same rule as the agent probe above, applied to the session list.
  //
  // On a desktop `sessions_list` reads local disk and returns in
  // milliseconds, so awaiting it cost nothing. In a browser it is a hub
  // round trip, and Home waited on it before painting anything -- which is
  // why pressing Back sat on the previous screen for several seconds while
  // the answer was already in local storage. Paint from the copy this
  // machine already has, then let the network correct it.
  //
  // `sessions_local` is the browser's instant read; a desktop has no such
  // command and falls through to the one call it always had.
  let painted = false;
  try {
    const quick = await invoke("sessions_local");
    if (quick) {
      renderSessions(quick);
      painted = true;
    }
  } catch (e) { /* desktop: no such command, and none needed */ }
  if (painted) {
    invoke("sessions_list")
      .then((full) => renderSessions(full))
      .catch(() => {});
  } else {
    // A list that fails to load must not stop Home from opening.
    try { renderSessions(await invoke("sessions_list")); } catch (e) { /* the shelf says it */ }
  }
  renderShelf();
  renderBuilding();
  refreshAgents();

  // Anything made on the web, brought home (K-362). The wall in the
  // browser promises "this session is waiting in Studio"; this is what
  // keeps that promise. It runs AFTER the first paint because it is a
  // network call and the apps already on this machine must not wait for
  // it, and it fails silently because a local list that is already right
  // is not improved by an error about the network.
  invoke("sessions_pull")
    .then(async (merged) => {
      if (merged > 0) renderSessions(await invoke("sessions_list"));
    })
    .catch(() => {});

  /* Land in the box.
   *
   * Home asks a question -- "What are we building?" -- and the answer is
   * typed into the field right under it, so the cursor should already be
   * there. It was not: onboarding focused the box on its last step, but a
   * normal launch put focus nowhere, and the first keystroke of every
   * session went into the void.
   *
   * Deferred a frame because showView has just swapped which view is
   * visible, and focusing an element that is still display:none silently
   * does nothing.
   *
   * Skipped when something else already has focus -- a person who reopened
   * the window mid-search should not have the caret yanked out of it.
   */
  requestAnimationFrame(() => {
    const box = $("homePrompt");
    if (!box || box.offsetParent === null) return;
    const busy = document.activeElement;
    if (busy && (busy.tagName === "INPUT" || busy.tagName === "TEXTAREA" || busy.isContentEditable)) return;
    box.focus({ preventScroll: true });
  });
}

/* A build keeps running while you browse. Without this the home screen looked
 * idle, the next request was refused with "one app is already being made",
 * and there was no way to reach the build to stop it. */
function renderBuilding() {
  // The composer's button is Send or Stop depending on whether a build is
  // running here, and every change to that fact passes through this
  // function -- so this is the one place that keeps the two in step.
  if (typeof syncSendMode === "function") syncSendMode();
  const bar = $("buildingNow");
  if (!bar) return;
  // Keyed on the building session alone, never on which view is showing:
  // opening another session used to smash the shared phase flag and make a
  // live build vanish from "making now" while it was still running.
  // The shelf's first tile now carries the running build (see renderShelf),
  // so this bar only shows where there is no shelf to carry it.
  const live = Boolean(state.buildingSession);
  const shelfShowing = !$("viewHome")?.classList.contains("hidden");
  bar.classList.toggle("hidden", !live || shelfShowing);
  // Redraw the shelf whichever way the fact changed.
  //
  // `if (live)` refreshed it while a build was running and never when one
  // ENDED -- so the tile kept saying "making..." after build.end, after
  // the .krate was on disk, and after the session file had its result. It
  // only corrected itself when an unrelated click forced a re-render
  // (K-840). The end of a build is exactly the moment that tile is wrong.
  renderShelf();
  if (live) {
    $("buildingNowTitle").textContent = state.buildingSession.title;
    // Clear any reveal from-state left on this bar.
    //
    // revealIn() snapshots `.reveal` elements when a view appears and sets
    // opacity:0 on each, then animates them back. But this bar is still
    // `hidden` at that moment -- renderBuilding un-hides it a couple of
    // awaits later, after the animation has already run and finished. So it
    // could come back invisible, or mid-transform: a live build that the
    // person knows is running, with nothing on the home page to show for it
    // (K-152). It is un-hidden after the fact, so it restores itself.
    bar.style.opacity = "1";
    bar.style.transform = "none";
  }
}

function renderAccount() {
  const a = state.account;
  if (!a) return;
  // The letter is written whatever happens. It used to be blanked to ""
  // whenever there was an avatar_url, so a photo that did not load left the
  // button completely empty.
  $("accountInitial").textContent = (a.login || "?")[0].toUpperCase();
  setAvatar($("avatar"), $("accountInitial"), a.avatar_url);
}

function renderSessions(sessions) {
  // Guarded HERE rather than at each caller, because there are six and
  // three of them already pass `|| []` while three do not. The spread
  // below throws on undefined, and this runs on the path that paints
  // Home: a command that answered with nothing would blank the screen
  // rather than show an empty list.
  if (!Array.isArray(sessions)) sessions = [];
  const grid = $("appsGrid");
  // The grid lives on its own page now. Startup still calls this before
  // that page has ever been shown, which is fine -- but a guard means a
  // future layout change cannot turn a missing element into a thrown
  // error on the path that boots the app.
  if (!grid) return;
  grid.innerHTML = "";
  // Cards are added below with .reveal; stagger them once the grid is built.
  setTimeout(() => revealIn(grid), 0);

  // The library's rules: only things that can be Opened or Sent. A packed
  // file gets a tile; a failed, cancelled, or still-making attempt does
  // not -- three retries of one sentence used to render as three blank
  // graves, and a first-time user read that as a messy product, not as
  // having typed twice. One tile per FILE (newest session per path wins),
  // and the newest unfinished attempt becomes one banner, not a card.
  const files = [];
  const seenPaths = new Set();
  const unfinished = [];
  for (const s of [...sessions].sort((a, b) => (b.updated || 0) - (a.updated || 0))) {
    if (s.result && s.result.path) {
      if (!seenPaths.has(s.result.path)) {
        seenPaths.add(s.result.path);
        files.push(s);
      }
    } else if (s.messages && s.messages.some((m) => m.who === "YOU")) {
      unfinished.push(s);
    }
  }

  const buildingId = state.buildingSession && state.buildingSession.id;
  const resume = unfinished.find((s) => s.id !== buildingId);
  if (resume) {
    const failed = Boolean(resume.failedRequest)
      || (resume.messages || []).some(
        (m) => m.kind === "fail"
          || (m.who === "KRATE" && /didn't come together|^stopped$/.test(m.body || "")),
      );
    const banner = document.createElement("button");
    banner.className = "apps-finish reveal";
    // A failed attempt says Resume, not Finish -- and carries its own way
    // out: nothing else on this screen could delete a dead attempt.
    banner.innerHTML = `<span>${failed ? "Resume" : "Finish"} <b></b></span><span class="go">&rarr;</span><span class="apps-x" title="Delete this attempt">&times;</span>`;
    banner.querySelector("b").textContent = resume.title || "your last app";
    banner.addEventListener("click", () => openSession(resume));
    banner.querySelector(".apps-x").addEventListener("click", async (e) => {
      e.stopPropagation();
      try { await invoke("session_delete", { id: resume.id }); } catch (err) {}
      loadAppsPage();
    });
    grid.appendChild(banner);
  }

  if (!files.length && !resume) {
    grid.innerHTML = `<p class="apps-empty">Nothing yet. Your first app is one sentence away.</p>`;
    return;
  }
  for (const s of files) {
    const card = document.createElement("button");
    card.className = "app-card";
    const size = s.result && s.result.size ? ` · ${s.result.size}` : "";
    const hasShot = s.result && s.result.shot;
    card.innerHTML = `<div class="thumb-well${hasShot ? "" : " blank"}"></div>
      <div class="card-body"><div class="card-txt"><p class="name"></p><p class="meta"></p></div></div>`;
    // The app's own icon beside its name; the Krate document icon when it
    // has none (IC-1017).
    if (s.result && s.result.path) card.querySelector(".card-body").prepend(appIconImg(s.result, "app-ic"));
    const well = card.querySelector(".thumb-well");
    if (hasShot) {
      const img = document.createElement("img");
      img.alt = "";
      // Shots live beside the session as PNG files now; "file" is the
      // marker. Loaded lazily per card so the grid itself paints in
      // milliseconds however many apps exist. Old sessions still carry an
      // inline data URL and use it directly.
      if (s.result.shot === "file") {
        invoke("session_shot", { id: s.id })
          .then((data) => { img.src = data; })
          .catch(() => { well.classList.add("blank"); });
      } else {
        img.src = s.result.shot;
      }
      well.appendChild(img);
    } else {
      well.textContent = "open to pick up where you left off";
    }
    const fileName = ((s.result && s.result.name) || s.title || "")
      .replace(/\.krate$/, "")
      .replace(/([a-z0-9])([A-Z])/g, "$1 $2").replace(/[-_]+/g, " ")
      .replace(/\b\w/g, (c) => c.toUpperCase());
    card.querySelector(".name").textContent = fileName || s.title;
    card.querySelector(".meta").textContent =
      `${clip(s.title || "", 60)} · ${timeAgo(s.updated)}${size}`;
    card.addEventListener("click", () => openSession(s));

    const x = document.createElement("button");
    x.className = "card-x";
    x.textContent = "×";
    x.title = "Remove from your apps";
    x.addEventListener("click", async (e) => {
      // The card underneath opens a session; this must not do both.
      e.stopPropagation();
      try { await invoke("session_delete", { id: s.id }); }
      catch (err) { toastish(`Could not remove it: ${String(err && err.message ? err.message : err)}`); return; }
      knownSessions.delete(s.id);
      // The whole page again, count and sidebar included (only the grid
      // was redrawn, so "3 apps" stayed after one was removed).
      loadAppsPage();
      if (window.__paintDrawerSessions) window.__paintDrawerSessions();
    });
    card.appendChild(x);
    card.classList.add("reveal");
    grid.appendChild(card);
  }
}

function timeAgo(secs) {
  const d = Math.floor(Date.now() / 1000) - secs;
  if (d < 90) return "just now";
  if (d < 3600) return `${Math.max(1, Math.floor(d / 60))} min ago`;
  if (d < 86400) return `${Math.max(1, Math.floor(d / 3600))} h ago`;
  const days = Math.round(d / 86400);
  return days <= 1 ? "yesterday" : `${days} days ago`;
}

/* ---- sessions --------------------------------------------------------- */

function newSession(firstRequest) {
  // A new session starts with no inherited conversation state: a planning
  // round left over from the LAST session once swallowed the first message
  // of the next one as its "answer" (seen live -- a fresh request greeted
  // with "folding your answer in").
  state.planning = null;
  const now = Math.floor(Date.now() / 1000);
  state.session = {
    id: `s-${Date.now()}`,
    title: clip(firstRequest, 60),
    created: now,
    updated: now,
    messages: [],
    result: null,
  };
  // Same reason as openSession: starting fresh moves which session is
  // current, and the rail is showing the old one until it is told.
  if (window.__paintDrawerSessions) window.__paintDrawerSessions();
}

// The newest copy of every session this window has saved. A row in Recents
// holds the copy it was drawn from; a build that finished while the person
// was elsewhere updated a newer one, and opening the row's old copy said
// "This one never got going" about a finished app.
const knownSessions = new Map();

function openSession(s) {
  if (s && s.id && knownSessions.has(s.id)) s = knownSessions.get(s.id);
  // Every door in reads a normal session (K-898).
  s = normalSession(s);
  if (!s) return;
  // A build can finish on disk after the window is gone. The shell records
  // the target path before it starts, so a session with no result but a
  // pending path may have a finished app waiting -- adopt it rather than
  // calling it unfinished and orphaning the app.
  if (!s.result && s.pending_path) {
    s.result = {
      path: s.pending_path,
      name: s.pending_path.split(/[\\/]/).pop(),
      size: "",
      asks: [],
      shot: "",
      recovered: true,
    };
  }
  // Reopening the session that is building right now must land back on the
  // live progress, not on "your app will appear here". The stage list, log
  // and timer are all still wired to it; use the building session's own
  // object so its transcript keeps growing in one place.
  const building = state.buildingSession && state.buildingSession.id === s.id;
  // Planning state belongs to one session; crossing into another must not
  // carry it (the ask-replay below rebuilds it when this session has one).
  state.planning = null;
  state.session = building ? state.buildingSession : s;
  state.attachments = [];
  // The rail marks the session you are IN, so it has to be told when that
  // changes. It was not: the mark stayed on whichever row was current when
  // the drawer last painted, so opening a second session left the first one
  // still looking selected -- the rail quietly disagreeing with the screen.
  if (window.__paintDrawerSessions) window.__paintDrawerSessions();
  $("railTitle").textContent = state.session.title;
  paintAppIcons();
  $("thread").innerHTML = "";
  resetPanel();
  const msgs = state.session.messages;
  // The last recorded question in a session that never built gets its
  // Build button back on replay. Without this, reopening showed the
  // questions wordlessly and the only affordance left was typing.
  // Only when no build was ever attempted: once Build was clicked the
  // question is answered, and re-arming the button under an old ask while
  // a failure card sits below it gave one session two competing pasts
  // (seen live: a glowing "Skip and build" after the build had already
  // run and died). The rail's own words are the fallback evidence for
  // session files saved before these facts survived disk (K-203): a
  // recorded failure line means a build ran, whatever the flags say.
  const failedInRail = msgs.some(
    (m) => m.kind === "fail"
      || (m.who === "KRATE" && /didn't come together|^stopped$/.test(m.body || "")),
  );
  const lastAsk = !building && !s.result && !s.buildStarted && !s.failedRequest && !failedInRail
    ? msgs.map((m, i) => (m.kind === "ask" ? i : -1)).filter((i) => i >= 0).pop()
    : undefined;
  // After a restart the in-memory planning state is gone; rebuild enough of
  // it from the transcript that Build it still means "build what I asked
  // for". The request is the person's first message.
  if (lastAsk !== undefined && !state.planning && s.planningSaved && s.planningSaved.request) {
    // A plan made while the person was in another session (planAnsweredAway).
    state.planning = { ...s.planningSaved, files: s.planningSaved.files || [], qa: s.planningSaved.qa || [] };
  }
  if (lastAsk !== undefined && !state.planning) {
    const first = msgs.find((m) => m.who === "YOU");
    if (first) {
      state.planning = {
        request: first.body,
        files: [],
        qa: [],
        rounds: 1,
        lastQuestions: [],
      };
    }
  }
  msgs.forEach((m, i) => {
    if (i === lastAsk && state.planning) {
      // Not primary, for the same reason it is not primary live: the bright
      // button under an unanswered question is the one that skips it (K-760).
      appendMessage(m.who, m.body, m.files, {
        variant: "ask",
        actions: [{ label: "Build it", run: finishPlanningAndBuild }],
      });
    } else {
      const note = m.kind === "note" || (m.who === "KRATE" && STATUS_LINES.has(String(m.body || "").trim()));
      appendMessage(m.who, m.body, m.files, { when: m.when, variant: note ? "note" : undefined });
    }
  });
  // A replayed ask is either the numbered questions or the agreed plan, and
  // only the questions belong on the stage card. The numbering is how the
  // questions were written down (runPlan joins them "1. ", "2. "), so it is
  // also how they are read back -- session files hold the rendered line, not
  // the list the planner returned.
  const replayedAsk = lastAsk !== undefined ? msgs[lastAsk] : null;
  const replayedQuestions = replayedAsk && /^\s*1\.\s/.test(replayedAsk.body || "")
    ? String(replayedAsk.body).split("\n").map((l) => l.replace(/^\s*\d+\.\s*/, "").trim()).filter(Boolean)
    : [];
  if (replayedQuestions.length && state.planning) state.planning.lastQuestions = replayedQuestions;
  if (building) {
    show("building");
    // Put the live progress back: stages, log, current line and clock. Without
    // this the pane is whatever was left in the DOM, which after a trip to
    // Cloud is nothing at all (K-152).
    restoreBuild(state.session.id);
  } else if (state.session.result) {
    const r = state.session.result;
    if (r.shot === "file") {
      // Draw the card now, pixels a beat later: the shot is on local disk.
      r.shot = "";
      fillDone(r, { reveal: false });
      invoke("session_shot", { id: state.session.id })
        .then((data) => { r.shot = data; fillDone(r, { reveal: false }); })
        .catch(() => {});
    } else {
      fillDone(r, { reveal: false });
    }
    show("done");
    setRevisePlaceholders();
  } else if (lastAsk !== undefined) {
    // Waiting on the person, honestly resumable: the question or plan
    // (with its Build button) is back in the rail, and the right pane
    // says so. When the ask was a QUESTION the pane repeats it in full --
    // a reopened session that only said "it's on the left" left the same
    // unanswered question as invisible as it was the first time (K-760).
    if (replayedQuestions.length) {
      showPlanning(
        replayedQuestions.length > 1 ? "Some questions first" : "One question first",
        "your answer goes in the box at the bottom",
        "waiting on you",
        replayedQuestions,
      );
      $("prompt").placeholder = "Type your answer here…";
    } else {
      showPlanning(
        "Waiting on you",
        "the plan is in the conversation: change it, or start the work from here",
        "paused",
        null,
        [{ label: "Build it", primary: true, run: finishPlanningAndBuild }],
      );
      $("prompt").placeholder = "Anything to change? Or hit Build it";
    }
  } else if (s.failedRequest || msgs.some((m) => m.who === "YOU")) {
    // Unfinished and not live: the build stopped, failed, or was cut off
    // by a restart. Never the idle "your app will appear here" ghost --
    // that pane plus a revise-flavored composer was the hour-old zombie
    // the founder kept meeting. The honest face is the stopped card with
    // Resume wired to the person's own words.
    const first = msgs.find((m) => m.who === "YOU");
    if (!s.failedRequest && first) s.failedRequest = first.body;
    state.lastFailed = s.failedRequest;
    if (sessionFailure(s)) {
      // A build that failed says why again, as it did when it failed, and
      // Details carries how far it got (K-962). It read "interrupted" and
      // "nothing was lost" over a real failure.
      $("retryBtn").textContent = "Try again";
      paintFailed(s.failure.why, s.failure);
      showFailReporting(true);
      $("switchAiBtn")?.classList.remove("hidden");
      show("failed");
      unlockComposer("Say it another way, or hit Try again");
    } else {
    $("failTitle").textContent = s.buildStarted
      ? "This build was interrupted."
      : "This one never got going.";
    $("failWhy").textContent =
      "Nothing was lost, your words are kept, ready to send again.";
    $("retryBtn").textContent = "Resume build";
    setFailRaw("");
    // An interruption is not a fault to report, nor a reason to change AI.
    showFailReporting(false);
    $("switchAiBtn")?.classList.add("hidden");
    show("failed");
    unlockComposer("Hit Resume build, or say what to do differently…");
    }
  } else {
    show("idle");
    unlockComposer("Describe the app you want…");
  }
  showView("session");
  // The send button belongs to this session: a Stop square left from the
  // session that is building elsewhere stopped that build (K-990).
  syncSendReady();
  $("prompt").focus();
}

async function persist() {
  return persistSession(state.session);
}

let recentsT = 0;
async function persistSession(s) {
  if (!s) return;
  s.updated = Math.floor(Date.now() / 1000);
  if (s.id) knownSessions.set(s.id, s);
  try {
    await invoke("session_save", { session: s });
    // Recents follows what was saved: a new session, a finished build, a
    // new title. It used to repaint only on open, rename or drawer open.
    clearTimeout(recentsT);
    recentsT = setTimeout(() => { if (window.__paintDrawerSessions) window.__paintDrawerSessions(); }, 250);
  } catch (e) {
    // History is a convenience; never let saving break making. But say so
    // somewhere: a save that failed silently lost whole sessions (K-897).
    invoke("dbg_log", { line: "session save failed: " + clip(e, 300) }).catch(() => {});
  }
}

/* ---- thread ----------------------------------------------------------- */

function appendMessage(who, body, files, extra) {
  const el = document.createElement("div");
  const variant = extra && extra.variant ? ` ${extra.variant}` : "";
  el.className = `msg ${who === "KRATE" ? "krate" : "you"}${variant}`;
  // Built from text nodes, not interpolated into HTML (IC-320). `who` comes
  // from a stored session, and sessions sync through the account -- so it is
  // network-shaped data reaching the DOM, and `${who}` in an innerHTML
  // template is the classic way that becomes markup. The body was already
  // set as text; the label now is too.
  const whoEl = document.createElement("span");
  whoEl.className = "who";
  whoEl.textContent = who;
  const bodyEl = document.createElement("span");
  bodyEl.className = "body";
  bodyEl.textContent = body;
  el.append(whoEl, bodyEl);
  if (files && files.length) {
    const f = document.createElement("span");
    f.className = "files";
    f.textContent = `📎 ${files.map(baseName).join(", ")}`;
    el.appendChild(f);
  }
  // Action buttons IN the thread: the escape from a question is a click,
  // never a magic phrase the person has to know.
  if (extra && extra.actions && extra.actions.length) {
    const row = document.createElement("span");
    row.className = "msg-actions";
    for (const action of extra.actions) {
      const btn = document.createElement("button");
      btn.className = action.primary ? "btn btn-primary msg-btn" : "btn msg-btn";
      btn.textContent = action.label;
      btn.addEventListener("click", () => {
        row.remove();
        action.run();
      });
      row.appendChild(btn);
    }
    el.appendChild(row);
  }
  const note = who === "KRATE" && extra && extra.variant === "note";
  placeInThread(el, note, extra && extra.when);
  if (who === "KRATE" && !note) addMsgTools(el, body, extra && extra.when);
}

/* Status lines from before they were marked as such (sessions saved by an
 * older Studio carry no `kind`). Exact sentences only: a real answer that
 * happens to start the same way must never be folded away. */
const STATUS_LINES = new Set([
  "Looking at your request…",
  "Picking your build back up where it was.",
  "Reading your app, then making that change.",
  "Folding that in and building again.",
]);

/* Where a line goes in the conversation.
 *
 * Status lines ("Looking at your request...", "Reading your app, then
 * making that change.") are the working-out, not the answer. One after
 * another they gather under a single line that opens, the way a chat shows
 * its thinking, so the answers are what the eye lands on. */
function placeInThread(el, note, when) {
  const thread = $("thread");
  const at = when ? when * 1000 : Date.now();
  if (note) {
    let group = thread.lastElementChild;
    if (!group || !group.classList.contains("thought")) {
      group = document.createElement("div");
      group.className = "thought";
      group.dataset.t0 = String(at);
      const head = document.createElement("button");
      head.type = "button";
      head.className = "thought-head";
      head.setAttribute("aria-expanded", "false");
      const caret = document.createElement("span");
      caret.className = "t-caret";
      caret.textContent = "›";
      const now = document.createElement("span");
      now.className = "t-now";
      head.append(now, caret);
      const steps = document.createElement("div");
      steps.className = "thought-steps";
      steps.hidden = true;
      head.addEventListener("click", () => {
        const open = steps.hidden;
        steps.hidden = !open;
        group.classList.toggle("open", open);
        head.setAttribute("aria-expanded", String(open));
      });
      group.append(head, steps);
      thread.appendChild(group);
      // Live only when it is happening now: a replayed transcript carries
      // its times and gets no running clock.
      if (!when) {
        group.classList.add("live");
        group._clock = setInterval(() => paintThoughtHead(group), 1000);
      }
    }
    // Every step keeps the moment it happened, counted from the first one,
    // so opening the fold reads as a record of the work, not one line twice.
    const stamp = document.createElement("time");
    stamp.className = "t-at";
    stamp.textContent = clockText(Math.max(0, Math.round((at - Number(group.dataset.t0)) / 1000)));
    el.insertBefore(stamp, el.firstChild);
    group.querySelector(".thought-steps").appendChild(el);
    paintThoughtHead(group);
  } else {
    // The answer closes whatever was being thought about. A replayed
    // session has no live group, so the thought just before the answer is
    // settled too -- it came back reading "Looking at your request" in the
    // present tense over a finished app (K-1371).
    const last = thread.lastElementChild;
    const live = thread.querySelector(".thought.live")
      || (last && last.classList.contains("thought") && !last.dataset.settled ? last : null);
    if (live) settleThought(live, at);
    thread.querySelectorAll(".msg.last").forEach((m) => m.classList.remove("last"));
    el.classList.add("last");
    thread.appendChild(el);
  }
  thread.scrollTop = thread.scrollHeight;
}

function clockText(secs) {
  return `${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, "0")}`;
}
function durationText(secs) {
  if (secs < 60) return `${secs} s`;
  const m = Math.floor(secs / 60), s = secs % 60;
  return s ? `${m} min ${s} s` : `${m} min`;
}

/* The fold's one line: the latest step and, while it is live, the clock. */
function paintThoughtHead(group) {
  const steps = group.querySelectorAll(".thought-steps > .msg");
  const last = steps[steps.length - 1];
  const said = last ? (last.querySelector(".body") || last).textContent.trim().replace(/[.…]+$/, "") : "";
  const now = group.querySelector(".t-now");
  if (group.classList.contains("live")) {
    const secs = Math.max(0, Math.round((Date.now() - Number(group.dataset.t0)) / 1000));
    now.textContent = `${said} · ${clockText(secs)}`;
  } else {
    now.textContent = steps.length > 1 ? `${said} · ${steps.length} steps` : said;
  }
}

/* When the answer lands: how long it took and how many steps there were. */
function settleThought(group, endMs) {
  clearInterval(group._clock);
  group.classList.remove("live");
  group.dataset.settled = "1";
  const n = group.querySelectorAll(".thought-steps > .msg").length;
  const secs = Math.max(1, Math.round((endMs - Number(group.dataset.t0)) / 1000));
  group.querySelector(".t-now").textContent = `Thought for ${durationText(secs)} · ${n} step${n === 1 ? "" : "s"}`;
}

/* Copy, and "..." for when it was said. Under Krate's answers only: your
 * own words are already yours to copy, and a status line is not worth it. */
function addMsgTools(el, body, when) {
  const text = String(body || "").trim();
  if (!text) return;
  const tools = document.createElement("div");
  tools.className = "msg-tools";
  const copy = document.createElement("button");
  copy.type = "button";
  copy.title = "Copy";
  copy.setAttribute("aria-label", "Copy this message");
  copy.innerHTML = ICON_COPY;
  copy.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(text);
      copy.innerHTML = ICON_TICK;
      setTimeout(() => { copy.innerHTML = ICON_COPY; }, 1200);
    } catch (e) {}
  });
  const more = document.createElement("button");
  more.type = "button";
  more.title = "More";
  more.setAttribute("aria-label", "More about this message");
  more.innerHTML = ICON_MORE;
  const at = when ? new Date(when * 1000) : new Date();
  more.addEventListener("click", () => {
    popMenu(more, [
      { label: "Copy the text", run: () => navigator.clipboard.writeText(text).catch(() => {}) },
      { label: "Said", value: at.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" }) },
      { label: "AI", value: agentLabel() },
    ]);
  });
  tools.append(copy, more);
  el.appendChild(tools);
}

const ICON_COPY = '<svg width="14" height="14" viewBox="0 0 16 16" fill="none"><rect x="5.2" y="5.2" width="8" height="8" rx="1.6" stroke="currentColor" stroke-width="1.3"/><path d="M10.8 5.2V3.9a1.3 1.3 0 00-1.3-1.3H3.9a1.3 1.3 0 00-1.3 1.3v5.6a1.3 1.3 0 001.3 1.3h1.3" stroke="currentColor" stroke-width="1.3"/></svg>';
const ICON_TICK = '<svg width="14" height="14" viewBox="0 0 16 16" fill="none"><path d="M3.5 8.4l3 3 6-6.4" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>';
const ICON_MORE = '<svg width="14" height="14" viewBox="0 0 16 16" fill="currentColor"><circle cx="3.6" cy="8" r="1.2"/><circle cx="8" cy="8" r="1.2"/><circle cx="12.4" cy="8" r="1.2"/></svg>';

/* The name of the AI writing this session's code, as the chip shows it. */
function agentLabel() {
  const n = $("agentName2") || $("agentName");
  return (n && n.textContent.trim()) || "—";
}

/* A small menu under a button. Items are {label, run} for actions and
 * {label, value} for facts; {rule: true} draws a line. One at a time,
 * closed by a click anywhere else or by Escape. */
function popMenu(anchor, items) {
  document.querySelectorAll(".pop").forEach((p) => p.remove());
  const pop = document.createElement("div");
  pop.className = "pop";
  pop.setAttribute("role", "menu");
  for (const item of items) {
    if (item.rule) { pop.appendChild(document.createElement("hr")); continue; }
    const row = document.createElement(item.run ? "button" : "div");
    row.className = item.run ? "" : "pop-row";
    if (item.run) { row.type = "button"; row.setAttribute("role", "menuitem"); }
    if (item.danger) row.classList.add("danger");
    const label = document.createElement("span");
    label.textContent = item.label;
    row.appendChild(label);
    if (item.value !== undefined) {
      const v = document.createElement("span");
      v.className = "pop-val";
      v.textContent = item.value;
      row.appendChild(v);
    }
    if (item.run) {
      row.addEventListener("click", (e) => {
        e.stopPropagation();
        const keep = item.run(row, label);
        if (keep !== true) close();
      });
    }
    pop.appendChild(row);
  }
  document.body.appendChild(pop);
  const r = anchor.getBoundingClientRect();
  const w = pop.offsetWidth;
  const h = pop.offsetHeight;
  const left = Math.max(8, Math.min(r.left, innerWidth - w - 8));
  const below = r.bottom + 6 + h <= innerHeight - 8;
  pop.style.left = left + "px";
  pop.style.top = (below ? r.bottom + 6 : Math.max(8, r.top - h - 6)) + "px";
  function close() {
    pop.remove();
    document.removeEventListener("mousedown", away, true);
    document.removeEventListener("keydown", esc, true);
  }
  function away(e) { if (!pop.contains(e.target) && e.target !== anchor && !anchor.contains(e.target)) close(); }
  function esc(e) { if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); close(); } }
  setTimeout(() => {
    document.addEventListener("mousedown", away, true);
    document.addEventListener("keydown", esc, true);
  }, 0);
  return pop;
}

/* A live build chip on the timeline: v3 building · <phase>. Returns the
   element so finish/fail can settle it into a receipt. Not recorded in the
   transcript while live; the settled receipt is. */
function appendLiveChip(version) {
  const el = document.createElement("div");
  el.className = "msg krate vlive";
  // The work, where the conversation is.
  //
  // What the AI was doing lived only on the right, under Details, so the
  // left side went quiet for ten minutes and the person had nothing to
  // read where they were already looking. Every terminal agent shows its
  // working inline and lets you open it; this is that, in the transcript
  // (K-823). Collapsed it is one live line; open it is the recent steps.
  el.innerHTML = `<span class="who">KRATE</span><span class="vchip vlivec"><b>v${version}</b> building <span class="vbar"><i style="transform:scaleX(0.08)"></i></span> <span class="vm" data-phase>getting started…</span></span>`
    + `<div class="vwork" data-work>`
    +   `<button class="vwork-head" data-worktoggle aria-expanded="false">`
    +     `<span class="vwork-caret">›</span>`
    +     `<span class="vwork-now" data-worknow>getting the AI started…</span>`
    +   `</button>`
    +   `<div class="vwork-steps" data-worksteps hidden></div>`
    + `</div>`;
  // Stop lives on the build itself, not only on the far side of the window.
  const stop = document.createElement("button");
  stop.className = "vact vg";
  stop.textContent = "Stop";
  stop.addEventListener("click", stopBuild);
  el.querySelector(".vchip").appendChild(stop);
  const toggle = el.querySelector("[data-worktoggle]");
  if (toggle) {
    toggle.addEventListener("click", () => {
      const steps = el.querySelector("[data-worksteps]");
      if (!steps) return;
      const open = steps.hasAttribute("hidden");
      if (open) steps.removeAttribute("hidden"); else steps.setAttribute("hidden", "");
      toggle.setAttribute("aria-expanded", open ? "true" : "false");
      el.querySelector(".vwork").classList.toggle("open", open);
      // Opening it should show the newest work, not the oldest.
      if (open) steps.scrollTop = steps.scrollHeight;
    });
  }
  $("thread").appendChild(el);
  $("thread").scrollTop = $("thread").scrollHeight;
  markLatestReceipt();
  return el;
}

function settleChipOk(el, version, sizeLabel, minsLabel, app) {
  if (!el) return;
  el.className = "msg krate vok";
  el.innerHTML = `<span class="who">KRATE</span><span class="vchip"><b>v${version}</b> built <span class="vm">${sizeLabel}${minsLabel}</span></span>`;
  const chip = el.querySelector(".vchip");
  // THIS version's file, captured as the chip settles.
  //
  // Both buttons used to call openApp and openSendSheet with no argument,
  // which read `state.session.result` -- the LATEST build. Every version's
  // Open handed over the newest app, so pressing Open on v1 after three
  // changes gave v3, under the same filename, and nothing said otherwise.
  // The session keeps one result and overwrites it, so the version is only
  // knowable here, at the moment it is still the current one.
  const mine = app && app.result && app.result.path
    ? { path: app.result.path, name: app.result.name, size: app.result.size }
    : null;
  const open = document.createElement("button");
  open.className = "vact";
  open.textContent = "Run";
  open.addEventListener("click", () => openApp(mine, version));
  chip.appendChild(open);
  const share = document.createElement("button");
  share.className = "vact vg";
  share.textContent = "Share";
  share.addEventListener("click", () => openSendSheet(mine, version, share));
  chip.appendChild(share);
  markLatestReceipt();
}

/* The newest receipt in the conversation carries no buttons of its own:
 * the app's card says the same things (Run, Share, Stop, Try again) next
 * to the app itself, and the same action in two places reads as two
 * actions. Older receipts keep theirs -- they are the only way back to
 * that version. */
function markLatestReceipt() {
  const all = [...document.querySelectorAll("#thread .msg.vlive, #thread .msg.vok, #thread .msg.vbad")];
  all.forEach((m, i) => m.classList.toggle("vlatest", i === all.length - 1));
}

function settleChipBad(el, version, retry, stopped) {
  if (!el) return;
  el.className = "msg krate vbad";
  // "failed" is wrong for a build somebody stopped on purpose, and the
  // timeline is the one place that record persists: a person scrolling
  // back should not find their own decision written down as a failure.
  const what = stopped === "replaced" ? "replaced" : stopped ? "stopped" : "failed";
  // A first build that stopped saved nothing; a change that stopped left
  // the app as it was. Each receipt says the one that is true.
  const firstBuild = !(state.session && state.session.result && state.session.result.path);
  const note = stopped === "replaced" ? "by your new words" : firstBuild ? "nothing was saved" : "app untouched";
  el.innerHTML = `<span class="who">KRATE</span><span class="vchip vbadc"><b>v${version}</b> ${what} <span class="vm">${note}</span></span>`;
  if (retry) {
    const fix = document.createElement("button");
    fix.className = "vact";
    fix.textContent = stopped && firstBuild ? "Start again" : "Try again";
    fix.addEventListener("click", retry);
    el.querySelector(".vchip").appendChild(fix);
  }
  markLatestReceipt();
}

function say(who, body, files, extra) {
  // Always the visible session by definition; drawn live with its buttons,
  // recorded without them -- a reopened transcript shows only the words.
  if (!state.session) return;
  appendMessage(who, body, files, extra);
  state.session.messages.push({
    who,
    body,
    files: files || [],
    when: Math.floor(Date.now() / 1000),
    ...(extra && extra.variant === "note" ? { kind: "note" } : {}),
  });
}

/* Record a line in a specific session, drawing it only when that session is
 * the one on screen. A build keeps talking after the person walks away; its
 * words must land in ITS transcript, not whichever thread they now look at. */
function sayTo(session, who, body, files) {
  if (!session) return;
  if (state.session && state.session.id === session.id) appendMessage(who, body, files);
  session.messages.push({ who, body, files: files || [], when: Math.floor(Date.now() / 1000) });
}

const baseName = (p) => p.split(/[\\/]/).pop();

/* ---- build state machine ---------------------------------------------- */

function show(phase) {
  // Leaving idle for anything else means the note has done its job; the
  // next visit to idle starts neutral again unless a caller sets it.
  if (phase !== "idle") setIdleNote("Your app will appear here.");
  state.phase = phase;
  for (const id of ["stateIdle", "statePlanning", "stateBuilding", "stateDone", "stateFailed"]) {
    $(id).classList.add("hidden");
  }
  $({ idle: "stateIdle", planning: "statePlanning", building: "stateBuilding", done: "stateDone", failed: "stateFailed" }[phase])
    .classList.remove("hidden");
  paintPanelBar();
}

/// The right pane during the conversation gate: the forming frame in
/// listening dress. The seconds between the person's sentence and the
/// first questions used to be an empty pane, and empty read as broken.
///
/// `questions`, when given, puts the outstanding question ON this pane --
/// see showPlanningAsk for why that is not optional.
function showPlanning(title, line, tag, questions, actions) {
  const t = $("planTitle");
  if (t) t.textContent = title;
  const l = $("planLine");
  if (l) l.textContent = line;
  const g = $("planTag");
  if (g) g.textContent = tag || "listening…";
  showPlanningAsk(questions || []);
  // The card can carry the button it talks about.
  //
  // The plan card said "read it on the left, Build it starts the work" and
  // showed no button, so the one thing standing between a person and their
  // app was a line of text pointing somewhere else. Nothing was happening
  // and nothing on the biggest surface on screen said what to do about it
  // -- the founder read it as a build already running (K-824). The
  // question card has had its own buttons since K-760; this is the plan
  // card catching up.
  const bar = $("planActions");
  if (bar) {
    bar.innerHTML = "";
    const list = actions || [];
    bar.classList.toggle("hidden", !list.length);
    for (const act of list) {
      const b = document.createElement("button");
      b.className = act.primary ? "btn btn-primary" : "btn btn-ghost";
      b.textContent = act.label;
      b.addEventListener("click", act.run);
      bar.appendChild(b);
    }
  }
  show("planning");
}

/// What does skipping this particular question cost?
///
/// A question of taste costs nothing to skip: Krate picks a colour and the
/// person says otherwise afterwards. A question whose answer becomes a
/// CAPABILITY costs the app its ability to do the thing that was asked for,
/// and there is no error anywhere -- the build "succeeds". That is K-759: an
/// API playground whose host question went unanswered shipped with
/// `net.connect:127.0.0.1:*` and could not reach a single API.
///
/// Matched on the question's own words rather than on a flag, because the
/// planner returns plain sentences and nothing tells us which kind this is.
/// A wrong guess here only costs an extra honest line, never a block.
function skipCost(questions) {
  const all = questions.join(" ").toLowerCase();
  if (/\bhost|\bserver|\bapi\b|\burl\b|\bendpoint|\bdomain|\brequests to\b/.test(all)) {
    // No " -- " here: it renders as a long dash, and coverage-test.mjs
    // fails the site build over it. Two sentences say the same thing.
    return "Skip and the app can only reach your own computer. An app "
      + "meant to call a real API will not be able to, so naming a host "
      + "(api.github.com:443) is what lets it out.";
  }
  if (/\bfile|\bfolder|\bdirectory|\bsave|\bdisk\b/.test(all)) {
    return "Skip and the app gets its own private folder only. If it was "
      + "meant to read your files, it will not be able to.";
  }
  if (/\bcamera|\bmicrophone|\bmic\b|\bscreen\b|\bclipboard|\bnotif|\bsound|\bspeech/.test(all)) {
    return "Skip and Krate leaves that ability out. An app that needed it "
      + "will come back without it.";
  }
  return "Skip and Krate decides for you. If it decides wrong you will see "
    + "it in the finished app, and saying what to change makes the next "
    + "version.";
}

/// Draw the outstanding question on the stage, or clear it.
///
/// The bug this exists for: the question "Which servers will you send
/// requests to?" appeared in the LEFT transcript only, in the same dress as
/// every other Krate message, while this entire pane was empty. A developer
/// read it as narration, pressed the Build it the question itself offered,
/// and got an app that could not work (K-760). Every other state of this
/// pane -- building, done, "Stopped." -- uses the right side to say what is
/// happening; a question was the one thing that did not.
///
/// Answering is the primary button and it goes to the composer, because the
/// answer is typed, not clicked. Skipping stays available and says what it
/// costs (K-759): the person is the boss, but not a person who was never
/// told.
function showPlanningAsk(questions) {
  const box = $("planAsk");
  if (!box) return;
  const list = $("planAskList");
  if (!questions.length) {
    box.classList.add("hidden");
    if (list) list.textContent = "";
    return;
  }
  if (list) {
    // Text nodes, never interpolated markup: these sentences come back from
    // the planning engine, which is network-shaped data reaching the DOM
    // (IC-320, same rule as appendMessage).
    list.textContent = "";
    for (const q of questions) {
      const li = document.createElement("li");
      li.textContent = q;
      list.appendChild(li);
    }
  }
  const lead = $("planAskLead");
  if (lead) {
    lead.textContent = questions.length > 1
      ? `Krate needs ${questions.length} things from you before it can build this.`
      : "Krate needs one thing from you before it can build this.";
  }
  const cost = $("planAskCost");
  if (cost) cost.textContent = skipCost(questions);
  box.classList.remove("hidden");
}

/* Never let a spinner outlive its build.
 *
 * Two independent guarantees, because they catch different failures:
 *
 *   1. LIVENESS -- every few seconds, ask the backend whether a process is
 *      actually running. A build whose engine died unseen (crash, sleep, a
 *      kill from outside) used to leave this screen spinning forever while
 *      a first-time person believed their app was being made.
 *   2. PROGRESS -- if nothing at all has been heard from the engine within
 *      the first ninety seconds, something is wrong with the plumbing
 *      rather than with the app; say so instead of animating.
 *
 * Both end the build the honest way, through the normal failure path, so
 * the words are the same ones the person would get from any other failure.
 */
function startBuildWatchdog() {
  clearInterval(state.watchdog);
  const started = Date.now();
  state.sawEngineLine = false;
  state.watchdog = setInterval(async () => {
    if (!state.buildingSession) {
      clearInterval(state.watchdog);
      return;
    }
    const age = Date.now() - started;
    // Give the engine a moment to spawn before asking about it.
    if (age < 6000) return;
    let alive = true;
    try {
      alive = await invoke("build_alive");
    } catch (err) {
      return; // a failed question is not an answer; try again next tick
    }
    if (!alive) {
      // The engine process is gone -- but "gone" is how BOTH a crash and a
      // normal finish look: create exits either way. The create promise is
      // the one that knows which, because it has the exit code and the result;
      // it settles the build a beat later. So the watchdog must NOT call this a
      // failure. It stops watching and yields. If the finish was real,
      // finishBuild fills the done card. If the process truly died without a
      // result, the create promise rejects and failBuild runs from the catch.
      //
      // The old behavior raced that promise: a watchdog tick landing in the
      // gap between the process exiting and the promise resolving settled the
      // chip to "failed" while the right panel then showed the completed app --
      // the exact left-says-failed / right-shows-done contradiction the founder
      // hit. Leaving the verdict to the promise removes the race entirely.
      clearInterval(state.watchdog);
      return;
    }
    if (!state.sawEngineLine && age > 90000) {
      clearInterval(state.watchdog);
      invoke("stop_build").catch(() => {});
      failBuild(
        "The build never got started. Krate's engine went quiet before it " +
          "said anything. Trying again usually works.",
        state.lastRequest || "",
      );
    }
  }, 4000);
}

/* Put a live build's progress back on screen after leaving and returning.
 *
 * `show("building")` only un-hides the pane -- it does not rebuild anything,
 * because everything the pane shows was written directly into the DOM as it
 * happened. Going to Cloud and back therefore left a running build looking
 * dead: no stages, no log, and the idle placeholder still reading "you'll see
 * the app preview here" (K-152). This replays the record kept in state.
 *
 * Defensive throughout, for the same reason beginBuild is: this runs while a
 * build is in flight, and a throw here must never be able to disturb it. */
/* One row in the live work panel: an action and the file it acts on.
 *
 * Krate's users are developers, and this is the view they asked for --
 * the files being edited as it happens, the way a terminal agent shows
 * its tool calls. Collapsed, the chip still shows the one-line summary;
 * expanded, this is the real work (K-836).
 *
 * Repeats collapse: an agent editing one file five times in a row is one
 * row with a count, not five identical lines. */
function addWorkTool(tool, file, path) {
  const rec = liveRecord();
  const verb = {
    Read: "read", Write: "wrote", Edit: "edited", Bash: "ran",
    Glob: "looked for", Grep: "searched", WebFetch: "fetched",
  }[tool] || tool.toLowerCase();
  const label = file || path || "";
  if (rec) {
    if (!Array.isArray(rec.tools)) rec.tools = [];
    rec.tools.push({ verb, label });
    if (rec.tools.length > 60) rec.tools.splice(0, rec.tools.length - 60);
  }
  const liveChip = state.buildChip || $("thread").querySelector(".msg.vlive");
  if (!liveChip) return;
  const steps = liveChip.querySelector("[data-worksteps]");
  if (!steps) return;
  const last = steps.lastElementChild;
  if (last && last.dataset.verb === verb && last.dataset.label === label) {
    const n = Number(last.dataset.count || "1") + 1;
    last.dataset.count = String(n);
    last.querySelector(".vwork-count").textContent = `x${n}`;
    return;
  }
  const row = document.createElement("p");
  row.className = "vwork-step vwork-tool";
  row.dataset.verb = verb;
  row.dataset.label = label;
  row.innerHTML = '<span class="vwork-verb"></span><span class="vwork-file"></span><span class="vwork-count"></span>';
  row.querySelector(".vwork-verb").textContent = verb;
  row.querySelector(".vwork-file").textContent = label;
  steps.appendChild(row);
  while (steps.childElementCount > 60) steps.removeChild(steps.firstElementChild);
  if (!steps.hasAttribute("hidden")) steps.scrollTop = steps.scrollHeight;
  // The collapsed face follows the work too, so the chip is never stale.
  const face = liveChip.querySelector("[data-worknow]");
  if (face && label) face.textContent = `${verb} ${label}`;
  // AND the chip's own word, which is the one always on screen.
  //
  // K-839 made it advance with the STAGE, and a stage lasts minutes -- so
  // the founder still watched "starting..." while the AI was demonstrably
  // reading and writing files. The work is the truest thing we know about
  // what is happening right now, so the chip says that, and the stage
  // rewrites it when the stage genuinely turns over (K-848).
  const phase = liveChip.querySelector("[data-phase]");
  if (phase && label) phase.textContent = `${verb} ${label}`;
  // Nudge the bar off zero on the first real sign of work: the build has
  // demonstrably started, whatever the stage machinery has noticed.
  const bar = liveChip.querySelector(".vbar i");
  if (bar && (bar.style.transform === "" || bar.style.transform === "scaleX(0.08)")) {
    bar.style.transform = "scaleX(0.16)";
  }
}

function restoreBuild(sessionId) {
  const rec = state.builds.get(sessionId);
  if (!rec) return;
  // The TRANSCRIPT's live chip comes back too.
  //
  // This restored the right-hand pane and nothing else, so walking out of
  // a running build and back left the conversation with no sign that
  // anything was happening -- the chip, its progress bar, its Stop and the
  // work panel are all created when a build STARTS and are not among the
  // messages a session file stores (K-831). Rebuilt here from the same
  // record the pane uses, with the steps seen so far put back so opening
  // the panel shows the work rather than an empty list.
  try {
    const thread = $("thread");
    if (thread && state.buildingSession && state.buildingSession.id === sessionId
        && !thread.querySelector(".msg.vlive")) {
      state.buildChip = appendLiveChip(state.buildVersion || 1);
      const face = state.buildChip.querySelector("[data-worknow]");
      if (face && rec.nowLine) face.textContent = rec.nowLine;
      const phase = state.buildChip.querySelector("[data-phase]");
      if (phase && rec.nowLine) phase.textContent = rec.nowLine;
      const steps = state.buildChip.querySelector("[data-worksteps]");
      if (steps && Array.isArray(rec.steps)) {
        for (const line of rec.steps.slice(-40)) {
          const row = document.createElement("p");
          row.className = "vwork-step";
          row.textContent = line;
          steps.appendChild(row);
        }
      }
    }
  } catch (e) { /* the pane below still restores */ }
  try {
    if (rec.title) $("buildTitle").textContent = rec.title;
    if (rec.expect) $("buildExpect").textContent = rec.expect;

    // Rebuild the stage list, then light it up to where the build has got to.
    //
    // The peek box needs more than beginBuild's rescue here. advanceStage
    // moves #peekBox inside #stages, so by the time a person navigates away
    // the peek -- and #nowLine inside it -- may already have been destroyed
    // with an earlier wipe of that list. Recreating it is the only way back:
    // rescuing assumes it still exists, and on this path it often does not.
    const peekHome = $("stateBuilding")?.querySelector(".build-card") || null;
    let peek = $("peekBox");
    if (!peek && peekHome) {
      peek = document.createElement("div");
      peek.className = "bpeek";
      peek.id = "peekBox";
      peek.innerHTML = '<span id="nowLine"></span><span class="caret"></span>';
      const stagesEl = $("stages");
    if (!stagesEl) { /* the step list is gone on purpose */ } else
      // Back where the markup puts it; advanceStage moves it under the live
      // row again below.
      if (stagesEl && stagesEl.parentElement === peekHome) {
        stagesEl.insertAdjacentElement("afterend", peek);
      } else {
        peekHome.appendChild(peek);
      }
    } else if (peek && peekHome && peek.parentElement !== peekHome) {
      peekHome.appendChild(peek);
    }
    const _stagesEl = $("stages");
  if (_stagesEl) _stagesEl.innerHTML = STAGES.map(
      (s) => `<li data-key="${s.key}"><span class="tick"></span>${s.label}</li>`,
    ).join("");
    const idx = rec.stageIndex;
    document.querySelectorAll("#stages li").forEach((li, i) => {
      li.className = i < idx ? "done" : i === idx ? "now" : "";
    });

    const log = $("buildLog");
    if (log) {
      log.textContent = rec.lines.join("\n");
      if (rec.lines.length) log.textContent += "\n";
      log.scrollTop = log.scrollHeight;
    }
    const now = $("nowLine");
    if (now && rec.nowLine) now.textContent = rec.nowLine;

    // The latest frame the AI rendered, if one has appeared; the skeleton
    // shimmers in the frame until then.
    const shotImg = $("buildShot");
    const ghost = $("formingGhost");
    const tag = $("buildShotTag");
    if (shotImg) {
      const showGhost = () => {
        shotImg.classList.add("hidden");
        shotImg.removeAttribute("src");
        if (ghost) ghost.classList.remove("hidden");
        if (tag) tag.textContent = "taking shape…";
      };
      if (rec.shot) {
        // The shimmer stays until the picture has really decoded. Revealing
        // on assignment left a broken frame whenever the shot could not be
        // read -- and there IS a placeholder here, so falling back to it
        // costs nothing (K-225).
        const probe = new Image();
        probe.onload = () => {
          if (!probe.naturalWidth) return;
          shotImg.src = rec.shot;
          shotImg.classList.remove("hidden");
          if (ghost) ghost.classList.add("hidden");
          if (tag) tag.textContent = "your app so far";
        };
        probe.onerror = showGhost;
        probe.src = rec.shot;
      } else {
        showGhost();
      }
    }
    const track = $("buildTrack");
    if (track && rec.stageIndex >= 0) {
      track.style.transform = `scaleX(${(rec.stageIndex + 0.5) / STAGES.length})`;
    }

    // The clock keeps counting from when the build really started, not from
    // when the person came back to look at it.
    if (rec.startedAt) {
      state.startedAt = rec.startedAt;
      const secs = Math.floor((Date.now() - rec.startedAt) / 1000);
      const el = $("elapsed");
      if (el) {
        el.textContent = `${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, "0")}`;
      }
    }
  } catch (err) {
    // A broken restore must never take the build with it.
    console.warn("restoreBuild failed:", err);
  }
}

function beginBuild(title, expect) {
  $("buildTitle").textContent = title;
  $("buildExpect").textContent = expect;
  // The composer stays OPEN during the build.
  //
  // It used to lock, because typing mid-build either got ignored or was
  // read as a new request, and a locked box with honest words beat both.
  // That is no longer the choice: words typed now ask whether to replace
  // the build or run after it. Locking the box made the button beside it
  // say "type to send instead" over a field nobody could type into --
  // which is worse than either of the things the lock was avoiding.
  const box = $("prompt");
  if (box) {
    box.disabled = false;
    box.placeholder = "Changed your mind? Say it here…";
  }
  // Rescue the peek box before wiping the stage list.
  //
  // THE SECOND-BUILD FREEZE (K-136). advanceStage MOVES #peekBox inside
  // #stages, tucked under the current row. So on the next build this
  // innerHTML wipe deleted the peek -- and with it #nowLine -- and the
  // "warming up" line below then threw "Cannot set properties of null",
  // which killed buildNow BEFORE it invoked create_app. The build silently
  // never started: no engine, no workspace, no error, and a UI stuck on
  // "building" forever. The first build always worked (peek still in its
  // original home) and every build after it died, which is exactly the
  // alternating pattern the founder hit for days.
  const peek = $("peekBox");
  const peekHome = $("stateBuilding")?.querySelector(".build-card") || null;
  if (peek && peekHome && peek.parentElement !== peekHome) {
    peekHome.appendChild(peek);
  }
  const _stagesEl = $("stages");
  if (_stagesEl) _stagesEl.innerHTML = STAGES.map(
    (s) => `<li data-key="${s.key}"><span class="tick"></span>${s.label}</li>`,
  ).join("");
  {
    const log = $("buildLog");
    if (log) log.textContent = "";
  }
  // The forming frame starts as the shimmering skeleton; the first real
  // test frame replaces it in place.
  const shotImg = $("buildShot");
  if (shotImg) { shotImg.classList.add("hidden"); shotImg.removeAttribute("src"); }
  const ghost = $("formingGhost");
  if (ghost) ghost.classList.remove("hidden");
  const shotTag = $("buildShotTag");
  if (shotTag) shotTag.textContent = "taking shape…";
  const track = $("buildTrack");
  if (track) track.style.transform = "scaleX(0.04)";
  state.stageIndex = -1;
  state.firstTimeSetupSaid = false;
  // Start this session's progress record fresh. Everything the pane shows is
  // mirrored here so re-entering the session can rebuild it (K-152).
  const rec = state.buildingSession ? buildRecord(state.buildingSession.id) : null;
  if (rec) {
    rec.lines = [];
    rec.stageIndex = -1;
    rec.nowLine = "";
    rec.title = title;
    rec.expect = expect;
    rec.startedAt = Date.now();
    rec.shot = "";
  }
  advanceStage("read");
  state.startedAt = Date.now();
  clearInterval(state.timer);
  state.lastLineAt = Date.now();
  let thinkIdx = 0;
  state.timer = setInterval(() => {
    const s = Math.floor((Date.now() - state.startedAt) / 1000);
    const el = $("elapsed");
    if (el) {
      el.textContent = `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
    }
    if (Date.now() - state.lastLineAt > 18000) {
      // Defensive: a missing peek must never throw inside a timer either --
      // an exception here would kill the clock for the rest of the build.
      const now = $("nowLine");
      if (now) now.textContent = thinkingLine(thinkIdx++);
      state.lastLineAt = Date.now() - 8000; // rotate every ~10s while quiet
    }
  }, 1000);
  // Defensive on purpose: nothing in this function may throw, because a throw
  // here happens BEFORE the build is invoked and loses it silently.
  const nowLine = $("nowLine");
  if (nowLine) nowLine.textContent = "warming up…";
  // Someone who asked for the log last time gets it from the first line of
  // this build, rather than having to press Details again every time.
  applyDetail(detailOn());
  const termStage = $("termStage");
  if (termStage) termStage.textContent = "starting…";
  show("building");
}

/* One rail line when the work genuinely shifts -- not for every stage, or the
 * conversation fills with narration. Reading -> writing is the moment the
 * person has been waiting for, and finishing is the moment it is nearly done. */
const STAGE_SAID = {};

/* Lines that mean "a window is about to appear on your screen". When one of
   these is the live step, the build card says so plainly, because the flash
   and the sound arrive with it. */
const FLASH_WORDS = /opening your app|running your app|looking at how your app/i;

function advanceStage(key) {
  const idx = STAGES.findIndex((s) => s.key === key);
  if (idx <= state.stageIndex) return;
  state.stageIndex = idx;
  // Remembered per session, so re-entering restores the lit step (K-152).
  const rec = liveRecord();
  if (rec) rec.stageIndex = idx;
  // The chip's own word, which is the one a person reads.
  //
  // This updated the bar, the card's track, the terminal header and the
  // dock progress -- four places -- and never the single word on the
  // build chip in the transcript. So the chip said "starting..." at 0:52,
  // 1:26, 2:06 and 2:34 while the right-hand pane had moved four times,
  // and the only thing most people look at was the one thing frozen
  // (K-839). The stage's own label, lower-cased to sit in the sentence.
  {
    const liveChip = state.buildChip || $("thread")?.querySelector(".msg.vlive");
    const phase = liveChip && liveChip.querySelector("[data-phase]");
    if (phase && STAGES[idx]) phase.textContent = STAGES[idx].label.toLowerCase();
  }
  // Two milestones worth saying out loud. Not five -- a chat that narrates
  // every step is noise, and the stage list already shows all of them.
  if (state.buildChip) {
    const bar = state.buildChip.querySelector(".vbar i");
    if (bar) bar.style.transform = `scaleX(${(idx + 0.5) / STAGES.length})`;
  }
  // The card's own thin track moves on real stages only -- never a timer
  // pretending to know how long an AI will think.
  const track = $("buildTrack");
  if (track) track.style.transform = `scaleX(${(idx + 0.5) / STAGES.length})`;
  // The terminal's own header says which step the raw lines belong to, so
  // a log that has scrolled past the last human sentence still has context.
  const termStage = $("termStage");
  if (termStage) termStage.textContent = `${idx + 1}/${STAGES.length} ${STAGES[idx].label.toLowerCase()}`;
  setProgress((idx + 0.5) / STAGES.length);
}

/* Progress lives on the dock icon (macOS) and the taskbar button (Windows),
 * because the person tabs away from a ten-minute build -- the icon is what
 * they can still see. It tracks real stages, never a timer pretending to
 * know how long an AI will think, and it stops at 92% until the app
 * actually exists: a bar sitting at 100% while nothing has finished is a
 * lie the person can see through. */
function setProgress(fraction) {
  const pct = Math.max(4, Math.min(92, Math.round(fraction * 100)));
  invoke("build_progress", { pct }).catch(() => {});
}

/* Clear the icon's bar -- the build ended, whichever way. */
function clearProgress(done) {
  if (done) {
    invoke("build_progress", { pct: 100 }).catch(() => {});
    setTimeout(() => invoke("build_progress", { pct: null }).catch(() => {}), 1500);
  } else {
    invoke("build_progress", { pct: null }).catch(() => {});
  }
}

/* The agent's own latest test frame, painted as it appears: the person
 * watches their app take shape instead of a static list (see
 * watch_build_shots in the shell). Kept in the session's build record so
 * leaving and coming back restores it -- the K-152 lesson. */
function onBuildShot(dataUrl) {
  const rec = liveRecord();
  if (!rec) return;
  rec.shot = dataUrl;
  const watching =
    state.session && state.buildingSession && state.session.id === state.buildingSession.id;
  if (!watching) return;
  const img = $("buildShot");
  if (img) {
    img.src = dataUrl;
    img.classList.remove("hidden");
  }
  const ghost = $("formingGhost");
  if (ghost) ghost.classList.add("hidden");
  const tag = $("buildShotTag");
  if (tag) tag.textContent = "your app so far";
}

/* Map the engine's own lines onto the stage story. These are our lines,
 * printed by our CLI -- if one changes, the worst case is a stage advancing
 * late, never a wrong claim. */
/* ---- details: the engine's own output ---------------------------------
 *
 * The build card shows the app forming, which is what most people want to
 * watch. A developer wants to know what is actually running -- which crate
 * is compiling, what the agent read, why a step took four minutes. Every
 * raw line already arrives here and is already recorded on the session
 * (bounded to BUILD_LOG_LINES); this only decides whether the card shows
 * the frame or the stream. The choice sticks, because someone who wants
 * the log wants it on every build, not once.
 */
const DETAIL_KEY = "krateShowDetail";
function detailOn() {
  try { return lsGet(DETAIL_KEY) === "1"; } catch (e) { return false; }
}
function applyDetail(on) {
  const term = $("buildTerm");
  const shot = $("buildShotBox");
  const toggle = $("detailToggle");
  const label = $("detailToggleLabel");
  if (term) term.classList.toggle("hidden", !on);
  if (shot) shot.classList.toggle("showing-term", on);
  if (toggle) toggle.setAttribute("aria-pressed", on ? "true" : "false");
  if (label) label.textContent = on ? "Preview" : "Details";
  if (on) {
    const log = $("buildLog");
    if (log) log.scrollTop = log.scrollHeight;
  }
}
function setDetail(on) {
  try { lsSet(DETAIL_KEY, on ? "1" : "0"); } catch (e) {}
  applyDetail(on);
}
$("detailToggle")?.addEventListener("click", () => setDetail(!detailOn()));
$("termCopy")?.addEventListener("click", async () => {
  const log = $("buildLog");
  if (!log) return;
  const button = $("termCopy");
  try {
    await navigator.clipboard.writeText(log.textContent || "");
    if (button) button.textContent = "Copied";
  } catch (e) {
    if (button) button.textContent = "Press cmd-C";
  }
  setTimeout(() => { if (button) button.textContent = "Copy"; }, 1400);
});

function onEngineLine(line) {
  // Any word from the engine is proof the plumbing works; the watchdog
  // only fires when we have heard nothing at all.
  state.sawEngineLine = true;
  return onEngineLineInner(line);
}

function onEngineLineInner(line) {
  // The tool marker is STRUCTURE, not a line to show anywhere raw.
  //
  // It was handled further down -- after the log pane had already appended
  // it -- so Details showed the marker verbatim, tabs and all, followed by
  // the agent's entire shell command:
  //   ==>tool Bash  ls -la   ls -la && echo "---MANIFEST---" && cat ...
  // That is the plumbing of my own K-836 change leaking into the one pane
  // a person opens when something has gone wrong (K-843). Intercepted
  // first now: it feeds the work rail and reaches no text surface.
  if (line.startsWith("==>tool ")) {
    const [tool, file, path] = line.slice(8).split("\t");
    if (tool) addWorkTool(tool, file || "", path || "");
    return;
  }
  // Keep the line in state as well as on screen, so re-entering the session
  // can rebuild the whole log rather than showing an empty pane (K-152).
  const rec = liveRecord();
  if (rec) {
    rec.lines.push(line);
    // Bounded: a long build can print thousands of lines, and the pane only
    // ever shows the tail. Holding every line would grow without limit.
    if (rec.lines.length > BUILD_LOG_LINES) {
      rec.lines.splice(0, rec.lines.length - BUILD_LOG_LINES);
    }
  }
  const log = $("buildLog");
  if (log) {
    log.textContent += line + "\n";
    log.scrollTop = log.scrollHeight;
  }
  const clean = line.replace(/^=+>\s*/, "").trim();
  if (clean) {
    // Only lines written for a person reach the visible peek. Raw engine
    // steps ("reading bindings.rs", crate names, file paths) stay in the
    // full log where they belong; on the face they re-smell of compiler.
    const HUMAN = /^(reading |writing |checking |opening your app|looking at how|packing |building it|running your app|testing )/i;
    const human = HUMAN.test(clean) && !/\.(rs|toml|wasm|lock)\b/i.test(clean);
    if (human && rec) rec.nowLine = clean;
    const now = $("nowLine");
    if (human && now) now.textContent = clean;
    // The same human line, in the transcript's own panel (K-823). The
    // steps list keeps the recent ones so opening it mid-build shows what
    // has been happening, not just this instant.
    // Found in the DOM, not held in a variable.
    //
    // state.buildChip is set when a build STARTS and is null after a trip
    // to Cloud and back -- the transcript is rebuilt from the session file
    // and the live chip is not among the messages it stores. Keying the
    // panel off that reference meant the work simply stopped updating for
    // anyone who navigated away mid-build and came back, silently, which
    // is the same shape as K-152.
    // The WORK panel is a different audience from the one-line peek.
    //
    // `human` above is deliberately narrow -- it feeds a single line on the
    // stage, where a file path reads as compiler noise. Reusing it here
    // left the panel stuck on "starting..." for whole builds, because the
    // step a person most wants to see, "writing src/lib.rs", is exactly
    // what that filter throws away. This panel exists to show the working,
    // the way a terminal agent does, so it takes every step the engine
    // narrates and only drops the true machine noise: compiler progress,
    // crate lists, and anything that is not a sentence (K-830).
    const STEP = /^(reading|writing|checking|opening|looking|packing|building|running|testing|fixing|planning|thinking|adding|removing|trying)\b/i;
    const NOISE = /^(compiling|finished|downloaded|updating|blocking|warning|error\[|\s*-->|\s*\||note:)/i;
    const step = STEP.test(clean) && !NOISE.test(clean) && clean.length < 160;
    // Kept on the record, so re-entering the session can put them back
    // (K-831). Bounded like the visible list.
    if (step && rec) {
      if (!Array.isArray(rec.steps)) rec.steps = [];
      rec.steps.push(clean);
      if (rec.steps.length > 40) rec.steps.splice(0, rec.steps.length - 40);
    }
    const liveChip = state.buildChip || $("thread").querySelector(".msg.vlive");
    if (step && liveChip) {
      const face = liveChip.querySelector("[data-worknow]");
      if (face) face.textContent = clean;
      const steps = liveChip.querySelector("[data-worksteps]");
      if (steps) {
        const row = document.createElement("p");
        row.className = "vwork-step";
        row.textContent = clean;
        steps.appendChild(row);
        while (steps.childElementCount > 40) steps.removeChild(steps.firstElementChild);
        if (!steps.hasAttribute("hidden")) steps.scrollTop = steps.scrollHeight;
      }
    }
    state.lastLineAt = Date.now();
    // A window is about to appear (or just did). Mark the card so the flash
    // and the sound have a visible explanation at the moment they happen.
    const card = document.querySelector("#stateBuilding .build-card");
    if (card) card.classList.toggle("flashing", FLASH_WORDS.test(clean));
  }
  // The one wait that is not the AI: the very first build on a machine sets
  // up the build tools. The engine says so in its own words ("needs a
  // compiler ... sets up once"); name that moment plainly instead of letting
  // five silent minutes sit under "Reading Krate's API". Once per build.
  if (!state.firstTimeSetupSaid && /needs a compiler|Still to install:/i.test(clean)) {
    state.firstTimeSetupSaid = true;
    sayTo(state.buildingSession || state.session, "KRATE",
      "First-time setup: getting the build tools ready. About five " +
      "minutes, and only this once. Every app you make after this " +
      "starts fast.");
    const expect = $("buildExpect");
    if (expect) expect.textContent = "first-time setup, about five minutes, only once";
    if (state.buildChip) {
      const phase = state.buildChip.querySelector("[data-phase]");
      if (phase) phase.textContent = "first-time setup (once)";
    }
  }
  // Drive the stages from what the AI is really doing, in the order it really
  // does it. The engine's progress vocabulary is the source: "reading ...",
  // "writing the app's code", "checking it builds ...". Stages only move
  // forward (advanceStage ignores going back), so the write/check alternation
  // settles on the furthest point reached rather than flickering.
  if (/^\s*\d*\.?\s*reading /i.test(clean) || /authoring|starter/i.test(line)) {
    advanceStage("read");
  }
  if (/writing (the app's code|a file)|writing .*\.rs|setting up the build|declaring what the app needs/i.test(clean)) {
    advanceStage("write");
  }
  if (/checking it builds|running your app to test|opening your app to see|looking at how your app/i.test(clean)) {
    advanceStage("test");
  }
  if (/==> building|Compiling|Generating bindings/i.test(line)) advanceStage("test");
  // Packing and the permission wall are the last seconds of a ten-minute
  // build; to a person they are one moment, so they share one step.
  if (/==> packing|==> verifying/.test(line)) advanceStage("done");
}

/* When the engine goes quiet -- an AI thinking is real silence -- the
 * heartbeat keeps beating with honest words, so quiet never looks dead.
 *
 * Keyed by the step that is actually lit. One flat list used to rotate
 * "the writing starts once it has read enough" underneath a lit "Writing the
 * code", which reads as the app contradicting itself and makes a person doubt
 * the whole display. Whatever the heartbeat says has to be true of the step
 * the person is looking at. */
const THINKING = {
  read: [
    "reading Krate's API reference, this part is quiet",
    "still reading, this is the longest part of a build",
    "working through the examples",
    "the writing starts once it has read enough",
  ],
  write: [
    "writing your app's code, this part is quiet",
    "still writing, a whole app is a lot of code",
    "working through the details",
    "nothing is stuck, long silences are normal here",
  ],
  test: [
    "building and testing your app",
    "still testing, it fixes what it finds",
    "compiling takes a minute on its own",
  ],
  done: [
    "packing everything into one file",
    "nearly there",
  ],
};

/* The quiet line for the step that is lit right now. */
function thinkingLine(index) {
  const key = (STAGES[state.stageIndex] || STAGES[0]).key;
  const lines = THINKING[key] || THINKING.read;
  return lines[index % lines.length];
}

function unlockComposer(placeholder) {
  const box = $("prompt");
  if (box) {
    box.disabled = false;
    box.placeholder = placeholder;
  }
}

/* A change the engine refused to apply: the app is the one from before.
 * The web says "unchanged"; the desktop relays the engine's own line. */
const CHANGE_NOT_APPLIED = "That change did not come together, so your app is as it was. Say it again with a little more detail.";
function changeNotApplied(result) {
  if (!result) return false;
  if (result.verdict === "unchanged") return true;
  return result.verdict === "off-request" && /^The change did not/.test(String(result.verdict_detail || ""));
}

function fillDone(result, opts) {
  unlockComposer("Say what to change…");
  try { lsSet("krateMadeOnce", "1"); } catch (e) {}
  $("doneName").textContent = result.name;
  $("doneSize").textContent = result.size;
  // The engine's request verdict stays in our records, never on the
  // person's screen (founder rule, 2026-11-23): a built app is shown exactly
  // like any other built app -- no "may be missing", no "not what you asked
  // for". The one exception is a change the engine refused to apply, where
  // the app on screen really is the one from before, and saying so plainly
  // is the only true thing to say.
  const verdictEl = $("doneVerdict");
  if (changeNotApplied(result)) {
    verdictEl.textContent = CHANGE_NOT_APPLIED;
    verdictEl.classList.remove("hidden");
  } else if (result.verdict === "ported") {
    // A port's honest ending: it builds, runs and refuses without its
    // access, and only the person can say whether it does what theirs did.
    verdictEl.textContent = String(result.verdict_detail || "Ported. Open it and check it does what your original did.");
    verdictEl.classList.remove("hidden");
  } else {
    verdictEl.textContent = "";
    verdictEl.classList.add("hidden");
  }
  // Text nodes, not interpolation (IC-320). An unrecognised capability falls
  // through friendlyAsk as its raw name from the app's OWN manifest -- a
  // bundle somebody sent you -- so this is untrusted text reaching the DOM.
  const asksEl = $("asks");
  asksEl.replaceChildren(
    ...cardAsks(result.asks).map((w) => {
      const li = document.createElement("li");
      li.textContent = w;
      return li;
    }),
  );
  // The preview is the share object: the still with the card's own caption
  // strip -- filename, size, and ONE human trust line. If someone
  // screenshots this screen, they are screenshotting the card.
  $("capName").textContent = result.name || "";
  $("capSize").textContent = result.size || "";
  $("capTrust").textContent = trustLine(result.asks || []);
  const shot = $("shot");
  const stage = $("shot").parentElement;
  if (result.shot) {
    shot.src = result.shot;
    shot.classList.remove("hidden");
    stage.classList.remove("no-shot");
    // A data URL that fails to decode would otherwise leave the broken
    // image glyph exactly where the app should be.
    shot.onerror = () => { shot.classList.add("hidden"); stage.classList.add("no-shot"); };
  } else {
    shot.removeAttribute("src");
    shot.classList.add("hidden");
    stage.classList.add("no-shot");
  }
  const card = $("doneCard");
  card.classList.remove("in");
  card.style.opacity = "";
  card.style.transform = "";
  if (opts && opts.reveal) {
    // Arriving now: play the reveal and the one sheen pass.
    card.style.opacity = "0";
    card.style.transform = "translateY(14px)";
    requestAnimationFrame(() =>
      requestAnimationFrame(() => {
        card.classList.add("in");
        card.style.opacity = "1";
        card.style.transform = "none";
      }),
    );
  }
}

function finishBuild(result) {
  // Settle once. If the watchdog already failed this build, ignore the late
  // success rather than drawing a done card behind a failed chip.
  if (state.buildSettled) return;
  state.buildSettled = true;
  clearInterval(state.timer);
  clearInterval(state.watchdog);
  clearProgress(true);
  // The result belongs to the session that was building, which is not
  // always the one on screen -- a person can browse other sessions while
  // the AI works. Attaching to state.session put finished apps on the
  // wrong session's card.
  const built = state.buildingSession || state.session;
  // The warm sitting: remember which conversation just built, so the next
  // NEW app this sitting resumes it instead of cold-reading the pack.
  // Measured (2026-08-30): cold 16.7 min / 18 steps, warm resume 14.6 min
  // for a fresh app -- the pack read is the fixed cost the resume deletes.
  if (result && result.path) {
    invoke("agent_session_tag", { path: result.path })
      .then((tag) => { state.sitting = { agent: state.agent, tag }; })
      .catch(() => {});
  }
  built.result = result;
  // A build that worked has nothing left to explain (K-962).
  delete built.failure;
  settleResultIcon(built);
  const mins = Math.round((Date.now() - state.startedAt) / 60000);
  const version = state.buildVersion || (built.builds || 0) + 1;
  built.builds = version;
  if (version === 1) countMake();
  settleChipOk(state.buildChip, version, result.size, "", built);
  state.buildChip = null;
  // The transcript keeps the receipt, not the live chip. A built app reads
  // as built, whatever the engine thought of it (founder rule, 2026-11-23).
  const unchanged = changeNotApplied(result);
  const ported = Boolean(result && result.verdict === "ported");
  built.messages.push({
    who: "KRATE",
    body: unchanged
      ? CHANGE_NOT_APPLIED
      : ported
      ? `v${version} ported · ${result.size}${mins ? ` · ${mins} min` : ""}. It builds, runs and asks only for what it declared. Open it and check it does what your original did; tell me what to change and it becomes v${version + 1}.`
      : `v${version} is ready · ${result.size}${mins ? ` · ${mins} min` : ""}. Tell me what to change and I'll reshape it.`,
    files: [],
    when: Math.floor(Date.now() / 1000),
  });
  persistSession(built);
  const watching = state.session && state.session.id === built.id;
  if (watching) {
    document.querySelectorAll("#stages li").forEach((li) => {
      li.className = "done";
    });
    fillDone(result, { reveal: true });
    show("done");
    setRevisePlaceholders();
  } else if (!$("viewHome").classList.contains("hidden")) {
    // On the home screen: the finished app should appear among the cards
    // without anyone pressing refresh.
    invoke("sessions_list").then(renderSessions).catch(() => {});
  }
}

/* The API key pane, opened from anywhere: the wall offers it as the way to
 * keep going, and a sentence alone ("add your own API key in Settings")
 * sent people hunting for a sidebar folded away at that width. */
function openKeyPane() {
  openAiSheet();
  const tab = document.querySelector('#aiNav button[data-ai="keys"]');
  if (tab) tab.click();
}

/* What a wall interrupted, picked up again once a key is saved. The wall
 * offers "Add my API key"; saving one used to leave the refusal on screen
 * with its buttons gone and the request unsent, so the person had to type
 * it again and the key looked like it had done nothing. One slot, tied to
 * the session it came from: the newest wall is the one on screen, and a
 * key saved after moving to another session must not start this one. */
let resumeAfterKey = null;

function resumeWhenKeyed(run) {
  const session = state.session;
  resumeAfterKey = () => {
    if (state.session !== session || state.buildingSession || isPlanning()) return;
    run();
  };
}

/* The page that adds Krate to Claude: any Claude chat, phones included,
   on the person's own Claude plan (the free plan takes one connector). */
const CLAUDE_CONNECTOR_URL = "https://krate.tech/docs/pages/make-an-app-with-claude.html";

/* What the wall offers. After the free app (download) or when the day's
   free pot is empty (pool), Claude comes first: most people who reach this
   wall have no API key, and a key screen is where they stop. The key stays,
   second, for people who have one; Studio on your own machine is last. */
function wallActions(err) {
  const actions = [{ label: "Add my API key", primary: true, run: openKeyPane }];
  if (err && (err.pool || err.download)) {
    actions.unshift({
      label: "Keep going in Claude",
      primary: true,
      run: () => invoke("open_external", { url: CLAUDE_CONNECTOR_URL }).catch(() => {}),
    });
    actions[1].primary = false;
  }
  if (err && err.download) {
    // On a phone a desktop download leads nowhere: the link goes to the
    // person's computer instead, through the phone's own share sheet (K-1370).
    actions.push(onPhone()
      ? { label: "Send Studio to my computer", run: sendStudioLink }
      : {
          label: "Get Krate Studio",
          // krate.tech/studio/ is the DOWNLOAD page, not the receive page.
          run: () => invoke("open_external", { url: "https://krate.tech/studio/" }).catch(() => {}),
        });
  }
  return actions;
}

/* A phone, in a tab (bridge.js's thisSystem; the desktop app has none). */
function onPhone() {
  return typeof thisSystem === "function" && thisSystem() === "phone";
}

/* Krate Studio's page, sent on from a phone: the share sheet, or copied. */
function sendStudioLink() {
  const url = "https://krate.tech/studio/";
  if (navigator.share) {
    navigator.share({ title: "Krate Studio", text: "Krate Studio, to make apps on my computer", url }).catch(() => {});
    return;
  }
  (navigator.clipboard ? navigator.clipboard.writeText(url) : Promise.reject())
    .then(() => toastish("Copied. Open the link on your computer."))
    .catch(() => toastish(`Open ${url} on your computer.`));
}

function setRevisePlaceholders() {
  $("prompt").placeholder = "Say what to change…";
  $("composerHint").textContent = "Changes edit this app in place.";
}

/* ---- why a build failed, kept on the session (K-962) --------------------
 * The failure card says "Details shows how far it got", and Details was
 * empty: the engine's logs were deleted on every ending and the session
 * kept only the words to retry. Now a failed build leaves `failure` on its
 * session -- the plain sentence, the step it reached, its last few steps,
 * the last lines worth reading, and on a computer the kept log file -- so
 * Details can say what happened, after a restart too. */
const FAIL_TAIL_LINES = 12;

/// The last lines of the engine's output a person can read: colour codes,
/// timestamps and carriage-return progress off; blank lines, compiler
/// progress, source excerpts, stack frames and raw JSON dropped; home
/// folders shortened to ~; each line clipped. Newest last.
function meaningfulTail(text, max) {
  const NOISE = /^(compiling|downloaded|downloading|updating|locking|finished|blocking|fresh|adding|installing|running `|checking [\w-]+ v\d|stack backtrace|note: run with `?RUST_BACKTRACE|thread '.*' panicked at|-->|\d+: (0x|\w+::)|at \S+ \(|at \S+:\d+|==>tool )/i;
  const out = [];
  for (let line of String(text == null ? "" : text).split(/\n/)) {
    line = line.split("\r").filter((part) => part.trim()).pop() || "";
    line = line
      .replace(/\x1b\[[0-9;?]*[ -\/]*[@-~]/g, "")
      .replace(/\x1b\][^\x07]*(\x07|\x1b\\)/g, "")
      .replace(/[\x00-\x08\x0b-\x1f\x7f]/g, "")
      .replace(/^\[?\d{4}-\d\d-\d\d[T ]\d\d:\d\d:\d\d(?:[.,]\d+)?(?:Z|[+-]\d\d:?\d\d)?\]?\s*/, "")
      .replace(/^\[?\d\d:\d\d:\d\d(?:[.,]\d+)?\]?\s*/, "")
      .replace(/(?:\/Users|\/home)\/[^\/\s]+/g, "~")
      .replace(/[A-Za-z]:\\Users\\[^\\\s]+/g, "~")
      .replace(/^=+>\s*/, "")
      .trim();
    if (!line || NOISE.test(line)) continue;
    // A source excerpt or its carets ("3 | fn x()", "  |  ^^^").
    if (/^(\d+\s*)?\|/.test(line) || /^[\^~\s-]+$/.test(line)) continue;
    if (/^[[{].*[\]}]$/.test(line)) continue;
    line = line.length > 200 ? clip(line, 199) + "\u2026" : line;
    if (out[out.length - 1] !== line) out.push(line);
  }
  return out.slice(-(max || FAIL_TAIL_LINES));
}

/// What a failed build leaves on its session. `raw` is the error the shell
/// gave (a desktop's stderr, a tab's one sentence from the build service);
/// `rec` is the build's live record, gone once the build settles; `kept` is
/// the build service's own last readable lines, when it sent them (K-1535):
/// a tab hears one line a poll, the service kept them all.
function failureRecord(why, raw, rec, kept) {
  const heard = meaningfulTail((kept && kept.length ? kept : (rec && rec.lines) || []).join("\n"));
  const said = meaningfulTail(raw);
  // A desktop's error IS the engine's output; a tab's is one sentence, so
  // the lines the tab heard come first and the sentence ends them.
  let tail = said.length > 1 ? said : heard.concat(said.filter((l) => l !== heard[heard.length - 1]));
  tail = tail.slice(-FAIL_TAIL_LINES);
  const steps = [];
  for (const st of (rec && rec.steps) || []) if (steps[steps.length - 1] !== st) steps.push(clip(st, 160));
  const idx = rec && typeof rec.stageIndex === "number" ? rec.stageIndex : state.stageIndex;
  return {
    why: String(why || ""),
    stage: idx >= 0 && STAGES[idx] ? idx + 1 : 0,
    steps: steps.slice(-5),
    tail,
    log: "",
    at: Math.floor(Date.now() / 1000),
  };
}

/// How far it got, in one sentence.
function failureReached(f) {
  const n = Number(f && f.stage) || 0;
  if (n >= 1 && STAGES[n - 1])
    return `It got to step ${n} of ${STAGES.length}: ${STAGES[n - 1].label.toLowerCase()}.`;
  return "It stopped before the work began.";
}

/// The card's sentence as Details says it: without the part that sends
/// the person to Details, which is where they are.
function whyInDetails(why) {
  const parts = String(why || "").split(/(?<=[.;])\s+/);
  const kept = parts
    .filter((p) => !/^(press )?details\b/i.test(p))
    .map((p) => p.replace(/;$/, "."))
    .map((p) => p.charAt(0).toUpperCase() + p.slice(1));
  return kept.join(" ") || String(why || "");
}

/// The card's sentence as the conversation says it (K-1536): without the
/// pointer to Details, and with the fix in its place. A phone's Chat screen
/// has no Details (it is an unlabelled tab on the App screen), and the line
/// is kept in the transcript and read back on any screen; the Try again it
/// names sits on the receipt just above it.
function whyInChat(why) {
  const text = String(why || "");
  if (!/\bdetails\b/i.test(text)) return text;
  const said = whyInDetails(text);
  return /try again|trying again|retry/i.test(said) ? said : `${said} Press Try again for another go, or say it another way.`;
}

/// The failure Details should show for a session, or null: never for a
/// session whose new build is running (that build's own card is the news).
function sessionFailure(s) {
  if (!s || !s.failure || !s.failure.why) return null;
  if (state.buildingSession && state.buildingSession.id === s.id) return null;
  return s.failure;
}

/// The raw engine tail is evidence, not decoration: folded away, and the
/// fold only exists when there is something inside it.
function setFailRaw(text) {
  const raw = $("failRaw");
  const wrap = $("failRawWrap");
  if (raw) raw.textContent = text || "";
  if (wrap) {
    wrap.classList.toggle("hidden", !text);
    wrap.open = false;
  }
}

/// `raw` is the error as the shell gave it, for Details (K-962).
function failBuild(why, request, raw) {
  // Settle once. If the build already succeeded, ignore this later failure --
  // most importantly a watchdog tick that fires just after create resolved.
  if (state.buildSettled) return;
  state.buildSettled = true;
  clearInterval(state.watchdog);
  clearProgress(false);
  // A redirect is a replacement, not a failure: its receipt says so and has
  // no Try again. Otherwise Try again rebuilds what was attempted; it used to
  // call make(), which posted the enriched request (plan and all) back into
  // the conversation as the person's own words and planned it again.
  const replaced = why === "stopped" && state.replacing;
  settleChipBad(state.buildChip, state.buildVersion || 1, replaced ? null : () => retryFailed(request), why === "stopped" ? (replaced ? "replaced" : "stopped") : false);
  state.buildChip = null;
  clearInterval(state.timer);
  const built = state.buildingSession || state.session;
  // A replaced build must not be remembered as the thing to resume. It was
  // abandoned on purpose, and leaving it here made the composer's "Resume
  // build" path rebuild the request the person had just replaced.
  if (!(why === "stopped" && state.replacing)) {
    state.lastFailed = request;
    if (built) built.failedRequest = request;
  }
  // Why, on the session, so Details can say it now and after a restart
  // (K-962). A stop is the person's own choice and clears an older reason.
  if (built) {
    if (why === "stopped") delete built.failure;
    else built.failure = failureRecord(why, raw == null ? "" : String(raw && raw.message ? raw.message : raw), buildRecord(built.id), raw && Array.isArray(raw.tail) ? raw.tail.map(String) : null);
  }
  if (built && built.failure && tauri) {
    const failure = built.failure;
    invoke("failed_log")
      .then((path) => {
        if (!path || built.failure !== failure) return;
        failure.log = String(path);
        persistSession(built);
        if (panel.pane === "details" && state.session && state.session.id === built.id) fillPane("details");
      })
      .catch(() => {});
  }
  // A stop that exists only to start a different build is a redirect, not an
  // ending. It has already said so in plainer words, so a second "stopped"
  // line reads as two events -- and marking that line kind:"fail" would
  // brand the sentence about the NEW build as the failure.
  const redirecting = why === "stopped" && state.replacing;
  if (!redirecting) {
    // The reason goes in the conversation too. On a phone the conversation
    // and the app are two screens, and the line here was the only thing on
    // the Chat side: "that build didn't come together", with the why only
    // on the App side, a tap away that nothing pointed at. The words start
    // the same, so older readers of the line still recognise a failure.
    sayTo(built, "KRATE", why === "stopped" ? "stopped" : `That build didn't come together. ${whyInChat(why)}`);
    // The failure is a recorded FACT on the message too, so replay can see
    // it even in a session file saved before failedRequest survived disk.
    const last = built && built.messages[built.messages.length - 1];
    if (last) last.kind = "fail";
  }
  persistSession(built);
  if (!(state.session && built && state.session.id === built.id)) return;
  // Do not paint the Stopped card over a build that is about to be replaced.
  // It flashed for one second and offered "Resume build" for work the person
  // had just told us to throw away.
  if (redirecting) return;
  /* The one hard rule of this card: plain words. A person here must never
   * meet a compiler error, an exit code, or a crate name. */
  if (why === "stopped") {
    $("failTitle").textContent = "Stopped.";
    $("failWhy").textContent = "Nothing was lost, your words are kept, ready to send again.";
    $("retryBtn").textContent = "Resume build";
    setFailRaw("");
    unlockComposer("Changed your mind? Say it, or hit Resume build");
    // Nothing failed: they pressed Stop. Offering "Report an issue" and
    // "we read what failed" after a deliberate stop asks somebody to
    // report their own decision as a defect.
    showFailReporting(false);
  } else {
    $("retryBtn").textContent = "Try again";
    unlockComposer("Say it another way, or hit Try again");
    showFailReporting(true);
    $("switchAiBtn")?.classList.remove("hidden");
    paintFailed(why, built && built.failure);
  }
  show("failed");
  // Details open while it failed: fill it with why, now.
  if (panel.pane === "details") fillPane("details");
}

/// The failure card for a build that went wrong on our side, from a live
/// failure or one read back from the session file.
function paintFailed(why, failure) {
  $("failTitle").textContent = "That one didn't come together.";
  $("failWhy").textContent = why;
  // The engine's last lines ride under the plain-words line, folded. Two
  // screenshots in a row said "needs signing in" for a PATH problem and
  // a toolchain problem; a failure screen that hides its evidence costs
  // a debugging round trip per bug. Cleaned the way Details shows them.
  setFailRaw(failure && failure.tail ? failure.tail.join("\n") : "");
}

/// Show or hide the failure card's reporting offers.
///
/// They belong to a build that went wrong on OUR side, not to one the
/// person stopped on purpose. Hidden rather than reworded: after a stop
/// there is nothing to report and nothing to send.
function showFailReporting(on) {
  for (const id of ["reportBtn", "makeitBtn"]) {
    const el = $(id);
    if (el) el.classList.toggle("hidden", !on);
  }
  // "Report an issue" works in a tab too now: the bridge packs the
  // conversation, the build service's record of the job and the app's
  // manifest and source out of the .krate (see report_collect there).
  const offer = document.querySelector(".fail-offer");
  if (offer) offer.classList.toggle("hidden", !on);
}

/* The card's one-line trust sentence: the abilities in plain words, ending
 * with the guarantee. Network absence is stated, because that is the line
 * that makes a stranger dare to open it. */
/* The done card is the trust line, not an audit log. Anything a person
 * would not be asked to say yes or no to -- printing text, reading its own
 * start-up options, the clock, the locale -- is plumbing, and it belongs
 * behind More info, which lists every last one. What stays on the card is
 * what a stranger receiving this file actually needs to decide. */
const ASK_PLUMBING = /^(io\.|time\.|locale\.|gfx\.gpu|random\.)/;
function trustLine(asks) {
  const words = [];
  for (const cap of asks) {
    if (ASK_PLUMBING.test(String(cap))) continue;
    const w = friendlyAsk(cap);
    if (w && !words.includes(w)) words.push(w);
    if (words.length === 2) break;
  }
  const net = asks.some((c) => String(c).startsWith("net."));
  let line = words.length ? "can " + words.join(" · ") : "asks for nothing beyond a window";
  if (!net) line += " · cannot use the network";
  return line;
}

function friendlyAsk(cap) {
  const map = {
    "ui.window:create": "open a window",
    "io.stdout": "print text",
    "io.args": "read its start-up options",
    "store.kv": "save your data on this computer",
    "store.shared": "share its data with people who have its invite code",
    "store.org": "keep its data in your organisation's store, shared with your team",
    "store.group": "share data with other apps from the same maker",
    "memory.budget": "use more memory than apps normally get",
    "store.sql": "keep records on this computer",
    "time.clock": "read the clock",
    "net.http": "reach the internet",
    "fs.read": "read files you choose",
    "fs.write": "save files you choose",
    "audio.capture": "use the microphone",
    "audio.playback": "play sound",
    "camera.capture": "use the camera",
    "speech.recognize": "turn your speech into text",
    "notify.send": "show you a notification",
    "clipboard.read": "read what you copied",
    "clipboard.write": "copy things for you",
    "random.bytes": "make random numbers",
    // IC-977: the manifest crate's own words (Capability::plain).
    "process.run:cargo": "run cargo on this computer: a project's build can run any code it contains",
    "process.run": "run a program on this computer: it can do what you can",
    "process.terminal": "open a terminal on this computer: it can do anything you can",
    // IC-985: the device the person picks, nothing else.
    "device.serial": "talk to a serial device you choose",
    // IC-986: the printer the person picks, nothing else.
    "device.printer": "print to a printer you choose",
  };
  // IC-987: the manifest crate's words, with the port the person is asked
  // about.
  const listen = /^net\.listen:(\d+)$/.exec(cap);
  if (listen) return `let other devices on your network open this app on port ${listen[1]}`;
  // IC-988: the manifest crate's words, with the device's ids.
  const usb = /^device\.usb:([0-9a-fA-F]{4}:[0-9a-fA-F]{4})$/.exec(cap);
  if (usb) return `talk to the ${usb[1].toLowerCase()} USB device you choose`;
  return map[cap] || map[cap.split(":")[0]] || cap;
}

function cardAsks(asks) {
  const out = [];
  for (const cap of asks || []) {
    if (ASK_PLUMBING.test(String(cap))) continue;
    const w = friendlyAsk(cap);
    if (w && !out.includes(w)) out.push(w);
  }
  return out;
}

/* ---- driving the engine ----------------------------------------------- */

/* ---- the free-tier counter (stage 19) --------------------------------
 * Local, honest, soft: ONE free app EVER, and one free change to it. Only
 * a session's FIRST successful build counts -- failed builds and revisions
 * never do. It is the free allowance on Krate's own AI key in a browser,
 * and nothing more: Krate has no paid plans (F-322).
 *
 * The number has drifted twice, in the same direction both times, and the
 * fix is the same each time: the HUB is the policy and this layer is the
 * one that lags. It once said "three NEW apps a month" while the hub
 * counted mkacct:/mkdev: with no month in the key, so every first of the
 * month the client offered three fresh makes and the server refused them.
 * That was corrected to "three ever" -- and then the ruling of 2026-09-19
 * made it ONE ever, the worker was changed (CASE_LIMIT_FREE = 1,
 * cloud/worker/src/index.js) and this layer was not. A person was told
 * "3 free apps" by a product that would refuse the second.
 *
 * So the number is a named constant now rather than a literal repeated at
 * six call sites, and it is the same number the worker enforces. If they
 * ever disagree again, the worker wins and this is what changes. */
const FREE_MAKES = 1;
/// The allowance this account actually has: one, or what the desk granted
/// (the hub's /me says free_apps; the wall itself is the hub's).
function freeMakes() {
  return Math.max(FREE_MAKES, Number(state.account && state.account.free_apps) || 0);
}
function monthKey() {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
}
/* The counter of record lives in the shell, keyed to the machine's own
 * hardware identity (~/.krate/plan.json): the free app belongs to the
 * DEVICE, so a cleared cache or a fresh email does not mint another.
 * localStorage stays as the seed for an older record and the fallback
 * when the shell cannot answer. */
function makesLocal() {
  try {
    const rec = JSON.parse(localStorage.getItem("krateMakes") || "{}");
    // No month comparison: a make counted in August is still counted in
    // September (IC-639).
    return rec.n || 0;
  } catch (e) { return 0; }
}
function mirrorLocal(n) {
  try {
    localStorage.setItem("krateMakes", JSON.stringify({ month: monthKey(), n }));
  } catch (e) {}
}
function makesThisMonth() {
  // Named for history; the count is lifetime. The month still travels in
  // the record so an older shell reading it is not confused, but nothing
  // compares it any more (IC-639).
  const p = state.planMakes;
  if (p && typeof p.n === "number") return p.n;
  return makesLocal();
}
async function loadPlanMakes() {
  try {
    const rec = await invoke("plan_makes", {
      seedMonth: monthKey(),
      seedN: makesLocal(),
    });
    // The two shells answer this with DIFFERENT SHAPES, and taking one
    // for granted zeroed the count.
    //
    // The desktop returns a record ({month, n}); the browser bridge returns
    // a bare NUMBER (`return out.n || 0`). Reading `rec.n` on a number gives
    // undefined, so `mirrorLocal(undefined || 0)` wrote n:0 back over the
    // real count -- and makesThisMonth() then fell through to that zero. A
    // person who had used their one free app was shown as still having it.
    //
    // Nothing was ever given away: the builder counts server-side and the
    // hub is the authority. It is a trust bug rather than a money one, and
    // a count that lies is a reason to stop trusting the rest.
    const made = typeof rec === "number" ? rec : Number(rec && rec.n) || 0;
    state.planMakes = typeof rec === "number" ? { n: rec } : rec;
    mirrorLocal(made);
  } catch (e) { /* the localStorage fallback carries it */ }
  renderFreeCount();
}
function countMake() {
  const n = makesThisMonth() + 1;
  state.planMakes = { month: monthKey(), n };
  mirrorLocal(n);
  invoke("plan_count_make")
    .then((rec) => { state.planMakes = rec; mirrorLocal(rec.n || 0); renderFreeCount(); })
    .catch(() => {});
  renderFreeCount();
}
/* Was the allowance spent by this MACHINE rather than by this person?
 *
 * A fresh account on a second-hand or shared Mac starts with its free app
 * already gone, because the free app is bound to the device -- that is
 * deliberate, and it is what stops a new email minting another one. What
 * was missing is that nothing said so, so the person met a wall with no
 * explanation and no reason to believe it was not a bug (K-807).
 *
 * True only when the machine's own share is what spends it. Someone who
 * used their app on this machine sees the ordinary words: their count and
 * the machine's are the same makes, and telling them the machine did it
 * would be false. */
function machineSpentIt() {
  const p = state.planMakes;
  // A NUMBER, not something that coerces to one. `Number("1")` is 1, so a
  // coercing check would explain a wall on the strength of whatever the
  // wire happened to carry -- and this decides what a person is told
  // about their own free app.
  const machine = p && p.machine;
  if (typeof machine !== "number" || !Number.isFinite(machine) || machine <= 0) {
    return false;
  }
  return machine >= freeMakes() && makesOwn() === 0;
}
/* What this person has made under their own account, as far as the screen
 * can tell: the count that is NOT explained by the machine. */
function makesOwn() {
  return Math.max(0, makesThisMonth() - machineShare());
}
/* The machine's share, or 0 when the hub did not say. Not coerced: see
 * machineSpentIt. */
function machineShare() {
  const machine = state.planMakes && state.planMakes.machine;
  return typeof machine === "number" && Number.isFinite(machine) && machine > 0
    ? machine
    : 0;
}
function machineNote() {
  const machine = machineShare();
  return machine === 1
    ? "This machine has already made its free app."
    : `This machine has already made ${machine} apps.`;
}
/// The one painter for the free app: the "What is free" sheet's first row,
/// and the line that explains a free app this MACHINE already spent
/// (K-807). Web only. A desktop build runs on the person's own machine with
/// their own AI and costs Krate nothing, so there is no allowance to show.
/// Krate has no paid plans (F-322): nothing here sells, it only tells.
function renderFreeCount() {
  if (tauri) return;
  const tag = $("planUsed");
  if (tag) tag.textContent = makesThisMonth() >= freeMakes() ? "used" : "free";
  const note = $("planNote");
  if (note && machineSpentIt()) {
    note.textContent = `${machineNote()} The free app belongs to the machine rather than the account, so signing in with a new address does not bring another one.`;
  }
}

async function make(request, opts) {
  // A failed port is retried as a port. The session remembers the folder,
  // so "Try again" (and a typed "retry") goes back through the port door
  // instead of handing "Port snake-game" to the create path as a prompt --
  // which is what it did: the retry built a new app FROM those two words.
  const porting = state.session;
  if (porting && porting.portSource && !porting.result && request === porting.failedRequest) {
    return portNow(porting.portSource);
  }
  // No AI, no build. On the desktop the app is authored by a tool on this
  // machine, so with none of them ready there is nothing to author with --
  // and Studio used to start anyway: the progress display ran, the agent
  // was never reachable, and the person watched a build fail for a reason
  // the first screen already knew. The connect sheet IS the answer, so it
  // opens instead of a failure arriving two minutes later (K-799).
  //
  // Desktop only. The web authors with Krate's own AI, which no chip on
  // this machine can speak for.
  if (tauri && !(opts && opts.pastAgentCheck)) {
    // Ask rather than trust the cached list: a sign-in finished in a
    // terminal thirty seconds ago must not be met with "connect an AI".
    try { await refreshAgents(); } catch (e) { /* fall through to the list we have */ }
    const ready = (state.agents || []).some((a) => a.state === "working");
    if (!ready) {
      state.pendingMake = { request, opts };
      openAiSheet();
      say(
        "KRATE",
        "Connect an AI first. None of the coding tools on this Mac are ready, "
          + "and one of them is what writes the app."
      );
      return;
    }
  }
  // No gate here. The free allowance on Krate's AI key is the hub's to
  // enforce (CASE_LIMIT_FREE, the tries and spend limits), and its wall
  // arrives as the build's answer, naming the two free ways on: your own
  // API key, or Krate Studio on your computer with your own AI. There is
  // no paid plan to sell at the limit (F-322).
  // Two builds at once would leave the first unstoppable; the backend
  // refuses it too, but stopping here keeps the UI honest. Keyed on the
  // building session, not the visible phase -- browsing away changes the
  // phase while the build very much continues.
  if (state.buildingSession) {
    // Self-heal a stuck flag: if the build already settled (stopped or
    // failed) but the create promise never came back to clear this, the
    // flag alone was blocking every future make -- silently. A settled
    // build is over; clear it and carry on.
    if (state.buildSettled) {
      state.builds.delete(state.buildingSession.id);
      state.buildingSession = null;
      renderBuilding();
    } else {
      // Never silent. Nine presses in a row hit this return on 2026-10-05
      // and nothing on screen said why, so each looked like a dead button.
      // The log names the caller, so the door that reached here can be
      // fixed at its own end.
      // The whole stack, short: Chromium starts it with "Error", WebKit does not.
      const from = String(new Error().stack || "").replace(/\s+/g, " ").slice(0, 400);
      invoke("dbg_log", { line: "make() BAILED: buildingSession set; from " + from }).catch(()=>{});
      const busy = clip(state.buildingSession.title || "your other app", 60);
      const words = `One app at a time: "${busy}" is still being made.`;
      if (state.session && state.session.id !== state.buildingSession.id) say("KRATE", words);
      else if ($("composerHint")) $("composerHint").textContent = words;
      return;
    }
  }
  if (!state.session) newSession(request);
  // The stage belongs to what is happening NOW. Without this a retry from
  // a rail chip left the previous failure card on screen while the plan
  // step ran and the next build started -- the founder watched exactly
  // that after a timeout.
  // What was on screen, for a question that turns out to change nothing
  // (K-1509): its answer puts it back.
  const shownBefore = state.phase;
  if (state.phase === "failed" || state.phase === "done") show("idle");
  const files = state.attachments.slice();
  state.attachments = [];
  renderAttachments();
  // A resume or an amend already spoke in the person's own words; echoing
  // the stitched request would print machinery at them.
  // `spokenAs` is what the PERSON typed, when the brief sent to the agent
  // carries more than that. A mid-build addition sends the original
  // request plus the change (K-816); the transcript must still show the
  // sentence they wrote, not our assembled version of it.
  if (!(opts && opts.silent)) say("YOU", (opts && opts.spokenAs) || request, files);
  persist();
  $("prompt").value = "";

  // "It won't open" is a problem report, not a change request. The first
  // real user said exactly that and watched the studio announce it was
  // "making that change" -- editing an app nobody can open. Check the app
  // ourselves and report what the runtime says instead.
  // Desktop only: diagnosing means RUNNING the app, and the browser has no
  // app to run. The bridge has no `diagnose_app`, so on the web this used to
  // reach the shell, get refused, and print "I couldn't check it (That part
  // of Studio needs the app on your computer.)" -- a dead end handed to
  // somebody who just said their app is broken, which is the exact scenario
  // the comment above describes fixing.
  //
  // On the web the honest answer is to treat it as what it is: a change
  // request we cannot pre-check, and say so before building.
  if (currentApp() && /\b(can'?t|cannot|unable|won'?t|doesn'?t|not)\s+(open|start|launch|run|work)|crash|nothing happens|not working|no window/i.test(request)) {
    if (tauri) return diagnoseCurrent(request, files);
    say(
      "KRATE",
      "I cannot open it from the browser to see for myself, so tell me what " +
        "you saw and I will change the app to fix it. If you have Krate on " +
        "your computer, opening it there says exactly what the runtime " +
        "reports.",
      null,
      { variant: "ask" },
    );
    return buildNow(request, files, true);
  }
  // A question about the app is not a change to it (K-1509). "How do I
  // share this with my sister?" after the first app went straight to a
  // change build: the person's build spent, an app rewritten for a
  // question, and still no answer. Words that end asking (a question mark
  // in any script) are read first by the same plan step; only a reply
  // stops the change, so "can you add a dark mode?" still builds.
  if (currentApp() && endsAsking(request)) return answerOrChange(request, files, shownBefore);
  // A change to an app that already works goes straight to the build: the
  // conversation already happened.
  if (currentApp()) return buildNow(request, files, true);
  // The conversation gate (K-123): before anything builds, the request is
  // looked at -- questions when answering them would change what gets
  // built, a plan otherwise. "Sadas" becomes a question, never an app.
  if (state.planning) return continuePlanning(request, files);
  return startPlanning(request, files);
}

/* ---- reporting an issue (K-128) --------------------------------------- */

/* The consent dialog names the real contents of the real file, gathered
   before it is shown -- a promise about what will be sent is not the same
   as a list of what IS in it, and only the second one earns a click. */
async function openReportSheet() {
  const session = state.session;
  if (!session) return;
  const sheet = $("reportSheet");
  $("repList").innerHTML = "<li class=\"dim\">Gathering this session…</li>";
  $("repSize").textContent = "";
  $("repResult").textContent = "";
  $("repNote").value = "";
  $("repSend").disabled = true;
  sheet.classList.remove("hidden");
  try {
    const info = await invoke("report_collect", { session: session.id });
    state.report = info;
    const WORDS = {
      "session.json": "this conversation, and what Krate said back",
      "about.txt": "your Krate version, operating system, and which AI tools are installed",
      "workspace/.agent-transcript.txt": "the AI's own log of what it did",
      "workspace/src/lib.rs": "the app code the AI had written",
      "workspace/Cargo.toml": "the app's build setup",
      "workspace/manifest.toml": "the permissions the app declared",
      "build.json": "the build service's record of this build",
    };
    $("repList").innerHTML = "";
    for (const f of info.files) {
      const li = document.createElement("li");
      li.textContent = WORDS[f] || f;
      $("repList").appendChild(li);
    }
    $("repSize").textContent = `${Math.max(1, Math.round(info.size / 1024))} KB in total.`;
    $("repSend").disabled = false;
  } catch (err) {
    $("repList").innerHTML = "";
    // Its own words: plainWords is for builds ("the build failed").
    $("repResult").textContent = `Could not gather the report: ${String(err && err.message ? err.message : err).replace(/^error:\s*/i, "")}`;
  }
}

async function sendReport() {
  if (!state.report) return;
  $("repSend").disabled = true;
  $("repSend").textContent = "Sending…";
  try {
    const said = await invoke("report_send", {
      path: state.report.path,
      session: state.session ? state.session.id : "",
      note: $("repNote").value.trim(),
    });
    $("reportSheet").classList.add("hidden");
    // A reply comes back in the inbox, the bell.
    say("KRATE", `Report sent (${takeReportKey(said)}). Thank you: this is how the next person avoids it. A reply from Krate shows up in your inbox, under the bell.`, null, { variant: "ask" });
  } catch (err) {
    $("repResult").textContent = `It did not send: ${String(err && err.message ? err.message : err).replace(/^error:\s*/i, "")}. Try again, or save it and email it.`;
    $("repSend").disabled = false;
  } finally {
    $("repSend").textContent = "Send report";
  }
}

/* When someone says the app will not open, run it and read the answer. */
async function diagnoseCurrent(request, files) {
  const app = currentApp();
  say("KRATE", "Let me try opening it myself and see what happens…");
  try {
    const verdict = await invoke("diagnose_app", { path: app.path });
    if (verdict === "ok" && !/\b(can'?t|cannot|unable|won'?t|doesn'?t|not)\s+(open|start|launch)\b|no window/i.test(request || "")) {
      // It opens, and the words were about what it DOES -- "the add button
      // does not work, make it add the item". That is a change to make, not
      // a launch problem: it used to end here with "the app is healthy, try
      // updating Krate" and the change was never made (K-903).
      say("KRATE", "It opens fine, so I'll change what you described.");
      return buildNow(request, files || [], true);
    }
    if (verdict === "ok") {
      say("KRATE", "It starts and draws its first screen when I run it here, so the app itself is healthy. Try updating Krate (the Update chip at the top if one is showing), then open it again. If it still won't open on a double-click, tell me what you see and I'll dig further.", null, { variant: "ask" });
    } else {
      say("KRATE", `Found it. When I run the app, this happens:\n\n${verdict}\n\nTell me to fix it and I'll make that change.`, null, {
        variant: "ask",
        actions: [{ label: "Fix it", primary: true, run: () => make(`The app fails to start. When run, it reports:\n${verdict}\nFix that.`) }],
      });
    }
  } catch (err) {
    say("KRATE", `I couldn't check it (${plainWords(err)}).`);
  }
  persist();
}

/* ---- the conversation before the build (K-123) ------------------------- */

function planContext() {
  const p = state.planning;
  let text = p.request;
  for (const qa of p.qa) {
    text += `\n\n(When asked "${qa.q}" the person answered: "${qa.a}")`;
  }
  return text;
}

async function startPlanning(request, files) {
  state.planning = { request, files, qa: [], rounds: 0, lastQuestions: [] };
  // Speak IMMEDIATELY. The plan call can take ten seconds, and ten silent
  // seconds after a person's very first message reads as broken.
  say("KRATE", "Looking at your request…", null, { variant: "note" });
  showPlanning("Reading your request", "checking what it needs, a few seconds…");
  await runPlan();
}

async function continuePlanning(text, files) {
  state.planning.files.push(...files);
  // The escape hatch, always available: the person is the boss.
  if (/^\s*(just\s+)?(build|make|go|start|yes|ok|okay|do|sure|yep|yeah)\s*(it|now|that|this)?\s*[.!]*\s*$/i.test(text)) {
    return finishPlanningAndBuild();
  }
  state.planning.qa.push({
    q: state.planning.planShown
      ? "anything to change about the plan?"
      : state.planning.lastQuestions.join(" / ") || "anything to add?",
    a: text,
  });
  // A plan was already shown: whatever they just said is the final word --
  // agreement, a tweak, anything -- and it builds WITH those words folded
  // in. The first live session answered a plan with "thousands of
  // particles yes" and got a second, longer plan; a plan is a preview,
  // never a negotiation loop.
  if (state.planning.planShown) {
    // In Plan first nothing is built: a change to the plan is a new plan
    // with that change in it (it was refused as "nothing was built").
    if (composerMode() === "plan") {
      state.planning.planShown = false;
      state.planning.rounds = Math.max(1, state.planning.rounds);
      clearAnsweredActions();
      showPlanning("Changing the plan", "folding your change in…");
      await runPlan();
      return;
    }
    return finishPlanningAndBuild();
  }
  clearAnsweredActions();
  showPlanning("Thinking it through", "folding your answer in…");
  await runPlan();
}

/* Is the agent we are about to run actually usable?
 *
 * Cheap insurance against sending work to an agent that cannot take it. The
 * failure this prevents took one second and named `claude` on a machine whose
 * chip said Codex -- the worst kind of error, because the thing it blames is
 * not the thing the user chose. If the roster says our agent is not working,
 * re-probe once (it may have been installed since) and switch to one that is
 * before starting, rather than after failing. */
async function ensureUsableAgent() {
  const usable = (name) =>
    (state.agents || []).some((a) => a.name === name && a.state === "working");
  if (usable(state.agent)) return true;
  await refreshAgents();
  return usable(state.agent);
}

/* One plan at a time, whatever asked for it.
 *
 * K-842 guarded startFromHome, and the founder still got two plans: the
 * session composer reaches planning by a different door, and
 * startPlanning OVERWRITES state.planning, so a second call wipes the
 * first's context and runs a second request against the model. Two
 * "Here's what I'll build" paragraphs, each with its own Build it, each
 * describing a slightly different app -- and no way to tell which one
 * pressing a button would make.
 *
 * Guarded where the work actually happens rather than at each door, so a
 * third door added later is covered too (K-847).
 */
// The session being planned: one plan per session at a time, while another
// session may plan beside it (the guard was global, so a second session's
// request was dropped without a word while the first one planned).
const planningIn = new Set();
// Whether the session on screen is planning right now (read by redesign.js).
function isPlanning() { return !!(state.session && planningIn.has(state.session.id)); }

async function runPlan() {
  const id = state.session && state.session.id;
  if (planningIn.has(id)) return;
  planningIn.add(id);
  // Anything new supersedes a wall that was waiting on a key.
  resumeAfterKey = null;
  try {
    await runPlanInner();
  } finally {
    planningIn.delete(id);
  }
}

/* The plan step answered after the person had moved to another session.
 * The answer belongs to the session that asked: it is written there, with
 * its Build it, and waits for them (it used to land in whatever session was
 * on screen, which then read "I'll skip the questions" and built nothing). */
function planAnsweredAway(S, P, answer, err) {
  if (!S) return;
  let body = "";
  if (!err && answer && answer.agent_session) P.agentSession = answer.agent_session;
  if (!err && answer && answer.shape) P.shape = String(answer.shape);
  if (!err && answer && answer.cannot) {
    // Nothing waits to be built, so nothing is kept to resume and no
    // Build it comes back when the session is reopened (K-1243).
    const m = cannotMessage(answer);
    S.messages.push({ who: "KRATE", body: m.body, files: [], when: Math.floor(Date.now() / 1000) });
    S.planningSaved = null;
    persistSession(S);
    if (window.krToast) window.krToast(`${S.planName || S.title || "Your app"}: Krate cannot build that one`);
    if (window.__paintDrawerSessions) window.__paintDrawerSessions();
    return;
  }
  if (!err && answer && answer.reply) {
    S.messages.push({ who: "KRATE", body: String(answer.reply), files: [], when: Math.floor(Date.now() / 1000) });
    S.planningSaved = null;
    persistSession(S);
    if (window.__paintDrawerSessions) window.__paintDrawerSessions();
    return;
  }
  if (!err && answer && answer.ask && answer.ask.length && P.rounds < 1) {
    P.rounds += 1;
    P.lastQuestions = answer.ask;
    body = answer.ask.map((q, i) => `${i + 1}. ${q}`).join("\n");
  } else if (!err && answer && answer.plan) {
    const m = planMessage(answer);
    if (m.named) { P.name = m.named; S.planName = m.named; }
    P.plan = m.plan; P.planShown = true;
    body = m.body;
  } else {
    body = err
      ? "The plan step stopped while you were in another session. Press Build it to build what you asked for, or send it again."
      : "Your plan is ready. Press Build it to start.";
  }
  S.messages.push({ who: "KRATE", body, files: [], when: Math.floor(Date.now() / 1000), kind: "ask" });
  // Enough to pick up where it left off when the session is opened.
  S.planningSaved = { request: P.request, files: P.files || [], qa: P.qa || [], rounds: P.rounds || 1, lastQuestions: P.lastQuestions || [], plan: P.plan || null, name: P.name || null, agentSession: P.agentSession || null, shape: P.shape || null };
  persistSession(S);
  if (window.krToast) window.krToast(`${S.planName || S.title || "Your app"}: ${body.startsWith("1.") ? "a question is waiting" : "the plan is ready"}`);
  if (window.__paintDrawerSessions) window.__paintDrawerSessions();
}

/* `krate plan`'s refusal (K-1243): {"cannot": "Krate cannot build that:
 * <reason>. Try instead: <instead>.", "instead", "reason", "limit"}. The
 * suggestion is offered as a button, so the words stop before it rather
 * than saying it twice. */
function cannotMessage(answer) {
  const line = String((answer && answer.cannot) || "").replace(/\s+/g, " ").trim();
  const instead = String((answer && answer.instead) || "").replace(/\s+/g, " ").trim().replace(/[.]$/, "");
  const said = (instead ? line.replace(/\s*Try instead:.*$/i, "") : line).trim() || "Krate cannot build that.";
  return {
    said,
    instead,
    body: instead ? `${said}\n\nWhat Krate can make instead: ${instead}.` : said,
  };
}

/* The plan step's answer to words that asked for no app (K-1502): said
 * plainly, with no Build it, and the box open for what they want to make. */
function showReply(text) {
  clearAnsweredActions();
  say("KRATE", String(text || "").trim(), null, { variant: "ask", actions: [] });
  state.planning = null;
  setIdleNote("");
  show("idle");
  unlockComposer("Describe an app to make…");
  $("send").disabled = false;
  persist();
}

/* Words that end the way a question ends, in any script: ? ？ ؟ (K-1509).
 * Only a gate for asking first; the plan step decides what they are. */
function endsAsking(text) {
  return /[?\uFF1F\u061F]["'\u201D\u2019)\s]*$/.test(String(text || ""));
}

/* What the plan step is told when an app already exists: which app, and
 * that a change to it is a request to make. Without the first line it
 * read "can it remember a camping list too?" as a question about Krate. */
function aboutTheApp(app, words) {
  const name = (app && app.name) || "their app";
  return `(They already have an app they made with Krate, "${name}". ` +
    `If these words ask for a change to it, that is a request to make. ` +
    `They now said:) ${words}`;
}

/* A question asked about an app that exists (K-1509): the plan step
 * answers it or says it is a change. A reply is said and nothing builds;
 * anything else, a failure included, is the change it would have been. */
async function answerOrChange(request, files, shownBefore) {
  const S = state.session;
  $("send").disabled = true;
  say("KRATE", "Reading that\u2026", null, { variant: "note" });
  let answer = null;
  try {
    await ensureUsableAgent();
    const raw = await invoke("plan_request", {
      request: aboutTheApp(currentApp(), request),
      attachments: files,
      agent: state.agent,
    });
    answer = JSON.parse(raw);
  } catch (err) {
    // A wall (paused, allowance) is said by the build it falls to.
    answer = null;
  }
  const reply = answer && typeof answer.reply === "string" ? answer.reply.trim() : "";
  if (state.session !== S) {
    if (S && reply) {
      S.messages.push({ who: "KRATE", body: reply, files: [], when: Math.floor(Date.now() / 1000) });
      persistSession(S);
      if (window.__paintDrawerSessions) window.__paintDrawerSessions();
    }
    return;
  }
  if (reply) return showAppReply(reply, shownBefore);
  $("send").disabled = false;
  return buildNow(request, files, true);
}

/* The answer to a question about the app: said, what was on screen (the
 * app, or the last try's failure) comes back, and the box is open for a
 * change. */
function showAppReply(text, shownBefore) {
  clearAnsweredActions();
  say("KRATE", String(text || "").trim(), null, { variant: "ask", actions: [] });
  if (shownBefore === "done" || shownBefore === "failed") show(shownBefore);
  unlockComposer("Say what to change\u2026");
  $("send").disabled = false;
  persist();
}

/* Said as its own answer, calmly: the reason, and the one thing that can
 * be made instead as a single tap. No Build it -- there is nothing here
 * Krate would build. */
function showCannot(answer) {
  const m = cannotMessage(answer);
  clearAnsweredActions();
  say("KRATE", m.body, null, {
    variant: "ask",
    actions: m.instead
      ? [{ label: "Make this instead", primary: true, run: () => { const box = $("prompt"); if (!box) return; box.value = m.instead; submitInSession(); } }]
      : [],
  });
  state.planning = null;
  setIdleNote("");
  show("idle");
  unlockComposer("Describe something else to make…");
  $("send").disabled = false;
  persist();
}

/* The plan as the card shows it: the sentence, short points, the name, and
 * what it will ask permission for. */
function planMessage(answer) {
  const points = (Array.isArray(answer.points) ? answer.points : [])
    .map((p) => String(p || "").replace(/\s+/g, " ").replace(/[.]$/, "").trim())
    .filter(Boolean)
    .slice(0, 6);
  const named = String(answer.name || "").replace(/\s+/g, " ").trim().slice(0, 40);
  const needs = (answer.needs || []).filter(Boolean);
  const needsLine = needs.length
    ? `\n\nIt will ask your permission to: ${needs
        .map((c) => {
          const w = capWords(c);
          return w.charAt(0).toLowerCase() + w.slice(1);
        })
        .join("; ")}.`
    : "";
  return {
    points,
    named,
    plan: points.length ? `${answer.plan} ${points.join(". ")}.` : answer.plan,
    body: `Here's what I'll build: ${answer.plan}${points.map((p) => `\n• ${p}`).join("")}${needsLine}`,
  };
}

async function runPlanInner() {
  $("composerHint").textContent = "";
  $("send").disabled = true;
  // The session and request this plan is for. The person may move to
  // another session while the AI thinks; its answer still belongs here.
  const S = state.session, P = state.planning;
  const away = () => state.session !== S || state.planning !== P;
  await ensureUsableAgent();
  if (away()) { planAnsweredAway(S, P, null, new Error("left")); return; }
  try {
    const raw = await invoke("plan_request", {
      request: planContext(),
      attachments: P.files,
      agent: state.agent,
    });
    const answer = JSON.parse(raw);
    if (away()) { planAnsweredAway(S, P, answer, null); return; }
    // The planning session's id, when the engine carried one: the build
    // resumes that session, so the request and the agreed plan are already
    // in the AI's context instead of being re-sent to a cold start.
    if (answer.agent_session) state.planning.agentSession = answer.agent_session;
    // The model's own pick of the working shape the build starts from --
    // the universal matcher (no keywords): it read the request, it chose.
    if (answer.shape) state.planning.shape = String(answer.shape);
    // The plan's third answer (K-1243): Krate will not build this. It is
    // neither a question nor a plan, and it used to fall through to the
    // build -- which `create` refused a second later, in Plan mode too.
    if (answer.cannot) {
      showCannot(answer);
      return;
    }
    // Not a request at all (K-1502): a question, a greeting, "start the
    // design". The AI answered it; nothing is built and nothing is spent.
    if (answer.reply) {
      showReply(answer.reply);
      return;
    }
    if (answer.ask && answer.ask.length && state.planning.rounds < 1) {
      // ONE round of questions, ever. The first live session got two
      // rounds and called it what it is: frustrating.
      state.planning.rounds += 1;
      state.planning.lastQuestions = answer.ask;
      const questions = answer.ask.map((q, i) => `${i + 1}. ${q}`).join("\n");
      // Build it is no longer the PRIMARY button on the question. It was, and
      // that is most of K-760: the one bright button under a message the
      // person had read as narration was the one that skipped the question.
      // Skipping is still one click away, on the card and here.
      say("KRATE", questions, null, {
        variant: "ask",
        actions: [{ label: "Build it", run: finishPlanningAndBuild }],
      });
      // The recorded message remembers it was a question, so reopening the
      // session can put the Build button back (see openSession) -- a
      // transcript that keeps the questions but loses the button leaves
      // typing as the only path, and a stray word becomes an app (K-196's
      // sibling trap, seen live as a calculator session).
      const rec = state.session.messages[state.session.messages.length - 1];
      if (rec) rec.kind = "ask";
      // The questions themselves go to the stage. They also stay in the
      // transcript, where the answer is typed, so the two sides agree.
      showPlanning(
        answer.ask.length > 1 ? "Some questions first" : "One question first",
        "your answer goes in the box at the bottom",
        "waiting on you",
        answer.ask,
      );
      // The composer is where the answer is typed, so it asks for one and
      // takes the cursor. A placeholder offering "or hit Build it" as an
      // equal option is how the question read as optional.
      $("prompt").placeholder = "Type your answer here…";
      const box = $("prompt");
      if (box) {
        box.disabled = false;
        try { box.focus(); } catch (e) {}
      }
    } else if (answer.plan) {
      // Short points read like the design's plan card; the sentence alone was
      // three long lines of theory. An engine from before points (or an AI
      // that left them out) still gives a plan: the card splits the sentence.
      const pm = planMessage(answer);
      const points = pm.points, named = pm.named;
      if (named) {
        state.planning.name = named;
        // Kept with the session, so the card and the right side can call the
        // app by its name after the plan is gone.
        if (state.session) state.session.planName = named;
      }
      state.planning.plan = pm.plan;
      state.planning.planShown = true;
      // In words, not capability ids: "From you it needs: store.kv" was
      // the first thing a stranger read about their own app (planMessage).
      // The plan is the one KRATE message a person reads closely -- it is
      // what they are agreeing to. Marked so it is set as substance rather
      // than as another line of narration (K-835).
      // A newer plan supersedes the older one's button.
      //
      // Belt and braces beside the runPlan guard (K-847): if a second
      // plan ever does reach the transcript, the person must not be left
      // choosing between two live Build it buttons describing two
      // different apps.
      clearAnsweredActions();
      // Build mode is "make it straight away": the plan is said, and the
      // build starts (the design's "Build, start to finish"). Plan first
      // waits on the card below.
      if (composerMode() !== "plan") {
        say("KRATE", pm.body, null, { variant: "plan" });
        finishPlanningAndBuild();
        return;
      }
      say("KRATE", pm.body, null, {
        variant: "plan",
        actions: [
          { label: "Build it", primary: true, run: finishPlanningAndBuild },
        ],
      });
      {
        const rec = state.session.messages[state.session.messages.length - 1];
        if (rec) rec.kind = "ask";
      }
      $("prompt").placeholder = "Anything to change?";
      showPlanning(
        "The plan is ready",
        "read it in the conversation, or start the work from here",
        "waiting on you",
        null,
        [{ label: "Build it", primary: true, run: finishPlanningAndBuild }],
      );
    } else {
      finishPlanningAndBuild();
      return;
    }
  } catch (err) {
    // The person moved to another session while this planned: the outcome
    // is written there, never into the session on screen.
    if (away()) { planAnsweredAway(S, P, null, err); return; }
    // The conversation must never become a wall in front of building --
    // and its failure must never read like one. One plain line, no nested
    // error prose (the first live run printed a build error inside a
    // parenthesis inside an apology).
    console.warn("plan step failed:", err);
    // A broken tool must not be reported as a decision. When the engine
    // beside this Studio is too old to plan, "I'll skip the questions this
    // time" describes a choice nobody made, and the person reads it as the
    // product quietly changing behaviour -- which is exactly how K-180 cost
    // an afternoon. Say what is wrong and what fixes it, then still build,
    // because refusing to work would be a worse answer than working without
    // the conversation.
    // A wall at the PLAN step must not become a build.
    //
    // The last-resort branch below says "I'll skip the questions this time
    // and build right away" and then builds -- which is right when the plan
    // step merely failed, and exactly wrong when it refused because the
    // service is switched off or the allowance is spent. The build hits the
    // same refusal, so the person read a cheerful sentence, waited, and got
    // a wall. Say the true thing once instead.
    if (err && err.wall) {
      const paused = err.status === 503;
      if (err.pool && typeof window.krPoolWall === "function") window.krPoolWall();
      say(
        "KRATE",
        `${String(err.message || "Making apps in the browser is paused.")}\n\n${
          paused
            ? "Nothing has been counted against you."
            : "Your work is saved here, and Studio on your own machine opens this session ready to edit."
        }`,
        null,
        { variant: "ask", actions: wallActions(err) },
      );
      const walled = state.planning;
      resumeWhenKeyed(() => {
        state.planning = walled;
        runPlan();
      });
      state.planning = null;
      setIdleNote("");
      show("idle");
      $("send").disabled = false;
      return;
    }
    // A refusal is an answer, not a failure to work around. The shell said
    // no in its own words (a request too long, a mode that does not build),
    // and building anyway would meet the same refusal one screen later
    // with a cheerful "I'll skip the questions" printed before it (K-776).
    if (err && err.refusal) {
      say("KRATE", String(err.message || "That cannot be done here."), null, { variant: "ask" });
      state.planning = null;
      setIdleNote("");
      show("idle");
      $("send").disabled = false;
      return;
    }
    if (String(err).includes("STALE_ENGINE")) {
      say("KRATE", "The Krate engine on this machine is older than this "
        + "Studio, so I cannot talk an app through before building it. "
        + "Updating Krate restores the questions. I'll build directly for now.");
      setIdleNote("Old engine: building without the planning step.");
      finishPlanningAndBuild();
      return;
    }
    // A question is not a build request. When the plan step cannot answer
    // AND the message reads as a question about Krate, answer it instead
    // of spending fifteen minutes building a reply to it.
    const asked = state.planning && state.planning.request;
    if (looksLikeAQuestion(asked)) {
      say("KRATE", "Yes. Tell me what the app should do and I'll build it. "
        + "A window, saved data, drawing, sound, the network: all fair game. "
        + "One sentence is enough to start.");
      $("prompt").placeholder = "Describe the app you want\u2026";
      setIdleNote("Tell me what to make and I'll start.");
      show("idle");
      $("send").disabled = false;
      return;
    }
    // A reason the BUILD would refuse too -- an attachment that is gone,
    // too big or a folder -- is not a planning hiccup to skip past: said
    // plainly, and nothing is built (K-904).
    if (/over the 10 MB attachment limit|a folder cannot be attached|attached file .* does not exist/i.test(String(err && err.message ? err.message : err))) {
      say("KRATE", plainWords(err));
      state.planning = null;
      setIdleNote("");
      show("idle");
      $("send").disabled = false;
      return;
    }
    // No connection is not a planning hiccup either: the build needs the
    // same connection, so "I'll skip the questions and build right away"
    // was followed, seconds later, by a failed build saying the connection
    // dropped. Said once, nothing built, and Try again asks again.
    if (/failed to fetch|networkerror|load failed|err_internet|err_network|\bnetwork\b|offline|could not connect|connection (refused|reset|dropped)/i
      .test(String(err && err.message ? err.message : err))) {
      const kept = state.planning;
      say("KRATE", "The connection dropped before I could read your request. Nothing was built, and your words are kept.", null, {
        variant: "ask",
        actions: [{ label: "Try again", primary: true, run: () => { state.planning = kept; runPlan(); } }],
      });
      state.planning = null;
      setIdleNote("");
      show("idle");
      $("send").disabled = false;
      return;
    }
    say("KRATE", "I'll skip the questions this time and build right away.");
    finishPlanningAndBuild();
    return;
  } finally {
    if (!away()) {
      $("composerHint").textContent = "";
      $("send").disabled = false;
    }
  }
  if (!away()) persist();
}

/* The idle stage's one line. It is the only thing on the right while the
   conversation happens, so it should say what is going on rather than
   showing the last build's ghost. */
function setIdleNote(text) {
  const note = $("idleNote");
  if (note) note.textContent = text;
}

/* Take the buttons off questions that no longer need an answer.
 *
 * Clicking one removes its own row, but ANSWERING BY TYPING -- which is
 * what the composer invites, and what the card tells people to do -- left
 * every "Build it" sitting in the transcript, live. The founder answered
 * a question and then found the old button still there, with no way to
 * know whether pressing it would build the thing he had just corrected
 * (K-828). A question that has been dealt with keeps its words and loses
 * its buttons. */
function clearAnsweredActions() {
  const thread = $("thread");
  if (!thread) return;
  thread.querySelectorAll(".msg-actions").forEach((row) => row.remove());
}

function finishPlanningAndBuild() {
  const p = state.planning;
  // The question has already been dealt with.
  //
  // The "Build it" button stays in the transcript after the question is
  // answered -- it has to, because reopening a session puts it back -- so
  // a person who typed their answer and then noticed the old button could
  // still press it. `state.planning` is null by then and this read
  // `p.request` straight off it: a TypeError, caught by nothing, and the
  // button did nothing at all. Silence is not an answer either (K-818).
  if (!p) {
    say("KRATE", "That question is already answered. I am building what you asked for.");
    return;
  }
  state.planning = null;
  if (state.session) delete state.session.planningSaved;
  clearAnsweredActions();
  $("prompt").placeholder = "Describe the app you want…";
  let enriched = p.request;
  for (const qa of p.qa) {
    enriched += `\n\n(When asked "${qa.q}" the person answered: "${qa.a}")`;
  }
  // A question that was never answered must be PASSED ON as unanswered.
  //
  // It used to vanish. Skipping the question sent the agent the bare
  // request, so the agent could not tell the difference between "nobody
  // asked" and "we asked and got no answer" -- and it did what anything
  // does with a missing fact: it guessed.
  //
  // Measured on a real user's build. Asked "which servers will you send
  // requests to?", he pressed Build it without answering, and the manifest
  // came out `net.connect:127.0.0.1:*`: an API playground that can only
  // reach his own computer. Impossible before a line was written, and the
  // build reported as a success (K-759).
  //
  // Saying it plainly costs one line and lets the agent choose the sane
  // wide default, or ask again in its own plan, instead of inventing a
  // narrow one nobody wanted.
  // Answered means ANY answer was given, not a per-question match: when
  // somebody replies, continuePlanning records one entry whose `q` is every
  // question joined together, so matching question-by-question would call
  // them all unanswered the moment one reply arrives.
  const answeredSomething = p.qa.length > 0;
  const unanswered = answeredSomething ? [] : p.lastQuestions || [];
  if (unanswered.length) {
    enriched +=
      `\n\n(The person was asked ${unanswered
        .map((q) => `"${q}"`)
        .join(" and ")} and chose not to answer. Do NOT invent a narrow ` +
      `answer. Pick the most generally useful option, and if it is a ` +
      `capability, declare the broad form rather than a guess that would ` +
      `make the app useless for what they asked.)`;
  }
  if (p.plan) {
    enriched += `\n\n(The agreed plan: ${p.plan})`;
    // The plan card showed this name; the app it builds should carry it.
    if (p.name) enriched += `\n\n(The app is called "${p.name}".)`;
  }
  return buildNow(enriched, p.files, false, p.agentSession || "", p.shape || "");
}

/* Put the build card back for a build that is already running.
 *
 * A refresh loses everything this tab knew about a build -- but not the
 * build, which goes on being made by the service and goes on counting
 * against the person's allowance. The browser shell writes the job down and
 * calls this when it finds one still going.
 *
 * It borrows the ordinary furniture rather than a second lifecycle: the
 * same chip, the same stage pane, the same finish. `reattach` is the
 * promise the shell hands back, resolving with the same result shape a
 * fresh build resolves with.
 */
async function resumeRunningBuild(request, reattach) {
  if (state.buildingSession) return;   // already watching one
  state.buildingSession = state.session;
  state.buildSettled = false;
  state.lastRequest = request;
  state.startedAt = Date.now();
  state.buildVersion = (state.session && state.session.builds ? state.session.builds : 0) + 1;
  state.buildChip = appendLiveChip(state.buildVersion);
  beginBuild(state.session ? state.session.title : "your app", "picking this back up\u2026");
  say("KRATE", "Picking your build back up where it was.", null, { variant: "note" });
  try {
    const result = await reattach;
    finishBuild(result);
  } catch (err) {
    failBuild(plainWords(err), request, err);
  } finally {
    state.buildingSession = null;
    renderBuilding();
  }
}

async function buildNow(request, files, revising, planSession, starterShape, portSource) {
  if (state.buildingSession) { invoke("dbg_log", { line: "buildNow() BAILED: buildingSession set" }).catch(()=>{}); return; }
  resumeAfterKey = null;
  // Plan mode means no new app, whatever the path here: a stray "build it"
  // in the chat, or a plan's own Build it button. Said before anything
  // else, so no "while I work..." precedes a build that never starts. The
  // web bridge refuses in create_app as well, for any path that skips this.
  if (!revising && composerMode() === "plan") {
    say("KRATE", "You are in Plan mode, so nothing was built. Switch to Build and I will make this app.", null, {
      variant: "ask",
      actions: [{
        label: "Switch to Build and make it",
        primary: true,
        run: () => {
          setComposerMode("build");
          buildNow(request, files, revising, planSession, starterShape);
        },
      }],
    });
    show("idle");
    unlockComposer("Describe the app you want…");
    return;
  }
  // The composer stays live during a build so a thought can be queued
  // rather than lost.
  $("prompt").placeholder = "Add a change. It runs when this finishes…";

  state.buildingSession = state.session;
  // This build's own token. A build replaced mid-way ("Stop it and use this
  // instead") still returns from the engine later; only the build holding
  // the current token may settle anything, or the old one's exit marked the
  // new build failed and cleared it (K-990).
  const token = {};
  state.buildToken = token;
  const current = () => state.buildToken === token;
  state.lastRequest = request;
  // The attempt itself is a fact about the session, persisted: a reopened
  // session must know a build ran even when the process, the result, and
  // this window are all gone.
  state.session.buildStarted = true;
  // Written down now: a reload or a restart mid-build must find it, or the
  // session reopened as "never got going" about a build that ran.
  persist();
  renderBuilding();
  startBuildWatchdog();
  // The rail is a conversation: it should answer. Without this the left
  // side showed one line and then nothing for six minutes while the right
  // side did all the talking.
  const version = (state.session.builds || 0) + 1;
  if (revising) say("KRATE", "Reading your app, then making that change.", null, { variant: "note" });
  if (portSource) say("KRATE", "Reading your project, then writing it again as a Krate app. Your original is not touched.", null, { variant: "note" });
  // Warn BEFORE the first flash, not after. While it works, the AI opens
  // the app to look at it and fix what it sees -- windows appear for a
  // second and sounds play. Unexplained, that reads as the machine
  // misbehaving; the founder watched exactly that (K-132).
  // The flashing window is a DESKTOP symptom: the engine runs on this
  // machine, so its test windows appear on this screen. On the web the
  // build happens on the build service, nothing opens on the person's
  // screen, and warning them about a flash that cannot happen invents a
  // worry -- the opposite of what this line is for.
  say(
    "KRATE",
    tauri
      ? "While I work, I'll open your app a few times to look at it, so a window may flash and you might hear its sounds. That's me testing it, not something breaking."
      : "While I work, I'll open your app a few times to look at it and fix what I see. That's me testing it, not something breaking.",
  );
  // The build itself is one chip on the timeline, born live and settled
  // into a receipt when it ends -- narration never piles up in the rail.
  state.buildChip = appendLiveChip(version);
  state.buildVersion = version;
  // A build settles exactly once. The watchdog fires on its own interval and
  // the create promise resolves on its own; both call in to settle the build,
  // and without a guard a watchdog that fires a moment before create resolves
  // settles the chip to "failed" AND then finishBuild fills the done card --
  // the left panel says failed while the right shows a completed app. The
  // founder watched exactly this. First outcome wins; the later one is ignored.
  state.buildSettled = false;
  // The build must survive a broken screen. Everything above this point is
  // presentation -- chips, stages, timers -- and none of it is a reason to
  // lose the person's build. A throw in beginBuild once killed buildNow before
  // it ever invoked the engine, and the app simply never got made (K-136).
  // Draw what we can; the invoke below happens either way.
  try {
    beginBuild(
      portSource ? "Porting your app" : revising ? "Making your change" : "Making your app",
      // Honest numbers: measured across real builds (traces in
      // ~/.krate/studio/builds), a fresh app is 5-15 minutes and the
      // median is ~13. "A few minutes" read as a promise and then as a lie.
      revising
        ? "changes are quicker, the AI reads your app first"
        : lsGet("krateMadeOnce")
          ? "a minute or two, sometimes more"
          // "on this computer" is the desktop's first-build cost: it is
          // warming a Rust toolchain on this machine. On the web the build
          // service is already warm and nothing is installed here, so the
          // sentence names a wait that is not being paid.
          : tauri
            ? "first time on this computer, a few minutes"
            : "a few minutes",
    );
  } catch (err) {
    console.warn("beginBuild failed, building anyway:", err);
    show("building");
  }

  try {
    const result = portSource
      ? await invoke("port_app", {
          source: portSource,
          agent: state.agent,
          outDir: state.outDir,
          session: state.session.id,
        })
      : revising
      ? await invoke("revise_app", {
          path: currentApp().path,
          change: request,
          agent: state.agent,
          attachments: files,
        })
      : await invoke("create_app", {
          request,
          agent: state.agent,
          attachments: files,
          outDir: state.outDir,
          session: state.session.id,
          // Warm chain: the planning conversation for THIS app wins;
          // otherwise resume the sitting's last successful build, so the
          // second app of a sitting never cold-reads the pack. Same-agent
          // only -- a codex session means nothing to claude.
          planSession:
            planSession
            || (state.sitting && state.sitting.agent === state.agent
              ? state.sitting.tag
              : ""),
          starterShape: starterShape || "",
        });
    if (!current()) return;
    finishBuild(result);
  } catch (err) {
    if (!current()) return;
    state.lastError = String(err);
    const text = String(err);
    // A feasibility refusal is an ANSWER, not an error: the AI read the
    // request and Krate's API and concluded the app cannot truthfully work
    // (a fake on-screen keyboard was the live case: apps cannot send
    // keystrokes to other programs, by design). "Try again" would be a
    // lie; say what is true and invite a different idea.
    const refusal = text.match(/Krate cannot build that: ([^]*?)(?:\n\n|$)/);
    // The allowance wall is an ANSWER too, and the most damaging one to get
    // wrong. Nothing failed: the person used the app Krate funded, and the
    // next one is theirs to make in Studio with their own AI. Falling
    // through to the failure card told them "That one didn't come
    // together. The build failed. Press Details for the engine output" and
    // offered "Try again" -- a button that can never work, on a build that
    // never ran, about a limit the card never mentions.
    if (err && err.wall) {
      // Settle the build's own furniture first. The chip was born live when
      // the build started and would otherwise sit at "building" forever
      // beside a message saying the build is not happening, with the
      // composer still locked to "Wait - v1 is becoming a…". `failBuild`
      // does this for real failures; nothing did it here.
      clearInterval(state.watchdog);
      clearInterval(state.timer);
      clearProgress(false);
      if (state.buildChip) {
        state.buildChip.remove();
        state.buildChip = null;
      }
      state.buildSettled = true;
      unlockComposer("Describe an app, or paste code to port…");
      // Two different things arrive here as `wall: true`, and they must not
      // be told the same way.
      //
      // 503 is US being switched off. The fallback sentence below says
      // "Your first app was on us", which is FALSE for somebody who has
      // built nothing -- a stranger hitting our outage was told, in effect,
      // that they had used up their free app. The server's own sentence is
      // correct and kind; only the fallback and the framing were wrong.
      const paused = err.status === 503;
      if (err.pool && typeof window.krPoolWall === "function") window.krPoolWall();
      say(
        "KRATE",
        `${String(
          err.message ||
            (paused
              ? "Making apps in the browser is paused. This is on our side, not your account."
              : "Your first app was on us."),
        )}\n\n${
          paused
            ? "Nothing has been counted against you. Your work is saved here, and Studio on your own machine opens this session ready to edit."
            : "Your work is saved here, and Studio on your own machine opens this session ready to edit."
        }`,
        null,
        { variant: "ask", actions: wallActions(err) },
      );
      resumeWhenKeyed(() => buildNow(request, files, revising, planSession, starterShape, portSource));
      // A wall on a CHANGE leaves the app they already made: keep it on
      // screen, and keep the box saying "change it". It went blank ("Your
      // app will appear here") and the box asked for a new app, although
      // the next message is still a change to this one.
      const made = state.session && state.session.result && state.session.result.path;
      if (made) {
        show("done");
        setRevisePlaceholders();
      } else {
        show("idle");
      }
    } else if (/which somebody else's app needs|built in a way that can't be changed here/.test(text)) {
      // An answer about an app somebody else made. Either this AI can't
      // change it, and the line names one that can: pick it below, and try
      // again. Or it is built in a way nobody but its maker should compile.
      clearInterval(state.watchdog);
      clearInterval(state.timer);
      clearProgress(false);
      if (state.buildChip) { state.buildChip.remove(); state.buildChip = null; }
      state.buildSettled = true;
      const made = state.session && state.session.result && state.session.result.path;
      unlockComposer("Describe the change you want…");
      const line = text.split("\n").map((l) => l.replace(/^error:\s*/i, "").trim()).find((l) => /which somebody else's app needs|can't be changed here/.test(l));
      say("KRATE", line, null, {
        variant: "ask",
        actions: /can't be changed here/.test(line) ? [] : [{ label: "Try again", primary: true, run: () => buildNow(request, files, revising, planSession, starterShape, portSource) }],
      });
      show(made ? "done" : "idle");
      if (made) setRevisePlaceholders();
    } else if (refusal) {
      say("KRATE", `This one can't work as a real app: ${refusal[1].trim()}\n\nTell me a different version of the idea and I'll build that.`, null, { variant: "ask" });
      show("idle");
    } else if (err && err.refusal) {
      // The shell said no, in its own words, and nothing failed.
      //
      // These ran through failBuild, which paints "That one didn't come
      // together" over the sentence and offers to report an issue. In Plan
      // mode -- a setting the person chose, remembered across visits -- the
      // card read as a broken build and invited them to file a bug about
      // their own preference. The same was true of a paste that was too
      // long and a file that was too big: every refusal in the bridge came
      // out looking like a defect in Krate.
      //
      // Settle the build's furniture the way the wall above does, then say
      // the refusal plainly. No Try again: the answer is to change the
      // thing the sentence names, not to run the same request twice.
      clearInterval(state.watchdog);
      clearInterval(state.timer);
      clearProgress(false);
      if (state.buildChip) {
        state.buildChip.remove();
        state.buildChip = null;
      }
      state.buildSettled = true;
      unlockComposer("Describe the app you want…");
      // Plan mode is a setting, so the answer is a button that changes it,
      // not a sentence pointing at a control they thought they had used.
      const actions = err.planMode && typeof window.setWebMode === "function"
        ? [{
            label: "Switch to Build and make it",
            primary: true,
            // The same build that was refused: the plan is already agreed.
            // This called make(request), which planned all over again and
            // posted the request -- with its "(The agreed plan: ...)"
            // annotation -- back into the conversation as the person's own.
            run: () => {
              window.setWebMode("build");
              buildNow(request, files, revising, planSession, starterShape);
            },
          }]
        : [];
      say("KRATE", String(err.message || "That cannot be done here."), null, {
        variant: "ask",
        actions,
      });
      show("idle");
    } else {
      failBuild(plainWords(err), request, err);
    }
  } finally {
    // A replaced build leaves the new one alone: its session, chip, queue.
    if (!current()) return;
    // Drop this build's progress record. It exists to survive navigation
    // WHILE a build runs; once the build has settled the session's own
    // result is what the pane shows, and keeping the record would let a
    // long sitting accumulate one per app made.
    if (state.buildingSession) state.builds.delete(state.buildingSession.id);
    state.buildingSession = null;
    renderBuilding();
    $("send").disabled = false;
    const queued = state.queued;
    state.queued = null;
    if (queued) {
      setRevisePlaceholders();
      // Silent: queueMidBuild already put the person's words in the
      // thread, and running it posted them a second time.
      setTimeout(() => make(queued, { silent: true }), 400);
    }
  }
}

/* Sign-in failures, in sign-in words.
 *
 * These used to run through plainWords(), the BUILD error translator, so a
 * failed login said "Something in the build went wrong" on a screen with no
 * build on it. A person reading that has no idea what to do, and clicking
 * again does nothing -- which is exactly what happened to the first people
 * who tried it. */
function signInWords(err) {
  const text = String(err && err.message ? err.message : err || "");
  if (/unexpected argument|unrecognized|usage:/i.test(text))
    return "This copy of Krate Studio and the Krate engine disagree. Update both from krate.tech.";
  if (/could not run|could not start|No such file/i.test(text))
    return "The Krate engine is missing from this install. Reinstall Krate Studio from krate.tech.";
  if (/network|offline|dns|connect|timed out|resolve/i.test(text))
    return "GitHub could not be reached. Check your connection and try again.";
  if (/denied|expired|declined/i.test(text))
    return "The sign-in was not approved in time. Press the button to get a new code.";
  // Anything else: show what actually happened rather than inventing a
  // reason. An unfamiliar error a person can read out is worth more than a
  // reassuring sentence that is wrong.
  return text.trim() ? `Sign-in failed: ${text.trim()}` : "Sign-in failed. Try again.";
}

/* Sentences Krate itself adds around a provider's error.
 *
 * They have to come out before anything is matched, because this function
 * decides what the person is told by looking for words in the text -- and
 * our own advice contains those words. "Sign in again, then try once more"
 * is appended by the engine whenever a provider error mentions
 * authentication; the classifier then read OUR sentence and told a person
 * with a working, signed-in, green-dotted Codex that their AI needed
 * signing in (K-184). "This is a problem with the AI tool, not with Krate
 * or your request. Check that `codex` runs on its own" is the same shape:
 * it contains "connect"-adjacent and tool-name words that steer the guess.
 *
 * This is the second time our own prose has been mistaken for evidence --
 * K-124 was the first, and the (?!or) guard below is its scar. Stripping
 * the whole family is the fix that does not need a new guard each time.
 */
const KRATE_OWN_PROSE = [
  /\n?\s*Sign in again, then try once more\.?/gi,
  /This is a problem with the AI tool, not with Krate or your request\.?/gi,
  /Check that `[^`]+` runs on its own, then try again\.?/gi,
  /The full transcript is at [^\s]+\.?/gi,
  /see \/[^\s]+\.agent-transcript\.txt/gi,
  /[a-z]+ could not write the app:/gi,
];

function providerWords(text) {
  let out = String(text);
  for (const pattern of KRATE_OWN_PROSE) out = out.replace(pattern, " ");
  return out;
}

/* Why a PUBLISH failed, in publishing's own words.
 *
 * `plainWords` classifies BUILD failures: compilers, agents, quotas,
 * toolchains. Publishing shares none of that vocabulary, so every publish
 * error fell through to its last resort -- "The build failed. Press
 * Details for the engine output" -- shown on a sheet with no Details
 * button, about a build that was not running. The app had already been
 * made; only the upload failed.
 *
 * A refusal passes through in its own words, as everywhere else.
 */
function publishWords(err) {
  if (err && err.refusal) return String(err.message || err);
  const text = String(err && err.message ? err.message : err);
  if (/\b401\b|\b403\b|unauthorized|sign.?in|not signed/i.test(text))
    return "Your sign-in expired. Sign in once more and try again.";
  if (/\b413\b|too (big|large)|payload/i.test(text))
    return "This app is too big to publish.";
  if (/\b429\b|rate.?limit|too many/i.test(text))
    return "Too many publishes just now. Try again in a minute.";
  if (/network|offline|dns|connect|fetch/i.test(text))
    return "The connection dropped while sending it. Try again.";
  if (/\b5\d\d\b|server|unavailable/i.test(text))
    return "Publishing is having a problem on our side. Try again shortly.";
  // Everything else says what actually happened, rather than inventing a
  // stage. The app is made and on this machine either way.
  return "It could not be published just now. Your app is still here, so nothing was lost.";
}

/* Cut text to `n` characters -- characters, not UTF-16 units. `slice`
 * splits an emoji in half, and a lone half is not valid JSON to the Rust
 * side: a request with an emoji near character 60 made a session title
 * that Tauri refused, and the session was silently never saved (K-897). */
function clip(text, n) {
  return Array.from(String(text == null ? "" : text)).slice(0, n).join("");
}

/* The engine's own last word on a failure.
 *
 * The engine ends every failed run with one `error: ...` line, after
 * everything else it printed. That line is its summary; the lines above it
 * are the log -- compiler output, the agent's chatter, file paths. Matching
 * keywords across the whole log is how a compile error in a workspace
 * under ~/.krate read as "Krate's engine is missing, reinstall" (every
 * Studio build path contains "krate", and rustc says "not found in this
 * scope"), and how a log mentioning cargo read as "the build tools aren't
 * set up" (K-892). rustc's own "could not compile" is not the engine's
 * verdict and is skipped. */
function engineVerdict(text) {
  const lines = String(text).split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
  for (let i = lines.length - 1; i >= 0; i--) {
    const m = /^error:\s*(.+)$/i.exec(lines[i]);
    if (m && !/^could not compile\b/i.test(m[1])) return m[1];
  }
  return "";
}

function plainWords(err) {
  const raw = String(err && err.message ? err.message : err);
  if (raw === "stopped") return "stopped";
  // A refusal is not a failure. The browser shell answers "that part needs
  // the app on your computer" for the commands only a desktop can run, and
  // that sentence is already the whole truth -- it matched none of the
  // patterns below, so it fell through to "the build failed, press Details"
  // on a screen with no Details and a build that never ran. Somebody asking
  // why their app would not open was told their app had failed to build.
  if (err && err.refusal) return raw;
  // Already plain words (the build service's own sentence for a build it
  // stopped or let expire): said as they are, not as "the build failed".
  if (err && err.plain) return raw;
  // A port that stopped names what stopped it on its last line ("Blocked on
  // primary-task: case `total` printed ... Workspace: ..."), and exits 8
  // (IC-120). Every such ending read "The build failed. Press Details" --
  // the engine had said exactly what was wrong and the card hid it
  // (K-1237). Said in words here, the raw line stays under Details.
  const blocked = /^Blocked on ([a-z-]+): (.*?)\.? Workspace: .*$/m.exec(raw);
  if (blocked) {
    const [, need, reason] = blocked;
    // Try again starts the port from its plan again (studio/src/main.rs
    // port_project): the stopped attempt stays on disk, it is not resumed.
    const kept = "Your project was not changed.";
    if (need === "primary-task")
      return `The port runs, but it did not do what your original does: ${reason}. ${kept}`;
    if (need === "build")
      return `The port would not build, even after it tried to repair itself. ${kept} Press Details for the compiler output.`;
    if (need === "agent")
      return `The AI tool stopped before the port was finished. Check it is signed in and working, then try again. ${kept}`;
    if (need === "source-unchanged")
      return "Your project changed while it was being ported. Let it settle, then try again.";
    return `The port stopped: ${reason}. ${kept}`;
  }
  // Classify on what the PROVIDER said, never on what Krate said about it.
  // Krate's own advice under a failure goes too: check-app ends a compile
  // failure with "Fix: ... The build uses rustup's toolchain and the
  // wasm32-wasip1 target; run `krate doctor` ...", and matching THAT told a
  // person with seven compile errors that the build tools were not set up,
  // and to press Try again (K-756). The advice runs from a "Fix:" line to
  // the next `error:` line or the end; Details still shows all of it.
  const text = providerWords(raw).replace(/^\s*Fix:[\s\S]*?(?=^\s*error:|(?![\s\S]))/gm, "");
  // The engine's summary when it gave one, else everything. The keyword
  // rules below read `judged`; only the compiler rule reads the whole log.
  const judged = engineVerdict(text) || text;
  // A broken install must say so. Falling through to the generic build
  // message told people to "try again" when nothing could ever work.
  if (/could not run the Krate engine|could not start the Krate engine|KRATE_STUDIO_ENGINE/i.test(text))
    return "Krate's engine is missing from this install. Reinstall Krate from krate.tech.";
  // Failures no retry can fix, said as what they are (K-904). Each used to
  // fall through to "The build failed ... a retry resumes from it", and
  // Try again repeated the same failure.
  if (/not a Krate app, or the file is damaged|is not a \.krate/i.test(judged))
    return "This file is not a Krate app, or it is damaged. Open a different one.";
  if (/attached file .* does not exist/i.test(judged))
    return "A file you attached is no longer there. Remove it from the message and try again.";
  if (/over the 10 MB attachment limit|a folder cannot be attached/i.test(judged)) return judged;
  if (/no space left on device|disk (is )?full/i.test(judged))
    return "The disk is full. Free some space, then try again.";
  // What kind of failure it was, as the engine now says it (K-1243, from
  // check-app's FailureKind in crates/cli/src/main.rs): `krate create`
  // leads with the kind's own sentence, check-app's text output with its
  // headline, and --json with `"kind"`. Read before the guesses below: a
  // sandbox refusing the build cache says "permission denied" too, and was
  // told to pick another folder in Settings.
  {
    const web = typeof tauri === "undefined" || !tauri;
    const KINDS = [
      ["environment", /This computer stopped Krate from building the app|This computer refused the build/i,
        web
          ? "The build service could not build the app just now. That is on Krate's side, not in your app's code. Try again in a few minutes."
          : "This computer stopped Krate from building the app: a permission, a sandbox or a missing tool, not your app's code. Press Details for what refused it."],
      ["imports", /reaches for parts of the computer Krate does not give apps|reaches for host APIs Krate does not provide/i,
        "The app builds, but it reaches for parts of the computer Krate does not give apps. Try again, and the AI takes them out."],
      ["capability", /builds, but it does not ask for what it uses|and its manifest\.toml disagree about what it may touch/i,
        "The app builds, but it does not ask permission for what it uses. Try again, and the AI fixes what it asks for."],
      ["test", /builds and opens, but it did not work when Krate tried it|fails when Krate uses it/i,
        "The app builds and opens, but it did not work when Krate tried it. Press Details for what went wrong."],
      ["timeout", /builds, but it ran too long when Krate tried it/i,
        "The app builds, but it ran too long when Krate tried it. Press Details for where it got stuck."],
      ["compile", /The app the AI wrote does not build yet|^The code does not compile\.|manifest\.toml says about them, are wrong/im,
        "The generated code did not compile. Press Details for the compiler output."],
    ];
    const named = /"kind"\s*:\s*"(project|compile|environment|imports|capability|test|timeout)"/.exec(raw);
    const want = named ? (named[1] === "project" ? "compile" : named[1]) : "";
    const hit = KINDS.find(([k, re]) => (want ? k === want : re.test(raw)));
    if (hit) return hit[2];
  }
  if (/read-only file system|permission denied|cannot write to|could not write/i.test(judged))
    return "Krate cannot save into that folder. Pick another folder in Settings, then try again.";
  if (/is not there any more/i.test(judged)) return judged;
  if (/already being made/i.test(judged)) return judged;
  // The engine's own words for a missing AI, not any "not installed": a
  // missing wasm target is "not installed" too, and is a toolchain.
  if (/no AI|command is not installed, so Krate cannot use|AI tool is not installed|unknown AI provider/i.test(judged))
    return "No AI is connected yet. Open the AI menu at the top to set one up.";
  // Specific before general: a rustup install log mentions authentication
  // incidentally, and matching the sign-in guess first told a person with a
  // PATH problem to go sign in -- a wrong door with a confident sign on it.
  //
  // The shapes that MEAN a missing toolchain, never a bare mention of one:
  // "rustup" or "toolchain" turn up in plenty of failures that have nothing
  // to do with the install (K-756).
  // rustc's "can't find crate for `core`" is read from the whole log: it is
  // the compiler's line, under an engine summary that does not repeat it.
  if (/can't find crate for `?(core|std)\b/i.test(text) ||
      /rustup target add|target (is |may )?(be )?not installed|target looks missing|rustup:? (is )?(not found|command not found|not available)|no such command|cargo-component is not|toolchain [^.\n]*(not installed|is missing|was not found)|build tools/i.test(judged))
    return "The build tools aren't set up yet. Trying again lets Krate install them.";
  if (/quota|rate.?limit/i.test(judged)) return "Your AI is out of quota right now. It usually comes back within the hour.";
  // The AI's own sandbox broke: its words, not a guess. Seen live with
  // Codex on Windows (its sandbox helper missing), where every command the
  // agent ran failed and the card blamed sign-in instead (K-124).
  if (/sandbox.*(helper|launch_failed)|orchestrator_helper/i.test(judged))
    return "Your AI's own sandbox is broken on this machine. Reinstall that AI, or pick another one from its menu at the top.";
  // Usage limits read as auth failures to a keyword match but are not one,
  // and telling someone to sign in when they are already signed in is the
  // most confusing thing this card can say. Check for the limit first.
  if (/usage limit|out of credits|insufficient_quota|too many requests|\b429\b/i.test(judged))
    return "Your AI has hit its usage limit. It works again once the limit resets, or pick another AI from the menu at the top.";
  // A real authentication failure, judged on the provider's OWN signal: an
  // HTTP 401/403, or the words a provider uses for an expired session. Our
  // own advice was stripped above, so nothing here can match Krate's prose.
  // \bauth catches authentication/unauthorized; the (?!or) guard keeps
  // "author command failed" -- our own generic failure line -- from telling
  // every user to go sign in (K-124: it did exactly that).
  if (/\b401\b|\b403\b|unauthorized|sign ?in|\bauth(?!or)|not logged in/i.test(judged))
    return "Your AI is not signed in, or its sign-in expired. Click its name at the top for the fix.";
  // A dropped connection, in every wording a browser uses for one.
  //
  // `network|offline|dns|connect` catches what a desktop engine says and
  // none of what a BROWSER says: Chrome throws "Failed to fetch", Firefox
  // "NetworkError when attempting to fetch resource", Safari "Load failed".
  // So pulling the network mid-build in a tab fell through to the generic
  // line -- "The build failed. Press Details for the engine output" -- about
  // a build that was fine, on a screen with no engine output to show,
  // telling somebody whose wifi dropped that their app was broken.
  if (/failed to fetch|networkerror|load failed|err_internet|err_network/i.test(judged))
    return "The connection dropped. Your request is kept, so Try again picks it up.";
  if (/\bnetwork\b|offline|dns|could not connect|connection (refused|reset|dropped)/i.test(judged))
    return "The internet connection dropped mid-build.";
  // Named failures, in the engine's own vocabulary. "Trying again usually
  // works" tells a developer nothing: they want the stage that failed so
  // they know whether to read compiler output, a capability refusal, or the
  // agent's transcript.
  if (/error\[E\d+\]|cannot find|mismatched types|borrow|does not live long enough/i.test(text))
    return "The generated code did not compile. Press Details for the compiler output.";
  if (/wasi:/i.test(text))
    return "The app tried to reach part of the computer that Krate keeps closed. Press Details to see which.";
  if (/check-app|component|componentize/i.test(text))
    return "The app did not pass Krate's check. Press Details to see why.";
  if (/timed out|did not finish/i.test(text))
    return "The agent ran out of time. Details shows how far it got; a retry resumes from the code already written.";
  // The last resort still says where to look rather than to shrug.
  return "The build failed. Press Details for the engine output; your request is kept and a retry resumes from it.";
}

/* ---- agents ----------------------------------------------------------- */


/* ---- the AI marks ------------------------------------------------------
 * Drawn inline rather than shipped as files: five small SVGs cost less
 * than five network-free image assets and inherit the theme's colours.
 * Each is the tool's own recognisable shape, simplified to one flat mark
 * so the row reads at a glance instead of being decoded. */
const AI_LOGOS = {
  claude:
    '<svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">' +
    '<path fill="#D97757" d="M6.1 15.6l3.4-1.9.06-.17-.06-.09h-.17l-.58-.04-1.98-.05-1.71-.07-1.66-.09-.42-.09-.39-.51.04-.26.35-.23.5.04 1.11.08 1.66.11 1.2.07 1.79.19h.28l.04-.11-.1-.07-.07-.07-1.68-1.14-1.82-1.2-.95-.7-.52-.35-.26-.33-.11-.72.47-.52.63.04.16.04.64.49 1.36 1.05 1.78 1.31.26.22.1-.07.01-.05-.12-.2-.98-1.77-1.05-1.8-.47-.75-.12-.45a2.2 2.2 0 01-.08-.53l.54-.73.3-.1.72.1.3.26.45 1.03.73 1.62 1.13 2.2.33.65.18.6.07.19h.12v-.11l.1-1.31.18-1.61.18-2.07.06-.58.29-.71.58-.38.45.22.37.53-.05.34-.22 1.45-.44 2.28-.29 1.53h.17l.19-.19.78-1.03 1.3-1.63.58-.65.67-.71.43-.34h.81l.6.89-.27.92-.84 1.06-.69.9-1 1.34-.62 1.07.06.09.15-.01 2.27-.48 1.23-.22 1.46-.25.66.31.07.31-.26.64-1.56.39-1.83.37-2.73.64-.03.02.04.05 1.23.11.53.03h1.29l2.4.18.63.41.37.51-.06.38-.97.49-1.3-.31-3.05-.72-1.04-.26h-.15v.09l.87.85 1.6 1.44 2 1.86.1.46-.26.36-.27-.04-1.78-1.34-.69-.6-1.55-1.31h-.1v.14l.36.52 1.89 2.84.1.87-.14.29-.49.17-.54-.1-1.11-1.56-1.15-1.76-.93-1.58-.11.07-.55 5.9-.26.3-.59.23-.5-.38-.26-.61.26-1.2.32-1.57.26-1.25.23-1.55.14-.51-.01-.04-.11.02-1.16 1.59-1.76 2.38-1.39 1.49-.34.13-.58-.3.05-.53.32-.48 1.94-2.46.68-.89 1.28-1.5-.01-.14h-.05L6.9 18.3l-1.15.15-.5-.47.06-.76.24-.25 1.96-1.35z"/></svg>',
  codex:
    '<svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">' +
    '<path fill="currentColor" d="M22.28 9.82a5.98 5.98 0 00-.52-4.91 6.05 6.05 0 00-6.51-2.9A6 6 0 004.98 4.18a5.98 5.98 0 00-4 2.9 6.05 6.05 0 00.74 7.1 5.98 5.98 0 00.51 4.91 6.05 6.05 0 006.52 2.9A5.98 5.98 0 0019.02 19.8a5.98 5.98 0 004-2.9 6.05 6.05 0 00-.74-7.09zm-9.02 12.6a4.48 4.48 0 01-2.88-1.04l.14-.08 4.78-2.76a.79.79 0 00.4-.68v-6.74l2.02 1.17a.07.07 0 01.04.05v5.58a4.5 4.5 0 01-4.5 4.5zM3.6 18.3a4.47 4.47 0 01-.54-3.01l.14.08 4.78 2.76a.78.78 0 00.78 0l5.84-3.37v2.33a.07.07 0 01-.03.06L9.73 19.95a4.5 4.5 0 01-6.14-1.65zM2.34 7.9a4.48 4.48 0 012.34-1.97v5.68a.78.78 0 00.39.67l5.81 3.36-2.02 1.17a.07.07 0 01-.07 0L4 14.03A4.5 4.5 0 012.34 7.9zm16.6 3.86l-5.84-3.4L15.12 7.2a.07.07 0 01.07 0l4.83 2.79a4.49 4.49 0 01-.68 8.1v-5.68a.78.78 0 00-.39-.66zm2.01-3.03l-.14-.09-4.77-2.78a.78.78 0 00-.79 0L9.42 9.24V6.9a.07.07 0 01.03-.06l4.83-2.79a4.5 4.5 0 016.68 4.66zM8.32 12.86L6.3 11.7a.07.07 0 01-.04-.06V6.07a4.5 4.5 0 017.38-3.45l-.14.08L8.72 5.46a.79.79 0 00-.4.68v6.72zm1.1-2.37L12.02 9l2.6 1.5v3l-2.6 1.5-2.6-1.5v-3z"/></svg>',
  gemini:
    '<svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">' +
    '<defs><linearGradient id="gemg" x1="0" y1="0" x2="1" y2="1">' +
    '<stop offset="0" stop-color="#4796E3"/><stop offset="0.5" stop-color="#9177C7"/>' +
    '<stop offset="1" stop-color="#D96570"/></linearGradient></defs>' +
    '<path fill="url(#gemg)" d="M12 1.5c.35 4.02 1.9 6.9 4.3 8.55 1.3.9 2.9 1.5 4.7 1.8v.3c-4.02.35-6.9 1.9-8.55 4.3-.9 1.3-1.5 2.9-1.8 4.7h-.3c-.35-4.02-1.9-6.9-4.3-8.55-1.3-.9-2.9-1.5-4.7-1.8v-.3c4.02-.35 6.9-1.9 8.55-4.3.9-1.3 1.5-2.9 1.8-4.7h.3z"/></svg>',
  copilot:
    '<svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">' +
    '<path fill="currentColor" d="M12 0C5.37 0 0 5.37 0 12c0 5.31 3.44 9.8 8.21 11.39.6.11.82-.26.82-.58v-2.23c-3.34.73-4.04-1.42-4.04-1.42-.55-1.39-1.34-1.76-1.34-1.76-1.09-.75.08-.73.08-.73 1.2.08 1.84 1.24 1.84 1.24 1.07 1.83 2.81 1.3 3.5.99.11-.78.42-1.31.76-1.61-2.67-.3-5.47-1.33-5.47-5.93 0-1.31.47-2.38 1.24-3.22-.13-.3-.54-1.52.12-3.18 0 0 1.01-.32 3.3 1.23a11.5 11.5 0 016.01 0c2.29-1.55 3.3-1.23 3.3-1.23.66 1.66.24 2.88.12 3.18.77.84 1.23 1.91 1.23 3.22 0 4.61-2.8 5.62-5.48 5.92.43.37.81 1.1.81 2.22v3.29c0 .32.22.7.83.58A12 12 0 0024 12c0-6.63-5.37-12-12-12z"/></svg>',
  grok:
    '<svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">' +
    '<path fill="currentColor" d="M3.3 20.7l9.2-9.2 3.3 3.3-6 6H3.3zm0-5.4L14.6 4h4.8L8.1 15.3H3.3zm14.1 5.4V9.9l3.3-3.3v14.1h-3.3z"/></svg>',
};

function aiLogo(name) {
  return AI_LOGOS[name] || '<svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">'
    + '<circle cx="12" cy="12" r="8" fill="none" stroke="currentColor" stroke-width="1.6"/></svg>';
}

/// The provider registry, in the order a person sees them. Mirrors
/// PROVIDERS in crates/cli/src/agent_provider.rs. It exists so the picker
/// can draw its rows before the probe answers; the probe's own list still
/// wins once it lands.
const AGENT_ORDER = [
  { name: "claude", label: "Claude" },
  { name: "codex", label: "Codex" },
  { name: "gemini", label: "Gemini" },
  { name: "copilot", label: "Copilot" },
  { name: "grok", label: "Grok" },
  // Not CLIs: an API key is the readiness, and these need nothing installed.
  { name: "anthropic", label: "Anthropic API" },
  { name: "openai", label: "OpenAI API" },
];

async function refreshAgents() {
  try {
    state.agents = await invoke("agents");
    state.agentsError = null;
    // A probe that answered, even with nothing: Settings stops "looking".
    state.agentsChecked = true;
  } catch (err) {
    // The full error rides on the chip's tooltip AND into the AI sheet, so
    // "engine not found" on someone else's machine is diagnosable from a
    // screenshot instead of a guessing round.
    state.agentsError = String(err);
    setChips("bad", "engine trouble", String(err));
    return;
  }
  const chosen =
    state.agents.find((a) => a.name === state.agent && a.state === "working") ||
    state.agents.find((a) => a.state === "working") ||
    state.agents[0];
  if (!chosen) {
    setChips("bad", "no AI found", "");
    return;
  }
  // The chip shows `chosen`, so the build must USE `chosen`. Updating
  // state.agent only in the "working" case let the two disagree: the chip
  // named the agent that was found while the build still ran the one that was
  // configured, and the mismatch surfaced as an instant failure naming an
  // agent the user never picked. If it is worth painting, it is what runs.
  //
  // A switch is SAID OUT LOUD, once.
  //
  // This line quietly moved somebody from the AI they picked to whichever
  // one happened to be working -- and refreshAgents runs on launch, on
  // window focus and before every build, so it could happen in the middle
  // of a session. The founder watched a build with Claude become a build
  // with Grok and had no idea why (K-821). Switching is the right
  // behaviour: the alternative is refusing to build at all. Doing it
  // without a word is not.
  const switchedFrom = state.agent && chosen.name !== state.agent
    ? (state.agents.find((a) => a.name === state.agent) || {}).label || state.agent
    : null;
  state.agent = chosen.name;
  if (switchedFrom && chosen.state === "working" && state.session) {
    say(
      "KRATE",
      `${switchedFrom} is not ready just now, so I am using ${chosen.label}. ` +
      `You can pick a different one from the chip above.`,
    );
  }
  // `paused` is the web's word for a build service that is switched off:
  // nothing to install and nothing to fix from here, so it is neither
  // "needs a fix" nor "not installed" (K-780).
  const dot = chosen.state === "working" ? "ok"
    : chosen.state === "not-ready" || chosen.state === "paused" ? "warn"
    : "bad";
  const text =
    chosen.state === "working" ? chosen.label
    : chosen.state === "not-ready" && aiLimited(chosen) ? `${chosen.label} · usage limit`
    : chosen.state === "not-ready" && aiSignedOut(chosen) ? `${chosen.label} · sign in`
    : chosen.state === "not-ready" ? `${chosen.label} · needs a fix`
    : chosen.state === "paused" ? `${chosen.label} · paused`
    : `${chosen.label} · not installed`;
  setChips(dot, text, chosen.detail || "");
  await checkEngineAge();
}

/* Is the engine this Studio drives older than the Studio itself? (K-171)
 *
 * On Windows and Linux the engine is found beside the Studio or in bin/,
 * and an installer that left an old krate.exe there gives a current Studio
 * an ancient engine with nothing saying so. The chip says so, in the same
 * place it says "engine trouble", and the AI sheet repeats it with the fix.
 * The engine speaks for itself here: the Studio never guesses a version. */
async function checkEngineAge() {
  try {
    const es = await invoke("engine_status");
    state.engineStatus = es;
    if (es && es.lags) {
      setChips(
        "warn",
        "engine out of date",
        `Studio ${es.studio_version} is driving engine ${es.version} at ${es.path}, which is older. Reinstall Krate from krate.tech/open to update the engine.`
      );
    }
  } catch (e) {
    state.engineStatus = null;
  }
}

/// The one name for the current AI, everywhere it is painted. The chips,
/// the home bar and the settings row must never disagree about who writes
/// the apps; they all read this.
function agentLabel() {
  const chosen = state.agents.find((a) => a.name === state.agent);
  if (chosen) return chosen.label;
  // The list did not load: still the AI's own name, written properly.
  const id = String(state.agent || "");
  return { claude: "Claude", codex: "Codex", gemini: "Gemini", grok: "Grok", opencode: "OpenCode", krate: "Krate" }[id] || (id.charAt(0).toUpperCase() + id.slice(1));
}

function setChips(dot, text, title) {
  for (const suffix of ["", "2"]) {
    const d = $(`agentDot${suffix}`);
    const n = $(`agentName${suffix}`);
    if (d) d.className = `dot ${dot}`;
    if (n) n.textContent = text;
    const chip = $(`agentChip${suffix}`);
    if (chip) chip.title = title || "";
  }
  // The home bar's "Built by" chip carries the same truth.
  const bbn = $("builtByName");
  const bbd = $("builtByDot");
  // The name when it is ready; the trouble when it is not ("Built by
  // Claude" with only a dot's colour hid a sign-out).
  if (bbn) bbn.textContent = dot === "ok" ? agentLabel() : text;
  if (bbd) bbd.className = `dot ${dot}`;
  const sv = $("setAgent");
  if (sv) sv.textContent = agentLabel();
}

/* ---- API keys: authoring without installing a CLI ---------------------
 *
 * The five CLI providers all require installing a tool and signing in to it
 * before Krate can do anything. A developer who already pays for the API
 * and just wants to try this has, until now, had no way in at all (K-218).
 *
 * The key never comes back across this bridge: api_keys() reports only
 * whether one is set and where it is kept. A key set in the environment is
 * shown and NOT editable here, because Studio overwriting what CI set would
 * be a surprise in the wrong direction.
 */
/* Where each provider makes a key (their own pages, nothing of ours). */
const KEY_PAGES = {
  anthropic: { name: "Anthropic", url: "https://console.anthropic.com/settings/keys" },
  openai: { name: "OpenAI", url: "https://platform.openai.com/api-keys" },
};

async function paintApiKeys() {
  const rows = $("aiKeyRows");
  if (!rows) return;
  let keys = [];
  try {
    keys = await invoke("api_keys");
  } catch (e) {
    rows.innerHTML = `<p class="ai-keys-note">Could not check for API keys.</p>`;
    return;
  }
  // Escaped like everything else drawn from an answer, and an empty answer
  // is an empty list (it threw "reading 'map'").
  const h = (v) => escapeHtml(String(v == null ? "" : v));
  rows.innerHTML = (Array.isArray(keys) ? keys : [])
    .map((k) => {
      if (k.set) {
        return `<div class="ai-key-row" data-vendor="${h(k.vendor)}">
          <span class="ai-key-name">${h(k.label)}</span>
          <span class="ai-key-state ok">${h(k.where_kept)}</span>
          ${k.from_env
            ? '<span class="ai-key-env">set outside Krate</span>'
            : `<button class="btn btn-ghost ai-key-forget" data-forget="${h(k.vendor)}">Remove</button>`}
        </div>`;
      }
      return `<div class="ai-key-row" data-vendor="${h(k.vendor)}">
        <span class="ai-key-name">${h(k.label)}</span>
        <input class="ai-key-input" type="password" autocomplete="off"
               spellcheck="false" placeholder="Paste a key" data-key="${h(k.vendor)}" />
        <button class="btn ai-key-save" data-save="${h(k.vendor)}">Save</button>
      </div>`;
    })
    .join("");
  // No key yet: one click to the provider's own key page, so the box is
  // not a dead end for someone who has never made one.
  const missing = (Array.isArray(keys) ? keys : []).filter((k) => !k.set && KEY_PAGES[k.vendor]);
  if (missing.length) {
    rows.insertAdjacentHTML("beforeend", missing.map((k) =>
      `<p class="ai-key-get">No ${h(KEY_PAGES[k.vendor].name)} key yet? <button type="button" class="ai-key-get-go" data-get="${h(k.vendor)}">Get one from ${h(KEY_PAGES[k.vendor].name)}</button>, then paste it here.</p>`).join(""));
    rows.querySelectorAll("[data-get]").forEach((b) => b.addEventListener("click", () => {
      const url = KEY_PAGES[b.dataset.get].url;
      invoke("open_external", { url }).catch(() => window.open(url, "_blank", "noopener"));
    }));
  }

  rows.querySelectorAll("[data-save]").forEach((button) => {
    button.addEventListener("click", async () => {
      const vendor = button.dataset.save;
      const input = rows.querySelector(`[data-key="${vendor}"]`);
      const note = $("aiKeyNote");
      const value = (input && input.value) || "";
      if (!value.trim()) {
        if (note) note.textContent = "Paste a key first.";
        return;
      }
      button.disabled = true;
      button.textContent = "Saving";
      try {
        const said = await invoke("api_key_set", { vendor, key: value.trim() });
        if (input) input.value = "";
        if (note) note.textContent = said || "Saved.";
        await paintApiKeys();
        // A key is a new way to author, so the picker has to know about it.
        await refreshAgents();
        if (resumeAfterKey) {
          const resume = resumeAfterKey;
          resumeAfterKey = null;
          $("aiSheet").classList.add("hidden");
          say("KRATE", "Thanks. Picking up where that stopped, on your key.", null, { variant: "note" });
          resume();
        }
      } catch (err) {
        if (note) note.textContent = String((err && err.message) || err);
        button.disabled = false;
        button.textContent = "Save";
      }
    });
  });

  rows.querySelectorAll("[data-forget]").forEach((button) => {
    button.addEventListener("click", async () => {
      const note = $("aiKeyNote");
      try {
        await invoke("api_key_forget", { vendor: button.dataset.forget });
        if (note) note.textContent = "Removed.";
        await paintApiKeys();
        await refreshAgents();
      } catch (err) {
        if (note) note.textContent = String((err && err.message) || err);
      }
    });
  });
}

/// Make `name` the AI that writes the apps, and remember it. The sheet's
/// "Use this" and the chip's quick menu both come here.
async function useAgent(name) {
  state.agent = name;
  await invoke("settings_set", { settings: { out_dir: state.outDir, agent: state.agent } });
  await refreshAgents();
}

/* Sign an AI tool in from its row.
 *
 * The engine reads the tool's own sign-in command from the installed tool
 * (`claude auth login` on Claude Code 2.1) and says whether it finishes in
 * the browser by itself. A browser sign-in runs in the background: the row
 * says to finish in the browser, offers Cancel, and turns Ready by itself
 * when the tool exits. One that needs typing opens a Terminal window
 * running exactly that command. Either way the command is one click from
 * the clipboard, for a machine where neither works.
 *
 * Studio used to type the bare tool name into Terminal, which on macOS
 * Terminal refused outright: the person got an empty window and nothing
 * else (the founder's report, 2026-12-20). */
/* Wait for a background sign-in to end: { ok, said }. */
async function waitForAiSignIn(name) {
  for (;;) {
    await new Promise((r) => setTimeout(r, 700));
    const p = await invoke("sign_in_progress", { name });
    if (!p.running) return p;
  }
}

function wireAiSignIn(a, row, button) {
  const note = row.querySelector(".ai-detail");
  const grow = row.querySelector(".grow");
  let extra = row.querySelector(".ai-signin");
  if (!extra) {
    extra = document.createElement("p");
    extra.className = "ai-signin";
    grow.insertBefore(extra, note.nextSibling);
  }
  let step = "start";
  let command = a.sign_in_command || a.remedy || a.name;
  let polling = 0;
  const offerCopy = () => {
    if (extra.querySelector("[data-copy]")) return;
    const copy = document.createElement("button");
    copy.className = "ai-link";
    copy.dataset.copy = "1";
    copy.textContent = "Copy the command";
    copy.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(command);
        copy.textContent = "Copied";
      } catch (e) {
        copy.textContent = command;
      }
    });
    extra.appendChild(copy);
  };
  const offerPage = (url) => {
    if (!url || extra.querySelector("[data-page]")) return;
    const open = document.createElement("button");
    open.className = "ai-link";
    open.dataset.page = "1";
    open.textContent = "Browser didn't open? Open the sign-in page";
    open.addEventListener("click", () => {
      invoke("open_external", { url }).catch(() => {});
    });
    extra.insertBefore(open, extra.firstChild);
  };
  // The tool's own last line: where every one of them puts its error.
  const lastWords = (said) =>
    String(said || "").trim().split("\n").filter(Boolean).slice(-1).join("");
  const settle = (text, label) => {
    clearInterval(polling);
    polling = 0;
    note.textContent = text;
    button.disabled = false;
    button.textContent = label;
  };
  button.addEventListener("click", async () => {
    if (step === "check") { refreshAgents(); openAiSheet(); return; }
    if (step === "waiting") {
      await invoke("sign_in_cancel", { name: a.name }).catch(() => {});
      note.classList.remove("installing");
      extra.innerHTML = "";
      settle("Sign-in cancelled.", "Sign in");
      step = "start";
      return;
    }
    button.disabled = true;
    button.textContent = "Starting…";
    extra.innerHTML = "";
    let started;
    try {
      started = await invoke("sign_in_agent", { name: a.name });
    } catch (err) {
      settle(String(err), "Try again");
      offerCopy();
      return;
    }
    if (started && started.command) command = started.command;
    if (!started || started.kind !== "browser") {
      settle("Finish in the Terminal window, then press Check again.", "Check again");
      step = "check";
      offerCopy();
      return;
    }
    settle("Finish signing in in your browser.", "Cancel");
    note.classList.add("installing");
    step = "waiting";
    polling = setInterval(async () => {
      let p;
      try {
        p = await invoke("sign_in_progress", { name: a.name });
      } catch (err) {
        note.classList.remove("installing");
        settle(String(err), "Try again");
        step = "start";
        return;
      }
      if (step !== "waiting") return;
      offerPage(p.url);
      if (p.running) return;
      note.classList.remove("installing");
      step = "start";
      if (p.ok) {
        settle("Signed in. Checking it works…", "Sign in");
        button.disabled = true;
        await refreshAgents();
        openAiSheet();
        return;
      }
      settle(lastWords(p.said) || `${a.label} stopped before the sign-in finished.`, "Try again");
      offerCopy();
    }, 700);
  });
}

function openAiSheet() {
  const list = $("aiList");
  list.innerHTML = "";
  paintApiKeys();
  if (state.agentsError && !state.agents.length) {
    const p = document.createElement("p");
    p.className = "ai-error";
    p.textContent = state.agentsError;
    list.appendChild(p);
  }
  if (state.engineStatus && state.engineStatus.lags) {
    const p = document.createElement("p");
    p.className = "ai-error";
    p.textContent = `This Studio (${state.engineStatus.studio_version}) is driving an older engine (${state.engineStatus.version}) at ${state.engineStatus.path}. Reinstall Krate from krate.tech/open to update it.`;
    list.appendChild(p);
  }
  /* Installed tools only.
   *
   * `krate ai --json` lists the API vendors alongside the CLIs, which is
   * right for the engine -- they are both ways to author. It is wrong for
   * this pane: "Anthropic - needs an API key" under a heading that says
   * INSTALLED TOOLS reads as a tool you failed to install, and the fix for
   * it is the pane next door. They appear there, with a field to paste the
   * key into, which is the only place a key can actually be given. */
  const API_VENDORS = new Set(["anthropic", "openai"]);
  // Ready ones first, under a heading that says so.
  //
  // The list came back in the engine's own order, so a working tool could
  // sit fourth under three that need fixing -- and the one question this
  // screen answers is "which of these can I use right now?". Someone
  // scanning it had to read every row and compare states to find out
  // (K-819). Two groups, each announced, and inside a group the engine's
  // order is kept so the list does not reshuffle between refreshes.
  const shown = state.agents.filter((a) => !API_VENDORS.has(a.name));
  const ready = shown.filter((a) => a.state === "working");
  const rest = shown.filter((a) => a.state !== "working");
  let headed = null;
  for (const a of [...ready, ...rest]) {
    const group = a.state === "working" ? "ready" : "rest";
    if (group !== headed && (group === "rest" ? ready.length : true) && shown.length) {
      headed = group;
      const head = document.createElement("p");
      head.className = "ai-group";
      head.textContent = group === "ready"
        ? (ready.length === 1 ? "Ready to use" : "Ready to use")
        : (ready.length ? "Needs a one-time fix" : "None are ready yet");
      list.appendChild(head);
    }
    const row = document.createElement("div");
    row.className = "ai-row";
    const dot = a.state === "working" ? "ok"
      : a.state === "not-ready" || a.state === "paused" ? "warn"
      : "bad";
    // Human words on the row; the raw command and any long engine output
    // live under a Terminal fold. A first-timer sees a state and a button,
    // never an npm line or a stack trace.
    const rawDetail =
      a.state === "working" ? (a.name === state.agent ? "ready · in use" : "ready")
      : a.detail || (a.state === "missing" ? "not installed" : "not ready");
    const tooTechnical = a.state !== "working" && rawDetail.length > 80;
    const detail = tooTechnical
      ? (a.state === "missing" ? "needs a one-time install" : "not ready · details under Terminal")
      : rawDetail;
    // What the tool itself printed, above our reading of it.
    //
    // The row says "is installed but not signed in". That is a CONCLUSION, and
    // the fold used to hold only the fix for it -- so when Claude Code was
    // signed in and working in a terminal, and Krate said it was not, there was
    // nothing on the screen that could settle which one was wrong. Both were
    // right: the tool really did print "Not logged in" to Krate's probe, for a
    // reason on that machine alone (K-754). One line of the tool's own output
    // ends that argument in a glance, so it goes first, named as the tool
    // speaking rather than us.
    // The summary already names the tool, so the block is not labelled again
    // inside itself -- the fold's own title says whose words these are. The
    // remedy IS labelled, because an unmarked command line under the tool's
    // output reads as more output rather than as the thing to do about it.
    const said = (a.said || "").trim();
    const foldText = [
      said,
      tooTechnical ? rawDetail : "",
      a.remedy ? `To fix it, run:  ${a.remedy}` : "",
    ]
      .filter(Boolean)
      .join("\n\n");
    // A fold labelled "Terminal" reads as a place for machine noise, so a
    // person with a question about their own sign-in does not open it. When
    // there is output to show, say that it is the tool's answer.
    const foldLabel = said ? `What ${a.label} said` : "Terminal";
    row.innerHTML = `
      <span class="ai-mark">${aiLogo(a.name)}<i class="dot ${dot}"></i></span>
      <div class="grow">
        <p class="ai-name"></p>
        <p class="ai-detail"></p>
        ${foldText ? `<details class="ai-terminal"${said ? " open" : ""}><summary></summary><pre class="ai-remedy"></pre></details>` : ""}
      </div>`;
    if (foldText) row.querySelector(".ai-terminal summary").textContent = foldLabel;
    row.querySelector(".ai-name").textContent = a.label;
    row.querySelector(".ai-detail").textContent = detail;
    if (foldText) row.querySelector(".ai-remedy").textContent = foldText;
    if (a.state === "working" && a.name !== state.agent) {
      const use = document.createElement("button");
      use.className = "btn";
      use.textContent = "Use this";
      use.addEventListener("click", async () => {
        await useAgent(a.name);
        $("aiSheet").classList.add("hidden");
      });
      row.appendChild(use);
    } else if (a.state === "not-ready" && !aiSignedOut(a)) {
      // Signed in but not usable right now: a spent plan, an old version, a
      // tool that will not start. "Sign in" here sent people to sign in to a
      // tool they were signed in to (K-943). The engine's sentence says what
      // it is; the button asks again, and the working AIs are one tap away.
      const again = document.createElement("button");
      again.className = "btn";
      again.textContent = "Check again";
      again.addEventListener("click", () => { refreshAgents(); openAiSheet(); });
      row.appendChild(again);
    } else if (a.state === "not-ready") {
      // Really signed out: the button opens the tool's own sign-in, then
      // asks again once it is done.
      const fix = document.createElement("button");
      fix.className = "btn";
      fix.textContent = "Sign in";
      wireAiSignIn(a, row, fix);
      row.appendChild(fix);
    } else if (a.state === "missing" && a.install_package) {
      // Installing here, rather than printing a command. Someone making their
      // first app should never have to find a terminal, leave this window,
      // and come back.
      const add = document.createElement("button");
      add.className = "btn btn-primary";
      add.textContent = "Install";
      // One handler, three steps: install, sign in, check again. The later
      // steps were added as a second handler beside the first, so pressing
      // Sign in installed the tool again too.
      add.addEventListener("click", async () => {
        const note = row.querySelector(".ai-detail");
        add.disabled = true;
        add.textContent = "Installing…";
        note.classList.add("installing");
        try {
          await invoke("install_agent", { name: a.name });
          note.classList.remove("installing");
          note.textContent = "Installed. One sign-in left.";
          // The sign-in is the next step, on a fresh button: this one's
          // handler installs.
          const signIn = document.createElement("button");
          signIn.className = "btn btn-primary";
          signIn.textContent = "Sign in";
          wireAiSignIn(a, row, signIn);
          add.replaceWith(signIn);
          refreshAgents();
        } catch (err) {
          note.classList.remove("installing");
          note.textContent = String(err);
          add.disabled = false;
          add.textContent = "Install";
        }
      });
      row.appendChild(add);
    }
    list.appendChild(row);
  }
  $("aiSheet").classList.remove("hidden");
}

/* The gate watches for a sign-in completed elsewhere.
 *
 * On Windows and Linux the browser hand-off lands in a SECOND studio
 * process that stores the identity and exits; the window the person left
 * open has no event to hear. So while the gate is showing, ask the engine
 * every few seconds -- and immediately on focus, which is the moment they
 * switch back from the browser. */
async function refreshAccountAndEnter() {
  try {
    const account = await invoke("account_status");
    if (account && account.signed_in) {
      // The popup is showing: it says "You're signed in" and moves on
      // itself. Entering Home here closed it mid-wait on Windows and Linux,
      // where no krate:// event arrives first.
      if (state.loginSurface === "popup" && window.krLoginDone && !state.popupDoneSaid) {
        state.popupDoneSaid = true;
        setTimeout(() => { state.popupDoneSaid = false; }, 5000);
        signedInFromBrowser(account);
        return true;
      }
      state.account = account;
      enterHome();
      return true;
    }
  } catch {}
  return false;
}
setInterval(() => {
  if (!$("viewGate").classList.contains("hidden")) refreshAccountAndEnter();
}, 3000);
window.addEventListener("focus", () => {
  if (!$("viewGate").classList.contains("hidden")) refreshAccountAndEnter();
});

/* Re-check the AIs when the window comes back.
 *
 * Someone who signs in to their AI, or installs one, in another window should
 * not have to restart the studio to be noticed -- "not installed" while it is
 * plainly installed is the single most confusing thing this app can say.
 * Re-checking on focus makes the fix take effect the moment they come back,
 * with no button to find.
 *
 * Throttled: the probe actually runs each tool, so doing it on every focus
 * event would spawn processes every time the window is touched. */
let lastAgentCheck = 0;
window.addEventListener("focus", () => {
  const now = Date.now();
  if (now - lastAgentCheck < 5000) return;
  lastAgentCheck = now;
  refreshAgents();
});

/* ---- attachments ------------------------------------------------------ */

async function attach() {
  // A refusal here has to be SEEN. On a desktop `pick_files` always
  // succeeds or returns nothing, so this never threw and needed no catch.
  // In a browser it refuses -- attaching is not built yet -- and with no
  // catch that refusal became an unhandled rejection: the paperclip
  // appeared to do nothing at all, which reads as a broken button rather
  // than a feature that has not arrived.
  let picked;
  try {
    picked = await invoke("pick_files");
  } catch (err) {
    const box = $("homeHint") || $("composerHint");
    if (box) {
      const was = box.textContent;
      // The picker's own words: plainWords is for builds, and said "The
      // build failed" under a box where nothing was building.
      const why = String(err && err.message ? err.message : err || "").replace(/^error:\s*/i, "").trim();
      box.textContent = why ? `Could not add a file: ${why}` : "Could not open the file picker. Try again.";
      setTimeout(() => { box.textContent = was; }, 4000);
    }
    return;
  }
  for (const p of picked || []) {
    if (!state.attachments.includes(p)) state.attachments.push(p);
  }
  renderAttachments();
}

/* A paste longer than the box holds (K-902).
 *
 * `maxlength` cut a long paste to 2,000 characters without a word, under a
 * placeholder that invites pasting code to port. On a desktop the paste
 * becomes an attached file; in a tab, where a request is refused past that
 * length anyway, it is stopped and said, not cut. */
const REQUEST_BOX_CHARS = 2000;
function guardLongPaste(box, hintId) {
  if (!box) return;
  box.addEventListener("paste", async (e) => {
    const pasted = (e.clipboardData && e.clipboardData.getData("text")) || "";
    const room = REQUEST_BOX_CHARS - (box.value.length - (box.selectionEnd - box.selectionStart));
    if (pasted.length <= room) return;
    e.preventDefault();
    const hint = $(hintId);
    const say = (text) => { if (hint) hint.textContent = text; };
    if (!tauri) {
      say(`That paste is ${pasted.length.toLocaleString()} characters; a request holds 2,000. `
        + "Paste the part that matters, or attach it as a file with the paperclip.");
      return;
    }
    try {
      const path = await invoke("stash_pasted_text", { text: pasted });
      if (!state.attachments.includes(path)) state.attachments.push(path);
      renderAttachments();
      say(`Your paste (${pasted.length.toLocaleString()} characters) is attached as a file. `
        + "Say what to make from it.");
    } catch (err) {
      say(String(err && err.message ? err.message : err));
    }
  });
}
guardLongPaste($("homePrompt"), "homeHint");
guardLongPaste($("prompt"), "composerHint");
// Typing up to the limit is said too: the box stopped taking letters
// without a word.
function guardLongTyping(box, hintId) {
  if (!box) return;
  box.addEventListener("input", () => {
    const hint = $(hintId); if (!hint) return;
    if (box.value.length >= REQUEST_BOX_CHARS) {
      hint.textContent = "That is the 2,000-character limit. For more, paste it: a long paste goes in as a file.";
      hint.dataset.limit = "1";
    } else if (hint.dataset.limit) { hint.textContent = ""; delete hint.dataset.limit; }
  });
}
guardLongTyping($("homePrompt"), "homeHint");
guardLongTyping($("prompt"), "composerHint");

/* ---- app details ------------------------------------------------------- */

/* A capability string is precise and unreadable. These are the same facts in
   words, so a person can decide whether an app should be doing that. Anything
   without a phrasing shows its raw name rather than being hidden -- an
   unexplained permission is exactly the one worth seeing. */
const CAP_WORDS = {
  "ui.window:create": "Open a window",
  "ui.dialog:confirm": "Ask you yes-or-no questions",
  "ui.dialog:message": "Show you messages",
  "ui.dialog:file-open": "Ask you to pick a file to open",
  "ui.dialog:file-save": "Ask you where to save a file",
  "ui.dialog:open-folder": "Ask you to pick a folder",
  "gfx.gpu:basic": "Draw with the graphics card",
  "io.stdout": "Print text",
  "io.stderr": "Print errors",
  "io.stdin": "Read typed input",
  "io.args": "Read the options it was started with",
  "io.log": "Write to its own log",
  "time.clock": "Read the current time",
  "time.monotonic": "Measure how long things take",
  "time.sleep": "Wait",
  "locale.info": "Know your language and region",
  "locale.format": "Format numbers and dates the way you write them",
  "random.bytes": "Use random numbers",
  "store.kv": "Save its own settings",
  "store.sql": "Keep its own database",
  "store.secret": "Keep its own sign-in keys, encrypted",
  "store.shared": "Share its data with anyone holding its invite code, via krate.tech",
  "store.org": "Keep its data in your organisation's store on Krate's hub, shared with your team",
  "store.group": "Share data with other apps from the same maker, on this computer",
  // IC-977: what a program can do, said plainly.
  "process.run:cargo": "Run cargo on this computer: a project's build can run any code it contains",
  "process.run": "Run a program on this computer: it can do what you can",
  "process.terminal": "Open a terminal on this computer: it can do anything you can",
  // IC-985: the device the person picks, nothing else.
  "device.serial": "Talk to a serial device you choose",
  // IC-986: the printer the person picks, nothing else.
  "device.printer": "Print to a printer you choose",
  // IC-988: shown with the device's ids, "(1915:7777)".
  "device.usb": "Talk to a USB device you choose",
  // IC-987: shown with its port, "(8080)".
  "net.listen": "Let other devices on your network open this app on a port",
  "memory.budget": "Use more memory than apps normally get",
  "audio.playback": "Play sound",
  "audio.capture": "Record from the microphone",
  "camera.capture": "Use the camera",
  // The engine's names, as printed by `krate run --dump-caps`. Three
  // entries here read "net.http", "clipboard.read" and "clipboard.write",
  // which no capability is called -- so an app that reached the internet
  // or the clipboard showed a raw id like "net.connect:api.site.com:443"
  // in a list whose whole job is plain English.
  "net.connect": "Reach the internet",
  "ui.clipboard:read": "Read the clipboard",
  "ui.clipboard:write": "Put things on the clipboard",
  "ui.open-url": "Open a link in your browser",
  "ui.notify": "Send you desktop notifications",
  "ui.menu:system": "Add items to the system menu",
  "ui.dropzone": "Accept files you drag onto it",
  "ui.dialog:*": "Use any of the file and message dialogs",
  "gfx.gpu:compute": "Run calculations on the graphics card",
  "fs.read": "Read files you allow",
  "fs.write": "Write files you allow",
  "fs.list": "List folders you allow",
  "fs.remove": "Delete files you allow",
  "fs.mkdir": "Create folders you allow",
};

/* A capability may carry a resource -- "net.connect:api.site.com:443",
   "fs.read:./notes/*". The words are keyed on the bare module.action, so
   the resource is stripped before the lookup and shown after the phrase,
   which is the part a person most wants to see: WHICH host, WHICH folder. */
function capWords(cap) {
  if (CAP_WORDS[cap]) return CAP_WORDS[cap];
  const i = cap.indexOf(":");
  if (i === -1) return cap;
  const bare = cap.slice(0, i);
  const resource = cap.slice(i + 1);
  const words = CAP_WORDS[bare];
  return words ? `${words} (${resource})` : cap;
}

/* The app's source, as a real Cargo crate on disk.
 *
 * Every build leaves Cargo.toml, manifest.toml and src/lib.rs in the
 * session's workspace, and Studio never said so. For a developer the first
 * question after "it built" is "show me the code", and until now the only
 * answer was to go and find it. */
async function sourceDirOf(app) {
  const direct = (app && (app.source_dir || app.sourceDir)) || "";
  if (direct) return direct;
  // Apps built before create_app reported this still have a workspace on
  // disk, addressed by session id. Without this, Source did nothing at all
  // for every app already in the library -- silently, which is worse than
  // not offering it.
  const id = state.session && state.session.id;
  if (!id) return "";
  try { return (await invoke("session_source_dir", { session: id })) || ""; }
  catch (e) { return ""; }
}

/* The command that reproduces this build.
 *
 * Whatever someone does twice in a UI they will want in a script. This is
 * the shortest path from Studio to a Makefile or a CI job. */
function buildCommandFor(session, app) {
  const request = ((session && session.title) || "an app").replace(/\s+/g, " ").trim();
  const agent = (state.agent || "claude").trim().replace(/[^a-z0-9-]/gi, "") || "claude";
  const out = (app && app.name) || "app.krate";
  return `krate create ${shellWord(request)} --agent ${agent} --output ${shellWord(out)}`;
}

/* One argument for a pasted command, quoted so nothing inside it runs.
 * Double quotes let a title holding $(...) or backticks run in the shell;
 * single quotes do not. PowerShell writes a quote inside one as ''. */
function shellWord(text) {
  const t = String(text);
  if (/^[\w.\/:@%+=,-]+$/.test(t)) return t;
  const win = /win/i.test(navigator.platform || navigator.userAgent || "");
  return win ? `'${t.replace(/'/g, "''")}'` : `'${t.replace(/'/g, "'\\''")}'`;
}

async function showInfo() {
  const app = currentApp();
  if (!app) return;
  const sheet = $("infoSheet");
  $("infoName").textContent = app.name || "Your app";

  // Source, and the command that made it.
  const src = await sourceDirOf(app);
  const srcLine = $("infoSourcePath");
  if (srcLine) {
    srcLine.textContent = src || "No source folder for this app.";
  }
  $("infoOpenSource")?.classList.toggle("hidden", !src);
  $("infoCopySource")?.classList.toggle("hidden", !src);
  const cmd = $("infoCmd");
  if (cmd) cmd.textContent = buildCommandFor(state.session, app);
  $("infoTrust").textContent = "Reading the app…";
  $("infoMeta").textContent = "";
  $("infoRows").innerHTML = "";
  $("infoCaps").innerHTML = "";
  $("infoAsks").innerHTML = "";
  sheet.classList.remove("hidden");

  try {
    const info = await invoke("app_info", { path: app.path });

    // The face: one human line and the quiet meta. If someone reads only
    // two lines of this sheet, they read the ones that make it sendable.
    const asks = info.asks || [];
    $("infoTrust").textContent = trustLine(asks.map((a) => a.cap || a.words));
    $("infoMeta").textContent =
      `${Math.round((info.size || 0) / 1024)} KB · Mac, Windows and Linux`;

    for (const a of asks) {
      const li = document.createElement("li");
      li.textContent = a.words;
      li.title = a.cap;
      $("infoAsks").appendChild(li);
    }
    if (!asks.length) {
      const li = document.createElement("li");
      li.textContent = "Nothing beyond drawing its own window.";
      $("infoAsks").appendChild(li);
    }

    for (const cap of info.capabilities || []) {
      const li = document.createElement("li");
      li.textContent = capWords(cap);
      li.title = cap;
      $("infoCaps").appendChild(li);
    }

    // The path and the full fingerprint are for the maker, behind the fold
    // -- on the face they read as machinery and scare the send away.
    const rows = [
      ["Where", info.path],
      ["Fingerprint", (info.identity || "").slice(0, 16) || "unknown"],
    ];
    for (const [k, v] of rows) {
      const dt = document.createElement("dt");
      dt.textContent = k;
      const dd = document.createElement("dd");
      dd.textContent = v;
      $("infoRows").append(dt, dd);
    }
    const copy = $("infoCopyPath");
    if (copy) {
      copy.onclick = async () => {
        try { await navigator.clipboard.writeText(info.path); copy.textContent = "Copied"; } catch (e) {}
        setTimeout(() => { copy.textContent = "Copy the file path"; }, 1400);
      };
    }
  } catch (err) {
    $("infoTrust").textContent = String(err);
  }
}

/* ---- Krate Cloud ------------------------------------------------------- */



/* The shelf an app sits on comes from the hub -- the publisher classified it
   at publish time. The keyword fallback only covers apps published before the
   hub stored a category. */
const CLOUD_CATS = [
  { id: "all", label: "Everything" },
  { id: "games", label: "Games" },
  { id: "productivity", label: "Productivity" },
  { id: "tools", label: "Tools" },
  { id: "media", label: "Media" },
  { id: "learning", label: "Learning" },
  { id: "apps", label: "More" },
];

function catOf(app) {
  const meta = app.meta || {};
  if (meta.category) return [meta.category];
  const hay = `${meta.name || ""} ${meta.description || ""}`.toLowerCase();
  if (["game", "dash", "nova", "flip", "dice", "arcade"].some((w) => hay.includes(w))) return ["games"];
  if (["note", "journal", "timer", "clock", "focus", "list", "track"].some((w) => hay.includes(w))) return ["productivity"];
  if (["calc", "split", "convert", "rename", "budget", "tip"].some((w) => hay.includes(w))) return ["tools"];
  return ["apps"];
}

function catLabel(id) {
  const cat = CLOUD_CATS.find((c) => c.id === id);
  return cat ? cat.label : id;
}

/* Apps have no uploaded logos, so each gets a monogram tile whose colour is
   derived from its own name -- stable across sessions, distinct across apps. */
/* What a Krate Cloud app with no icon of its own wears (IC-1017): the Krate
 * document icon, never a letter. */
function appTile() {
  const icon = document.createElement("img");
  icon.className = "cloud-icon";
  icon.src = ICON_DOC;
  icon.alt = "";
  return icon;
}

async function openCloud() {
  showView("cloud");
  $("cloudError").classList.add("hidden");
  // The skeleton replaces the old "Reading Krate Cloud…" line: cards in
  // the shape of the answer, in the place the answer lands, so the wait
  // reads as loading rather than as nothing happening. Painted here --
  // after the grid is cleared -- because clearing it first wiped it.
  $("cloudLoading").classList.add("hidden");
  $("cloudGrid").innerHTML = "";
  $("cloudCount").textContent = "";
  showCloudSkeleton();
  try {
    const q = ($("cloudSearch").value || "").trim();
    const cat = state.cloudCat && state.cloudCat !== "all" ? state.cloudCat : "";
    const payload = JSON.parse(await invoke("cloud_apps", { q, cat }));
    state.cloud = (payload.apps || []).map((app) => ({ ...app, cats: catOf(app) }));
    state.cloudCats = payload.cats || null;
    renderCloudCats();
    if (payload.shelves && !q && !cat) {
      // The landing view: rows the hub chose, not everything it holds.
      $("cloudCount").textContent = payload.total
        ? `${payload.total} app${payload.total === 1 ? "" : "s"} shared`
        : "";
      renderCloudShelves(payload.shelves);
    } else if (payload.results) {
      // The hub did the filtering, so the client must not filter again --
      // it only holds what came back.
      $("cloudCount").textContent = payload.results.length
        ? `${payload.results.length} app${payload.results.length === 1 ? "" : "s"}`
        : "";
      renderCloud(state.cloud, Boolean(q || cat));
    } else {
      // An older hub: a flat list, filtered here as before.
      filterCloud();
    }
  } catch (err) {
    // Plain words: the raw error ("SyntaxError: Unexpected token '<'") went
    // straight onto the page. The real one goes to the log.
    invoke("dbg_log", { line: "gallery load failed: " + clip(err, 300) }).catch(() => {});
    $("cloudError").dataset.kind = "error";
    $("cloudError").textContent = navigator.onLine === false
      ? "You are offline, so the gallery cannot load. It comes back when you reconnect."
      : "The gallery did not load just now. Try again in a moment.";
    $("cloudError").classList.remove("hidden");
  } finally {
    $("cloudLoading").classList.add("hidden");
  }
}

function renderCloudCats() {
  const box = $("cloudCats");
  box.innerHTML = "";
  for (const cat of CLOUD_CATS) {
    // Which categories exist is the HUB's answer now, not something counted
    // from what is on screen: state.cloud used to be the whole gallery and is
    // now only the shelves, so counting from it would hide a category with
    // plenty of apps just because none of them made this week's rows.
    // state.cloudCats comes back with the payload; without it (an older hub)
    // fall back to counting, which is right for a flat list.
    const known = state.cloudCats;
    const present = known
      ? cat.id === "all" || known.includes(cat.id)
      : cat.id === "all" || state.cloud.some((a) => a.cats.includes(cat.id));
    if (!present) continue;
    const chip = document.createElement("button");
    chip.className = "cat" + (state.cloudCat === cat.id ? " on" : "");
    chip.textContent = cat.label;
    chip.addEventListener("click", () => {
      state.cloudCat = cat.id;
      // Ask the hub for that category rather than filtering what is on
      // screen: the client only holds the shelves, not the whole gallery.
      openCloud();
    });
    box.appendChild(chip);
  }
}

/* One published app, in full: its screenshot, who made it, what it is allowed
   to do -- and only then a button that runs it. Browsing a gallery should not
   be one click away from executing something. */
function showCloudApp(app) {
  const meta = app.meta || {};
  state.cloudApp = app;
  showView("appDetail");
  $("appCrumb").textContent = meta.name || "App";

  // The icon sits on the stage, over the screenshot.
  const head = $("detailHead");
  head.innerHTML = "";
  if (app.icon) {
    const icon = document.createElement("img");
    icon.className = "cloud-icon";
    icon.src = app.icon;
    icon.alt = "";
    icon.onerror = () => icon.replaceWith(appTile());
    head.appendChild(icon);
  } else {
    head.appendChild(appTile());
  }

  $("detailName").textContent = meta.name || "Untitled app";
  $("detailNote").textContent = "";

  // Who made it, with their real photo when the hub has one. An avatar and
  // a name say "a person made this" in a way a line of grey text does not.
  const by = $("detailBy");
  by.innerHTML = "";
  if (meta.avatar_url) {
    const av = document.createElement("img");
    av.className = "ident-avatar";
    av.src = meta.avatar_url;
    av.alt = "";
    av.onerror = () => av.remove();
    by.appendChild(av);
  }
  by.append(document.createTextNode(meta.author || "Someone on Krate"));
  const cat = document.createElement("span");
  cat.className = "ident-cat";
  cat.textContent = catLabel((app.cats && app.cats[0]) || meta.category || "apps");
  by.appendChild(cat);

  const shot = $("detailShot");
  shot.innerHTML = "";
  if (app.shot) {
    // Two copies of one picture: a blurred backdrop that fills the stage,
    // and the real thing at its own shape on top. App windows are anywhere
    // from portrait to landscape, so nothing is cropped to make it fit.
    const bed = document.createElement("img");
    bed.className = "shot-bed";
    bed.src = app.shot;
    bed.alt = "";
    // Decorative: it is the blurred backdrop behind the real picture, so a
    // failure should take it out of the layout rather than leave a broken
    // box filling the stage.
    bed.onerror = () => bed.remove();
    bed.setAttribute("aria-hidden", "true");

    const img = document.createElement("img");
    img.className = "shot";
    img.src = app.shot;
    img.alt = `${meta.name || "The app"}, as it renders`;
    // The hub has no screenshot for every app; a broken image frame looks
    // like a fault, so it removes itself and the placeholder shows instead.
    img.onerror = () => { shot.innerHTML = ""; shot.appendChild(shotPlaceholder()); };

    shot.append(bed, img);
  } else {
    shot.appendChild(shotPlaceholder());
  }

  // The two facts weighed before clicking Open ride beside the button.
  const size = meta.size ? `${Math.round(meta.size / 1024)} KB` : "unknown";
  const when = meta.published ? timeAgo(meta.published) : "unknown";
  $("detailQuick").innerHTML = "";
  for (const [k, v] of [["Size", size], ["Published", when]]) {
    const box = document.createElement("div");
    box.innerHTML = `<span class="k"></span><span class="v"></span>`;
    box.querySelector(".k").textContent = k;
    box.querySelector(".v").textContent = v;
    $("detailQuick").appendChild(box);
  }

  // Most published apps carry no description, so the card must read as
  // finished without one rather than leaving a gap where prose would go.
  $("detailDesc").textContent = meta.description || "";
  $("detailDesc").classList.toggle("hidden", !meta.description);

  const rows = [
    ["Runs on", "Mac, Windows, Linux"],
    ["Download", size],
    ["Published", when],
  ];
  $("detailRows").innerHTML = "";
  for (const [k, v] of rows) {
    const dt = document.createElement("dt");
    dt.textContent = k;
    const dd = document.createElement("dd");
    dd.textContent = v;
    $("detailRows").append(dt, dd);
  }

  const code = $("detailCode");
  $("detailCodeText").textContent = (app.url || "").replace(/^https:\/\//, "");
  code.classList.remove("copied");
  code.classList.toggle("hidden", !app.url);

  // Permissions come from the engine reading the published bundle, without
  // running it -- the same wall that will apply if it is opened.
  const caps = $("detailCaps");
  const count = $("detailCount");
  caps.innerHTML = '<p class="cap-dim">Checking what it can do…</p>';
  count.textContent = "";
  invoke("app_info", { path: app.url })
    .then((info) => {
      // No list at all is not an empty list: an app published before the
      // list was kept would otherwise read "No network, no camera", which
      // nobody knows.
      if (!info || !Array.isArray(info.capabilities)) {
        caps.innerHTML = '<p class="cap-dim">This app was published before Krate kept a list of what it asks for. Krate still checks it when it opens.</p>';
        if (window.krGalCapsFailed) window.krGalCapsFailed("This app was published before Krate kept a list of what it asks for. Krate still checks it when it opens.");
        return;
      }
      const list = info.capabilities;
      count.textContent = list.length
        ? `${list.length} permission${list.length === 1 ? "" : "s"}`
        : "";
      renderCapGroups(caps, list);
    })
    .catch((err) => {
      // A refusal carries the true reason ("published before Krate recorded
      // what apps ask for"); anything else is a plain could-not-read.
      const why = err && err.refusal && err.message ? String(err.message) : "";
      caps.innerHTML = `<p class="cap-dim">${escapeHtml(why || "Could not read this app right now.")}</p>`;
      // The redesigned page says it too (it waited on "Reading the file…").
      if (window.krGalCapsFailed) window.krGalCapsFailed(why ? `${why} Krate still checks it when the app opens.` : "");
    });
}

/* The permissions that cross the app's own wall: they read the person's
   room, their files, their clipboard, or move data off the machine.
   Everything else the app does to itself and its own window.
 *
 * The split is about DIRECTION, not about whether the engine asks. Some
 * capabilities are an explicit ask purely so the list discloses them
 * (store.kv, store.sql, random.bytes) while nothing leaves the app --
 * those belong under "stays inside" even though they are not
 * default-granted.
 *
 * Names are the engine's own, as printed by `krate run --dump-caps` and
 * defined in KRATE_CAPABILITY_SPECS (crates/manifest/src/lib.rs). Listed
 * one by one rather than matched by prefix: a capability added later
 * should have to be classified deliberately, and an unrecognised one
 * falls to the cautious side rather than being quietly called harmless. */
const CAPS_REACH_OUT = new Set([
  // The person's room, camera and files.
  "audio.capture",
  "camera.capture",
  "ui.clipboard:read",
  "ui.clipboard:write",
  "ui.dialog:file-open",
  "ui.dialog:file-save",
  "ui.dialog:open-folder",
  "ui.dialog:*",
  "ui.dropzone",
  // Off the machine.
  "net.connect",
  "store.shared",
  "store.org",
  // Programs and a shell on this computer, with the person's own power
  // (IC-977).
  "process.run",
  "process.terminal",
  // A device on a wire the person picks (IC-985).
  "device.serial",
  // Paper and labels out in the world, on a printer the person picks
  // (IC-986).
  "device.printer",
  // A USB device the person picks (IC-988).
  "device.usb",
  // Other devices on the network reaching in (IC-987).
  "net.listen",
  // Acts on the desktop outside its own window.
  "ui.open-url",
  "ui.notify",
  "ui.menu:system",
  // The filesystem.
  "fs.read", "fs.write", "fs.list", "fs.remove", "fs.mkdir",
]);

/* Capabilities that stay entirely within the app: drawing its own window,
   its own storage, its own output, reading the clock.

   audio.playback is here deliberately. The engine default-grants it with
   the note "Output is not input" -- playing sound is the app doing its
   obvious job, not reaching for anything of the person's. */
const CAPS_STAY_IN = new Set([
  "ui.window:create", "ui.dialog:confirm", "ui.dialog:message",
  "gfx.gpu:basic", "gfx.gpu:compute",
  "io.stdout", "io.stderr", "io.stdin", "io.args", "io.log",
  "time.clock", "time.monotonic", "time.sleep",
  "locale.info", "locale.format", "random.bytes",
  "store.kv", "store.sql", "store.secret",
  "audio.playback",
]);

function reachesOut(cap) {
  if (CAPS_REACH_OUT.has(cap)) return true;
  if (CAPS_STAY_IN.has(cap)) return false;

  // Several capabilities arrive carrying a resource -- "fs.read:./notes/*",
  // "net.connect:api.example.com:443" -- so an exact match alone would call
  // every one of them unknown. Try the bare module.action too, and only
  // then give up.
  const bare = cap.slice(0, cap.indexOf(":") === -1 ? cap.length : cap.indexOf(":"));
  if (CAPS_REACH_OUT.has(bare)) return true;
  if (CAPS_STAY_IN.has(bare)) return false;

  // Unknown to this build of Studio -- a capability newer than this
  // release. Show it in the group that gets read rather than calling
  // something we cannot name harmless.
  return true;
}

/* Fourteen permissions as a stacked bullet list was fourteen lines of
   equal weight, and the one worth noticing hid among the dull ones. As
   pills in two groups it fits in a glance and the split carries meaning. */
function renderCapGroups(host, list) {
  host.innerHTML = "";
  if (!list.length) {
    const p = document.createElement("p");
    p.className = "cap-dim";
    p.textContent = "Nothing beyond drawing its own window.";
    host.appendChild(p);
    return;
  }

  const out = list.filter(reachesOut);
  const inside = list.filter((c) => !reachesOut(c));
  // With only one group the coloured pip and its heading say nothing, so
  // the pills stand alone.
  const solo = !out.length || !inside.length;

  for (const [cls, title, items] of [
    ["out", "Reaches outside the app", out],
    ["in", "Stays inside the app", inside],
  ]) {
    if (!items.length) continue;
    const group = document.createElement("div");
    group.className = `pgroup ${cls}`;
    if (!solo) {
      const head = document.createElement("div");
      head.className = "pgroup-t";
      head.innerHTML = `<span class="pip"></span>`;
      head.append(document.createTextNode(title));
      group.appendChild(head);
    }
    const ul = document.createElement("ul");
    ul.className = "plist";
    for (const cap of items) {
      const li = document.createElement("li");
      li.textContent = capWords(cap);
      li.title = cap;
      ul.appendChild(li);
    }
    group.appendChild(ul);
    host.appendChild(group);
  }
}

function shotPlaceholder() {
  const box = document.createElement("div");
  box.className = "shot-none";
  box.textContent = "No screenshot yet";
  return box;
}

function filterCloud() {
  const q = ($("cloudSearch").value || "").trim().toLowerCase();
  const shown = state.cloud.filter((app) => {
    const meta = app.meta || {};
    const inCat = state.cloudCat === "all" || app.cats.includes(state.cloudCat);
    const hay = `${meta.name || ""} ${meta.description || ""} ${meta.author || ""}`.toLowerCase();
    return inCat && (!q || hay.includes(q));
  });
  $("cloudCount").textContent = shown.length
    ? `${shown.length} app${shown.length === 1 ? "" : "s"}`
    : "";
  renderCloud(shown, Boolean(q) || state.cloudCat !== "all");
}

/* The gallery, as SHELVES rather than one endless grid.
 *
 * A grid of everything is fine at twenty apps and useless at a thousand:
 * nobody scrolls a gallery hoping to find something good. So the landing
 * view is a few short rows -- new, most opened, then the busiest categories
 * -- and everything else is reached by searching, which is a question rather
 * than a scroll. The hub sends the rows already chosen and capped, so the
 * window never holds more than a few dozen cards.
 *
 * `shelves` is what a current hub returns. A hub that has not been deployed
 * yet still sends a flat `apps`, and that path still works. */
function renderCloudShelves(shelves) {
  const grid = $("cloudGrid");
  grid.innerHTML = "";
  grid.className = "cloud-shelves";
  $("cloudError").classList.add("hidden");
  for (const shelf of shelves) {
    if (!shelf.apps || !shelf.apps.length) continue;
    const row = document.createElement("section");
    row.className = "shelf-row";

    const head = document.createElement("div");
    head.className = "shelf-row-head";
    const h = document.createElement("h2");
    h.textContent = catLabel(shelf.id) === shelf.id ? shelf.label : catLabel(shelf.id);
    head.appendChild(h);
    // A category shelf shows twelve of however many there are; the link is
    // how you see the rest without the page trying to hold them all.
    if (shelf.id !== "new" && shelf.id !== "opened") {
      const more = document.createElement("button");
      more.className = "shelf-row-more";
      more.textContent = "See all →";
      more.addEventListener("click", () => {
        state.cloudCat = shelf.id;
        $("cloudSearch").value = "";
        openCloud();
      });
      head.appendChild(more);
    }
    row.appendChild(head);

    const strip = document.createElement("div");
    strip.className = "shelf-strip";
    for (const app of shelf.apps) strip.appendChild(cloudCard(app));
    row.appendChild(strip);
    grid.appendChild(row);
  }
}

function renderCloud(apps, filtered) {
  const grid = $("cloudGrid");
  grid.innerHTML = "";
  grid.className = "cloud-grid";
  $("cloudError").classList.add("hidden");
  if (!apps.length) {
    // An empty list is not an error; the redesigned gallery says it itself.
    $("cloudError").dataset.kind = "empty";
    $("cloudError").textContent = filtered
      ? "Nothing here matches that."
      : "Nothing published yet. Yours could be first.";
    $("cloudError").classList.remove("hidden");
    return;
  }
  for (const app of apps) grid.appendChild(cloudCard(app));
}

/* One card. Shared by the shelves and the search results, so a card looks
   the same wherever it is drawn. */
function cloudCard(app) {
  {
    const meta = app.meta || {};
    const card = document.createElement("button");
    card.className = "cloud-card";

    // The app's own first frame on top -- a store where you can SEE the
    // apps reads as a store; a list of names reads as a mess.
    const shot = document.createElement("div");
    shot.className = "cloud-shot";
    if (app.shot) {
      const img = document.createElement("img");
      img.src = app.shot;
      img.loading = "lazy";
      img.alt = "";
      img.onerror = () => { img.remove(); };
      shot.appendChild(img);
    }
    card.appendChild(shot);

    // Icon tile, name and shelf on one line, like any app store row.
    const head = document.createElement("div");
    head.className = "cloud-id";
    if (app.icon) {
      const icon = document.createElement("img");
      icon.className = "cloud-icon";
      icon.src = app.icon;
      icon.alt = "";
      icon.onerror = () => icon.replaceWith(appTile());
      head.appendChild(icon);
    } else {
      head.appendChild(appTile());
    }
    const titles = document.createElement("div");
    titles.className = "cloud-titles";
    const name = document.createElement("p");
    name.className = "cloud-name";
    name.textContent = meta.name || "Untitled app";
    titles.appendChild(name);
    const tag = document.createElement("p");
    tag.className = "cloud-tag";
    tag.textContent = catLabel((app.cats && app.cats[0]) || "apps");
    titles.appendChild(tag);
    head.appendChild(titles);
    card.appendChild(head);

    if (meta.description) {
      const desc = document.createElement("p");
      desc.className = "cloud-desc";
      desc.textContent = meta.description;
      card.appendChild(desc);
    }

    const foot = document.createElement("div");
    foot.className = "cloud-foot";
    if (meta.author) {
      const by = document.createElement("p");
      by.className = "cloud-by";
      // The avatar is remote; a broken image would look like a bug, so it
      // simply removes itself.
      if (meta.avatar_url) {
        const img = document.createElement("img");
        img.src = meta.avatar_url;
        img.alt = "";
        img.onerror = () => img.remove();
        by.appendChild(img);
      }
      by.appendChild(document.createTextNode(meta.author));
      foot.appendChild(by);
    }
    const bits = [];
    if (meta.size) bits.push(`${Math.round(meta.size / 1024)} KB`);
    if (meta.published) bits.push(timeAgo(meta.published));
    if (bits.length) {
      const line = document.createElement("p");
      line.className = "cloud-meta";
      line.textContent = bits.join(" \u00b7 ");
      foot.appendChild(line);
    }
    card.appendChild(foot);

    card.addEventListener("click", () => showCloudApp(app));
    return card;
  }
}

function renderAttachments() {
  for (const id of ["attachRow", "homeAttachRow"]) {
    paintAttachRow($(id));
  }
}

function paintAttachRow(row) {
  if (!row) return;
  row.classList.toggle("hidden", state.attachments.length === 0);
  row.innerHTML = "";
  state.attachments.forEach((p, i) => {
    const chip = document.createElement("span");
    chip.className = "attach-chip";
    const name = baseName(p);
    const ext = (name.match(/\.([a-z0-9]+)$/i) || [, "file"])[1];
    const kind = document.createElement("span");
    kind.className = "kind";
    kind.textContent = ext.slice(0, 4);
    chip.appendChild(kind);
    chip.appendChild(document.createTextNode(name));
    const x = document.createElement("button");
    x.textContent = "×";
    x.title = "Remove";
    x.addEventListener("click", () => {
      state.attachments.splice(i, 1);
      renderAttachments();
    });
    chip.appendChild(x);
    row.appendChild(chip);
  });
}

/* ---- done-card actions ------------------------------------------------ */

/// The finished app of the open session, or null.
///
/// Guards every action that needs one. A session can be open with no result
/// (a build that failed or was stopped), and reaching into `.path` there
/// throws -- which reads to a person as a button that silently does nothing.
function currentApp() {
  const r = state.session && state.session.result;
  return r && r.path ? r : null;
}

/* ---- the app's icon (IC-1017) --------------------------------------------
 * The AI draws each app's icon in the same pass that writes it, and every
 * place an app appears shows it: the card, the shelf, the session's title,
 * the done row. An app with no icon wears the Krate document icon, never a
 * blank or a letter. The maker keeps it, asks for another (one small
 * request to the same AI), or uses their own picture, cropped square here
 * and painted into the app by the engine; nothing is rebuilt. */
const ICON_DOC = "krate-document-icon.png";
const ICON_KEEP_SIDE = 192;

function appIconSrc(result) {
  return (result && result.icon) || ICON_DOC;
}

/* A picture as a square PNG data URL `side` wide: the middle square of it,
 * so a wide photo is cropped and never squashed. SVG, PNG and JPG alike,
 * through the browser's own decoder. */
function squarePicture(src, side) {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => {
      const w = img.naturalWidth || side, h = img.naturalHeight || side;
      const crop = Math.min(w, h);
      const c = document.createElement("canvas");
      c.width = side; c.height = side;
      const g = c.getContext("2d");
      g.imageSmoothingQuality = "high";
      g.drawImage(img, (w - crop) / 2, (h - crop) / 2, crop, crop, 0, 0, side, side);
      try { resolve(c.toDataURL("image/png")); } catch (e) { reject(e); }
    };
    img.onerror = () => reject(new Error("that picture could not be read; pick a PNG, JPG or SVG"));
    img.src = src;
  });
}

/* The icon a session keeps: a small copy, so sixty sessions stay light. */
async function keepIcon(session, answer) {
  if (!session || !session.result) return;
  // `own: false` is the Krate document icon, which is not kept: every
  // surface already falls back to it.
  const big = answer && answer.own !== false ? answer.icon : "";
  let small = "";
  if (big) { try { small = await squarePicture(big, ICON_KEEP_SIDE); } catch (e) { small = big; } }
  session.result.icon = small;
  session.result.icon_own = Boolean(big);
  paintAppIcons();
  persistSession(session);
}

/* Every icon on screen that belongs to the open session. */
function paintAppIcons() {
  const r = state.session && state.session.result;
  const src = appIconSrc(r);
  for (const id of ["railIcon", "doneIcon"]) {
    const el = $(id);
    if (el && el.getAttribute("src") !== src) el.setAttribute("src", src);
  }
  const rail = $("railIcon");
  if (rail) rail.classList.toggle("hidden", !(r && r.path));
  document.dispatchEvent(new CustomEvent("kr-icon", { detail: { src } }));
}

/* A built app arrives with its icon at full size; keep the small copy. */
function settleResultIcon(session) {
  const r = session && session.result;
  if (!r) return;
  if (r.icon && r.icon.length > 24000) keepIcon(session, { icon: r.icon, own: true });
  else paintAppIcons();
}

/* An <img> that shows an app's icon and falls back to the Krate document
 * icon if its own picture will not load. */
function appIconImg(result, cls) {
  const img = document.createElement("img");
  img.className = cls || "app-ic";
  img.alt = "";
  img.decoding = "async";
  img.src = appIconSrc(result);
  img.addEventListener("error", () => { if (img.getAttribute("src") !== ICON_DOC) img.src = ICON_DOC; });
  return img;
}

/* The icon sheet: what the app wears, and the three choices. */
let iconSheetBusy = false;
function openIconSheet(anchor) {
  const app = currentApp();
  const session = state.session;
  if (!app || !session) return;
  document.querySelectorAll(".kr-icosheet").forEach((n) => n.remove());
  const sheet = document.createElement("div");
  sheet.className = "kr-pop kr-icosheet";
  sheet.setAttribute("role", "dialog");
  sheet.setAttribute("aria-label", "App icon");
  sheet.innerHTML =
    `<div class="kr-ico-top"><img class="kr-ico-big" alt="This app's icon"><div class="kr-ico-txt"><b>App icon</b><span class="kr-ico-why"></span></div></div>` +
    `<div class="kr-ico-acts"><button type="button" class="btn kr-dark" data-ic="remake">Make another</button>` +
    `<button type="button" class="btn kr-ghost" data-ic="own">Use my own picture</button>` +
    `<button type="button" class="btn kr-plain" data-ic="keep">Keep it</button></div>` +
    `<p class="kr-ico-say" aria-live="polite"></p>` +
    `<input type="file" accept="image/png,image/jpeg,image/svg+xml,.png,.jpg,.jpeg,.svg" hidden>`;
  document.body.appendChild(sheet);
  const big = sheet.querySelector(".kr-ico-big");
  const why = sheet.querySelector(".kr-ico-why");
  const say = sheet.querySelector(".kr-ico-say");
  const file = sheet.querySelector("input[type=file]");
  const paint = () => {
    const r = session.result || {};
    big.src = appIconSrc(r);
    why.textContent = r.icon_own === false || !r.icon
      ? "None yet, so it shows the Krate icon. Make one, or use your own picture."
      : "It shows on the dock, phones, its Krate Cloud card and shared links.";
  };
  paint();
  const place = () => {
    const box = anchor && anchor.getBoundingClientRect ? anchor.getBoundingClientRect() : null;
    const w = sheet.offsetWidth, h = sheet.offsetHeight;
    if (!box || window.innerWidth < 520) { sheet.classList.add("kr-ico-low"); return; }
    let left = Math.min(Math.max(12, box.left), window.innerWidth - w - 12);
    let top = box.bottom + 8;
    if (top + h > window.innerHeight - 12) top = Math.max(12, box.top - h - 8);
    sheet.style.left = `${left}px`; sheet.style.top = `${top}px`;
  };
  place();
  const close = () => { sheet.remove(); document.removeEventListener("pointerdown", outside, true); document.removeEventListener("keydown", esc, true); };
  const outside = (e) => { if (!sheet.contains(e.target) && !iconSheetBusy) close(); };
  const esc = (e) => { if (e.key === "Escape" && !iconSheetBusy) close(); };
  setTimeout(() => document.addEventListener("pointerdown", outside, true), 0);
  document.addEventListener("keydown", esc, true);
  const busy = (on, words) => {
    iconSheetBusy = on;
    sheet.classList.toggle("busy", on);
    sheet.querySelectorAll("button").forEach((b) => { b.disabled = on; });
    say.textContent = words || "";
    place();   // a line said can make it taller; keep it clear of its anchor
  };
  const change = async (command, args, working) => {
    busy(true, working);
    try {
      const answer = await invoke(command, { path: app.path, ...args });
      await keepIcon(session, answer);
      paint();
      busy(false, answer && answer.icon ? "Done. Keep it, or make another." : "");
    } catch (e) {
      busy(false, String(e && e.message ? e.message : e).replace(/^error:\s*/i, ""));
    }
  };
  sheet.addEventListener("click", (e) => {
    const b = e.target.closest("button[data-ic]");
    if (!b || iconSheetBusy) return;
    if (b.dataset.ic === "keep") close();
    else if (b.dataset.ic === "remake") change("icon_remake", {}, "Drawing another one…");
    else if (b.dataset.ic === "own") file.click();
  });
  file.addEventListener("change", async () => {
    const picked = file.files && file.files[0];
    file.value = "";
    if (!picked) return;
    if (picked.size > 8 * 1024 * 1024) { say.textContent = "That picture is over 8 MB. Pick a smaller one."; return; }
    const url = URL.createObjectURL(picked);
    try {
      const picture = await squarePicture(url, 512);
      await change("icon_use", { picture }, "Putting your picture on it…");
    } catch (e) {
      say.textContent = String(e && e.message ? e.message : e);
    } finally {
      URL.revokeObjectURL(url);
    }
  });
}
window.krIconSheet = openIconSheet;

/* Open a specific version, or the current one when nothing is named.
 *
 * `which` is only trusted when it carries a path. These functions are also
 * bound directly as click handlers, where the first argument is a MouseEvent
 * -- taking that as an app would open nothing and say nothing. */
// What happened, said back to whoever asked (the Run it pill read the hint
// under the box to guess, and got it wrong both ways on the web):
// "opened", "asking" (a tab asks whether Krate is installed), "downloaded"
// (a tab hands over the file), or "failed" with the reason.
async function openApp(which, version) {
  const app = (which && which.path) ? which : currentApp();
  if (!app) return { kind: "failed", why: "There is no app here to open yet." };
  try {
    const r = await invoke("open_app", { path: app.path, version });
    return { kind: r === "asking" ? "asking" : "opened" };
  } catch (err) {
    const why = String(err && err.message ? err.message : err || "");
    // A tab's "Downloaded. Double-click the file..." is how it succeeds.
    if (/^Downloaded\./.test(why)) { toastish(why); return { kind: "downloaded", why }; }
    showActionError(err);
    return { kind: "failed", why: why.replace(/^error:\s*/i, "") };
  }
}

/// Say why an action on the finished app failed, where the person is
/// already looking -- the share row, which is the only line on this card
/// that can carry a sentence.
function showActionError(err) {
  toastish(err);
}
/* The publish sheet: what the person is about to put in the store, shown
   before it goes -- name, one line, screenshot, optional logo. Publishing
   again later replaces the listing server-side, so this is also the edit
   path. */
const pubState = { shotPath: null, iconPath: null, plan: null };
/* The publish button's words: "Publish", or "Publish update (v3)" once the
 * hub says this app is already out (IC-976). */
function pubGoLabel() {
  return (pubState.plan && pubState.plan.update) ? pubState.plan.label : "Publish";
}
/* The sheet says what a publish will do: a first publish, or the next
 * version behind the same link. Asked when the sheet opens. */
function paintPublishPlan(app) {
  pubState.plan = null;
  const head = document.querySelector("#publishSheet h2");
  const sub = document.querySelector("#pubForm .pub-sub");
  if (head) head.textContent = "Publish";
  if (sub) sub.textContent = "Anyone with the link can open it. Publishing again later updates it.";
  return versionsOf(app).then((line) => {
    if (!currentApp() || currentApp().path !== app.path) return null;
    const plan = publishPlan(line);
    pubState.plan = plan;
    if (plan.update) {
      if (head) head.textContent = "Publish update";
      if (sub) sub.textContent = plan.sub;
    }
    if (!$("pubGo").dataset.busy) $("pubGo").textContent = pubGoLabel();
    return plan;
  });
}

/* Share: a small menu on the Share button, not a sheet. Three things you can
 * do with the app, each one row; the link, once there is one, is the first
 * row and pressing it copies. `which` is the version a chip asked about. */
/* The organisations this person can send to for approval (IC-948 I): the
 * engine's `krate org list`, kept between opens so the menu opens at once;
 * the first open waits for it. In a tab the bridge answers from the hub
 * (G5): the same list, owners and developers only. */
const orgTargets = { list: null, asked: null };
function refreshOrgTargets() {
  if (!tauri && !window.__KRATE_BRIDGE__) return Promise.resolve([]);
  orgTargets.asked = invoke("org_targets")
    .then((list) => { orgTargets.list = Array.isArray(list) ? list : []; return orgTargets.list; })
    .catch(() => { orgTargets.list = orgTargets.list || []; return orgTargets.list; });
  return orgTargets.asked;
}

/* ---- the company's apps (IC-953) ---------------------------------------
 * A "Company apps" section on Home for a signed-in member: one card per
 * app their organisations released to them (their audience, nothing
 * withdrawn), with its organisation, what it can do in one line, and Open.
 * The engine's `krate org apps --json` is the list; it also keeps the apps
 * a company allows offline ready on this computer, so Open is instant and
 * works without a connection while the offline access lasts. Refreshed on
 * launch and every 15 minutes while Studio is open: a withdrawn app
 * disappears, and a rollback's Open opens the older one, because Open asks
 * the engine for what opens now.
 *
 * When the computer's policy names an organisation and nobody is signed
 * in, the section is one card asking them to sign in with that
 * organisation's company sign-in: what IT set up is the first thing a new
 * laptop shows. */
const companyApps = { answer: null, at: 0, timer: 0, busy: null, said: {} };
const COMPANY_EVERY = 15 * 60 * 1000;

function companyAppCards(answer) {
  const cards = [];
  for (const org of (answer && Array.isArray(answer.orgs)) ? answer.orgs : []) {
    for (const app of Array.isArray(org.apps) ? org.apps : []) cards.push({ org, app });
  }
  return cards;
}

/* What an app can do, in one line: the words the approver saw (IC-950). */
function companyCanDo(app) {
  const words = (Array.isArray(app.capabilities) ? app.capabilities : [])
    .map((c) => (c && (c.words || c.cap)) || "").filter(Boolean);
  return words.length ? words.join(" · ") : "Asks for nothing on this computer";
}

function renderCompanyApps(answer) {
  const box = $("companyApps"), list = $("companyAppsList"), note = $("companyAppsNote");
  if (!box || !list) return;
  list.innerHTML = "";
  note.hidden = true;
  const cards = companyAppCards(answer);
  const ask = answer && answer.signed_in === false && answer.policy_org;
  if (!cards.length && !ask) { box.hidden = true; return; }
  box.hidden = false;
  if (ask) {
    // The new-laptop prompt: the organisation IT named, its own sign-in.
    const slug = String(answer.policy_org);
    // The name IT gave the organisation in the policy, when it gave one.
    const name = String(answer.policy_name || slug);
    const label = `Sign in to ${name}`;
    const card = document.createElement("article");
    card.className = "co-card co-ask";
    card.innerHTML = `<div class="co-txt"><b>${escapeHtml(name)} uses Krate</b>` +
      `<small>Sign in with your work account to see the apps ${escapeHtml(name)} made for you.</small></div>`;
    const go = document.createElement("button");
    go.type = "button"; go.className = "co-open"; go.textContent = label;
    go.addEventListener("click", () => {
      go.disabled = true; go.textContent = "Opening your browser…";
      beginBrowserSignIn(`org:${slug}`).catch(() => {}).finally(() => { go.disabled = false; go.textContent = label; });
    });
    card.appendChild(go);
    list.appendChild(card);
    return;
  }
  if (answer.offline) {
    note.textContent = "No connection. These are your company's apps as last seen; the ones kept on this computer open offline.";
    note.hidden = false;
  }
  for (const { org, app } of cards) {
    const card = document.createElement("article");
    card.className = "co-card";
    const orgName = org.name || org.slug;
    const ready = app.ready_offline_until ? " · works offline" : "";
    card.innerHTML =
      `<div class="co-txt"><b>${escapeHtml(app.name || app.app_id)}</b>` +
      `<small>${escapeHtml(orgName)} · ${escapeHtml(app.version || "")}${ready}</small>` +
      `<span class="co-can" title="${escapeHtml(companyCanDo(app))}">${escapeHtml(companyCanDo(app))}</span>` +
      `<span class="co-said" role="status"></span></div>`;
    const open = document.createElement("button");
    open.type = "button"; open.className = "co-open"; open.textContent = "Open";
    open.setAttribute("aria-label", `Open ${app.name || app.app_id} from ${orgName}`);
    // Why it last did not open stays on its card through a refresh.
    const said = card.querySelector(".co-said");
    said.textContent = companyApps.said[`${org.slug}/${app.app_id}`] || "";
    open.addEventListener("click", () => openCompanyApp(org, app, open, said));
    card.appendChild(open);
    list.appendChild(card);
  }
}

async function openCompanyApp(org, app, button, said) {
  if (button.disabled) return;
  const key = `${org.slug}/${app.app_id}`;
  button.disabled = true;
  button.textContent = "Opening…";
  said.textContent = "";
  delete companyApps.said[key];
  try {
    await invoke("org_app_open", { slug: org.slug, appId: app.app_id });
  } catch (err) {
    // The engine's own words: removed, withdrawn, offline access ran out.
    said.textContent = clip(String(err && err.message ? err.message : err || "It did not open."), 220);
    companyApps.said[key] = said.textContent;
    // What it opens may have changed: look again.
    refreshCompanyApps(true);
  } finally {
    button.disabled = false;
    button.textContent = "Open";
  }
}

/* The last list, kept per computer, so Home shows the company's apps the
 * moment it opens instead of after the engine answers; the fresh list
 * replaces it as soon as it lands. Never authority: Open always asks. */
const COMPANY_KEPT = "krate-company-apps";
function keptCompanyApps() {
  try {
    const kept = typeof lsGet === "function" ? JSON.parse(lsGet(COMPANY_KEPT) || "null") : null;
    return kept && kept.signed_in === true ? kept : null;
  } catch (e) { return null; }
}

function refreshCompanyApps(force) {
  if (companyApps.busy) return companyApps.busy;
  if (!force && companyApps.answer && Date.now() - companyApps.at < 60 * 1000) {
    renderCompanyApps(companyApps.answer);
    return Promise.resolve(companyApps.answer);
  }
  if (!companyApps.answer) {
    const kept = keptCompanyApps();
    if (kept) renderCompanyApps(kept);
  }
  companyApps.busy = invoke("org_apps")
    .then((answer) => {
      companyApps.answer = answer || { orgs: [] };
      companyApps.at = Date.now();
      renderCompanyApps(companyApps.answer);
      try { if (typeof lsSet === "function") lsSet(COMPANY_KEPT, JSON.stringify(companyApps.answer.signed_in === true ? companyApps.answer : null)); } catch (e) {}
      return companyApps.answer;
    })
    .catch(() => companyApps.answer)
    .finally(() => { companyApps.busy = null; });
  return companyApps.busy;
}

(function companyAppsClock() {
  clearInterval(companyApps.timer);
  companyApps.timer = setInterval(() => refreshCompanyApps(true), COMPANY_EVERY);
})();

async function openSendSheet(which, version, anchor) {
  const app = (which && which.path) ? which : currentApp();
  if (!app) return;
  const orgs = orgTargets.list || await refreshOrgTargets();
  if (orgTargets.list) refreshOrgTargets();
  const url = !which && state.session && state.session.result && state.session.result.share_url;
  const items = [];
  if (url) {
    items.push({ label: "Copy link", value: url.replace(/^https?:\/\//, ""), run: (row, label) => {
      navigator.clipboard.writeText(url).then(() => { label.textContent = "Copied"; setTimeout(() => { label.textContent = "Copy link"; }, 1200); }).catch(() => {});
      return true;
    } });
  } else {
    items.push({ label: "Share a link", value: "anyone can open it", run: () => openPublishSheet() });
  }
  items.push({ label: "Send the file", value: "a picture with the app inside", run: (row, label) => { sendCard(app, label); return true; } });
  // One row per organisation that lets this person publish: the app goes
  // up signed, as a candidate, and someone else approves it. The one Studio
  // was opened for (the console's New app page, /app/?org=<slug>) is first.
  const picked = typeof window.krOrgPick === "function" ? window.krOrgPick() : null;
  const ordered = orgs.slice().sort((a, b) => Number(b.slug === picked) - Number(a.slug === picked));
  for (const org of ordered) {
    const name = org.name || org.slug;
    items.push({ label: `Send to ${name} for approval`, value: org.role === "owner" ? "signed by " + name : "signed by " + name + ", approved by a reviewer", run: (row, label) => {
      // In a tab a version can carry a release note (G5): the row opens a
      // line to write one under it, and Send goes from there.
      if (!tauri && !row.dataset.waiting) { if (!row.dataset.open) openOrgNote(app, org, row, label); return true; }
      sendToOrg(app, org, row, label);
      return true;
    } });
  }
  // The third way: a gift file that installs Krate once and then opens the
  // app. Only the krate binary on this computer can make one, so in a tab
  // the row says what does work from here instead of pretending.
  if (!tauri) {
    items.push({ label: "For someone new to Krate", value: "share the link: they get Krate once" });
  } else if (!giftHere()) {
    items.push({ label: "For someone new to Krate", value: "share the link: they get Krate once" });
  } else items.push({ label: "For someone new to Krate", value: "installs once, then opens", run: (row) => {
    if (row.dataset.open) return true;
    row.dataset.open = "1";
    let after = row;
    for (const [os, name] of [giftHere()]) {
      const b = document.createElement("button");
      b.type = "button"; b.setAttribute("role", "menuitem"); b.className = "pop-sub";
      const label = document.createElement("span"); label.textContent = `For a ${name}`;
      b.appendChild(label);
      b.addEventListener("click", (e) => { e.stopPropagation(); makeWrap(app, os, label); });
      after.insertAdjacentElement("afterend", b); after = b;
    }
    return true;
  } });
  if (version && state.session && state.session.builds && version < state.session.builds) {
    items.push({ rule: true });
    items.push({ label: `Sharing v${version}`, value: `newest is v${state.session.builds}` });
  }
  popMenu(anchor || $("barShare"), items);
}

/* The one gift this computer can make with Krate inside (K-951): the engine
 * rides along only for the system it runs on, a Mac (when Krate signed it)
 * or Linux. Windows, and a gift for another system, would send the friend
 * to krate.tech first, which the link already does better. */
function giftHere() {
  const plat = (typeof navigator !== "undefined" && navigator.platform) || "";
  return /mac/i.test(plat) ? ["mac", "Mac"] : /linux/i.test(plat) ? ["linux", "Linux"] : null;
}

/* "Publish to <org>" (IC-958 D): the engine does everything -- this
 * computer's permission to publish (asked for, and approved in the
 * background by an owner's computer), signing as the organisation, the
 * upload, and the release itself when the owner is the only one who can
 * approve. Nothing here says "key". While the organisation has not approved
 * this person yet, the row says who can, and Studio asks again by itself
 * every 20 seconds for ten minutes. */
async function sendToOrg(app, org, row, label, note) {
  const name = org.name || org.slug;
  if (row.dataset.waiting) {
    invoke("open_external", { url: row.dataset.waiting }).catch(() => {});
    return;
  }
  const was = label.textContent;
  label.textContent = `Getting ${app.name || "it"} ready for ${name}…`;
  const value = row.querySelector(".pop-val");
  const said = (sent) => {
    label.textContent = sent.state === "waiting-for-approval" ? `Sent. ${String(sent.words || "").replace(/\.$/, "")}.` : sent.words;
    if (value && value !== label) value.textContent = sent.state === "released" ? "open it" : "see it in the dashboard";
  };
  // The desktop's command takes the file and the organisation; a tab's
  // also takes the app's name and the release note.
  const args = tauri ? { path: app.path, slug: org.slug } : { path: app.path, slug: org.slug, name: app.name || "", note: note || "" };
  try {
    let sent = await invoke("send_to_org", args);
    said(sent);
    if (sent.state === "waiting-for-publisher") {
      toastish(sent.words);
      const until = Date.now() + 10 * 60 * 1000;
      while (sent.state === "waiting-for-publisher" && Date.now() < until) {
        await new Promise((r) => setTimeout(r, 20000));
        sent = await invoke("send_to_org", args);
      }
      said(sent);
    }
    row.dataset.waiting = sent.state === "released" && sent.url ? sent.url : sent.waiting_url;
    if (sent.state === "released") toastish(`${app.name || "It"} is released. Everyone in ${name} can use it now.`);
    else if (sent.state === "waiting-for-approval") toastish(`Sent to ${name}. ${sent.words}.`);
    else toastish(`${sent.words} Publish again once one of them has Krate open.`);
  } catch (err) {
    label.textContent = was;
    toastish(String(err && err.message ? err.message : err || "").replace(/^error:\s*/i, ""));
  }
}

/* The release note, in a tab (G5): a line under the organisation's row of
 * the Send menu, 0-1,000 characters, shown to whoever approves the version
 * and to everyone who opens the release. Enter or Send sends it. */
function openOrgNote(app, org, row, label) {
  row.dataset.open = "1";
  const name = org.name || org.slug;
  const box = document.createElement("div");
  box.className = "pop-note";
  box.addEventListener("click", (e) => e.stopPropagation());
  const input = document.createElement("input");
  input.type = "text";
  input.maxLength = 1000;
  input.placeholder = "What changed (optional)";
  input.setAttribute("aria-label", `A note for whoever approves it in ${name}`);
  const go = document.createElement("button");
  go.type = "button";
  go.className = "btn btn-primary btn-sm";
  go.textContent = "Send";
  go.setAttribute("aria-label", `Send to ${name} for approval`);
  const send = async () => {
    if (go.disabled) return;
    go.disabled = true;
    input.disabled = true;
    await sendToOrg(app, org, row, label, input.value.trim());
    if (row.dataset.waiting) { box.remove(); return; }
    go.disabled = false;
    input.disabled = false;
  };
  go.addEventListener("click", send);
  input.addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); send(); } });
  box.appendChild(input);
  box.appendChild(go);
  row.insertAdjacentElement("afterend", box);
  input.focus();
}

/* ---- start from a spreadsheet (G6) ---------------------------------------
 * A .csv or .xlsx, read in the tab (the bridge's sheet_pick): its columns
 * with their kinds and the first rows on screen, a name and one sentence
 * of what it is for, and who keeps the records -- the person, or one of
 * their organisations as team data. Make starts a normal build from Home
 * whose request holds the columns and a sample of rows; the whole sheet
 * goes with it as the app's asset (an attachment), imported on first run. */
const sheetStart = { summary: null, busy: false };

function sheetSay(text) {
  const note = $("sheetNote");
  if (note) note.textContent = text || "";
}

async function openSheetStart() {
  if (tauri || !$("sheetSheet")) return;
  if (webSignInFirst("")) return;
  sheetStart.summary = null;
  drawSheetStart();
  $("sheetSheet").classList.remove("hidden");
  // Who can keep the records: the person, or an organisation they make
  // apps for. The one Studio was opened for is chosen.
  const orgs = orgTargets.list || await refreshOrgTargets();
  const pick = $("sheetFor");
  if (pick) {
    pick.innerHTML = "";
    const me = document.createElement("option");
    me.value = "";
    me.textContent = "Just me, on my computer";
    pick.appendChild(me);
    const wanted = typeof window.krOrgPick === "function" ? window.krOrgPick() : null;
    for (const org of orgs) {
      const o = document.createElement("option");
      o.value = org.slug;
      o.textContent = `${org.name || org.slug}, as team data`;
      if (org.slug === wanted) o.selected = true;
      pick.appendChild(o);
    }
    $("sheetForRow")?.classList.toggle("hidden", orgs.length === 0);
  }
}

async function chooseSheetFile() {
  if (sheetStart.busy) return;
  sheetStart.busy = true;
  sheetSay("");
  try {
    const got = await invoke("sheet_pick");
    if (got) {
      sheetStart.summary = got;
      if ($("sheetName") && !$("sheetName").value.trim()) $("sheetName").value = got.name || "";
    }
  } catch (err) {
    sheetSay(String(err && err.message ? err.message : err || "").replace(/^error:\s*/i, ""));
  } finally {
    sheetStart.busy = false;
    drawSheetStart();
  }
}

/// The chosen sheet on screen: its columns and kinds over the first rows,
/// in a table that scrolls sideways inside the sheet, never the page.
function drawSheetStart() {
  const s = sheetStart.summary;
  const has = Boolean(s);
  $("sheetFile").textContent = has ? `${s.file} · ${s.rows.toLocaleString()} ${s.rows === 1 ? "row" : "rows"} · ${s.columns.length} ${s.columns.length === 1 ? "column" : "columns"}` : "";
  $("sheetChoose").textContent = has ? "Choose another file" : "Choose a file";
  const tabs = $("sheetTab");
  $("sheetTabRow").classList.toggle("hidden", !has || s.sheets.length < 2);
  if (has && s.sheets.length > 1) {
    tabs.innerHTML = "";
    s.sheets.forEach((n, i) => {
      const o = document.createElement("option");
      o.value = String(i);
      o.textContent = n;
      if (i === s.sheet) o.selected = true;
      tabs.appendChild(o);
    });
  }
  const problem = $("sheetProblem");
  problem.textContent = has && s.problem ? s.problem : "";
  problem.classList.toggle("hidden", !(has && s.problem));
  const grid = $("sheetCols");
  grid.innerHTML = "";
  const usable = has && !s.problem;
  grid.classList.toggle("hidden", !usable);
  $("sheetForm").classList.toggle("hidden", !usable);
  $("sheetMake").disabled = !usable;
  if (!usable) return;
  const table = document.createElement("table");
  table.className = "sheet-table";
  const head = document.createElement("tr");
  for (const c of s.columns) {
    const th = document.createElement("th");
    th.scope = "col";
    const b = document.createElement("b");
    b.textContent = c.name;
    const kind = document.createElement("span");
    kind.className = "sheet-kind";
    kind.textContent = c.type;
    th.appendChild(b);
    th.appendChild(kind);
    head.appendChild(th);
  }
  const thead = document.createElement("thead");
  thead.appendChild(head);
  table.appendChild(thead);
  const body = document.createElement("tbody");
  for (const r of s.sample) {
    const tr = document.createElement("tr");
    for (const v of r) {
      const td = document.createElement("td");
      td.textContent = clip(String(v), 60);
      tr.appendChild(td);
    }
    body.appendChild(tr);
  }
  table.appendChild(body);
  grid.appendChild(table);
  if (s.rows > s.sample.length) {
    const more = document.createElement("p");
    more.className = "sheet-more";
    more.textContent = `and ${(s.rows - s.sample.length).toLocaleString()} more. Every row goes into the app; only these first ones go to the AI.`;
    grid.appendChild(more);
  }
}

async function useSheetTab() {
  try {
    sheetStart.summary = await invoke("sheet_use", { sheet: Number($("sheetTab").value) });
  } catch (err) {
    sheetSay(String(err && err.message ? err.message : err || ""));
  }
  drawSheetStart();
}

async function makeFromSheet() {
  const s = sheetStart.summary;
  if (!s || s.problem || sheetStart.busy) return;
  const name = $("sheetName").value.trim();
  if (!name) { sheetSay("Give the app a name."); $("sheetName").focus(); return; }
  sheetStart.busy = true;
  try {
    const made = await invoke("sheet_request", { name, purpose: $("sheetPurpose").value.trim(), org: $("sheetFor") ? $("sheetFor").value : "" });
    $("sheetSheet").classList.add("hidden");
    // A normal build from Home, with the sheet attached as a file is.
    if (!state.attachments.includes(made.attachment)) state.attachments.push(made.attachment);
    renderAttachments();
    $("homePrompt").value = made.request;
    if (typeof syncSendReady === "function") syncSendReady();
    await startFromHome();
  } catch (err) {
    sheetSay(String(err && err.message ? err.message : err || "").replace(/^error:\s*/i, ""));
  } finally {
    sheetStart.busy = false;
  }
}

(function wireSheetStart() {
  if (tauri || !window.__KRATE_BRIDGE__ || !$("sheetSheet")) return;
  $("homeSheetLine")?.removeAttribute("hidden");
  $("homeSheet")?.addEventListener("click", (e) => { e.preventDefault(); openSheetStart(); });
  $("sheetChoose").addEventListener("click", chooseSheetFile);
  $("sheetTab").addEventListener("change", useSheetTab);
  $("sheetMake").addEventListener("click", makeFromSheet);
  // /app/?start=sheet, from the console's New app page: the sheet opens
  // once, with nothing chosen and nothing sent.
  if (typeof window.krStartSheet === "function" && window.krStartSheet()) setTimeout(openSheetStart, 400);
})();

/* Opened for one organisation (/app/?org=<slug>, from its console's New app
 * page): Home says so, and where the app goes once it is built. */
(async function sayOrgPick() {
  const slug = !tauri && typeof window.krOrgPick === "function" ? window.krOrgPick() : null;
  if (!slug || !$("homeSub")) return;
  const orgs = await refreshOrgTargets();
  const org = orgs.find((o) => o.slug === slug);
  if (org) $("homeSub").textContent = `Describe an app for ${org.name || org.slug}. Once it is built, send it to ${org.name || org.slug} for approval from Share.`;
})();

/* This computer's share for its organisations (IC-958), while Studio is
 * open: on start and every minute. Quiet unless it did something. */
function startOrgSync() {
  if (!tauri) return;
  const once = () => invoke("org_sync").then((lines) => {
    for (const line of lines || []) toastish(line);
  }).catch(() => {});
  setTimeout(once, 5000);
  setInterval(once, 60000);
}

/* krate://org/setup?org=<slug> and krate://org/apps?org=<slug>, from the
 * dashboard (IC-958 B step 5). Setup makes this computer one of the
 * organisation's devices; apps opens Studio's apps. */
async function onOrgLink(link) {
  if (!link || !link.org) return;
  if (link.what === "apps") {
    showView("apps");
    loadAppsPage();
    return;
  }
  toastish(`Setting this computer up for ${link.org}…`);
  try {
    const done = await invoke("org_setup", { slug: link.org });
    toastish(done.words);
    if (done.recovery_code) showRecoveryCode(link.org, done.recovery_code);
  } catch (err) {
    toastish(String(err && err.message ? err.message : err || ""));
  }
}

/* The recovery code, shown once, with Copy: what brings the organisation's
 * keys back if every computer and browser that holds them is lost. */
function showRecoveryCode(org, code) {
  const box = document.createElement("div");
  box.className = "recovery-once";
  box.setAttribute("role", "dialog");
  box.setAttribute("aria-label", `${org}'s recovery code`);
  box.style.cssText = "position:fixed;right:16px;bottom:16px;max-width:360px;padding:16px;border-radius:12px;background:var(--surface,#fff);color:var(--text,#111);box-shadow:0 8px 30px rgba(0,0,0,.25);z-index:9999";
  const title = document.createElement("b");
  title.textContent = `${org}'s recovery code`;
  const p = document.createElement("p");
  p.textContent = "Shown once. Keep it where your company keeps passwords: with it, an owner gets the organisation back on a new computer.";
  const codeEl = document.createElement("code");
  codeEl.textContent = code;
  const copy = document.createElement("button");
  copy.type = "button";
  copy.textContent = "Copy";
  copy.addEventListener("click", () => navigator.clipboard.writeText(code).then(() => { copy.textContent = "Copied"; }).catch(() => {}));
  const done = document.createElement("button");
  done.type = "button";
  done.textContent = "I kept it";
  done.addEventListener("click", () => box.remove());
  box.append(title, p, codeEl, copy, done);
  document.body.appendChild(box);
}

async function sendCard(app, label) {
  const was = label.textContent;
  label.textContent = "Photographing your app…";
  try {
    const cardPath = await invoke("make_card", { path: app.path });
    const name = cardPath.split(/[\\/]/).pop();
    // The file in their hand: the OS share sheet with the card, so AirDrop,
    // Mail and Messages are one tap away. Where the sheet is not available,
    // the Finder reveal is the honest fallback.
    try {
      await invoke("share_file", { path: cardPath });
      label.textContent = `${name} · pick where it goes`;
    } catch (e) {
      label.textContent = `${name} · in the folder that opened`;
      try { await invoke("reveal", { path: cardPath }); } catch (e2) {}
    }
  } catch (err) {
    label.textContent = plainWords(err);
    setTimeout(() => { label.textContent = was; }, 2500);
  }
}

async function makeWrap(app, os, label) {
  const was = label.textContent;
  label.textContent = "Making it…";
  try {
    const wrapPath = await invoke("make_wrap", { path: app.path, target: os });
    const name = wrapPath.split(/[\\/]/).pop();
    // The Mac gift is one disk image: an opener Apple has notarized, the app
    // and the player it installs. A folder only when no image could be made.
    // The player rides inside a Mac gift, and inside a Linux gift made on
    // Linux. Anything else still sends the friend to krate.tech first, and
    // says so rather than promising an install it cannot do.
    // In a tab the build service (Linux) makes the gift, so Linux carries it too.
    const here = giftHere();
    const carries = !tauri ? (os === "mac" || os === "linux") : !!here && here[0] === os;
    label.textContent = os === "mac" && !/\.(dmg|zip)$/i.test(name) ? `${name} · send the whole folder`
      : carries ? `${name} · send this one file, Krate comes with it`
      : `${name} · your friend gets Krate from krate.tech first`;
    // In a tab the gift arrived as a download; there is no folder to show.
    if (tauri) try { await invoke("reveal", { path: wrapPath }); } catch (e) {}
  } catch (err) {
    label.textContent = plainWords(err);
    setTimeout(() => { label.textContent = was; }, 2500);
  }
}

/* ---- an app's versions (IC-976) ---------------------------------------
 * Publishing the same app again is its next version, behind one link: the
 * link people already have opens the update. Studio asks the hub, before
 * anything goes up, whether this person has published this app (by the id
 * in its manifest), so the publish control can say "Publish update (v3)"
 * and Details can list the versions with a way to make an older one
 * current again. Only the publisher is ever answered with the list.
 *
 * `app_versions` answers the hub's view with `this_version` (which version
 * this very file is, null when it is not published yet) and `next` (the
 * number a publish would make it), or null: not published, or signed out. */
const appVersions = { byPath: new Map() };

/* Kept per file for a minute, so Share and Details open at once. */
function versionsOf(app, force) {
  if (!app || !app.path) return Promise.resolve(null);
  if (!tauri && !window.__KRATE_BRIDGE__) return Promise.resolve(null);
  const kept = appVersions.byPath.get(app.path);
  if (!force && kept && Date.now() - kept.at < 60 * 1000) return kept.ask;
  const ask = invoke("app_versions", { path: app.path })
    .then((v) => (v && v.id && v.url ? v : null))
    .catch(() => null);
  appVersions.byPath.set(app.path, { at: Date.now(), ask });
  return ask;
}
function forgetVersions(app) {
  if (app && app.path) appVersions.byPath.delete(app.path);
}

/* What the publish control says for this file: a first publish, an update
 * to the next version, or this exact build already published. */
function publishPlan(line) {
  if (!line) return { update: false, label: "Publish", sub: "" };
  if (line.this_version) {
    return {
      update: false, same: true, n: line.this_version, url: line.url,
      label: "Publish",
      sub: `This build is v${line.this_version}, already at your link.`,
    };
  }
  const n = Number(line.next) || (Number(line.versions) || 0) + 1;
  return {
    update: true, n, url: line.url, current: line.current,
    label: `Publish update (v${n})`,
    sub: `Your link stays the same. Everyone who has it gets v${n}.`,
  };
}

/* The hub's answer to a publish, whichever engine gave it: an older one
 * answered with the link alone. */
function publishAnswer(out) {
  if (typeof out === "string") return { url: out, version: null, updated: false };
  return {
    url: (out && out.url) || "",
    version: out && Number.isFinite(out.version) ? out.version : null,
    updated: Boolean(out && out.updated),
    version_url: (out && out.version_url) || null,
  };
}

/* Said once a publish lands. */
function publishedWords(out) {
  if (out && out.updated && out.version) {
    return `Updated to v${out.version}. Everyone with the link now gets it. The link is copied.`;
  }
  return "Link copied. It's under Share whenever you need it.";
}

function versionWhen(at) {
  const d = new Date((Number(at) || 0) * 1000);
  if (!at || Number.isNaN(d.getTime())) return "";
  const now = new Date();
  const opts = { day: "numeric", month: "short" };
  if (d.getFullYear() !== now.getFullYear()) opts.year = "numeric";
  return d.toLocaleDateString(undefined, opts) + ", " + d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
}
function versionSize(bytes) {
  const n = Number(bytes) || 0;
  if (!n) return "";
  return n < 1024 * 1024 ? `${Math.max(1, Math.round(n / 1024))} KB` : `${(n / (1024 * 1024)).toFixed(1)} MB`;
}

/* The versions list: newest first, each with its number, when, its size,
 * the current one marked, a link that opens that version alone, and Make
 * current with one line saying what it does before it does it. `onChange`
 * hears the hub's new view after a version is made current. */
function renderVersions(host, line, onChange) {
  host.replaceChildren();
  if (!line || !Array.isArray(line.history) || !line.history.length) { host.hidden = true; return; }
  host.hidden = false;
  const el = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text !== undefined) e.textContent = text; return e; };
  const head = el("div", "vers-head");
  head.appendChild(el("p", "vers-title", "Versions"));
  head.appendChild(el("p", "vers-sub", `Your link opens v${line.current}. Only you see this list.`));
  host.appendChild(head);
  const list = el("ol", "vers-list");
  const rows = line.history.slice().sort((a, b) => b.n - a.n);
  for (const v of rows) {
    const li = el("li", "vers-row" + (v.current ? " on" : ""));
    li.dataset.n = String(v.n);
    const top = el("div", "vers-top");
    top.appendChild(el("b", "vers-n", `v${v.n}`));
    // When and how big first, so the dates line up down the list; the
    // marks follow them.
    top.appendChild(el("span", "vers-meta", [versionWhen(v.at), versionSize(v.size)].filter(Boolean).join(" · ")));
    if (v.current) top.appendChild(el("span", "vers-pill", "Current"));
    if (line.this_version === v.n) top.appendChild(el("span", "vers-pill ghost", "This build"));
    const acts = el("span", "vers-acts");
    const open = el("button", "dt2-link", "Open");
    open.type = "button";
    open.title = v.url;
    open.setAttribute("aria-label", `Open v${v.n} on its own`);
    open.addEventListener("click", () => invoke("open_external", { url: v.url }).catch(() => {}));
    acts.appendChild(open);
    if (!v.current) {
      const make = el("button", "dt2-link", "Make current");
      make.type = "button";
      make.addEventListener("click", () => askMakeCurrent(li, line, v, onChange));
      acts.appendChild(make);
    }
    top.appendChild(acts);
    li.appendChild(top);
    list.appendChild(li);
  }
  host.appendChild(list);
}

/* One line saying what Make current does, and the press that does it. */
function askMakeCurrent(li, line, v, onChange) {
  const old = li.querySelector(".vers-ask");
  if (old) { old.remove(); return; }
  const ask = document.createElement("div");
  ask.className = "vers-ask";
  const say = document.createElement("p");
  say.textContent = `Everyone with the link gets v${v.n} again.`;
  const go = document.createElement("button");
  go.type = "button"; go.className = "btn btn-sm vers-go"; go.textContent = `Make v${v.n} current`;
  const no = document.createElement("button");
  no.type = "button"; no.className = "btn btn-sm ghost vers-no"; no.textContent = "Cancel";
  no.addEventListener("click", () => ask.remove());
  go.addEventListener("click", async () => {
    if (go.disabled) return;
    go.disabled = true; no.disabled = true; go.textContent = "Switching…";
    try {
      const view = await invoke("app_make_current", { line: line.id, version: v.n });
      const next = { ...line, ...(view || {}), this_version: line.this_version, next: line.next };
      toastish(`v${v.n} is current. Everyone with the link gets it.`);
      if (onChange) onChange(next);
    } catch (err) {
      say.textContent = clip(String(err && err.message ? err.message : err || "That did not work just now."), 200);
      say.className = "vers-err";
      go.disabled = false; no.disabled = false; go.textContent = `Make v${v.n} current`;
    }
  });
  const btns = document.createElement("span");
  btns.className = "vers-btns";
  btns.append(go, no);
  ask.append(say, btns);
  li.appendChild(ask);
}
/* ---- end of an app's versions ---- */

/* ---- the publish screen (IC-1015) ----------------------------------------
 *
 * One layout for every door: the app's card as people will see it, then the
 * declaration -- who it's for, its category, what it does with a person's
 * data. Every word, the shelves and the one table from a permission to its
 * data line are publish-screen.json, the same file the CLI prints from
 * (crates/bundle/src/publish-screen.json; a test holds the two equal). The
 * answers are prefilled: by Krate's AI for an app it made (listing.toml,
 * carried in the bundle), from the app's permissions for one made by hand.
 * A blank says "needs your answer", and Publish waits until there are none.
 */
const decl = { screen: null, asked: null, age: {}, source: "prefilled", ready: null };
function loadPublishScreen() {
  if (decl.screen) return Promise.resolve(decl.screen);
  if (!decl.asked) {
    decl.asked = fetch("publish-screen.json")
      .then((r) => (r.ok ? r.json() : Promise.reject(new Error(String(r.status)))))
      .then((screen) => (decl.screen = screen))
      .catch((err) => { decl.asked = null; throw err; });
  }
  return decl.asked;
}
function declRating(age) {
  const s = decl.screen;
  if (!s || !s.questions.every((q) => typeof age[q.key] === "boolean")) return "";
  const hit = s.ratings.find(([key]) => age[key] === true);
  return hit ? hit[1] : s.rating_none;
}
/* "a", "a and b", "a, b and c". */
function andWords(list) {
  return list.length < 2 ? list.join("") : `${list.slice(0, -1).join(", ")} and ${list[list.length - 1]}`;
}
function declMissing() {
  const s = decl.screen;
  if (!s) return ["the questions, which did not load"];
  const left = [];
  if (!$("pubName").value.trim()) left.push("a name");
  if (!$("pubDesc").value.trim()) left.push(s.summary.words.toLowerCase());
  for (const q of s.questions) if (typeof decl.age[q.key] !== "boolean") left.push(q.words.toLowerCase());
  if (!$("pubCategory").value) left.push(s.category.title.toLowerCase());
  return left;
}
function blankTag(el, blank) {
  el.textContent = decl.screen ? decl.screen.blank : "";
  el.classList.toggle("hidden", !blank);
}
function renderQuestions() {
  const s = decl.screen;
  const box = $("pubAgeQs");
  box.textContent = "";
  for (const q of s.questions) {
    const answered = typeof decl.age[q.key] === "boolean";
    const row = document.createElement("div");
    row.className = "pub-q" + (answered ? "" : " is-blank");
    const text = document.createElement("div");
    text.className = "pub-q-text";
    const words = document.createElement("span");
    words.className = "pub-q-words";
    words.id = `pubQ-${q.key}`;
    words.textContent = q.words;
    const hint = document.createElement("span");
    hint.className = "pub-q-hint";
    hint.textContent = q.hint;
    text.append(words, hint);
    if (!answered) {
      const tag = document.createElement("span");
      tag.className = "pub-blank";
      tag.textContent = s.blank;
      text.append(tag);
    }
    const seg = document.createElement("span");
    seg.className = "pub-seg";
    seg.setAttribute("role", "group");
    seg.setAttribute("aria-labelledby", words.id);
    for (const [value, label] of [[true, "Yes"], [false, "No"]]) {
      const b = document.createElement("button");
      b.type = "button";
      b.textContent = label;
      b.setAttribute("aria-pressed", String(decl.age[q.key] === value));
      b.addEventListener("click", () => { decl.age[q.key] = value; renderDecl(); });
      seg.appendChild(b);
    }
    row.append(text, seg);
    box.appendChild(row);
  }
}
function dataLines() {
  return [...$("pubData").querySelectorAll("textarea")].map((i) => i.value.trim()).filter(Boolean).slice(0, 12);
}
/* A line of text that wraps and grows with what it holds, never a
 * newline: the card's one line and each data line. */
function growLine(el) {
  el.value = el.value.replace(/\s*\n\s*/g, " ");
  el.style.height = "auto";
  if (el.scrollHeight) el.style.height = `${el.scrollHeight}px`;
}
function addDataLine(text, focus) {
  const li = document.createElement("li");
  const input = document.createElement("textarea");
  input.rows = 1;
  input.maxLength = 160;
  input.addEventListener("input", () => growLine(input));
  input.spellcheck = false;
  input.value = text || "";
  input.setAttribute("aria-label", "What it does with your data");
  const x = document.createElement("button");
  x.type = "button";
  x.className = "pub-data-x";
  x.setAttribute("aria-label", "Remove this line");
  x.textContent = "×";
  x.addEventListener("click", () => { li.remove(); paintDataNone(); });
  li.append(input, x);
  $("pubData").appendChild(li);
  growLine(input);
  paintDataNone();
  if (focus) input.focus();
}
function paintDataNone() {
  const none = !$("pubData").children.length;
  $("pubDataNone").classList.toggle("hidden", !none);
  $("pubDataAdd").disabled = $("pubData").children.length >= 12;
}
/* Where the card is shown, said on the card. */
function paintWhere() {
  const s = decl.screen;
  if (!s) return;
  const rating = declRating(decl.age);
  const listed = $("pubListed").checked;
  $("pubWhere").textContent = !listed ? s.card.link_only
    : rating ? `${s.card.listed}, rated ${rating}` : s.card.not_yet;
}
function paintMonogram() {
  const name = $("pubName").value.trim();
  $("pubIconNone").textContent = (name.match(/[\p{L}\p{N}]/u) || ["K"])[0].toUpperCase();
}
function renderDecl() {
  const s = decl.screen;
  if (!s) return;
  $("pubCardTitle").textContent = s.card.title;
  $("pubOwner").textContent = decl.source === "app" ? s.owner_ai : s.owner_hand;
  $("pubWhoTitle").textContent = s.who.title;
  $("pubWhoHint").textContent = s.who.hint;
  $("pubCatTitle").textContent = s.category.title;
  $("pubCatHint").textContent = s.category.hint;
  $("pubDataTitle").textContent = s.data_title;
  $("pubDataHint").textContent = s.data_hint;
  $("pubDataNone").textContent = s.data_none;
  const sel = $("pubCategory");
  if (sel.options.length !== s.categories.length + 1) {
    const keep = sel.value;
    sel.textContent = "";
    const pick = new Option(s.category.pick, "");
    pick.disabled = true;
    sel.add(pick);
    for (const [id, words] of s.categories) sel.add(new Option(words, id));
    sel.value = keep;
  }
  renderQuestions();
  const rating = declRating(decl.age);
  $("pubAge").textContent = rating;
  $("pubAge").classList.toggle("hidden", !rating);
  blankTag($("pubCatBlank"), !sel.value);
  sel.classList.toggle("is-blank", !sel.value);
  blankTag($("pubDescBlank"), !$("pubDesc").value.trim());
  paintWhere();
  paintMonogram();
  paintPublishReady();
}
/* Publish waits for every answer, and says which are left. */
function paintPublishReady() {
  const go = $("pubGo");
  if (go.dataset.busy) return;
  const left = declMissing();
  go.disabled = left.length > 0;
  $("pubMissing").textContent = left.length && decl.screen
    ? decl.screen.missing.replace("{what}", andWords(left))
    : left.length ? "The publish questions did not load. Close this and open it again." : "";
}
/* The declaration in one line, for a door that shows less than the sheet:
 * "Rated 13+, Games, 3 lines about your data. Check the answers". */
function declSummaryWords() {
  const s = decl.screen;
  if (!s) return "";
  const left = declMissing().filter((w) => w !== "a name");
  if (left.length) return s.missing.replace("{what}", andWords(left));
  const shelf = (s.categories.find(([id]) => id === $("pubCategory").value) || [])[1] || "";
  const n = dataLines().length;
  const data = n ? `${n} ${n === 1 ? "line" : "lines"} about your data` : s.data_none.replace(/\.$/, "").replace(/^./, (c) => c.toLowerCase());
  return `Rated ${declRating(decl.age)}, ${shelf}, ${data}. Check the answers`;
}
function declarationFromSheet() {
  const out = { v: 1, age: { ...decl.age }, data: dataLines() };
  const category = $("pubCategory").value;
  if (category) out.category = category;
  const summary = $("pubDesc").value.trim();
  if (summary) out.summary = summary.slice(0, 140);
  return out;
}
async function fillDeclaration(app) {
  decl.age = {};
  decl.source = "prefilled";
  $("pubCategory").value = "";
  $("pubData").textContent = "";
  let got = null;
  try {
    [, got] = await Promise.all([loadPublishScreen(), invoke("publish_declaration", { path: app.path })]);
  } catch (err) {
    invoke("dbg_log", { line: "declaration: " + clip(err, 300) }).catch(() => {});
    try { await loadPublishScreen(); } catch (e) {}
  }
  const l = (got && got.listing) || {};
  decl.age = { ...(l.age || {}) };
  decl.source = got && got.source === "app" ? "app" : (got && !got.source && l.category ? "app" : "prefilled");
  renderDecl();
  if (l.category) $("pubCategory").value = l.category;
  for (const line of Array.isArray(l.data) ? l.data : []) addDataLine(line);
  paintDataNone();
  // The AI's own one line wins over the plan's first sentence.
  if (l.summary) $("pubDesc").value = clip(l.summary, 140);
  renderDecl();
  for (const el of $("publishSheet").querySelectorAll("#pubDesc, .pub-data textarea")) growLine(el);
}
$("pubCategory").addEventListener("change", renderDecl);
$("pubDataAdd").addEventListener("click", () => addDataLine("", true));
for (const id of ["pubName", "pubDesc"]) $(id).addEventListener("input", renderDecl);
$("pubDesc").addEventListener("input", () => growLine($("pubDesc")));
// Grown once the sheet is on screen (a hidden textarea measures nothing),
// and again whenever the window changes width, which rewraps every line.
function regrowPublishLines() {
  if ($("publishSheet").classList.contains("hidden")) return;
  // Reading scrollHeight lays the sheet out, so this needs no frame wait
  // (a frame never comes while the window is in the background).
  for (const el of $("publishSheet").querySelectorAll("#pubDesc, .pub-data textarea")) growLine(el);
}
new MutationObserver(regrowPublishLines).observe($("publishSheet"), { attributes: true, attributeFilter: ["class"] });
// The sheet's own width, not the window's: it narrows with the window, a
// split view or a zoom, and a resize event does not come for all of them.
if (window.ResizeObserver) {
  let lastW = 0;
  new ResizeObserver(([entry]) => {
    const w = Math.round(entry.contentRect.width);
    if (w && w !== lastW) { lastW = w; regrowPublishLines(); }
  }).observe(document.querySelector(".sheet-publish"));
} else {
  window.addEventListener("resize", regrowPublishLines);
}
$("pubListed").addEventListener("change", paintWhere);

function openPublishSheet() {
  const app = currentApp();
  if (!app) return;
  pubState.shotPath = null;
  pubState.iconPath = null;
  $("pubName").value = (app.name || "").replace(/\.krate$/, "").replace(/-/g, " ")
    .replace(/\b\w/g, (c) => c.toUpperCase());
  // The description is what the app IS, not what somebody typed to get it.
  //
  // This prefilled the person's raw prompt, so the public gallery filled
  // with instructions to a builder: "make a weather app", "make a app
  // which plays like a chess ame" -- typo and all -- shown to strangers
  // as though it described the software. Three of the four people who
  // have published to the hub have a card like that (K-850).
  //
  // The AI already writes the right sentence: the plan it agreed to,
  // "Here's what I'll build: ...", is a description of the finished thing
  // in the third person. Prefer it, fall back to the request when there
  // is no plan (a starter build, a session replayed from an old file),
  // because a prompt is better than an empty box.
  const said = (body) => String(body || "").replace(/\s+/g, " ").trim();
  const planMsg = [...state.session.messages]
    .reverse()
    .find((m) => m.who === "KRATE" && /^Here's what I'll build:/i.test(said(m.body)));
  const firstAsk = said((state.session.messages.find((m) => m.who === "YOU") || {}).body);
  const fromPlan = planMsg
    ? said(planMsg.body)
        .replace(/^Here's what I'll build:\s*/i, "")
        // The plan ends with the permissions it needs, which the app's own
        // page already lists beside the download. Not description.
        .replace(/\s*(From you it needs|It will ask your permission to):.*$/i, "")
        .trim()
    : "";
  // One sentence, not the whole plan: this is a card in a gallery.
  const firstSentence = fromPlan.split(/(?<=[.!?])\s+/)[0] || fromPlan;
  $("pubDesc").value = clip(firstSentence || firstAsk, 140);
  pubState.declReady = fillDeclaration(app);
  const shotImg = $("pubShotImg");
  const noShot = () => {
    shotImg.classList.add("hidden");
    shotImg.removeAttribute("src");
    $("pubShotNone").classList.remove("hidden");
  };
  if (app.shot) {
    // "No screenshot" is already designed for; a broken frame is not. Wait
    // for the picture to decode before claiming there is one (K-225).
    const probe = new Image();
    probe.onload = () => {
      if (!probe.naturalWidth) return;
      shotImg.src = app.shot;
      shotImg.classList.remove("hidden");
      $("pubShotNone").classList.add("hidden");
    };
    probe.onerror = noShot;
    probe.src = app.shot;
    noShot();          // until it arrives
  } else {
    noShot();
  }
  // The icon the app wears, which the hub takes from the file itself
  // (IC-1017): the AI's drawing, the maker's picture, or the Krate icon.
  paintPublishIcon();
  $("pubNote").textContent = "";
  delete $("pubGo").dataset.busy;
  $("pubGo").textContent = "Publish";
  paintPublishReady();
  paintPublishPlan(app);
  $("publishSheet").classList.remove("hidden");
}

async function pickPublishImage(kind) {
  const title = kind === "shot" ? "Choose a screenshot (PNG)" : "Choose a logo (PNG)";
  let path;
  try {
    path = await invoke("pick_image", { title });
  } catch (err) {
    $("pubNote").textContent = `${kind === "shot" ? "That screenshot" : "That logo"} could not be used: ${String(err && err.message ? err.message : err).replace(/^error:\s*/i, "")}`;
    return;
  }
  if (!path) return;
  try {
    const data = await invoke("read_image", { path });
    if (kind === "shot") {
      pubState.shotPath = path;
      $("pubShotImg").src = data;
      $("pubShotImg").classList.remove("hidden");
      $("pubShotNone").classList.add("hidden");
    } else {
      pubState.iconPath = path;
      $("pubIconImg").src = data;
      $("pubIconImg").classList.remove("hidden");
      $("pubIconNone").classList.add("hidden");
    }
    $("pubNote").textContent = "";
  } catch (err) {
    $("pubNote").textContent = `${kind === "shot" ? "That screenshot" : "That logo"} could not be used: ${String(err && err.message ? err.message : err).replace(/^error:\s*/i, "")}`;
  }
}

/* The sign-in step inside the publish sheet: the form steps aside, one
 * button does the browser round trip, and the publish resumes by itself
 * the moment the account lands. The code path stays as the fallback. */
function showPubSignin(why) {
  state.loginSurface = "publish";
  $("pubForm").classList.add("hidden");
  $("pubSignin").classList.remove("hidden");
  $("pubCodeWrap").classList.add("hidden");
  $("pubSigninErr").classList.add("hidden");
  if (why) $("pubSigninWhy").textContent = why;
  delete $("pubGo").dataset.busy;
  $("pubGo").textContent = pubGoLabel();
  paintPublishReady();
}
function pubSigninDone() {
  state.loginSurface = "gate";
  clearInterval(state.pubSigninPoll);
  $("pubSignin").classList.add("hidden");
  $("pubForm").classList.remove("hidden");
  // Only while the sheet is still open: a sign-in that lands after the
  // person closed the sheet must not publish an app they walked away from
  // (K-971).
  if ($("publishSheet").classList.contains("hidden")) return;
  publishFromSheet();
}
function onPublishLoginStep(step) {
  if (step.step === "code") {
    $("pubCodeWrap").classList.remove("hidden");
    $("pubCodeValue").textContent = step.code;
    $("pubCodeValue").onclick = async () => {
      try { await navigator.clipboard.writeText(step.code); } catch {}
    };
    $("pubCodeUrl").textContent = step.url;
  } else if (step.step === "done" || step.step === "adopted") {
    if (step.login) {
      state.account = { signed_in: true, login: step.login, name: step.name, avatar_url: step.avatar_url };
    }
    pubSigninDone();
  } else if (step.step === "error" || step.step === "handoff-failed") {
    $("pubSigninErr").textContent = step.step === "handoff-failed" ? HANDOFF_FAILED : signInWords(step.why || step);
    $("pubSigninErr").classList.remove("hidden");
  }
}
$("pubSigninGo").addEventListener("click", () => {
  state.loginSurface = "publish";
  beginBrowserSignIn().catch(() => {});
  // The browser hand-off lands as a login-step event; polling is the net
  // under it, and also catches an approval finished in another window.
  clearInterval(state.pubSigninPoll);
  state.pubSigninPoll = setInterval(async () => {
    if ($("pubSignin").classList.contains("hidden")) { clearInterval(state.pubSigninPoll); return; }
    try {
      const a = await invoke("account_status");
      if (a && a.signed_in) { state.account = a; pubSigninDone(); }
    } catch {}
  }, 3000);
});
$("pubSigninCode").addEventListener("click", () => {
  state.loginSurface = "publish";
  invoke("account_login").catch((err) => {
    $("pubSigninErr").textContent = signInWords(err);
    $("pubSigninErr").classList.remove("hidden");
  });
});

async function publishFromSheet() {
  const app = currentApp();
  if (!app) return;
  // The answers first: every blank is the maker's to fill, so a publish
  // with one left shows the sheet with it marked instead of going out.
  window.__krPubNeeds = false;
  try { await pubState.declReady; } catch (e) {}
  if (declMissing().length) {
    window.__krPubNeeds = true;
    paintPublishReady();
    $("publishSheet").classList.remove("hidden");
    return;
  }
  // Publishing needs an account; find out BEFORE the engine does. The
  // engine behind a pipe cannot show anyone a code.
  if (!(state.account && state.account.signed_in)) {
    let ok = false;
    try {
      const a = await invoke("account_status");
      if (a && a.signed_in) { state.account = a; ok = true; }
    } catch {}
    if (!ok) { showPubSignin(); return; }
  }
  $("pubGo").disabled = true;
  $("pubGo").dataset.busy = "1";
  $("pubGo").textContent = pubState.plan && pubState.plan.update ? "Updating…" : "Publishing…";
  $("pubNote").textContent = "";
  try {
    const out = publishAnswer(await invoke("publish", {
      path: app.path,
      description: $("pubDesc").value.trim(),
      name: $("pubName").value.trim(),
      shot: pubState.shotPath,
      icon: pubState.iconPath,
      unlisted: !$("pubListed").checked,
      listing: declarationFromSheet(),
    }));
    const url = out.url;
    if (!url) throw new Error("published, but no link came back");
    // The link to share is the app's own (IC-976): it opens whichever
    // version is current, so the link sent today opens tomorrow's update.
    state.session.result.share_url = url;
    if (out.version) state.session.result.published_version = out.version;
    // In the gallery once it was published listed. A later link-only share
    // does not take it off the shelf (the hub keeps an updated listed app
    // listed), so this is never turned back to false.
    if ($("pubListed").checked) state.session.result.listed = true;
    state.lastPublish = out;
    delete $("pubGo").dataset.busy;
    forgetVersions(app);
    $("publishSheet").classList.add("hidden");
    // Copied at once; it stays one press away under Share.
    try { await navigator.clipboard.writeText(url); } catch (e) {}
    toastish(publishedWords(out));
    persist();
  } catch (err) {
    // The raw engine words go to the log even when the sheet shows plainer
    // ones -- a failure nobody can read back is a failure twice. (K-210)
    invoke("dbg_log", { line: "publish failed: " + clip(err, 600) }).catch(() => {});
    // A revoked or expired sign-in comes back as words about signing in.
    // That is one click away from fixed, so offer the click, not prose.
    if (/sign.?in|signed in|not signed/i.test(String(err))) {
      showPubSignin("Your sign-in expired. Sign in once more and the publish finishes by itself.");
      return;
    }
    $("pubNote").textContent = publishWords(err);
    delete $("pubGo").dataset.busy;
    $("pubGo").textContent = pubGoLabel();
    paintPublishReady();
  }
}

/* ---- settings --------------------------------------------------------- */

async function openSettings() {
  $("outDirValue").textContent = state.outDir;
  $("settingsSheet").classList.remove("hidden");
}

/* Two buttons that opened one sheet is two buttons too many. The account is
 * about who you are; settings is about where things go. */
function openAccount() {
  const a = state.account || {};
  $("accountName").textContent = a.name || a.login || "Signed in";
  $("accountLogin").textContent = a.login ? "@" + a.login : "";
  // No initial to fall back to in this sheet, so the image simply stays
  // hidden unless it really loads -- better a name with no photo than a
  // broken box beside it.
  setAvatar($("accountAvatar"), null, a.avatar_url);
  $("accountSheet").classList.remove("hidden");
}


/* ---- the rotating word ------------------------------------------------ */

/* krate.tech's own hero: the word swaps, letters leaving upward and
 * arriving from below with a blur, 40ms apart. Copied to the same numbers
 * so the app and the site read as one product. */
const ROT_WORDS = ["keep", "send", "run", "trust"];

function startRotator() {
  const el = $("rotWord");
  if (!el) return;
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  let wi = 0;
  const setWord = (word, entering) => {
    el.innerHTML = "";
    word.split("").forEach((ch, i) => {
      const sp = document.createElement("span");
      sp.textContent = ch;
      sp.style.transition = "opacity .3s ease, transform .3s ease, filter .3s ease";
      sp.style.transitionDelay = i * 40 + "ms";
      if (entering) {
        sp.style.opacity = "0";
        sp.style.transform = "translateY(14px)";
        sp.style.filter = "blur(4px)";
        // A timeout, not a double rAF. The word sits inside a .reveal block
        // that starts hidden, and rAF callbacks for an offscreen/hidden
        // subtree do not reliably fire -- the letters stayed at opacity 0
        // with the entering styles applied and the word was invisible.
        // A timer always runs.
        setTimeout(() => {
          sp.style.opacity = "1";
          sp.style.transform = "none";
          sp.style.filter = "none";
        }, 20);
      }
      el.appendChild(sp);
    });
  };
  // The first word never animates in: it is already on screen when the
  // page reveals, and a first paint at opacity 0 is just an invisible
  // headline.
  setWord(ROT_WORDS[0], false);
  paintFlow(el);
  setInterval(() => {
    [...el.children].forEach((sp, i) => {
      sp.style.transitionDelay = i * 40 + "ms";
      sp.style.opacity = "0";
      sp.style.transform = "translateY(-14px)";
      sp.style.filter = "blur(4px)";
    });
    setTimeout(() => {
      wi = (wi + 1) % ROT_WORDS.length;
      setWord(ROT_WORDS[wi], true);
      paintFlow(el);
    }, 380);
  }, 3200);
}

/* Give every letter the same gradient, offset by where it sits in the word.
 *
 * A background clipped to text does not reach child elements, so each letter
 * must paint its own -- but if each paints a full colour ramp the word shows
 * one gradient PER CHARACTER, which is what "trust" looked like: five
 * separate runs instead of one flowing through it.
 *
 * Sizing the gradient to the whole word and shifting each letter's origin by
 * its own left offset makes the letters sample one continuous ramp. The tile
 * is two word-widths so the animation can travel exactly one tile and loop
 * with no seam.
 */
function paintFlow(word) {
  // Each letter is a window onto one word-wide gradient: measure where the
  // letter sits and how wide the word is, and hand both to the CSS as
  // custom properties. Measured from rects, so the enter/leave transforms
  // (translateY only) never skew the numbers. If the view is hidden the
  // rects are zero -- harmless, because every word change measures again.
  const base = word.getBoundingClientRect();
  if (!base.width) return;
  for (const sp of word.children) {
    const r = sp.getBoundingClientRect();
    sp.style.setProperty("--off", r.left - base.left + "px");
    sp.style.setProperty("--ww", Math.max(base.width, 60) + "px");
  }
}

/* ---- drag to resize the rail ------------------------------------------ */

/* How much room the conversation deserves against the app is a preference,
 * not a constant. Someone reading a long thread wants a wide rail; someone
 * watching a build wants a wide stage. The width persists. */
function setupDivider() {
  const divider = $("divider");
  const rail = document.querySelector(".rail");
  if (!divider || !rail) return;
  const set = (w) => rail.style.setProperty("--rail-w", w + "px");

  const saved = Number(lsGet("krate.railWidth2") || 0);
  if (saved >= 300 && saved <= 760) set(saved);

  // Double-click restores the default split: a person who drags the rail
  // to an unusable width needs a way back that is not "guess a number".
  divider.addEventListener("dblclick", () => {
    rail.style.removeProperty("--rail-w");
    lsSet("krate.railWidth2", "");
  });

  divider.addEventListener("mousedown", (e) => {
    e.preventDefault();
    document.body.classList.add("resizing");
    divider.classList.add("dragging");
    // From the rail's own left edge. This used the pointer's distance from
    // the window's edge, so with the sidebar open the rail jumped wider by
    // the sidebar's whole width on the first pixel of a drag.
    const left = rail.getBoundingClientRect().left;
    let w = rail.getBoundingClientRect().width;
    const move = (ev) => {
      // Bounded: narrower than 300 cannot hold the prompt bar's controls,
      // and wider than 760 leaves the app no room.
      w = Math.round(Math.max(300, Math.min(760, ev.clientX - left)));
      set(w);
    };
    const up = () => {
      document.body.classList.remove("resizing");
      divider.classList.remove("dragging");
      document.removeEventListener("mousemove", move);
      document.removeEventListener("mouseup", up);
      lsSet("krate.railWidth2", String(w));
    };
    document.addEventListener("mousemove", move);
    document.addEventListener("mouseup", up);
  });
}

/* ---- Build or Plan, chosen in the prompt bar ----------------------------
 *
 * Build: a question or two when the answer would change the app, a plan,
 * then the app. Plan: a plan and nothing else -- no build, no file.
 *
 * Plan is a promise, so it is kept where a new build starts (buildNow, and
 * the web bridge's create_app), not only by the switch. The switch sits in
 * every prompt bar, on the desktop and in a tab, and the choice is
 * remembered under the key the web used first so nobody's setting resets. */
const COMPOSER_MODE_KEY = "krate_web_mode";
function composerMode() {
  return lsGet(COMPOSER_MODE_KEY) === "plan" ? "plan" : "build";
}
function setComposerMode(mode) {
  lsSet(COMPOSER_MODE_KEY, mode === "plan" ? "plan" : "build");
  paintModes();
}
window.setWebMode = setComposerMode;

/* What the engine found, in two questions the buttons depend on. The
 * engine's sentence is the contract: "not signed in" for a sign-out,
 * "usage limit" for a spent plan (K-943). */
function aiSignedOut(a) {
  return /not signed in/i.test(String((a && a.detail) || ""));
}
function aiLimited(a) {
  return /usage limit/i.test(String((a && a.detail) || ""));
}

function paintModes() {
  const mode = composerMode();
  document.querySelectorAll(".web-mode button").forEach((b) => {
    b.setAttribute("aria-pressed", String(b.dataset.mode === mode));
  });
  const box = $("homePrompt");
  if (box) {
    box.placeholder = mode === "plan"
      ? "Describe an app. You will get a plan, not a build…"
      : "Describe an app, or paste code to port…";
  }
  const send = $("homeSend");
  if (send) send.title = mode === "plan" ? "Plan it (Enter)" : "Make it (Enter)";
}

function mountModes() {
  document.querySelectorAll(".bigbar-row").forEach((row) => {
    if (row.querySelector(".web-mode")) return;
    const wrap = document.createElement("div");
    wrap.className = "web-mode";
    wrap.setAttribute("role", "group");
    wrap.setAttribute("aria-label", "Plan or build");
    wrap.innerHTML = `
      <button type="button" data-mode="build" title="A question or two if needed, then the app">Build</button>
      <button type="button" data-mode="plan" title="A plan only, nothing is built">Plan</button>`;
    wrap.querySelectorAll("button").forEach((b) => {
      b.addEventListener("click", () => setComposerMode(b.dataset.mode));
    });
    const grow = row.querySelector(".grow");
    if (grow) row.insertBefore(wrap, grow.nextSibling);
    else row.appendChild(wrap);
  });
  paintModes();
}

/* ---- the panel: Preview, Files, Code, Details --------------------------
 *
 * Preview is the stage it always was. The other three are read from the
 * .krate itself (app_contents: the same zip on a desktop and in a tab), so
 * what they show is what the person would send, not a guess at it. Each is
 * filled when opened and kept until the app changes. */
const panel = { pane: "preview", filledFor: {}, contents: null, contentsFor: "", codeFile: "" };

function resetPanel() {
  panel.filledFor = {};
  panel.contents = null;
  panel.contentsFor = "";
  panel.codeFile = "";
  // A search typed for the last app does not carry into this one, where
  // its box may not even show (it kept filtering, and said "Nothing
  // matches" with no box to clear).
  if ($("codeSearch")) $("codeSearch").value = "";
  if (panel.pane !== "preview") fillPane(panel.pane);
  paintPanelBar();
}

function setPane(name) {
  panel.pane = name;
  document.querySelectorAll("#panelTabs button").forEach((b) => {
    const on = b.dataset.pane === name;
    b.classList.toggle("on", on);
    b.setAttribute("aria-selected", String(on));
  });
  document.querySelectorAll("#panel .panel-pane").forEach((p) => {
    p.classList.toggle("hidden", p.dataset.pane !== name);
  });
  if (name !== "preview") fillPane(name);
}

/* Run and Share live on the app's own card, under the preview, and
 * nowhere else. The panel's header used to carry them too, as "Run it"
 * and "Share" beside the card's Run and Share and the receipt's Open and
 * Share: one app, two actions, three names. The header buttons stay in
 * the page, hidden, because older doors still press them by id. */
function paintPanelBar() {
  const run = $("barRun");
  const share = $("barShare");
  if (!run || !share) return;
  run.classList.add("hidden");
  share.classList.add("hidden");
}

async function appContents(app) {
  if (!app) return null;
  if (panel.contents && panel.contentsFor === app.path) return panel.contents;
  const list = await invoke("app_contents", { path: app.path });
  panel.contents = Array.isArray(list) ? list : [];
  panel.contentsFor = app.path;
  return panel.contents;
}

async function fillPane(name) {
  const app = currentApp();
  const key = app ? app.path : "";
  if (panel.filledFor[name] === key && name !== "details") return;
  panel.filledFor[name] = key;
  try {
    if (name === "files") await fillFiles(app);
    else if (name === "code") await fillCode(app);
    else if (name === "details") await fillDetails(app);
  } catch (err) {
    panel.filledFor[name] = null;
    const where = name === "files" ? $("filesList") : name === "code" ? $("codeEmpty") : $("detailsHost");
    if (where) {
      if (name === "code") { $("codeEmpty").classList.remove("hidden"); document.querySelector("#paneCode .code-wrap").classList.add("hidden"); }
      where.textContent = `Could not read the app: ${clip(err && err.message ? err.message : err, 200)}`;
    }
  }
}

const FILE_NOTES = {
  "manifest.toml": "Name, version and what it may touch",
  "code.wasm": "The app itself, compiled",
  "closure.json": "The interfaces it was built against",
  "derived-from.json": "What it was made from",
  "signature": "Who made it",
  "assets/icon.png": "The icon",
};

function prettyBytes(n) {
  n = Number(n) || 0;
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${Math.round(n / 1024)} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}

/* One file: its icon, its name with a line saying what it is under it,
 * its size on the right, and at most one action. */
function fileRow(icon, name, note, action, size) {
  const row = document.createElement("div");
  row.className = "f-row";
  const ico = document.createElement("span");
  ico.className = "f-ico";
  ico.innerHTML = icon;
  const tx = document.createElement("span");
  tx.className = "f-tx";
  const n = document.createElement("span");
  n.className = "f-name";
  n.textContent = name;
  n.title = name;
  tx.appendChild(n);
  if (note) {
    const t = document.createElement("span");
    t.className = "f-note";
    t.textContent = note;
    tx.appendChild(t);
  }
  row.append(ico, tx);
  if (size) {
    const z = document.createElement("span");
    z.className = "f-size";
    z.textContent = size;
    row.appendChild(z);
  }
  if (action) {
    const b = document.createElement("button");
    b.type = "button";
    b.textContent = action.label;
    b.addEventListener("click", action.run);
    row.appendChild(b);
  }
  return row;
}

const ICON_FILE = '<svg width="15" height="15" viewBox="0 0 16 16" fill="none"><path d="M3.6 2.4h5.6l3.2 3.2v8H3.6z" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round"/><path d="M9 2.6v3.2h3.2" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round"/></svg>';
const ICON_APP = '<svg width="15" height="15" viewBox="0 0 16 16" fill="none"><rect x="2.4" y="2.4" width="11.2" height="11.2" rx="2.6" stroke="currentColor" stroke-width="1.3"/><path d="M2.6 5.8h10.8" stroke="currentColor" stroke-width="1.3"/></svg>';
const ICON_CODE = '<svg width="15" height="15" viewBox="0 0 16 16" fill="none"><path d="M5.6 4.4L2 8l3.6 3.6M10.4 4.4L14 8l-3.6 3.6" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/></svg>';
const ICON_CHIP = '<svg width="15" height="15" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.3"><rect x="4" y="4" width="8" height="8" rx="1.6"/><path d="M6.5 2v2M9.5 2v2M6.5 12v2M9.5 12v2M2 6.5h2M2 9.5h2M12 6.5h2M12 9.5h2" stroke-linecap="round"/></svg>';
const ICON_KRATE = '<img src="krate-doc.png" alt="" width="18" height="22">';
const ICON_CLIP = '<svg width="15" height="15" viewBox="0 0 16 16" fill="none"><path d="M13 7.5l-4.9 4.9a3.2 3.2 0 01-4.5-4.5l5.3-5.3a2.1 2.1 0 013 3l-5.3 5.3a1 1 0 01-1.5-1.5L9.8 4.7" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/></svg>';

function group(label, rows) {
  const g = document.createElement("div");
  g.className = "f-group";
  const l = document.createElement("p");
  l.className = "f-label";
  l.textContent = label;
  g.append(l, ...rows);
  return g;
}

async function fillFiles(app) {
  const host = $("filesList");
  host.replaceChildren();
  // The header's own Download (or Show in folder) did what the app's row
  // below does, one above the other. The row keeps it; the header button
  // stays in the page, hidden, because Share and the card's menu press it.
  $("filesSave").classList.add("hidden");
  $("filesSave").textContent = tauri ? "Show in folder" : "Download the file";
  // What the person handed the AI, from their own messages.
  const given = [];
  for (const m of (state.session && state.session.messages) || []) {
    for (const f of m.files || []) if (!given.includes(f)) given.push(f);
  }
  if (!app) {
    if (given.length) host.appendChild(group("You gave the AI", given.map((f) => fileRow(ICON_CLIP, baseName(f)))));
    const empty = document.createElement("p");
    empty.className = "pane-empty";
    empty.textContent = "The app's files appear here once it is built: the file you send, and everything inside it.";
    host.appendChild(empty);
    return;
  }
  host.appendChild(group("Your app", [
    fileRow(ICON_KRATE, app.name || baseName(app.path), "Opens on macOS, Windows and Linux", {
      label: tauri ? "Show in folder" : "Download",
      run: () => invoke("reveal", { path: app.path }).catch((e) => toastish(e)),
    }, app.size || ""),
  ]));
  const list = await appContents(app);
  const inside = list.filter((e) => !e.name.startsWith("source/") && e.name !== "krate-profile" && !e.name.endsWith("/"));
  const source = list.filter((e) => e.name.startsWith("source/") && !e.name.endsWith("/") && !baseName(e.name).startsWith("."));
  const rows = inside.map((e) => fileRow(/\.wasm$/.test(e.name) ? ICON_CHIP : ICON_FILE, e.name, FILE_NOTES[e.name] || "", null, prettyBytes(e.size)));
  if (source.length) {
    const bytes = source.reduce((n, e) => n + (Number(e.size) || 0), 0);
    rows.push(fileRow(ICON_CODE, "source/", `The Rust project it was built from, so it can be changed later · ${source.length} file${source.length === 1 ? "" : "s"}`, {
      label: "View code",
      run: () => setPane("code"),
    }, prettyBytes(bytes)));
  }
  // A file that could not be opened read as a heading with nothing under
  // it, which looks like an app with nothing inside. Say it instead.
  if (rows.length) host.appendChild(group("Inside the krate", rows));
  else {
    const none = document.createElement("p");
    none.className = "pane-empty";
    none.textContent = "Krate could not read what is inside this file here. Press Download to keep it and open it.";
    host.appendChild(none);
  }
  if (given.length) host.appendChild(group("You gave the AI", given.map((f) => fileRow(ICON_CLIP, baseName(f)))));
}

function toastish(err) {
  const text = clip(err && err.message ? err.message : String(err), 160);
  // Under the box in a session, where the person is looking; anywhere else
  // a toast, or the line was written into a box nobody could see.
  const inSession = !$("viewSession").classList.contains("hidden");
  const hint = $("composerHint");
  if (inSession && hint) { hint.textContent = text; return; }
  if (window.krToast) window.krToast(text);
  else if (hint) hint.textContent = text;
}

/* The source, in the order a person reads it: the code first, the
 * project files after, the lockfile last. */
function sourceOrder(a, b) {
  const rank = (n) => (n.startsWith("src/") ? 0 : n === "Cargo.toml" ? 1 : n === "manifest.toml" ? 2 : n === "Cargo.lock" ? 9 : 5);
  return rank(a) - rank(b) || a.localeCompare(b);
}

async function fillCode(app) {
  const wrap = document.querySelector("#paneCode .code-wrap");
  const empty = $("codeEmpty");
  $("codeProject").textContent = tauri ? "Open the project" : "Download the project";
  if (!app) {
    wrap.classList.add("hidden");
    empty.classList.remove("hidden");
    empty.textContent = "The code appears here once the app is built. It is a Rust project you can read, copy, or open in your own editor.";
    return;
  }
  const list = await appContents(app);
  const files = list
    .filter((e) => e.name.startsWith("source/") && !e.name.endsWith("/") && !baseName(e.name).startsWith("."))
    .map((e) => ({ ...e, rel: e.name.slice("source/".length) }))
    .sort((a, b) => sourceOrder(a.rel, b.rel));
  if (!files.length) {
    wrap.classList.add("hidden");
    empty.classList.remove("hidden");
    empty.textContent = "This app does not carry its source.";
    return;
  }
  empty.classList.add("hidden");
  wrap.classList.remove("hidden");
  // A search box for a project worth searching; a few files read at a glance.
  $("codeSearch").hidden = files.length <= 8;
  // On a desktop the IDE is where the project opens (its button sits here);
  // in a tab the project is a download.
  $("codeProject").classList.toggle("hidden", !!tauri);
  panel.codeFiles = files;
  if (!files.some((f) => f.rel === panel.codeFile)) {
    panel.codeFile = (files.find((f) => f.rel === "src/lib.rs") || files.find((f) => f.rel.startsWith("src/")) || files[0]).rel;
  }
  paintCodeTree();
  showCodeFile(panel.codeFile);
}

function paintCodeTree() {
  // The same list as a picker, for a panel too narrow to show the tree.
  const pick = $("codePick");
  if (pick) {
    pick.replaceChildren(...(panel.codeFiles || []).map((f) => {
      const o = document.createElement("option");
      o.value = f.rel;
      o.textContent = f.rel;
      o.selected = f.rel === panel.codeFile;
      return o;
    }));
  }
  const host = $("codeFiles");
  const q = ($("codeSearch").value || "").trim().toLowerCase();
  host.replaceChildren();
  let dir = null;
  for (const f of panel.codeFiles || []) {
    if (q && !f.rel.toLowerCase().includes(q) && !(f.text || "").toLowerCase().includes(q)) continue;
    const d = f.rel.includes("/") ? f.rel.slice(0, f.rel.lastIndexOf("/") + 1) : "";
    if (d !== dir) {
      dir = d;
      if (d) {
        const label = document.createElement("div");
        label.className = "code-dir";
        label.innerHTML = '<svg class="cf-ico" width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"><path d="M2.5 4.6c0-.6.5-1.1 1.1-1.1h2.8l1.4 1.5h4.6c.6 0 1.1.5 1.1 1.1v5.8c0 .6-.5 1.1-1.1 1.1H3.6c-.6 0-1.1-.5-1.1-1.1z"/></svg>';
        label.appendChild(document.createTextNode(d.replace(/\/$/, "")));
        host.appendChild(label);
      }
    }
    const b = document.createElement("button");
    b.type = "button";
    b.className = "code-file" + (f.rel === panel.codeFile ? " on" : "") + (d ? " in" : "");
    const ic = document.createElement("span");
    ic.className = "cf-ico";
    ic.innerHTML = /\.rs$/.test(f.rel) ? ICON_CODE : ICON_FILE;
    b.appendChild(ic);
    const name = document.createElement("span");
    name.className = "cf-name";
    name.textContent = baseName(f.rel);
    b.title = f.rel;
    b.appendChild(name);
    b.addEventListener("click", () => { panel.codeFile = f.rel; paintCodeTree(); showCodeFile(f.rel); });
    host.appendChild(b);
  }
  if (!host.children.length) {
    const none = document.createElement("div");
    none.className = "code-dir";
    none.textContent = "Nothing matches.";
    host.appendChild(none);
  } else if (q && !host.querySelector(".code-file.on")) {
    // The open file fell out of the search: the first match is shown.
    const first = host.querySelector(".code-file");
    if (first) { panel.codeFile = first.title; first.classList.add("on"); }
  }
}

function showCodeFile(rel) {
  const f = (panel.codeFiles || []).find((x) => x.rel === rel);
  const pre = $("codeText");
  const stats = $("codeStats");
  $("codePath").textContent = rel || "";
  pre.replaceChildren();
  if (stats) stats.textContent = "";
  if (!f) return;
  if (typeof f.text !== "string") {
    pre.textContent = `${prettyBytes(f.size)} -- not text, so it is not shown here.`;
    return;
  }
  const q = ($("codeSearch").value || "").trim();
  const lang = codeLang(rel);
  const lines = f.text.replace(/\r\n/g, "\n").split("\n");
  if (lines.length && lines[lines.length - 1] === "") lines.pop();
  const frag = document.createDocumentFragment();
  const st = { block: false };
  let firstHit = null, hits = 0;
  for (const line of lines.slice(0, 20000)) {
    const ln = document.createElement("span");
    ln.className = "ln";
    if (line) ln.appendChild(highlightLine(line, lang, st)); else ln.textContent = " ";
    if (q) {
      const n = markHits(ln, q);
      if (n) { hits += n; if (!firstHit) firstHit = ln; }
    }
    frag.appendChild(ln);
  }
  // A very long file says where it stops, rather than counting lines it
  // does not draw.
  const LIMIT = 20000;
  if (lines.length > LIMIT) {
    const more = document.createElement("span");
    more.className = "ln code-more";
    more.textContent = `… ${(lines.length - LIMIT).toLocaleString()} more lines are not shown here. Open the source folder to read the whole file.`;
    frag.appendChild(more);
  }
  pre.appendChild(frag);
  pre.scrollTop = 0;
  if (stats) {
    stats.textContent = `${lines.length.toLocaleString()} line${lines.length === 1 ? "" : "s"}` + (lines.length > LIMIT ? ` · first ${LIMIT.toLocaleString()} shown` : "") + (q ? ` · ${hits} match${hits === 1 ? "" : "es"}` : "");
  }
  if (firstHit) firstHit.scrollIntoView({ block: "center" });
}

/* ---- a small highlighter: one line at a time, text nodes only ---------
 * Source is data. Every token becomes a span holding a text node; nothing
 * from the file is ever parsed as markup. Block comments carry over lines
 * through `st.block`. Three grammars, which is what a .krate holds. */
function codeLang(rel) {
  const n = (rel || "").toLowerCase();
  if (n.endsWith(".rs")) return "rust";
  if (n.endsWith(".toml") || n.endsWith(".lock")) return "toml";
  if (n.endsWith(".json")) return "json";
  if (n.endsWith(".md")) return "md";
  return "text";
}
const RUST_KW = new Set(("as break const continue crate else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while async await dyn").split(" "));
const RUST_TY = new Set(("u8 u16 u32 u64 u128 usize i8 i16 i32 i64 i128 isize f32 f64 bool char str String Vec Option Result Box Some None Ok Err").split(" "));
function tok(frag, cls, text) {
  const s = document.createElement("span");
  if (cls) s.className = "tk-" + cls;
  s.textContent = text;
  frag.appendChild(s);
}
function highlightLine(line, lang, st) {
  const frag = document.createDocumentFragment();
  if (lang === "text" || lang === "md") { frag.appendChild(document.createTextNode(line)); return frag; }
  let i = 0;
  const n = line.length;
  while (i < n) {
    const rest = line.slice(i);
    if (st.block) {
      const end = rest.indexOf("*/");
      if (end < 0) { tok(frag, "cm", rest); return frag; }
      tok(frag, "cm", rest.slice(0, end + 2)); i += end + 2; st.block = false; continue;
    }
    let m;
    if (lang === "rust" && rest.startsWith("/*")) { st.block = true; continue; }
    if (lang === "rust" && rest.startsWith("//")) { tok(frag, "cm", rest); return frag; }
    if ((lang === "toml") && rest.startsWith("#")) { tok(frag, "cm", rest); return frag; }
    if ((m = /^"(?:[^"\\]|\\.)*"?/.exec(rest)) || (lang === "rust" && (m = /^b?'(?:[^'\\]|\\.)'/.exec(rest)))) { tok(frag, "str", m[0]); i += m[0].length; continue; }
    if (lang === "rust" && (m = /^#!?\[[^\]]*\]?/.exec(rest))) { tok(frag, "attr", m[0]); i += m[0].length; continue; }
    if (lang === "toml" && i === 0 && (m = /^\s*\[\[?[^\]]*\]\]?/.exec(rest))) { tok(frag, "ty", m[0]); i += m[0].length; continue; }
    if ((m = /^(?:0x[0-9a-fA-F_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:e[+-]?\d+)?(?:_?[iuf](?:8|16|32|64|128|size))?)/.exec(rest))) { tok(frag, "num", m[0]); i += m[0].length; continue; }
    if ((m = /^[A-Za-z_][A-Za-z0-9_]*!?/.exec(rest))) {
      const w = m[0];
      let cls = "";
      if (lang === "rust") {
        if (w.endsWith("!")) cls = "mac";
        else if (RUST_KW.has(w)) cls = "kw";
        else if (RUST_TY.has(w) || /^[A-Z]/.test(w)) cls = "ty";
        else if (line[i + w.length] === "(") cls = "fn";
      } else if (lang === "toml") {
        if (w === "true" || w === "false") cls = "num";
        else if (/^\s*$/.test(line.slice(0, i)) || /[.\s]$/.test(line.slice(0, i))) cls = "key";
      } else if (lang === "json") {
        if (w === "true" || w === "false" || w === "null") cls = "num";
      }
      tok(frag, cls, w); i += w.length; continue;
    }
    if (lang === "json" && (m = /^"(?:[^"\\]|\\.)*"(?=\s*:)/.exec(rest))) { tok(frag, "key", m[0]); i += m[0].length; continue; }
    if ((m = /^\s+/.exec(rest))) { frag.appendChild(document.createTextNode(m[0])); i += m[0].length; continue; }
    if ((m = /^(?:->|=>|::|[-+*\/%=<>!&|^~?:;,.(){}\[\]@$#'`\\])/.exec(rest))) { tok(frag, /[(){}\[\]]/.test(m[0]) ? "" : "op", m[0]); i += m[0].length; continue; }
    frag.appendChild(document.createTextNode(rest[0])); i += 1;
  }
  return frag;
}
/* Wrap each match inside the line's text nodes in <mark>; returns how many. */
function markHits(root, q) {
  const needle = q.toLowerCase();
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const nodes = [];
  while (walker.nextNode()) nodes.push(walker.currentNode);
  let count = 0;
  for (const node of nodes) {
    const text = node.nodeValue;
    const low = text.toLowerCase();
    let at = 0, idx = low.indexOf(needle);
    if (idx < 0) continue;
    const frag = document.createDocumentFragment();
    while (idx >= 0) {
      if (idx > at) frag.appendChild(document.createTextNode(text.slice(at, idx)));
      const hit = document.createElement("mark");
      hit.className = "hit";
      hit.textContent = text.slice(idx, idx + q.length);
      frag.appendChild(hit);
      count += 1;
      at = idx + q.length;
      idx = low.indexOf(needle, at);
    }
    if (at < text.length) frag.appendChild(document.createTextNode(text.slice(at)));
    node.parentNode.replaceChild(frag, node);
  }
  return count;
}

/* Details is the info sheet's own content, moved into the panel once.
 * showInfo fills it the way it always has; the overlay it lived in stays
 * shut. */
/* Details: what the app is, in cards. Built fresh each time from the same
 * facts the info sheet reads: what it asks for, what it imports, where it
 * lives, how to build it again. Text nodes only -- the manifest is the
 * app's own, so its words are untrusted. */
/* Details: the facts about the file, in one table, as the design has it.
 * Every row is read from the file or the session -- the name, the file,
 * the version, the size, which AI wrote it, where it runs, what it may and
 * may not touch, and its fingerprint -- with the run command one click
 * away. Where the source lives and how to build it again stay as rows. */
/// What a failed build tells Details (K-962): the sentence, how far it got,
/// its last steps, the engine's last lines, and the doors out: Try again,
/// Copy, and on a computer the whole log.
function failureDetails(f, el, copyBtn) {
  const wrap = el("div", "dt2 dt2-fail");
  const head = el("div", "pane-head dt2-head");
  head.appendChild(el("p", "pane-title", "What happened"));
  head.appendChild(el("span", "grow"));
  const again = el("button", "btn btn-sm btn-primary", "Try again");
  again.type = "button";
  again.addEventListener("click", () => {
    setPane("preview");
    retryFailed(state.lastFailed || (state.session && state.session.failedRequest));
  });
  head.appendChild(again);
  wrap.appendChild(head);
  const rows = el("dl", "dt2-rows");
  const row = (k, v) => {
    rows.appendChild(el("dt", "", k));
    const d = el("dd", "");
    if (v instanceof Node) d.appendChild(v); else d.textContent = v;
    rows.appendChild(d);
  };
  row("Why", whyInDetails(f.why));
  row("How far it got", failureReached(f));
  if (f.steps && f.steps.length) {
    const list = el("span", "dt2-steps");
    for (const st of f.steps) list.appendChild(el("span", "", st));
    row("Last steps", list);
  }
  if (f.at) row("When", new Date(f.at * 1000).toLocaleString([], { dateStyle: "medium", timeStyle: "short" }));
  wrap.appendChild(rows);
  if (f.tail && f.tail.length) {
    const said = el("div", "dt2-said");
    const top = el("div", "dt2-said-head");
    top.appendChild(el("p", "", "The last thing the engine said"));
    top.appendChild(el("span", "grow"));
    top.appendChild(copyBtn("Copy", f.tail.join("\n"), "dt2-link"));
    if (tauri && f.log) {
      const full = el("button", "dt2-link", "Show the full log");
      full.type = "button";
      full.addEventListener("click", () => invoke("reveal", { path: f.log }).catch((e) => toastish(plainWords(e))));
      top.appendChild(full);
    }
    said.appendChild(top);
    said.appendChild(el("pre", "dt2-tail", f.tail.join("\n")));
    wrap.appendChild(said);
  }
  return wrap;
}

async function fillDetails(app) {
  const host = $("detailsHost");
  host.replaceChildren();
  const el = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text !== undefined) e.textContent = text; return e; };
  const copyBtn = (label, text, cls) => {
    const b = el("button", cls || "btn btn-sm", label);
    b.type = "button";
    b.addEventListener("click", async () => {
      try { await navigator.clipboard.writeText(text); b.textContent = "Copied"; } catch (e) {}
      setTimeout(() => { b.textContent = label; }, 1400);
    });
    return b;
  };
  // A build that failed: what happened first, then the app (a change that
  // failed still has the app from before it).
  const failure = sessionFailure(state.session);
  if (failure) host.appendChild(failureDetails(failure, el, copyBtn));
  if (!app) {
    if (!failure) host.appendChild(el("p", "pane-empty", "Details appear once the app is built: what it may use, its size, its version and where it runs."));
    return;
  }
  const wrap = el("div", "dt2");
  const head = el("div", "pane-head dt2-head");
  head.appendChild(el("p", "pane-title", "Details"));
  head.appendChild(el("span", "grow"));
  wrap.appendChild(head);
  const table = el("dl", "dt2-rows");
  table.appendChild(el("dt", "", "Name"));
  table.appendChild(el("dd", "", "Reading the app…"));
  wrap.appendChild(table);
  host.appendChild(wrap);

  let info = null;
  try { info = await invoke("app_info", { path: app.path }); } catch (err) { table.lastChild.textContent = plainWords(err); return; }
  table.replaceChildren();
  const row = (k, v, cls) => {
    table.appendChild(el("dt", "", k));
    const d = el("dd", cls || "");
    if (v instanceof Node) d.appendChild(v); else d.textContent = v;
    table.appendChild(d);
    return d;
  };
  const caps = (info.asks || []).map((x) => String(x.cap || ""));
  const kb = Math.max(1, Math.round((info.size || 0) / 1024));
  const builds = state.session && state.session.builds;
  // The version the project declares, when its source is in the file.
  let version = "";
  try {
    const list = await appContents(app);
    const man = (list || []).find((e) => e.name === "source/manifest.toml" || e.name === "source/Cargo.toml");
    const m = man && typeof man.text === "string" && man.text.match(/^\s*version\s*=\s*"([^"]+)"/m);
    if (m) version = m[1];
  } catch (e) {}
  const display = (app.name || "").replace(/\.krate$/, "").replace(/([a-z0-9])([A-Z])/g, "$1 $2").replace(/[-_]+/g, " ").replace(/\b\w/g, (c) => c.toUpperCase());
  // What a person asks first: what it is, which version, how big, where it
  // runs and what it may touch. Who built it, the file and the developer's
  // commands come after.
  row("Name", display || "Your app");
  if (version) row("Version", version);
  row("Size", `${kb} KB · opens with Krate, installed once`);
  // A link opens it in a browser, on a phone too (the web Player), so a
  // phone is one of the places it runs.
  const os = el("span", "dt2-os");
  for (const n of ["macOS", "Windows", "Linux", "Any browser, by link"]) { const i = el("span", "", n); os.appendChild(i); }
  row("Runs on", os);
  // What it may touch, in words, and what it may not. Every app has its
  // window, said once (the window's own capability read "open a window"
  // beside it: "A window, open a window, and ...").
  const words = [];
  for (const c of caps) {
    if (ASK_PLUMBING.test(c)) continue;
    const w = friendlyAsk(c);
    if (w && !/\bwindow\b/i.test(w) && !words.includes(w)) words.push(w);
  }
  const may = ["A window", ...words.map((w) => (w === "save your data on this computer" ? "its own saved data" : w))];
  const list = (a) => (a.length > 1 ? a.slice(0, -1).join(", ") + ", and " + a[a.length - 1] : a[0]);
  row("May touch", may.length > 2 ? list(may) : may.join(", and "));
  const not = [];
  if (!caps.some((c) => c.startsWith("net."))) not.push("the network");
  if (!caps.some((c) => c.startsWith("camera."))) not.push("the camera");
  if (!caps.some((c) => c.startsWith("audio.capture"))) not.push("the microphone");
  if (!caps.some((c) => c.startsWith("fs."))) not.push("your other files");
  if (not.length) row("May not touch", (not[0].charAt(0).toUpperCase() + not[0].slice(1)) + (not.length > 1 ? ", " + not.slice(1).join(", ") : ""));
  // Which AI wrote it: the session's own record when it has one.
  const agentId = (state.session && state.session.agent) || state.agent || "";
  const agentName = (AGENT_ORDER.find((x) => x.name === agentId) || {}).label || agentLabel();
  const by = el("span", "dt2-by");
  // Krate's own AI wears Krate's mark, not the empty ring kept for a tool
  // with no logo of its own.
  const mark = el("span", "dt2-mk");
  mark.innerHTML = !AI_LOGOS[agentId] && /krate/i.test(agentName) ? '<img src="krate-logo.png" alt="" width="16" height="16">' : aiLogo(agentId);
  by.appendChild(mark);
  by.appendChild(document.createTextNode(`${agentName}, ${tauri ? "on this computer" : "on Krate's build service"}`));
  row("Built by", by);
  // The builds made in this session, not published versions: those are
  // the Versions list below (IC-976), so this row never says "v2" beside it.
  if (builds) row("Builds", `${builds} in this session`);
  row("File", app.name || baseName(info.path || app.path), "mono");
  // Where it is, and where its source is.
  if (tauri && info.path) {
    const w = el("span", "dt2-act");
    w.appendChild(el("span", "mono dt2-path", info.path));
    const show = el("button", "dt2-link", "Show in folder"); show.type = "button";
    show.addEventListener("click", () => invoke("reveal", { path: info.path }).catch((e) => toastish(e)));
    w.appendChild(show);
    row("Where", w);
  }
  const src = await sourceDirOf(app);
  if (tauri && src) {
    const w = el("span", "dt2-act");
    w.appendChild(el("span", "mono dt2-path", src));
    const open = el("button", "dt2-link", "Open"); open.type = "button";
    open.addEventListener("click", () => openSourceFolder());
    w.appendChild(open);
    row("Source", w);
  } else if (!tauri) {
    const dl = el("button", "dt2-link", "Download the project"); dl.type = "button";
    dl.addEventListener("click", () => openSourceFolder());
    row("Source", dl);
  }
  if (info.identity) {
    const f = el("span", "dt2-act");
    f.appendChild(el("span", "mono dt2-hash", info.identity));
    f.appendChild(copyBtn("Copy", info.identity, "dt2-link"));
    row("Fingerprint", f);
  }
  // Its link and its versions, when this person published it (IC-976).
  // Asked after the facts are on screen: the hub is a network away.
  const vers = el("section", "vers");
  vers.hidden = true;
  wrap.appendChild(vers);
  versionsOf(app).then((line) => {
    if (!line || !vers.isConnected) return;
    const l = el("span", "dt2-act");
    l.appendChild(el("span", "mono dt2-path", String(line.url).replace(/^https?:\/\//, "")));
    l.appendChild(copyBtn("Copy", line.url, "dt2-link"));
    row("Link", l);
    const paint = (next) => {
      appVersions.byPath.set(app.path, { at: Date.now(), ask: Promise.resolve(next) });
      renderVersions(vers, next, paint);
    };
    renderVersions(vers, line, paint);
  });
  // The terminal commands, for a developer, at the foot and folded: they
  // led the pane as its two white buttons, on the web and on phones too,
  // where there is no terminal to paste them into. Only on a computer with
  // Krate installed (the desktop Studio) are they offered at all.
  if (tauri) {
    const dev = el("details", "dt2-dev");
    dev.appendChild(el("summary", "", "Terminal commands"));
    const cmds = el("dl", "dt2-rows");
    const cmd = (k, text) => {
      cmds.appendChild(el("dt", "", k));
      const d = el("dd", "");
      const w = el("span", "dt2-act");
      const code = el("span", "mono dt2-path", text); code.title = text;
      w.appendChild(code);
      w.appendChild(copyBtn("Copy", text, "dt2-link"));
      d.appendChild(w);
      cmds.appendChild(d);
    };
    cmd("Run", `krate launch ${shellWord(info.path || app.name || "app.krate")}`);
    const build = buildCommandFor(state.session, app);
    if (build) cmd("Build again", build);
    dev.appendChild(cmds);
    wrap.appendChild(dev);
  }
}

function setupPanel() {
  document.querySelectorAll("#panelTabs button").forEach((b) => {
    b.addEventListener("click", () => setPane(b.dataset.pane));
  });
  // Arrow keys move between tabs, the way a tab list does.
  $("panelTabs")?.addEventListener("keydown", (e) => {
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
    const tabs = [...document.querySelectorAll("#panelTabs button")];
    const i = tabs.findIndex((t) => t.dataset.pane === panel.pane);
    const next = tabs[(i + (e.key === "ArrowRight" ? 1 : tabs.length - 1)) % tabs.length];
    setPane(next.dataset.pane);
    next.focus();
  });
  $("barRun")?.addEventListener("click", () => $("openBtn").click());
  $("barShare")?.addEventListener("click", () => openSendSheet(null, null, $("barShare")));
  // Straight to the file picker: clicking the box's + opened its menu at
  // the foot of the window, far from the button that was pressed.
  $("filesAttach")?.addEventListener("click", () => attach());
  $("filesSave")?.addEventListener("click", () => {
    const app = currentApp();
    if (app) invoke("reveal", { path: app.path }).catch((e) => toastish(e));
  });
  $("codeSearch")?.addEventListener("input", () => { paintCodeTree(); showCodeFile(panel.codeFile); });
  $("codePick")?.addEventListener("change", (e) => {
    panel.codeFile = e.target.value;
    paintCodeTree();
    showCodeFile(panel.codeFile);
  });
  $("codeCopy")?.addEventListener("click", async () => {
    const f = (panel.codeFiles || []).find((x) => x.rel === panel.codeFile);
    if (!f || typeof f.text !== "string") return;
    try {
      await navigator.clipboard.writeText(f.text);
      $("codeCopy").textContent = "Copied";
      setTimeout(() => { $("codeCopy").textContent = "Copy"; }, 1200);
    } catch (e) {}
  });
  $("codeProject")?.addEventListener("click", () => openSourceFolder());
  // The app's name, and what can be done to the session itself.
  $("sessTitleBtn")?.addEventListener("click", (e) => {
    const btn = e.currentTarget;
    popMenu(btn, [
      { label: "Rename", run: () => { renameSessionTitle(); } },
      { label: "Change the AI", value: agentLabel(), run: () => { openAiSheet(); } },
      { rule: true },
      {
        label: "Remove this app",
        danger: true,
        run: (row, label) => {
          if (!row.dataset.armed) {
            row.dataset.armed = "1";
            label.textContent = "Click again to remove it";
            return true;
          }
          removeCurrentSession();
        },
      },
    ]);
  });
}

function renameSessionTitle() {
  const s = state.session;
  const name = $("railTitle");
  if (!s || !name) return;
  const before = name.textContent;
  name.contentEditable = "plaintext-only";
  if (name.contentEditable !== "plaintext-only") name.contentEditable = "true";
  name.focus();
  const range = document.createRange();
  range.selectNodeContents(name);
  const sel = window.getSelection();
  sel.removeAllRanges();
  sel.addRange(range);
  let done = false;
  const finish = async (keep) => {
    if (done) return;
    done = true;
    name.contentEditable = "false";
    const next = name.textContent.replace(/\s+/g, " ").trim().slice(0, 120);
    if (!keep || !next || next === before) { name.textContent = before; return; }
    name.textContent = next;
    s.title = next;
    await persistSession(s);
    if (window.__paintDrawerSessions) window.__paintDrawerSessions();
  };
  name.addEventListener("keydown", (e) => {
    if (e.key === "Enter") { e.preventDefault(); finish(true); }
    else if (e.key === "Escape") { e.preventDefault(); finish(false); }
    e.stopPropagation();
  });
  name.addEventListener("blur", () => finish(true), { once: true });
}

async function removeCurrentSession() {
  const s = state.session;
  if (!s) return;
  if (state.buildingSession && state.buildingSession.id === s.id) {
    toastish("It is still building. Stop the build first, then remove it.");
    return;
  }
  try {
    await invoke("session_delete", { id: s.id });
  } catch (err) {
    toastish(err);
    return;
  }
  knownSessions.delete(s.id);
  // Off the screen before leaving: Back saves the session on screen, and
  // saved this one straight back after it was removed.
  state.session = null;
  if (window.__paintDrawerSessions) window.__paintDrawerSessions();
  enterHome();
}

/* ---- wiring ----------------------------------------------------------- */

/* Does this read as a request to build, or a question about Krate?
 *
 * The engine's plan step can only answer with questions or a plan -- it
 * has no way to say "that was not a request", so anything conversational
 * fell through to a fifteen-minute build. "can we make any app?" produced
 * an app. This catches the shapes people actually type, and it errs
 * toward building: wrongly calling a request a question is far worse than
 * building something somebody half-meant. */
function looksLikeAQuestion(text) {
  const t = String(text || "").trim().toLowerCase();
  if (!t.endsWith("?")) return false;   // no question mark, no doubt
  if (t.length > 90) return false;      // long enough to be a spec
  if (!/^(can|could|does|do|is|are|will|would|what|how|why|which|who|when)\b/.test(t)) {
    return false;
  }
  // A polite request names its thing -- "can you make me a tip calculator?"
  // Vague scope words mean they are asking about the tool, not ordering.
  const vague = /\b(any|anything|what kind|what sort|whatever|something)\b/.test(t);
  // ...but "app", "program", "thing" name nothing on their own. "Can you
  // make an app?" is a question about the product, and matching "an app"
  // as a named subject sent exactly that phrase into a fifteen-minute
  // build. Only generic when the sentence ENDS there: "can you make an app
  // that tracks my water intake?" says what it wants and must still build.
  const generic = /\b(a|an|the|any)\s+(app|application|program|thing|software|tool)s?\s*\?$/.test(t);
  const namesAThing = /\b(a|an|me|my)\s+[a-z]+/.test(t) && !vague && !generic;
  return !namesAThing;
}

/* A greeting is not an app.
 *
 * `looksLikeAQuestion` needs a question mark, which is right for its job --
 * it decides whether a FAILED plan step was really a question. It cannot
 * catch "hi", and nothing else did either, so a greeting went to the
 * planner, which invented an app for it and built one.
 *
 * That is not merely wasted time on the web: the free allowance is one app
 * that produced a file, so somebody who typed "hi" to see what happens
 * could spend their whole allowance on a greeting before they had asked for
 * anything.
 *
 * Deliberately narrow. Only a message that is ONLY a greeting, with nothing
 * else in it -- "hi there, build me a clock" is a request and must build.
 */
function isJustAGreeting(text) {
  const t = String(text || "").trim().toLowerCase().replace(/[!.,?]+$/, "");
  if (!t || t.length > 24) return false;
  return /^(hi|hey|hello|yo|hiya|howdy|sup|hi there|hey there|hello there|good morning|good afternoon|good evening|test|testing)$/.test(t);
}

/* On the web, nothing reaches a session without an account (2026-10-06).
 *
 * A signed-out send used to open a session, put the words in it and only
 * then ask for sign-in from inside the build; closing the popup reloaded
 * the page. Now the press itself asks: the sign-in popup opens over Home,
 * the words stay in the box, and no session is made. The bridge decides
 * (it holds the token); on a desktop there is no such door. */
function webSignInFirst(text, opts) {
  if (tauri || typeof window.krNeedsSignIn !== "function") return false;
  return window.krNeedsSignIn(text, opts || {});
}

/* One request per press, however fast the presses come.
 *
 * startFromHome is async -- it awaits the AI check before creating a
 * session -- so two Enters 141 ms apart both got past the top and each
 * made a session. The founder's double-tap produced two session files,
 * two "Here's what I'll build" paragraphs each with its own Build it, and
 * three identical rows in Recent; the orphan then leaked into the build
 * output as "the earlier session could not be continued". K-803 disabled
 * the BUTTON during the check, which is why the button was safe and the
 * keyboard was not (K-842).
 *
 * A plain flag, cleared in a finally, because the window between the two
 * presses is milliseconds and anything that outlives the call would
 * strand the composer. */
let startingFromHome = false;

async function startFromHome() {
  if (startingFromHome) return;
  startingFromHome = true;
  try {
    await startFromHomeInner();
  } finally {
    startingFromHome = false;
  }
}

async function startFromHomeInner() {
  const text = $("homePrompt").value.trim();
  if (!text) return;
  if (webSignInFirst(text, { start: true })) return;
  if (isJustAGreeting(text)) {
    // Answer where they are. Opening a session for "hi" would put them on
    // a build screen with nothing being built.
    const hint = $("homeHint");
    if (hint) {
      hint.textContent = "Hello. Tell me what the app should do and I'll build it: "
        + "a window, saved data, drawing, sound, the network. One sentence is enough.";
    }
    $("homePrompt").value = "";
    syncSendReady();
    return;
  }
  // One app at a time, said at the door. This used to open a new, empty
  // session, clear the box, and then have make() bail silently because a
  // build was running -- the request lost, and the only button on screen,
  // "Stop this build", stopped the OTHER app (K-901). The words stay in
  // the box, and the hint names what is being made.
  if (state.buildingSession && !state.buildSettled) {
    const hint = $("homeHint");
    const busy = clip(state.buildingSession.title || "your other app", 60);
    if (hint) {
      hint.textContent = `One app at a time: "${busy}" is still being made. `
        + "Your words are kept here. Press Make again once it is done.";
    }
    return;
  }
  // Into the session at once; the AI check is the first step of Krate's
  // thinking there.
  //
  // It used to run on Home first (K-803): seventeen seconds cold on a
  // machine where codex times out, with "checking your AI..." under the box
  // and nothing else moving. Before that it ran on a blank session screen.
  // Now the person's words are already in the conversation, and Krate is
  // visibly thinking ("Checking your AI" is a step of that thought) while
  // the probe runs; with no AI ready, the sheet opens over the session and
  // their words go back into the box.
  newSession(text);
  $("railTitle").textContent = state.session.title;
  $("thread").innerHTML = "";
  show("idle");
  showView("session");
  $("homePrompt").value = "";
  // The files go on the message too, so the person sees what was sent.
  say("YOU", text, (state.attachments || []).slice());
  // The probe already ran at launch and on every focus. When it found an AI
  // that works, the request goes straight on and the list is refreshed
  // behind it; waiting on a fresh probe here was the pause that read as
  // nothing happening (a cold codex probe alone can take many seconds).
  // Only with no working AI on record does the session wait for one, and
  // then the right side says so and moves while it does.
  const ready = () => (state.agents || []).some((a) => a.state === "working");
  if (tauri && ready()) {
    refreshAgents().catch(() => {});
  } else if (tauri) {
    say("KRATE", "Checking your AI\u2026", null, { variant: "note" });
    showPlanning("Checking your AI", "a moment\u2026", "listening\u2026");
    try { await refreshAgents(); } catch (e) { /* use the list we have */ }
    if (!ready()) {
      show("idle");
      openAiSheet();
      say(
        "KRATE",
        "Connect an AI first. None of the coding tools on this computer are ready, "
          + "and one of them is what writes the app. Your words are back in the box.",
      );
      const box = $("prompt");
      if (box) { box.value = text; box.dispatchEvent(new Event("input")); }
      return;
    }
  }
  // Said already, and the probe just ran: make() repeats neither.
  make(text, { pastAgentCheck: true, silent: true });
}

/* ---- porting an app the person already has ----------------------------
 *
 * The second way in. A folder on this computer, not a sentence: the engine
 * reads it (never builds, runs or changes it) and says what the port would
 * take -- the verdict, every finding with its file and line, and the
 * permissions the app would ask for. That is the plan message, and Port it
 * is its Build it. The port itself runs through buildNow, so the chip, the
 * stages, the stop button and the done card are the ones a build has. */
async function startPortFromHome() {
  if (webSignInFirst("")) return;
  if (state.buildingSession && !state.buildSettled) {
    const hint = $("homeHint");
    if (hint) hint.textContent = `One app at a time: "${clip(state.buildingSession.title || "your other app", 60)}" is still being made.`;
    return;
  }
  let source = null;
  try { source = await invoke("pick_source_folder"); } catch (err) {
    // Said under the box: the reason only reached the console.
    const hint = $("homeHint");
    if (hint) hint.textContent = String(err && err.message ? err.message : err).replace(/^error:\s*/i, "");
    return;
  }
  if (!source) return;
  const name = baseName(source) || source;
  // The app is called by its folder's name everywhere it is shown (the
  // card said "Port My App" and the header "New app").
  const pretty = name.replace(/([a-z0-9])([A-Z])/g, "$1 $2").replace(/[-_]+/g, " ").replace(/\b\w/g, (c) => c.toUpperCase());
  if (tauri) {
    try { await refreshAgents(); } catch (e) { /* use the list we have */ }
    if (!(state.agents || []).some((a) => a.state === "working")) {
      openAiSheet();
      return;
    }
  }
  newSession(`Port ${name}`);
  state.session.planName = pretty;
  $("railTitle").textContent = state.session.title;
  $("thread").innerHTML = "";
  show("idle");
  showView("session");
  say("YOU", `Port my app: ${name}`);
  say("KRATE", "Reading your project…", null, { variant: "note" });
  unlockComposer("The plan comes first; then Port it.");
  let plan;
  try {
    plan = JSON.parse(await invoke("port_plan", { source }));
  } catch (err) {
    // The engine's own reason: plainWords is for builds, and turned a
    // folder Krate could not read into "pick another folder in Settings".
    let why = String(err && err.message ? err.message : err || "").replace(/^error:\s*/i, "").split("\n")[0].trim();
    // A service page (502, an HTML error) is not a reason a person can read.
    if (/<\/?(html|body|head)\b|bad gateway|service unavailable|gateway time-?out/i.test(why)) why = "the build service did not answer just now. Try again in a moment";
    say("KRATE", `I couldn't read that folder${why ? `: ${why}` : "."}${/permission denied|operation not permitted/i.test(why) ? " Krate needs to be allowed to read it; check the folder's permissions, or copy the project somewhere it can read." : ""}`, null, { variant: "ask" });
    return;
  }
  showPortPlan(plan, source, name);
}

/* The plan, in the conversation. Blockers first and in full, because a
 * blocker is the whole answer; changes as a list the person can skim. */
function showPortPlan(plan, source, name) {
  const findings = plan.findings || [];
  const blockers = findings.filter((f) => f.severity === "blocker");
  const changes = findings.filter((f) => f.severity === "change");
  const where = (f) => {
    // A finding about the whole project carries "." as its path; that is
    // not a place to look, so it is not shown as one.
    const ev = (f.evidence || []).slice(0, 3)
      .filter((e) => e.path && e.path !== ".")
      .map((e) => (e.line ? `${e.path}:${e.line}` : e.path));
    return ev.length ? ` (${ev.join(", ")})` : "";
  };
  const needs = (plan.suggested_capabilities || []).filter(Boolean);
  const needsLine = needs.length
    ? `\n\nThe ported app will ask your permission to: ${needs.map((c) => { const w = capWords(c); return w.charAt(0).toLowerCase() + w.slice(1); }).join("; ")}.`
    : "";
  const langs = (plan.languages || []).join(", ");
  const fws = (plan.frameworks || []).join(", ");
  const head = `${name} is ${langs || "a project"}${fws ? ` using ${fws}` : ""}. ` +
    `I read ${plan.scan ? plan.scan.files_scanned : "its"} files and changed nothing.`;
  if (plan.verdict === "unsupported" || blockers.length) {
    const why = blockers.map((f) => `• ${f.title}${where(f)}\n  ${f.detail}`).join("\n");
    say("KRATE", `${head}\n\nThis one can't be ported as it is:\n${why}\n\nFix that in the project, or tell me a smaller piece of it to port, and I'll look again.`, null, { variant: "ask" });
    return;
  }
  const work = changes.length
    ? `\n\nWhat the port changes:\n${changes.map((f) => `• ${f.title}${where(f)}`).join("\n")}`
    : "\n\nNothing in it needs changing: it ports as it is.";
  // On the session, so it survives a restart and a failed port can be
  // tried again through the same door.
  state.session.portSource = source;
  clearAnsweredActions();
  say("KRATE", `${head}${work}${needsLine}\n\nThe port rewrites the app against Krate's SDK and keeps your original untouched. Press Port it and it comes out as one file.`, null, {
    variant: "plan",
    actions: [{ label: "Port it", primary: true, run: () => portNow(source) }],
  });
  {
    const rec = state.session.messages[state.session.messages.length - 1];
    if (rec) rec.kind = "ask";
  }
  showPlanning("The port plan is ready", "read it in the conversation, or start the work from here", "waiting on you", null,
    [{ label: "Port it", primary: true, run: () => portNow(source) }]);
}

async function portNow(source) {
  if (state.buildingSession) return;
  clearAnsweredActions();
  await buildNow(`Port ${baseName(source)}`, [], false, "", "", source);
}

/* Something was typed while a build was running. Two honest answers, and
 * the person picks. The words stay in the box until they do, so backing out
 * of the sheet loses nothing. */
function askMidBuild(text) {
  const sheet = $("midSheet");
  if (!sheet) {
    // No sheet in this shell: fall back to the old behaviour rather than
    // dropping what was typed.
    return queueMidBuild(text);
  }
  const short = Array.from(text).length > 90 ? clip(text, 90) + "…" : text;
  $("midSub").textContent = `"${short}"`;
  sheet.classList.remove("hidden");
  state.midText = text;
}

function queueMidBuild(text) {
  state.queued = text;
  $("prompt").value = "";
  autoGrow($("prompt"));
  syncSendReady();
  say("YOU", text);
  // An answer to what the person chose, so it stays in sight; folded into
  // the build's live "Thinking" it was hidden until the build ended.
  say("KRATE", "Noted. I'll do that as soon as this one is finished.");
  $("composerHint").textContent = "Queued for after this build";
}

/* Stop what is running and start again from the new words. The old build's
 * partial work is gone either way, so say that in the sheet rather than
 * discovering it afterwards. */
async function replaceWithMidBuild(text) {
  $("prompt").value = "";
  autoGrow($("prompt"));
  // Clear the queue first: stopBuild settles the build, and a queued thought
  // left behind would run after the replacement and build twice.
  state.queued = null;
  // This stop is a redirect, not an abandonment. Without the flag the
  // transcript picked up a bare "stopped" line and the stage showed the
  // "Stopped. / Resume build" card for a build nobody wanted resumed --
  // one second before the replacement started and covered it.
  state.replacing = true;
  say("KRATE", "Stopping that one. Building this instead.");
  try {
    await stopBuild();
  } finally {
    // Cleared on a TIMER, not the moment stop returns.
    //
    // stopBuild settles the build itself, but the engine's own exit event
    // can still be in flight and arrives after this line -- and the guard
    // that keeps a redirect from painting the red "v1 stopped / Try again"
    // card reads this flag. So the card appeared anyway, telling somebody
    // who had just redirected the build that it had failed, above the very
    // line saying what was being built instead (K-817). Three seconds is
    // far longer than the exit takes and costs nothing: the only thing
    // this flag suppresses is a failure notice for a build we ended on
    // purpose.
    setTimeout(() => { state.replacing = false; }, 3000);
  }
  syncSendReady();
  // The ORIGINAL request travels with the new words.
  //
  // This sent `text` alone, so "add a little nicer UI in that" arrived at
  // the agent as the whole brief -- no paint app, no canvas, no tools --
  // and it answered, reasonably, "there is no prior app here for me to
  // restyle; what should this desktop app actually do?" A person who had
  // just described a paint program in detail was asked what they wanted,
  // and their addition had silently replaced their request instead of
  // joining it (K-816).
  //
  // A mid-build comment is an ADDITION to what is being built, which is
  // exactly what the person means by typing it while they watch. So the
  // brief is both: what they asked for, and the change they just made to
  // it. Only when there IS an original -- a redirect in an empty session
  // is its own first request.
  const original = String((state.session && state.session.title) || "").trim();
  const first = state.session && state.session.messages
    ? (state.session.messages.find((m) => m.who === "YOU") || {}).body
    : "";
  const brief = String(first || original || "").trim();
  const combined = brief && brief !== text
    ? `${brief}\n\nAlso, and this is part of the same app, not a separate one: ${text}`
    : text;
  // silent: the YOU line is said by make itself, and saying it here too put
  // the request in the transcript twice.
  make(combined, { pastAgentCheck: true, spokenAs: text });
}

function submitInSession() {
  const text = $("prompt").value.trim();
  if (!text) return;
  if (webSignInFirst(text)) return;
  // Same guard as Home. In a session with no app yet a greeting would start
  // a build; in one with an app it would be read as a change to make.
  if (isJustAGreeting(text)) {
    $("prompt").value = "";
    autoGrow($("prompt"));
    syncSendReady();
    say("YOU", text);
    say("KRATE", state.session && state.session.result
      ? "Hello. Tell me what to change and I'll make it."
      : "Hello. Tell me what the app should do and I'll build it.");
    return;
  }
  if (state.buildingSession) {
    if (state.session && state.buildingSession.id === state.session.id) {
      // Words typed mid-build mean one of two things and we cannot tell
      // which: "stop, do this instead" or "when you're done, also do this".
      // Guessing was wrong half the time -- it always queued, so anyone who
      // had changed their mind watched a build they no longer wanted run to
      // the end. Ask, in two words each.
      askMidBuild(text);
    } else {
      // A different session is building. Silence here would eat the words.
      say("KRATE", `"${state.buildingSession.title}" is still being made, one app at a time. This will be ready to send once it finishes.`);
    }
    return;
  }
  const s = state.session;
  if (s && !s.result && s.failedRequest && !state.planning) {
    $("prompt").value = "";
    if (/^\s*(resume|continue|keep going|go on|try again|retry|finish( it)?|build( it)?)\s*[.!]*\s*$/i.test(text)) {
      say("YOU", text);
      say("KRATE", "Resuming the same build.");
      return make(s.failedRequest, { silent: true });
    }
    say("YOU", text);
    say("KRATE", "Folding that in and building again.", null, { variant: "note" });
    return make(`${s.failedRequest}\n\n(After the stopped build, they added: ${text})`, { silent: true });
  }
  make(text);
}

$("loginBtn").addEventListener("click", login);
$("homeSend").addEventListener("click", startFromHome);
$("homePort")?.addEventListener("click", (e) => { e.preventDefault(); startPortFromHome(); });


/* Speak it. Browser speech recognition, which the webview provides, so
 * nothing is installed and no audio leaves the machine except through the
 * engine the OS already uses for dictation. The button was decorative. */
/* ---- speaking instead of typing ---------------------------------------
 *
 * The webview provides webkitSpeechRecognition (probed in the running
 * window: SpeechRecognition undefined, webkitSpeechRecognition a
 * function). macOS still gates it behind two things the bundle has to
 * declare -- NSSpeechRecognitionUsageDescription and the audio-input
 * entitlement -- and the entitlement was false, so every attempt was
 * denied before a prompt could appear.
 *
 * Rules this follows:
 *   - what is already typed is never destroyed; speech appends
 *   - interim words appear as they are heard, so it is obviously live
 *   - pressing again stops it, and it stops itself on silence
 *   - a refusal says which refusal it was, and the message clears
 */
(function voiceInput() {
  const Rec = window.SpeechRecognition || window.webkitSpeechRecognition;
  const pairs = [
    { btn: $("homeVoiceBtn"), field: $("homePrompt"), hint: $("homeHint") },
    { btn: $("voiceBtn"), field: $("prompt"), hint: $("composerHint") },
  ].filter((x) => x.btn && x.field);
  if (!pairs.length) return;

  const say = (hint, text) => {
    if (!hint) return;
    if (hint.dataset.was === undefined) hint.dataset.was = hint.textContent;
    hint.textContent = text;
  };
  const restore = (hint) => {
    if (!hint || hint.dataset.was === undefined) return;
    hint.textContent = hint.dataset.was;
    delete hint.dataset.was;
  };

  if (!Rec) {
    for (const { btn, hint } of pairs) {
      btn.title = "Speech input is not available in this window";
      btn.addEventListener("click", () => {
        say(hint, "Speech input is not available here. Type it instead.");
        setTimeout(() => restore(hint), 4000);
      });
    }
    return;
  }

  let active = null;

  for (const { btn, field, hint } of pairs) {
    btn.title = "Say it out loud";

    btn.addEventListener("click", () => {
      // Pressing again is stop. Without this the only way out was silence.
      if (active) {
        active.stop();
        return;
      }

      const rec = new Rec();
      rec.lang = navigator.language || "en-US";
      rec.interimResults = true;
      rec.continuous = false;
      rec.maxAlternatives = 1;

      // Anything already typed is kept and spoken words are added to it.
      const base = field.value.trim();
      let heard = "";

      // Settles once. `onend` fires after `onerror`, and a second settle
      // restored the hint over the refusal that had just been written
      // there -- so a blocked microphone showed nothing at all (K-794).
      let settled = false;
      const settle = () => {
        if (settled) return;
        settled = true;
        active = null;
        btn.classList.remove("listening");
        btn.title = "Say it out loud";
        restore(hint);
        // Leave the caret where a person would expect to keep typing.
        field.focus();
        const end = field.value.length;
        try { field.setSelectionRange(end, end); } catch (e) {}
      };

      rec.onstart = () => {
        active = rec;
        btn.classList.add("listening");
        btn.title = "Stop listening";
        say(hint, "Listening. Press again to stop.");
      };

      rec.onresult = (event) => {
        let finalText = "";
        let interim = "";
        for (let i = event.resultIndex; i < event.results.length; i += 1) {
          const chunk = event.results[i][0].transcript;
          if (event.results[i].isFinal) finalText += chunk;
          else interim += chunk;
        }
        if (finalText) heard = (heard + " " + finalText).trim();
        const shown = (heard + " " + interim).trim();
        field.value = base ? `${base} ${shown}`.trim() : shown;
        // Keep the box growing and the send button lighting up as it fills.
        field.dispatchEvent(new Event("input", { bubbles: true }));
      };

      rec.onerror = (event) => {
        // The two refusals mean different things in a tab than on a
        // desktop, and the desktop wording sends a browser user to the
        // wrong place entirely: a tab's microphone permission is granted
        // in the address bar, and System Settings has nothing to do with
        // it. Everything else reads the same on both.
        const why = {
          "not-allowed": tauri
            ? "Krate needs microphone permission. Allow it in System Settings, Privacy and Security."
            : "Your browser blocked the microphone. Allow it from the address bar, then press the microphone again.",
          "service-not-allowed": tauri
            ? "macOS blocked speech recognition for this app."
            : "Your browser blocked speech recognition on this page.",
          "no-speech": "Did not catch that. Press the microphone and try again.",
          "audio-capture": "No microphone was found.",
          "network": "Speech recognition needs a connection.",
        }[event.error] || "Speech input stopped.";
        settle();
        say(hint, why);
        setTimeout(() => restore(hint), 5000);
      };

      rec.onend = settle;

      // One line before the browser's own prompt, so the permission
      // dialog that appears next is expected rather than a surprise.
      // `onstart` replaces it with "Listening" once the microphone is on.
      if (!tauri) say(hint, "Your browser will ask to use the microphone. Allow it, then talk.");

      try {
        rec.start();
      } catch (err) {
        settle();
        say(hint, "Could not start listening.");
        setTimeout(() => restore(hint), 4000);
      }
    });
  }
})();

// Enter sends -- the way every chat on earth works. Shift+Enter keeps the
// newline for anyone writing a longer brief.
$("homePrompt").addEventListener("keydown", (e) => {
  if (e.key === "Enter" && !e.shiftKey && !e.isComposing) { e.preventDefault(); startFromHome(); }
});

/* Both composers grow to fit what is typed, up to a cap. A one-line box
 * that scrolls internally is the single most common way a text field feels
 * cheap. */
function autoGrow(el) {
  el.style.height = "auto";
  el.style.height = Math.min(el.scrollHeight, 132) + "px";
}

/* The send button goes live the moment there is something to send.
 * A permanently identical button gives no sign the box heard anything;
 * lighting it on the first character is the cheapest possible "ready". */
function syncSendReady() {
  const pairs = [
    { field: $("homePrompt"), button: $("homeSend") },
    { field: $("prompt"), button: $("send") },
  ];
  for (const { field, button } of pairs) {
    if (!field || !button) continue;
    button.classList.toggle("ready", field.value.trim().length > 0);
  }
  syncSendMode();
}

/* Is a BUILD running in the session on screen right now? Only a build: the
 * planning round trip is a few seconds with no process to kill, and typing
 * during it is an answer to a question rather than an interruption. A build
 * in a DIFFERENT session does not count either -- the button below THIS box
 * cannot stop that one. */
function busyHere() {
  const b = state.buildingSession;
  return !!(b && state.session && b.id === state.session.id);
}

/* The button below the box is Send or Stop depending on what is going on.
 *
 * People reach for that exact spot to stop a running thing, because every
 * chat tool now puts stop there. So while the app is working and the box is
 * empty, it is a stop button. The moment a character is typed it is a send
 * button again, because now there is something to send and pressing it
 * should not throw the work away silently. */
function syncSendMode() {
  const btn = $("send");
  const box = $("prompt");
  if (!btn || !box) return;
  // Untrimmed on purpose. `trim()` is the right test for "is there something
  // worth sending", and the wrong one here: a box holding four spaces LOOKS
  // typed-into, so a person who hits the button is aiming at Send. Trimming
  // kept the square there and their press killed the build.
  const typed = box.value.length > 0;
  const stopMode = busyHere() && !typed;
  const was = btn.classList.contains("stopping");
  btn.classList.toggle("stopping", stopMode);
  // `ready` and `stopping` must never both be on. They set the same property
  // at the same specificity, and `.send.ready` comes later in the sheet, so a
  // stale `ready` painted the stop square blue with a send button's glow.
  if (stopMode) btn.classList.remove("ready");
  btn.title = stopMode ? "Stop this build" : "Make it (Enter)";
  btn.setAttribute("aria-label", stopMode ? "Stop this build" : "Send");
  // The button must be pressable in stop mode even while the build has the
  // send path disabled. Without this the square rendered and did nothing.
  if (stopMode) btn.disabled = false;
  // The mid-build question has an expiry: the build it asks about. If it
  // finished while the sheet sat open, the sheet is asking about something
  // that no longer exists, so put the words back and let them send normally.
  const sheet = $("midSheet");
  if (sheet && !sheet.classList.contains("hidden") && !busyHere()) {
    sheet.classList.add("hidden");
    if (state.midText) {
      box.value = state.midText;
      state.midText = null;
      autoGrow(box);
      btn.classList.add("ready");
    }
  }
  // Say what the button now does, so the square is not a guess. Only on the
  // edges: the hint also carries the queued note and "thinking it through",
  // and rewriting it every keystroke would wipe those.
  const hint = $("composerHint");
  if (!hint || stopMode === was) return;
  if (stopMode) {
    hint.textContent = "Building · the square stops it";
  } else if (busyHere()) {
    hint.textContent = "Still building";
  } else {
    // The build ended. Leave a live note (queued, thinking) alone and only
    // clear the two lines this function wrote, or a stop would erase the
    // "queued - runs when this build finishes" note that is still true.
    if (/the square stops it|^Still building$/.test(hint.textContent)) {
      hint.textContent = "";
    }
  }
}
["prompt", "homePrompt"].forEach((id) => {
  $(id)?.addEventListener("input", syncSendReady);
});
syncSendReady();
["prompt", "homePrompt"].forEach((id) => {
  const el = $(id);
  if (el) el.addEventListener("input", () => autoGrow(el));
});

/* One button, routed by what it currently is. Reading the class rather than
 * recomputing keeps the press and the picture in agreement: whatever the
 * person is looking at is what happens. */
function sendOrStop() {
  // Stop only ever stops the build in THIS session.
  if ($("send").classList.contains("stopping") && busyHere()) return stopBuild();
  submitInSession();
}
$("send").addEventListener("click", sendOrStop);
$("midStopBtn")?.addEventListener("click", () => {
  const text = state.midText;
  state.midText = null;
  $("midSheet").classList.add("hidden");
  if (text) replaceWithMidBuild(text);
});
$("midWaitBtn")?.addEventListener("click", () => {
  const text = state.midText;
  state.midText = null;
  $("midSheet").classList.add("hidden");
  if (text) queueMidBuild(text);
});
$("prompt").addEventListener("keydown", (e) => {
  if (e.key !== "Enter" || e.shiftKey || e.isComposing) return;
  e.preventDefault();
  // Enter never stops a build, even though the button beside it does in stop
  // mode. Pressing that square is aimed at it; Enter on an empty box is a
  // habit, and killing a running build by reflex is not a thing to build in.
  if ($("send").classList.contains("stopping")) return;
  submitInSession();
});
$("backBtn").addEventListener("click", () => {
  // Save, but do not make the person watch it.
  //
  // `session_save` writes to local storage and then to the hub. On a
  // desktop that is a local file and returns at once; in a browser it is a
  // network round trip, and awaiting it here is what made Back take three
  // to five seconds. The save still happens, and it cannot be lost by
  // navigating: the record is written before the request goes out, and
  // `persistSession` already swallows its own failures because history is
  // a convenience that must never block making.
  persist();
  enterHome();
});

/* Your apps had no way out: no back button, no drawer toggle. Both now
   behave exactly as they do on every other view. */
$("appsBackBtn")?.addEventListener("click", () => enterHome());
/* Settings had no way out either: no back, no panel button. */
$("setBackBtn")?.addEventListener("click", () => enterHome());
$("profBackBtn")?.addEventListener("click", () => enterHome());
$("setOpenDocs")?.addEventListener("click", () => {
  invoke("open_external", { url: "https://krate.tech/docs/" }).catch(() => {});
});
$("loginBrowserBtn").addEventListener("click", async () => {
  $("gateError").classList.add("hidden");
  try {
    await beginBrowserSignIn();
    // The krate:// handoff emits the same login-step "done" the device flow
    // uses; beginBrowserSignIn also looks at the account until it lands.
  } catch (err) {
    $("gateError").textContent = signInWords(err);
    $("gateError").classList.remove("hidden");
    $("loginBtn").classList.remove("hidden");
  }
});
$("attachBtn").addEventListener("click", attach);
$("homeAttachBtn").addEventListener("click", attach);
/* "Open a file" is a real refusal in a browser, and it has to be read.
 *
 * On a desktop this opens a file picker and runs what you choose, so a
 * swallowed error was harmless: nothing to say. In a tab there is no
 * engine to run a .krate, and the bridge says so in a sentence worth
 * reading. `.catch(() => {})` threw that sentence away, so the button did
 * nothing at all -- no picker, no message, no sign it had been pressed. */
$("openKrateBtn").addEventListener("click", async () => {
  try {
    await invoke("open_krate");
  } catch (err) {
    // Beside the button that was pressed, which is where a person is
    // already looking. It holds the app count, so it is put back after.
    const note = $("appsCount");
    if (note) {
      const was = note.textContent;
      note.textContent = plainWords(err);
      setTimeout(() => { note.textContent = was; }, 5000);
    }
  }
});
$("cloudBtn").addEventListener("click", openCloud);
$("cloudBackBtn").addEventListener("click", enterHome);
$("cloudRefresh").addEventListener("click", openCloud);
/* Searching asks the HUB, because the client no longer holds every app --
 * it holds the few dozen on the shelves. Debounced so typing a word is one
 * request rather than one per keystroke. */
let cloudSearchTimer = null;
$("cloudSearch").addEventListener("input", () => {
  clearTimeout(cloudSearchTimer);
  cloudSearchTimer = setTimeout(() => {
    // Clearing the box goes back to the shelves rather than to an empty grid.
    if (!$("cloudSearch").value.trim()) state.cloudCat = "all";
    openCloud();
  }, 220);
});
$("appBackBtn").addEventListener("click", () => showView("cloud"));
$("detailRun").addEventListener("click", async () => {
  const app = state.cloudApp;
  if (!app) return;
  const btn = $("detailRun");
  btn.disabled = true;
  btn.textContent = "Opening…";
  try {
    await invoke("cloud_run", { url: app.url });
    // True of the desktop, where Krate runs it behind the wall. A tab only
    // opened the app's page, and promised a prompt that never comes.
    $("detailNote").textContent = tauri
      ? "Opening. It asks your permission before it can do anything."
      : "Its page opened in a new tab. Get the file there to run it on your computer.";
  } catch (err) {
    $("detailNote").textContent = String(err);
  }
  btn.disabled = false;
  btn.textContent = "Open it";
});
$("detailCopy").addEventListener("click", async () => {
  const app = state.cloudApp;
  if (!app) return;
  try {
    await navigator.clipboard.writeText(app.url);
    $("detailNote").textContent = "Link copied. Anyone with it can open this app.";
  } catch {
    $("detailNote").textContent = app.url;
  }
});

/* The link field copies too. Someone who sees a link expects clicking it
   to do something, and the confirmation belongs on the thing they clicked
   rather than in a note further up the page. */
$("detailCode").addEventListener("click", async () => {
  const app = state.cloudApp;
  if (!app || !app.url) return;
  const code = $("detailCode");
  const label = $("detailCodeText");
  try {
    await navigator.clipboard.writeText(app.url);
    const was = label.textContent;
    code.classList.add("copied");
    label.textContent = "Copied";
    setTimeout(() => {
      code.classList.remove("copied");
      // Only put the link back if the page is still showing the same app.
      if (state.cloudApp === app) label.textContent = was;
    }, 1400);
  } catch {
    $("detailNote").textContent = app.url;
  }
});
/* Stopping is a person's decision and must always be one click away: from
   the build stage, from the home bar, and from the live chip in the rail.
   All three call this. */
async function stopBuild() {
  // Stop must ALWAYS end the build in the UI, even when the engine is already
  // gone. The old version leaned entirely on the engine's exit landing in the
  // failure path to move the UI out of "building" -- but if the process had
  // already died (or never started; see K-136), that exit already happened and
  // was missed, so the clock ran forever and Stop looked broken. It was: the
  // founder clicked Stop on a build with no process and nothing changed.
  //
  // So kill whatever is there, then settle the build to "stopped" ourselves.
  // settleBuild is idempotent (buildSettled guards it), so if the engine's real
  // exit does still arrive it is a no-op rather than a double-settle.
  try {
    await invoke("stop_build");
  } catch (err) {
    // Even if the kill call errors, still end the build in the UI -- a Stop
    // that leaves a spinner running is worse than a Stop that logs an error.
    console.warn("stop_build failed:", err);
  }
  if (state.buildChip) {
    const phase = state.buildChip.querySelector("[data-phase]");
    if (phase) phase.textContent = "stopping…";
  }
  // failBuild with the "stopped" reason renders the stopped screen and settles
  // the chip once; the settle-once guard makes a later real exit harmless.
  failBuild("stopped", state.lastRequest || "");
  // And end the building STATE, not just the screen. buildNow's finally
  // clears these when the create promise settles -- but a kill that leaves
  // a zombie IPC never settles the promise, and the stale flag kept the
  // home bar saying "Making…" and silently refused every next build
  // ("cancelled it already but it still shows active", seen live for an
  // hour). buildNow's late finally is harmless after this: delete and
  // null are both idempotent.
  if (state.buildingSession) {
    state.builds.delete(state.buildingSession.id);
    state.buildingSession = null;
  }
  renderBuilding();
}

$("stopBtn").addEventListener("click", stopBuild);
// The stage's own answer path (K-760). "Answer it" does not answer anything
// by itself -- it puts the cursor where the answer is typed, because the
// composer is on the far side of the window from the card the person is
// reading and a button that only says "type over there" is no help.
$("planAnswerBtn").addEventListener("click", () => {
  const box = $("prompt");
  if (!box) return;
  box.disabled = false;
  try { box.focus(); } catch (e) {}
});
// The escape hatch, kept honest: the cost is already printed above this
// button, so pressing it is a choice somebody made with the facts.
$("planSkipBtn").addEventListener("click", () => {
  if (!state.planning) return;
  finishPlanningAndBuild();
});
$("openBtn").addEventListener("click", () => openApp());
// Called with nothing on purpose: Ship it on the done card shares the app
// that card is showing, which is the newest. Binding openSendSheet directly
// would pass the MouseEvent as the version to share -- harmless in browsers
// where an event has no `path`, and not something to depend on, since older
// Chrome gave events exactly that property.
$("pubGo").addEventListener("click", publishFromSheet);
document.querySelector('[data-close="publishSheet"]').addEventListener("click", () => {
  state.loginSurface = "gate";
  clearInterval(state.pubSigninPoll);
  $("pubSignin").classList.add("hidden");
  $("pubForm").classList.remove("hidden");
});
$("pubShotPick").addEventListener("click", () => pickPublishImage("shot"));
// The card's icon is the app's own: changing it here changes the app, so
// the gallery, the phones and every link show the same one (IC-1017).
$("pubIconPick").addEventListener("click", () => openIconSheet($("pubIconPick")));
function paintPublishIcon() {
  const img = $("pubIconImg");
  img.src = appIconSrc(state.session && state.session.result);
  img.classList.remove("hidden");
  $("pubIconNone").classList.add("hidden");
}
document.addEventListener("kr-icon", () => {
  if (!$("publishSheet").classList.contains("hidden")) paintPublishIcon();
});
/* Source, from the card and from the sheet. `reveal` shows the folder in
   Finder or Explorer, which is where a developer wants to be: their own
   editor is one keystroke from there, and we do not have to guess which
   editor that is. */
async function openSourceFolder() {
  const app = currentApp();
  const btn = $("sourceBtn");
  const dir = await sourceDirOf(app);
  if (!dir) {
    // Never fail silently: a button that does nothing when pressed is the
    // thing this whole pass is meant to remove.
    if (btn) {
      const was = btn.textContent;
      btn.textContent = "No source folder";
      setTimeout(() => { btn.textContent = was; }, 1800);
    }
    return;
  }
  try {
    await invoke("reveal", { path: dir });
  } catch (e) {
    // In a tab there is no folder to reveal: the bridge downloads the
    // project and answers with a sentence saying so ("Downloaded the
    // project: 4 files ..."), delivered as a refusal. Swallowing it made
    // Source look dead on the web -- the zip arrived with no word about it.
    const words = String((e && e.message) || e || "").trim();
    if (words) say("KRATE", words, null, { variant: "note" });
  }
}
$("sourceBtn")?.addEventListener("click", openSourceFolder);
$("infoOpenSource")?.addEventListener("click", openSourceFolder);
$("infoCopySource")?.addEventListener("click", async () => {
  const dir = await sourceDirOf(currentApp());
  const btn = $("infoCopySource");
  if (!dir || !btn) return;
  try { await navigator.clipboard.writeText(dir); btn.textContent = "Copied"; } catch (e) {}
  setTimeout(() => { btn.textContent = "Copy the path"; }, 1400);
});
$("infoCopyCmd")?.addEventListener("click", async () => {
  const btn = $("infoCopyCmd");
  const cmd = $("infoCmd")?.textContent || "";
  if (!cmd || !btn) return;
  try { await navigator.clipboard.writeText(cmd); btn.textContent = "Copied"; } catch (e) {}
  setTimeout(() => { btn.textContent = "Copy the command"; }, 1400);
});

$("infoBtn").addEventListener("click", () => setPane("details"));
// The welcome note closes and puts the cursor where the work starts.
$("welcomeGo")?.addEventListener("click", () => {
  $("welcomeSheet").classList.add("hidden");
  // Straight into the box they came to type in. A modal that closes onto a
  // page with no obvious next step has only cost them a click.
  const box = document.querySelector("#viewHome textarea, #viewHome input[type=text]");
  if (box) {
    try { box.focus(); } catch (e) {}
  }
});

async function openPlanSheet() {
  // The desktop has no free-app allowance -- builds there run on the
  // person's own machine with their own AI -- so the "What is free" rows
  // are the browser's alone. On the desktop the sheet is only the sharing
  // part.
  if (tauri) {
    openShareOnly();
    return;
  }
  $("planNote").textContent = "";
  renderFreeCount();
  $("planSheet").classList.remove("hidden");
  fillReferral();
}

/* Share Krate on a desktop: only the sharing part. The free-app rows are the
 * browser's plan ("Made by Krate's AI") and were wrong here. Signed out, the
 * link is krate.tech itself; signed in, their own invite link. */
function openShareOnly() {
  const sheet = $("planSheet");
  sheet.classList.add("kr-shareonly");
  const h = sheet.querySelector("h2"); if (h) h.textContent = "Share Krate";
  $("planSub").textContent = "Send it to someone who builds things. Krate Studio is free on their computer with their own AI.";
  $("refLink").value = "https://krate.tech";
  $("refStat").textContent = "Sign in to get your own link and see who joined through it.";
  $("refBlock").classList.remove("hidden");
  $("planNote").textContent = "";
  sheet.classList.remove("hidden");
  fillReferral();
}

/// The referral corner of the plan sheet: your link, and how many people
/// joined through it. Needs a signed-in account; hides otherwise.
async function fillReferral() {
  try {
    const me = await invoke("me_info");
    const r = me && me.referral;
    if (!r || !r.code) return;
    $("refLink").value = `https://krate.tech/login/?ref=${r.code}`;
    $("refStat").textContent =
      r.count === 0 ? "Nobody yet."
      : `${r.count} ${r.count === 1 ? "person has" : "people have"} joined through your link.`;
    $("refBlock").classList.remove("hidden");
  } catch (e) { /* not signed in: the block stays hidden */ }
}
$("refCopy")?.addEventListener("click", () => {
  const inp = $("refLink");
  inp.select();
  try { navigator.clipboard.writeText(inp.value); } catch (e) { document.execCommand("copy"); }
  $("refCopy").textContent = "Copied";
  setTimeout(() => { $("refCopy").textContent = "Copy"; }, 1500);
});
loadPlanMakes();

// The three painters the browser shell repaints with when ANOTHER TAB
// writes.
//
// bridge.js's keepTabsInStep listens for `storage` and calls
// window.renderSessions / window.renderShelf / window.renderFreeCount --
// and none of them were ever put on `window`, so every one of those calls
// was a silent no-op and the whole cross-tab repaint has never once run.
// A `typeof x === "function"` guard around a name that does not exist
// fails quietly forever, which is why nobody noticed.
//
// Exposed here rather than declaring them global, so the seam is one
// visible line instead of three scattered definitions changing shape.
window.renderSessions = renderSessions;
window.renderShelf = renderShelf;
window.renderFreeCount = renderFreeCount;

/* ---- support: a real conversation ------------------------------------ */
function supKeys() {
  try { return JSON.parse(lsGet("krateSupKeys") || "[]"); } catch (e) { return []; }
}
function rememberSupKey(ref) {
  try {
    const keys = supKeys();
    keys.unshift(ref);
    personSet("krateSupKeys", JSON.stringify(keys.slice(0, 20)));
  } catch (e) {}
}
/* Is there an account behind this sheet? Signed in, the hub already knows
 * where to reply and the thread is enough. Signed out, an address is the
 * only way an answer can reach anyone, so the field says it is needed
 * before Send is pressed, not in a 400 after (K-785). */
function supportSignedIn() {
  return Boolean(state.account && state.account.signed_in);
}
async function openSupportSheet() {
  $("supNote").textContent = "";
  const signedIn = supportSignedIn();
  $("supEmail").classList.toggle("hidden", signedIn);
  $("supEmail").placeholder = "Your email, so the reply can reach you (required)";
  $("supIntro").textContent = signedIn
    ? "A real person answers, in this same thread. Replies show up right here."
    : "A real person answers. Replies show up right here and go to your email as well.";
  $("supportSheet").classList.remove("hidden");
  renderSupportTickets();
}
async function renderSupportTickets() {
  const box = $("supTickets");
  box.innerHTML = "";
  try {
    const out = await invoke("support_list", { keys: supKeys() });
    for (const t of (out.tickets || [])) {
      const d = document.createElement("div");
      d.className = "sup-tick";
      d.innerHTML = '<div class="sup-head"><b></b><span class="sup-status"></span></div>'
        + '<div class="sup-msgs"></div>'
        + '<div class="sup-replyrow"><input class="makeit-email" placeholder="Reply…" /><button class="btn">Send</button></div>';
      d.querySelector("b").textContent = t.subject;
      d.querySelector(".sup-status").textContent = t.status;
      const msgs = d.querySelector(".sup-msgs");
      for (const m of t.messages) {
        const el = document.createElement("div");
        el.className = "sup-msg" + (m.who === "krate" ? " krate" : "");
        el.textContent = m.text;
        const who = document.createElement("span");
        who.className = "sup-who";
        who.textContent = (m.who === "krate" ? "Krate support" : "you") + " · " + new Date(m.at).toLocaleString();
        el.appendChild(who);
        msgs.appendChild(el);
      }
      const input = d.querySelector("input");
      d.querySelector("button").addEventListener("click", async () => {
        const line = input.value.trim();
        if (!line) return;
        const ref = supKeys().find((k) => k.id === t.id) || { id: t.id, key: "" };
        try {
          await invoke("support_reply", { id: t.id, key: ref.key || "", message: line });
          renderSupportTickets();
        } catch (err) { $("supNote").textContent = String(err); }
      });
      box.appendChild(d);
    }
  } catch (e) { /* offline: the new-ticket form still works next time */ }
}
$("supportBtn")?.addEventListener("click", openSupportSheet);
$("supSend")?.addEventListener("click", async () => {
  const subject = $("supSubject").value.trim();
  const body = $("supBody").value.trim();
  const email = $("supEmail").value.trim();
  if (!subject || !body) { $("supNote").textContent = "Say what it is about, and what happened."; return; }
  // Checked here, in a sentence, rather than by the hub's 400 shown with
  // an "Error:" in front of it. The hub keeps its own check.
  if (!supportSignedIn() && !/^[^\s@]+@[^\s@]+\.[^\s@]{2,}$/.test(email)) {
    $("supNote").textContent = "Add your email first, so the answer can reach you.";
    $("supEmail").focus();
    return;
  }
  $("supSend").disabled = true;
  // Whatever support will need to find the fault travels with the ticket:
  // when a session is open, its report (the conversation, the build's
  // record, the app's manifest and source, this machine) is sent first and
  // named in the ticket, so nobody has to ask "which build?" and "can you
  // send the log?" as the first reply. A report that cannot be gathered
  // never stops the ticket: the words still go.
  let attached = "";
  try {
    if (state.session) {
      const info = await invoke("report_collect", { session: state.session.id });
      const said = takeReportKey(await invoke("report_send", { path: info.path, session: state.session.id, note: subject }));
      attached = `\n\n[${said}: ${(info.files || []).join(", ")}]`;
    }
  } catch (e) {
    attached = `\n\n[no report could be gathered: ${plainWords(e)}]`;
  }
  const where = `\n[${tauri ? "Studio desktop" : "Studio web"} · ${navigator.platform || ""}` + (state.session ? ` · session ${state.session.id}` : "") + "]";
  try {
    const out = await invoke("support_new", { subject, message: body + attached + where, email, session: state.session ? state.session.id : "" });
    if (out && out.id) rememberSupKey({ id: out.id, key: out.key });
    $("supSubject").value = ""; $("supBody").value = "";
    $("supNote").textContent = supportSignedIn()
      ? "Sent. The reply lands right here."
      : "Sent. The reply lands right here, and in your email.";
    renderSupportTickets();
  } catch (err) { $("supNote").textContent = String((err && err.message) || err); }
  $("supSend").disabled = false;
});
{
  const g = $("galleryBtn");
  // Settings closes first, or it stayed over the gallery.
  if (g) g.addEventListener("click", () => { try { closeSettings(); } catch (e) {} showView("cloud"); });
}
$("reportBtn")?.addEventListener("click", openReportSheet);
$("repSend")?.addEventListener("click", sendReport);
$("repReveal")?.addEventListener("click", async () => {
  if (!state.report) return;
  // In a browser "reveal" downloads the file and then SAYS so. That
  // sentence is the useful part -- without it a file appears in the
  // downloads folder with nothing on screen explaining why.
  try {
    await invoke("reveal", { path: state.report.path });
  } catch (err) {
    const note = $("repResult");
    if (note) note.textContent = plainWords(err);
  }
});
$("retryBtn").addEventListener("click", () => {
  const again = state.lastFailed;
  show("idle");
  if (!again) return;
  // Straight back to the build, not back through the plan.
  //
  // `make` runs the conversation gate, which exists so a request nobody
  // could build becomes a question rather than an app. On a RETRY that
  // conversation has already happened: this exact request was planned,
  // the plan was agreed, and the build failed for its own reasons. Going
  // through the gate again showed the same plan and asked the person to
  // press "Build it" a second time for a request they had already
  // approved, at the moment they are least patient with the product.
  //
  // `state.lastFailed` is the ENRICHED request `finishPlanningAndBuild`
  // built: the words, the answers given to the AI's questions, and the
  // agreed plan folded in. Handing that straight to `buildNow` retries
  // exactly what was attempted. A request that never reached a plan (a
  // change to an existing app, say) has no such text, and goes back
  // through `make` as before.
  retryFailed(again);
});

/* Try again, from the card or the receipt: the same build again, straight
 * to the engine. The words were already said and the plan agreed, so
 * nothing is posted or planned a second time. A change to a built app is
 * retried as a change. */
function retryFailed(again) {
  if (!again || state.buildingSession) return;
  show("idle");
  // A failed port is ported again, from its folder (it went down the
  // make path and built a new app from the words "Port todo-app").
  const portSource = state.session && !(state.session.result && state.session.result.path) && state.session.portSource;
  if (portSource) { buildNow(again, [], false, "", "", portSource); return; }
  const revising = !!(state.session && state.session.result && state.session.result.path);
  buildNow(again, [], revising, "", "");
}
// The failure card's second door: a different brain, one click away. The
// sheet it opens is the same AI picker as everywhere else.
$("switchAiBtn")?.addEventListener("click", openAiSheet);

/* "We'll make it for you": the human fallback. Everything a person at
 * Krate needs is already in the session -- the request and the answers
 * given to the AI's questions -- so the sheet only has to ask for an
 * email to send the finished file back to. */
function openMakeitSheet() {
  const s = state.session;
  const msgs = (s && s.messages) || [];
  const first = msgs.find((m) => m.who === "YOU");
  const req = (s && s.failedRequest) || (first ? first.body : "");
  if (!req) return;
  // Their answers: every later message of theirs, in their own words.
  const answers = msgs
    .filter((m) => m.who === "YOU" && m !== first)
    .map((m) => m.body)
    .join("\n");
  state.makeit = { request: req, answers, why: $("failWhy").textContent || "" };
  $("makeitRecap").textContent =
    "“" + clip(req, 160) + (Array.from(req).length > 160 ? "…" : "") + "”";
  $("makeitNote").textContent = "";
  // Ask for the email once, ever: the GitHub sign-in deliberately never
  // gives us one (minimum scope), so the first send remembers it.
  try {
    const known = localStorage.getItem("krateMakeitEmail") || "";
    if (known && !$("makeitEmail").value) $("makeitEmail").value = known;
  } catch (e) {}
  $("makeitSend").disabled = false;
  $("makeitSend").textContent = "Send the request";
  $("makeitSheet").classList.remove("hidden");
  $("makeitEmail").focus();
}
$("makeitBtn")?.addEventListener("click", openMakeitSheet);
$("makeitSend")?.addEventListener("click", async () => {
  const email = ($("makeitEmail").value || "").trim();
  if (!/^[^\s@]+@[^\s@]+\.[^\s@]{2,}$/.test(email)) {
    $("makeitNote").textContent = "That does not look like an email address.";
    return;
  }
  $("makeitSend").disabled = true;
  $("makeitSend").textContent = "Sending…";
  try {
    await invoke("make_for_me", {
      email,
      request: state.makeit.request,
      answers: state.makeit.answers,
      agent: state.agent || "",
      why: state.makeit.why,
    });
    try { personSet("krateMakeitEmail", email); } catch (e) {}
    $("makeitSend").textContent = "Sent";
    // Not "the finished file lands in your inbox, usually within a day".
    // That was a delivery time with no queue, no staffing and no SLA
    // behind it -- one person reads these (IC-425). Say what is true:
    // it arrived, somebody will read it, and nothing is promised back.
    $("makeitNote").textContent =
      "Sent. We read what failed, and it makes Krate better.";
  } catch (err) {
    $("makeitSend").disabled = false;
    $("makeitSend").textContent = "Send the request";
    $("makeitNote").textContent = String(err);
  }
});
["agentChip", "agentChip2", "builtByChip"].forEach((id) => {
  const chip = $(id);
  if (chip) chip.addEventListener("click", openAiSheet);
});
$("buildingNowOpen")?.addEventListener("click", () => {
  if (state.buildingSession) openSession(state.buildingSession);
});
$("buildingNowStop")?.addEventListener("click", stopBuild);
// Settings is a dock page now; the old titlebar gear became the theme
// switch. The sheet stays reachable from the page's own controls.
$("settingsBtn")?.addEventListener("click", openSettings);
$("accountBtn").addEventListener("click", openAccount);
$("changeDirBtn").addEventListener("click", async () => {
  // A browser has no folder to choose: downloads go where the browser
  // puts them. The bridge says exactly that, and without a catch the
  // sentence was thrown away and the button did nothing.
  let dir;
  try {
    dir = await invoke("pick_folder");
  } catch (err) {
    const value = $("outDirValue");
    if (value) {
      const was = value.textContent;
      value.textContent = plainWords(err);
      setTimeout(() => { value.textContent = was; }, 5000);
    }
    return;
  }
  if (dir) {
    state.outDir = dir;
    $("outDirValue").textContent = dir;
    await invoke("settings_set", { settings: { out_dir: dir, agent: state.agent } })
      .catch(() => {});
  }
});
/* Signing out lands on the sign-in page, wherever it was pressed.
 *
 * The profile row used to stay on the profile page ("signing out is not
 * leaving the app"), and the founder pressed it and saw nothing change:
 * no way back to signing in, no sign that anything had happened. One
 * function now, so the account sheet, the profile row and the sidebar's
 * menu all end in the same place. */
async function signOutToGate() {
  try { await invoke("account_logout"); } catch (e) {
    // Still signed in: said, and the person stays where they are. It used
    // to show the sign-in page, then bounce back home three seconds later.
    toastish(`Could not sign out: ${String(e && e.message ? e.message : e).replace(/^error:\s*/i, "")}`);
    return;
  }
  state.account = null;
  // In a tab, signing out is leaving: the site's front page is where a
  // signed-out person belongs, and it is one press from signing back in.
  if (!tauri) { location.replace("/"); return; }
  // The button may live on a sheet or the settings dialog; nothing may be
  // left floating over the gate.
  document.querySelectorAll(".sheet-wrap").forEach((w) => w.classList.add("hidden"));
  try { closeSettings(); } catch (e) {}
  // Signed out from the drawer on a narrow window: close it, or its dimming
  // layer stays over the sign-in page and nothing on it can be pressed.
  const scrim = $("sideScrim");
  if (scrim && !scrim.hidden) scrim.click();
  $("gateStart").classList.remove("hidden");
  $("gateCode").classList.add("hidden");
  renderAccount();
  showView("gate");
  // One action on the first screen. The code path is the fallback for a
  // browser hand-off that is not going to arrive; it appears when the wait
  // says so, or the moment the browser path errors -- not as a second
  // button competing with the first before anything has gone wrong.
  clearTimeout(state.gateFallback);
  state.gateFallback = setTimeout(() => $("loginBtn").classList.remove("hidden"), 15000);
}
$("logoutBtn").addEventListener("click", signOutToGate);
/* Every close button, by what it DOES rather than what it looks like.
 *
 * This bound to .sheet-close, which is a styling class -- so when the AI
 * dialog was rebuilt with the settings dialog's .set-close button, it kept
 * the data-close attribute that says which panel to shut and lost the
 * listener that reads it. The button was correct and inert.
 *
 * Selecting on [data-close] fixes that permanently: the attribute is the
 * contract, and any button that carries it closes what it names no matter
 * which class it wears. */
document.querySelectorAll("[data-close]").forEach((b) =>
  b.addEventListener("click", () => $(b.dataset.close)?.classList.add("hidden")),
);
document.querySelectorAll(".sheet-wrap").forEach((w) =>
  w.addEventListener("click", (e) => { if (e.target === w) { w.classList.add("hidden"); sheetClosed(w); } }),
);
/* A sheet closed by a click outside or Escape ends what it started, the
 * same as its X: a publish sign-in left running wrote a later gate code
 * into the hidden sheet and, when the account landed, published an app the
 * person had walked away from (K-971). */
function sheetClosed(w) {
  if (w && w.id === "publishSheet") {
    state.loginSurface = "gate";
    clearInterval(state.pubSigninPoll);
    $("pubSignin").classList.add("hidden");
    $("pubForm").classList.remove("hidden");
  }
}
// Escape closes an open sheet, same as clicking outside it. A panel the
// keyboard cannot back out of reads as a trap.
document.addEventListener("keydown", (e) => {
  if (e.key !== "Escape" && e.key !== "Esc" && e.keyCode !== 27) return;
  // The sheet on top: the last open one. The first in the page is Settings,
  // so Escape over the AI or Support sheet closed Settings underneath and
  // left the sheet the person was looking at (K-993).
  const all = [...document.querySelectorAll(".sheet-wrap:not(.hidden)")];
  const open = all[all.length - 1];
  if (!open) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  if (open.id === "setSheet") { closeSettings(); return; }
  open.classList.add("hidden"); sheetClosed(open);
});

/* Dragging the window by its title bar.
 *
 * `-webkit-app-region: drag` did not move the window through several
 * attempts. Tauri's `startDragging` hands the drag to the window manager,
 * which is what a native title bar does internally.
 *
 * Delegated from `document` rather than bound per `.titlebar`: the bars live
 * inside views that are hidden at load, and a per-element binding also has to
 * be redone whenever markup is re-rendered. One capturing listener cannot miss
 * one. `capture: true` so it runs before anything inside the bar can stop the
 * event.
 *
 * Failures are logged rather than swallowed. A silent no-op is exactly how
 * this bug survived three rounds of "fixed". */
document.addEventListener("mousedown", (e) => {
  if (e.button !== 0) return;
  const bar = e.target.closest && e.target.closest(".titlebar");
  if (!bar) return;
  if (e.target.closest("button, input, a, .agent-chip")) return;
  const win = tauri && tauri.window &&
    (tauri.window.getCurrentWindow ? tauri.window.getCurrentWindow() : tauri.window.appWindow);
  if (!win || !win.startDragging) {
    console.warn("[drag] no window handle; the title bar cannot move the window");
    return;
  }
  e.preventDefault();
  Promise.resolve(win.startDragging()).catch((err) => {
    console.warn("[drag] startDragging refused:", err);
  });
}, true);

document.addEventListener("dblclick", (e) => {
  const bar = e.target.closest && e.target.closest(".titlebar");
  if (!bar || e.target.closest("button, input, a, .agent-chip")) return;
  const win = tauri && tauri.window &&
    (tauri.window.getCurrentWindow ? tauri.window.getCurrentWindow() : tauri.window.appWindow);
  if (win && win.toggleMaximize) Promise.resolve(win.toggleMaximize()).catch(() => {});
}, true);

if (tauri) {
  // A rejected listen was invisible once: the capabilities grant was
  // missing, invokes worked, and the build screen froze on stage one with
  // an empty log. Surfacing the rejection into the log is the tripwire.
  tauri.event.listen("engine-line", (e) => onEngineLine(e.payload))
    .catch((err) => onEngineLine(`(!) event channel failed: ${err}`));
  tauri.event.listen("login-step", (e) => onLoginStep(e.payload))
    .catch(() => {});
  // The dashboard's krate://org/ links (IC-958): one that arrived while
  // Studio was open, and one that started it.
  tauri.event.listen("org-link", (e) => onOrgLink(e.payload))
    .catch(() => {});
  invoke("take_org_link").then((link) => { if (link) onOrgLink(link); }).catch(() => {});
  startOrgSync();
  tauri.event.listen("build-shot", (e) => onBuildShot(e.payload))
    .catch(() => {});
  // A newer interface arrived and checked out (IC-998, live_ui.rs). It is
  // used from the next start either way; Reload shows it now. Never forced:
  // a reload in the middle of a build would throw away what is on screen.
  tauri.event.listen("ui-update-ready", () => {
    if ($("krUiReady")) return;
    const bar = document.createElement("div");
    bar.id = "krUiReady";
    bar.className = "kr-toast kr-uiready";
    bar.setAttribute("role", "status");
    bar.innerHTML = '<span>Studio’s screens were updated</span><button type="button" class="go">Reload</button><button type="button">Later</button>';
    const [reload, later] = bar.querySelectorAll("button");
    reload.addEventListener("click", () => location.reload());
    later.addEventListener("click", () => bar.remove());
    document.body.appendChild(bar);
    requestAnimationFrame(() => bar.classList.add("on"));
  }).catch(() => {});
  // Install progress, so a two-minute npm run is not a frozen button. The
  // last line is enough: nobody wants npm's full output, they want to see
  // that something is happening.
  tauri.event.listen("agent-install", (e) => {
    const row = document.querySelector(".ai-row .ai-detail.installing");
    if (row) row.textContent = clip(e.payload, 90);
  }).catch(() => {});
}

/* ---- mock backend: design-review mode only ---------------------------- */

/// First-run state for the no-backend mock, kept for the life of the page.
let mockOnboarded = false;
let mockUsage = "unasked";

async function mockInvoke(cmd, args) {
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  switch (cmd) {
    case "account_status":
      return { signed_in: true, login: "you", name: "You" };
    case "account_login":
      onLoginStep({ step: "code", code: "ABCD-1234", url: "github.com/login/device" });
      await sleep(1800);
      onLoginStep({ step: "done", login: "you", name: "You" });
      return;
    case "settings_get":
      return { out_dir: "~/Documents/Krate Apps", agent: "claude", ai_icon: true };
    case "settings_set":
      return;
    // The app's icon (IC-1017), drawn here so the sheet can be worked on.
    case "app_icon":
    case "icon_clear":
      return { own: false, icon: "" };
    case "icon_remake": {
      await sleep(900);
      const hue = Math.floor(Math.random() * 360);
      const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><rect width="512" height="512" fill="hsl(${hue} 55% 32%)"/><circle cx="256" cy="256" r="120" fill="hsl(${(hue + 40) % 360} 90% 80%)"/></svg>`;
      return { own: true, icon: `data:image/svg+xml;base64,${btoa(svg)}` };
    }
    case "icon_use":
      return { own: true, icon: args.picture };
    // With no backend there is nowhere to keep this, so the mock holds it
    // in memory: the interface can be worked on without the welcome
    // reappearing on every reload, and replaying it still works.
    case "usage_get":
      return { answer: mockUsage, counting: false, org_off: false };
    case "usage_set":
      mockUsage = args && args.on ? "yes" : "no";
      return { answer: mockUsage, counting: false, org_off: false };
    case "onboarded_get":
      return mockOnboarded;
    case "onboarded_set":
      mockOnboarded = args && args.done !== false;
      return;
    case "sessions_list":
      return [
        { id: "s-1", title: "a habit tracker", created: 0, updated: Math.floor(Date.now() / 1000) - 7200,
          messages: [{ who: "YOU", body: "a habit tracker", files: [] }, { who: "KRATE", body: "done · habit-tracker.krate · 24 KB" }],
          result: { path: "/tmp/h.krate", name: "habit-tracker.krate", size: "24 KB", asks: ["ui.window:create", "store.kv"], shot: mockShot() } },
        { id: "s-2", title: "a tip splitter for dinners", created: 0, updated: Math.floor(Date.now() / 1000) - 200000,
          messages: [{ who: "YOU", body: "a tip splitter for dinners", files: [] }], result: null },
      ];
    case "session_save":
    case "session_delete":
      return;
    case "agents":
      return [
        { name: "claude", label: "Claude", state: "working", detail: "", remedy: null },
        { name: "codex", label: "Codex", state: "working", detail: "", remedy: null },
        { name: "gemini", label: "Gemini", state: "missing", detail: "not installed", remedy: "npm install -g @google/gemini-cli" },
      ];
    case "pick_files":
      return ["/Users/you/Desktop/sketch.png"];
    case "pick_folder":
      return "/Users/you/Documents/Krate Apps";
    case "create_app":
    case "revise_app": {
      const lines = [
        "==> asking your AI to write the app",
        "  7. writing src/lib.rs (agent)",
        "==> building the component",
        "==> packing the app",
        "==> verifying the permission wall",
      ];
      // Slow enough to walk away from and come back to -- the browsable
      // mock exists to judge exactly that journey, and a three-second
      // "build" cannot show it.
      for (const l of lines) { onEngineLine(l); await sleep(2500); }
      return { path: "/tmp/h.krate", name: "habit-tracker.krate", size: "24 KB",
               asks: ["ui.window:create", "store.kv", "io.args"], shot: mockShot() };
    }
    case "publish":
      await sleep(700);
      return { url: "https://hub.krate.tech/a/v0f2deb8a764", version: 1, updated: false };
    case "app_versions":
      return null;
    // What the AI wrote in the app's listing.toml (IC-1015): all four
    // answered, as the authoring pack asks and check-app holds it to.
    // A preview can hand in another app's (window.__mockDecl), as
    // `krate publish --declaration` printed it.
    case "publish_declaration":
      return window.__mockDecl || { source: "app", listing: { v: 1, category: "productivity", summary: "Tick off daily habits and see your streaks",
        data: ["Keeps your habits on this device"], age: { scary: false, adult: false, strangers: false, money: false } } };
    default:
      return;
  }
}

function mockShot() {
  const c = document.createElement("canvas");
  c.width = 1040; c.height = 640;
  const g = c.getContext("2d");
  g.fillStyle = "#101218"; g.fillRect(0, 0, 1040, 640);
  g.fillStyle = "#ffffff"; g.font = "500 34px Geist, sans-serif";
  g.fillText("Habits", 48, 76);
  const rows = ["Read 20 minutes", "Walk", "No sugar", "Sleep by 11"];
  rows.forEach((t, i) => {
    g.fillStyle = "#16171b";
    g.beginPath(); g.roundRect(48, 120 + i * 92, 944, 72, 14); g.fill();
    g.strokeStyle = i < 2 ? "#6cf4d7" : "#2e323a";
    g.lineWidth = 2;
    g.beginPath(); g.roundRect(76, 142 + i * 92, 28, 28, 8); g.stroke();
    if (i < 2) { g.fillStyle = "#6cf4d7"; g.font = "18px sans-serif"; g.fillText("✓", 82, 163 + i * 92); }
    g.fillStyle = "#ffffff"; g.font = "400 19px Geist, sans-serif";
    g.fillText(t, 128, 166 + i * 92);
  });
  return c.toDataURL();
}

startRotator();
setupDivider();
setupPanel();
mountModes();

boot().then(async () => {
  // Automation hook: KRATE_STUDIO_AUTORUN makes the studio drive one real
  // request the moment it opens -- an end-to-end test without faking a
  // keyboard. Unset for people.
  try {
    const auto = await invoke("autorun");
    if (auto && state.account) {
      $("homePrompt").value = auto;
      startFromHome();
    }
  } catch (e) {}
  // Opened from a shared app's Make your own (bridge.js reads #like= and
  // #idea=): the box starts with "An app like <name> that " or the words
  // the person already gave, ready to finish. Nothing is sent.
  const words = typeof window.krStartWords === "function" ? window.krStartWords() : "";
  const box = $("homePrompt");
  if (words && box && !box.value.trim()) {
    window.krArrivedWithWords = true;
    box.value = words;
    box.dispatchEvent(new Event("input"));
    try { box.focus({ preventScroll: true }); box.setSelectionRange(words.length, words.length); } catch (e) {}
  }
});

/* =======================================================================
 * The dock, the two new pages, and the updater.
 *
 * Added at the end so the file above is untouched: every existing view and
 * flow keeps working exactly as it did, and these listeners layer the new
 * navigation on top.
 * ===================================================================== */

/* ---- dock navigation --------------------------------------------------- */
/* The dock's avatar carries the person's initial from the moment the app
 * knows who they are -- it showed a bare dot until the profile page was
 * visited, which is a page most people never open. */
async function seedDockAvatar() {
  try {
    const account = await invoke("account_status");
    const name = account?.name || account?.login || "";
    if (!name) return;
    // The initial is set ALWAYS, not only when there is no photo. It used to
    // live in the else branch, so an account with an avatar_url never got
    // one -- and if that photo failed to load the button fell back to the
    // placeholder dot rather than to the person's letter.
    const initial = $("dockInitial");
    if (initial) initial.textContent = name.trim().charAt(0).toUpperCase();
    setAvatar($("dockAvImg"), initial, account.avatar_url);
  } catch (e) { /* signed out: the dot is the honest answer */ }
}
seedDockAvatar();

document.querySelectorAll("#dock button[data-page]").forEach((button) => {
  button.addEventListener("click", () => {
    const page = button.dataset.page;
    if (page === "apps") { showView("apps"); loadAppsPage(); return; }
    if (page === "cloud") { openCloud(); return; }
    if (page === "settings") { openSettings(); return; }
    showView("home");
  });
});

$("dockProfile")?.addEventListener("click", () => openSettings("Profile"));

/* Scrolling drops the dock lower and makes it solid, then it settles back.
 * Bound per scroller because each page owns its own scroll container. */
(function bindDockScroll() {
  let idle = null;
  const attach = (el) => {
    if (!el || el.dataset.dockBound) return;
    el.dataset.dockBound = "1";
    el.addEventListener("scroll", () => {
      // Low and solid WHILE the page is moving; back to rest the moment it
      // stops, wherever it stopped. Tying the resting state to scrollTop
      // meant the dock stayed pinned down for as long as somebody was
      // scrolled -- which is most of the time on a full page.
      document.body.classList.add("scrolled");
      clearTimeout(idle);
      idle = setTimeout(() => document.body.classList.remove("scrolled"), 260);
    }, { passive: true });
  };
  document.querySelectorAll("[data-scroller]").forEach(attach);
  // The home view scrolls in its own element.
  attach(document.querySelector(".home"));
})();

/* Keep the pill aligned when the window resizes -- a label's box moves. */
window.addEventListener("resize", () => {
  const on = document.querySelector("#dock button.on");
  if (on) moveGlide(on);
});

/* ---- the shelf ---------------------------------------------------------
 * What they have made, along the foot of the room. It answers the second
 * question a person asks -- "where did my last one go?" -- while the box
 * above answers the first.
 *
 * Packed files only, newest first, deduped by path. A session that never
 * became a file is not a thing you can pick up again, and putting one here
 * would make the shelf a list of attempts rather than a shelf of apps.
 */
async function renderShelf() {
  const body = $("shelfBody");
  if (!body) return;
  let sessions = [];
  // A failed read keeps the shelf as it was: drawn empty, it looked as if
  // the person had never made anything.
  try { sessions = (await invoke("sessions_list")) || []; } catch (e) { return; }

  const files = [];
  const seen = new Set();
  for (const s of [...sessions].sort((a, b) => (b.updated || 0) - (a.updated || 0))) {
    if (s.result && s.result.path && !seen.has(s.result.path)) {
      seen.add(s.result.path);
      files.push(s);
    }
  }

  // The shelf marks itself empty so the CSS can collapse it to its head and
  // the room can stop reserving a shelf's worth of floor. An empty slab is
  // the biggest thing on a first run otherwise.
  const shelf = $("shelf");
  const room = document.querySelector(".home");
  if (!files.length) {
    body.innerHTML = "";
    if (shelf) shelf.dataset.empty = "true";
    if (room) room.dataset.shelf = "empty";
    return;
  }
  if (shelf) shelf.dataset.empty = "false";
  if (room) room.removeAttribute("data-shelf");

  body.innerHTML = "";

  /* A running build takes the first slot, as a tile that is visibly
   * working. It used to be a separate bar above the shelf, which pushed
   * the whole tray down and read as an alert about the app rather than as
   * the app itself being made. This is the same object in the same row as
   * everything else, just not finished yet. */
  const live = state.buildingSession;
  if (live && !files.some((f) => f.id === live.id)) {
    const card = document.createElement("button");
    card.className = "shelf-card building";
    const label = (live.title || "New app")
      .replace(/\.krate$/, "")
      .replace(/([a-z0-9])([A-Z])/g, "$1 $2").replace(/[-_]+/g, " ")
      .replace(/\b\w/g, (c) => c.toUpperCase());
    card.innerHTML =
      `<span class="shot"><span class="shot-working" aria-hidden="true"></span></span>` +
      `<b>${escapeHtml(label)}</b><small class="shelf-making">making…</small>`;
    card.title = "Open this build";
    card.addEventListener("click", () => openSession(live));
    body.appendChild(card);
  }

  for (const session of files.slice(0, 12)) {
    const card = document.createElement("button");
    card.className = "shelf-card";
    // The same naming the apps grid uses, so one app is not called two
    // different things on two screens.
    const label = ((session.result && session.result.name) || session.title || "")
      .replace(/\.krate$/, "")
      .replace(/([a-z0-9])([A-Z])/g, "$1 $2").replace(/[-_]+/g, " ")
      .replace(/\b\w/g, (c) => c.toUpperCase());
    // Size and when, under the name: which of two similar apps is the one
    // from this morning is the question the shelf is for.
    const meta = [session.result && session.result.size, session.updated ? timeAgo(session.updated).replace(/^\w/, (c) => c.toUpperCase()) : ""]
      .filter(Boolean).join(" · ");
    card.innerHTML = `<span class="shot"></span><b>${escapeHtml(label || session.title || "App")}</b>` +
      (meta ? `<small class="shelf-meta">${escapeHtml(meta)}</small>` : "");
    if (session.result && session.result.path) card.querySelector("b").prepend(appIconImg(session.result, "app-ic shelf-ic"));
    card.addEventListener("click", () => openSession(session));
    body.appendChild(card);

    // The app's own picture, and nothing where there is none. A missing
    // still leaves the frame empty rather than showing a broken-image
    // glyph exactly where the app should be.
    const slot = card.querySelector(".shot");
    const shot = session.result && session.result.shot;
    if (shot && shot !== "file") {
      const img = new Image();
      img.alt = "";
      img.onload = () => slot.appendChild(img);
      img.src = shot;
    } else if (shot === "file") {
      // Persisted sessions keep their pixels beside the file.
      invoke("session_shot", { id: session.id })
        .then((data) => {
          if (!data) return;
          const img = new Image();
          img.alt = "";
          img.onload = () => slot.appendChild(img);
          img.src = data;
        })
        .catch(() => {});
    }
  }
}

/* The shelf is shut on arrival and remembers being opened.
 *
 * Open it is 232px -- a third of the window on a 672px work area, given to
 * something the person did not ask for, and enough to push the last
 * suggestion underneath it. Shut, its head stays as a handle, so the apps
 * are one click away rather than gone.
 *
 * Shut is the DEFAULT, not the stored state: only an explicit "1" opens it,
 * so a first run and a browser with storage disabled both start shut. */
const SHELF_KEY = "krateShelfOpen";

function shelfIsOpen() {
  try { return lsGet(SHELF_KEY) === "1"; } catch (e) { return false; }
}

function setShelfOpen(open) {
  const shelf = $("shelf");
  const room = document.querySelector(".home");
  const grip = $("shelfGrip");
  if (shelf) shelf.classList.toggle("shut", !open);
  if (room) room.dataset.shelfOpen = open ? "1" : "0";
  if (grip) {
    grip.setAttribute("aria-expanded", open ? "true" : "false");
    grip.title = open ? "Hide your apps" : "Show your apps";
  }
  try { lsSet(SHELF_KEY, open ? "1" : "0"); } catch (e) {}
}

(function shelfControls() {
  setShelfOpen(shelfIsOpen());
  $("shelfGrip")?.addEventListener("click", () => setShelfOpen(!shelfIsOpen()));
  // The head is the handle, but the tabs and Browse all inside it are not:
  // clicking a tab should switch tabs, not fold the shelf away.
  document.querySelector(".shelf-head")?.addEventListener("click", (ev) => {
    if (ev.target.closest(".shelf-tab, .shelf-all, .shelf-grip")) return;
    setShelfOpen(!shelfIsOpen());
  });
  $("shelfAll")?.addEventListener("click", () => { showView("apps"); loadAppsPage(); });
  $("tabMine")?.addEventListener("click", () => {
    $("tabMine").classList.add("on");
    $("tabExamples").classList.remove("on");
    // Picking a tab means you want to look at it.
    if (!shelfIsOpen()) setShelfOpen(true);
    renderShelf();
  });
  $("tabExamples")?.addEventListener("click", () => {
    $("tabExamples").classList.add("on");
    $("tabMine").classList.remove("on");
    openCloud();
  });
})();

/* ---- the workspace drawer ----------------------------------------------
 * Closed on arrival, opened by the panel button. The box in the middle is
 * the only thing this page is for, and a drawer standing open beside it is
 * a second thing to read before typing.
 *
 * It floats OVER the room rather than pushing it: pushing would slide the
 * box sideways mid-thought, and the box is where the person is looking.
 */
(function sidebar() {
  const side = $("side");
  const scrim = $("sideScrim");
  // Each view carries its own panel button; they all open the same drawer.
  const toggles = [...document.querySelectorAll(".side-toggle")];
  const toggle = toggles[0];
  if (!side || !toggle) return;

  /* Whether the rail was open last time.
   *
   * A sidebar that has to be reopened on every launch is not navigation,
   * it is a menu -- and the whole point of keeping it open while you work
   * is that it stays where you put it. Remembered per machine. */
  const OPEN_KEY = "krateSideOpen";

  function setOpen(open, remember = true) {
    side.dataset.open = open ? "true" : "false";
    // Off-canvas is off-limits to the keyboard too. Closed, the drawer sits
    // at -100% and stays in the tab order, so Tab walked seven invisible
    // controls (toggle, mark, search, Home, Your apps, Gallery, a kebab)
    // before anything on screen (K-784). `inert` removes it from focus and
    // from the accessibility tree until it is open.
    side.inert = !open;
    // A phone's drawer is a menu over the page: opening it there is not a
    // choice to keep, or every later visit opened onto the drawer.
    if (remember && !window.matchMedia("(max-width: 860px)").matches) {
      try { lsSet(OPEN_KEY, open ? "1" : "0"); } catch (e) {}
    }
    // The body class is what lets the room step aside and take its rounded
    // corner, so the two panels read as one window with a seam.
    document.body.classList.toggle("side-open", open);
    // Every view has its own toggle button and they all drive this one
    // drawer, so they all have to agree about its state.
    for (const t of toggles) {
      t.setAttribute("aria-expanded", open ? "true" : "false");
      t.title = open ? "Hide your workspace" : "Show your workspace";
    }
    // The scrim dims the page behind a drawer that COVERS it.
    //
    // On a desktop the drawer covers nothing: the views inset by its
    // width, so a dark sheet would be dimming the app for no reason. On a
    // narrow screen it DOES cover the page -- 320px of a 375px phone --
    // and then the scrim is doing its real job: saying the drawer is
    // modal, and giving somebody a way to dismiss it without hunting for
    // the toggle.
    if (scrim) {
      const covers = window.matchMedia("(max-width: 760px)").matches;
      scrim.hidden = !(open && covers);
    }
  }

  // A window made narrow with the drawer open: the drawer now covers the
  // page, so it closes (without forgetting the wide window's choice).
  // It stayed open over Home with nothing to dismiss it.
  try {
    const narrow = window.matchMedia("(max-width: 760px)");
    narrow.addEventListener("change", (e) => { if (e.matches && side.dataset.open === "true") setOpen(false, false); });
  } catch (e) {}

  // Restore it before anything paints, so the window does not open closed
  // and then visibly slide the rail in.
  try {
    // Nothing remembered yet: open on a screen wide enough to hold it. A
    // first visit with the drawer shut hid Your apps, Gallery and Settings
    // behind an icon -- the web wall said "add your key in Settings" to
    // people who could not see a Settings anywhere. A narrow screen still
    // starts shut, because there the drawer covers the page.
    const stored = localStorage.getItem(OPEN_KEY);
    const wide = window.matchMedia && window.matchMedia("(min-width: 1100px)").matches;
    const phone = window.matchMedia && window.matchMedia("(max-width: 860px)").matches;
    if (!phone && (stored === "1" || (stored === null && wide))) {
      document.body.classList.add("side-restoring");
      setOpen(true, false);
      // One frame with transitions off, then hand animation back for every
      // toggle the person actually makes.
      requestAnimationFrame(() => {
        requestAnimationFrame(() => document.body.classList.remove("side-restoring"));
      });
    }
  } catch (e) {}
  // The markup ships the drawer closed, and only an open drawer reaches the
  // tab order; say so from the first paint, not the first toggle.
  side.inert = side.dataset.open !== "true";

  for (const t of toggles) {
    t.addEventListener("click", () => setOpen(side.dataset.open !== "true"));
  }
  scrim?.addEventListener("click", () => setOpen(false));
  // Escape closes it, the way it closes every other panel here. A drawer
  // the keyboard cannot back out of reads as a trap.
  document.addEventListener("keydown", (e) => {
    if (!(e.key === "Escape" || e.key === "Esc") || side.dataset.open !== "true") return;
    // Escape closes the topmost thing only. With a sheet open (Settings,
    // Ship it) it closed the sheet AND folded the drawer away, so the
    // navigation vanished every time somebody backed out of a dialog.
    const sheetOpen = [...document.querySelectorAll(".sheet-wrap")].some(
      (w) => !w.classList.contains("hidden"),
    );
    if (sheetOpen || e.defaultPrevented) return;
    setOpen(false);
  });

  // The drawer STAYS OPEN when you navigate with it.
  //
  // Two comments used to sit here saying opposite things -- one that the
  // drawer stays open, one that navigating closes it -- and the code did
  // the second. So every click made the navigation disappear, and no page
  // in Studio could ever be seen next to its own sidebar. That is the
  // layout every real settings screen uses, and Studio could not reach it.
  //
  // The old reasoning was that the drawer overlays the room and would cover
  // the page you just asked for. That stopped being true: body.side-open
  // insets the views by the rail's width, so the page steps aside instead
  // of hiding under it. Nothing is covered, and the app keeps its
  // navigation while you use it.
  const goes = {
    home: () => showView("home"),
    all: () => { showView("apps"); loadAppsPage(); },
    discover: () => openCloud(),
  };
  document.querySelectorAll("#side .side-row").forEach((row) => {
    row.addEventListener("click", () => {
      // No marking here: showView owns which row is lit, so a click and a
      // dock press and a back button all end up saying the same thing.
      const go = goes[row.dataset.side];
      if (go) go();
    });
  });

  // Where the drawer covers the page (a phone), choosing somewhere to go
  // closes it: it stayed open over the app you had just picked, so the
  // pick looked like it had done nothing. Not remembered -- on a wide
  // window the drawer beside the work is the person's choice to keep.
  side.addEventListener("click", (e) => {
    if (!window.matchMedia("(max-width: 760px)").matches) return;
    if (!e.target.closest(".side-row, .sess-row, .side-card")) return;
    if (e.target.closest(".sess-kebab") || e.target.isContentEditable) return;
    setTimeout(() => setOpen(false, false), 0);
  });

  /* The avatar opens the profile PAGE, not the sign-out sheet. The page
     has what someone actually wants -- how many apps, how much they weigh,
     which account publishes them -- and the sheet was a dead end whose only
     action was to sign out. */
  $("sideAccount")?.addEventListener("click", () => openSettings("Profile"));
  $("sideSettings")?.addEventListener("click", openSettings);
  /* The bell is the inbox: what Krate wrote to you, replies to your
     reports, and a newer Krate when one is ready (it leads the list). */
  $("sideBell")?.addEventListener("click", () => {
    if (window.krInbox && $("inboxSheet")) {
      $("sideBellDot")?.classList.add("hidden");
      window.krInbox.open();
      return;
    }
    openSettings();
    // Straight to Updates. Sections are switched rather than scrolled past
    // now, so this picks the section instead of hunting for a y position.
    setTimeout(() => {
      const nav = $("setNav");
      const button = [...(nav?.children || [])].find((b) => b.textContent.trim() === "Updates");
      button?.click();
    }, 60);
    // Clear the unread mark once it has been looked at.
    $("sideBellDot")?.classList.add("hidden");
  });
  $("sideDocs")?.addEventListener("click", () => {
    setOpen(false);
    invoke("open_external", { url: "https://krate.tech/docs/" }).catch(() => {});
  });
  $("sideShare")?.addEventListener("click", () => {
    setOpen(false);
    openPlanSheet();
  });
  $("sideHome")?.addEventListener("click", () => setOpen(false));
})();

/* ---- starter suggestions ---------------------------------------------- */
document.querySelectorAll("#suggList button[data-sugg]").forEach((button) => {
  button.addEventListener("click", () => {
    const box = $("homePrompt");
    if (!box) return;
    box.value = button.dataset.sugg;
    box.focus();
    box.dispatchEvent(new Event("input"));
  });
});

/* ---- your apps page ----------------------------------------------------
 * The grid moved off the home screen: home is the prompt and nothing else,
 * and a person's library is a place they go to, not a wall they scroll past
 * to reach the thing they came for. renderSessions still owns the cards, so
 * there is one list, not two that can disagree. */
async function loadAppsPage() {
  try {
    const sessions = await invoke("sessions_list");
    renderSessions(sessions || []);
    // Count what the grid shows: files, deduped by path -- not sessions.
    // Three edits to one app are one app, and the chip saying 21 over a
    // grid of 12 read as a bug (it was one).
    const made = new Set(
      (sessions || [])
        .filter((s) => s.result && s.result.path)
        .map((s) => s.result.path),
    ).size;
    const count = $("appsCount");
    if (count) count.textContent = made === 1 ? "1 app" : `${made} apps`;
  } catch (e) {
    // Said, with a way to try again: a failed list drew a blank page.
    const grid = $("appsGrid");
    if (grid) {
      grid.innerHTML = '<p class="apps-empty">Your apps could not be listed just now. <button type="button" class="btn btn-sm" id="appsRetry">Try again</button></p>';
      grid.querySelector("button")?.addEventListener("click", () => loadAppsPage());
    }
    invoke("dbg_log", { line: "sessions_list failed: " + clip(e, 300) }).catch(() => {});
  }
}

/* ---- settings page ----------------------------------------------------- */
/* Give each settings section one panel and a nav entry.
 *
 * Done in code rather than in the markup because the alternative is a
 * hand-written list of section names beside the sections themselves --
 * two things to keep in step, and the copy that goes stale is always the
 * one nobody is looking at. Reading the <h2>s means a section added to the
 * HTML appears in the nav by existing.
 *
 * Idempotent: settings can be opened many times in one run, and wrapping
 * the rows twice would nest panels inside panels.
 */
/* Wrap each section's rows in one panel. Shared by settings and profile,
 * which are the same shape and were drifting apart by being styled twice. */
function dressGroups(scope) {
  for (const group of document.querySelectorAll(`${scope} .set-group`)) {
    const heading = group.querySelector("h2");
    if (!heading) continue;
    if (group.querySelector(":scope > .set-panel")) continue;
    const rows = [...group.children].filter((el) => el !== heading);
    if (!rows.length) continue;
    const panel = document.createElement("div");
    panel.className = "set-panel";
    heading.after(panel);
    panel.append(...rows);
  }
}

function dressSettings() {
  dressGroups("#setSheet");
  const nav = $("setNav");
  if (!nav) return;
  nav.innerHTML = "";

  const groups = [...document.querySelectorAll("#setSheet .set-group")];
  const entries = [];

  for (const group of groups) {
    const heading = group.querySelector("h2");
    if (!heading) continue;

    if (!group.id) {
      group.id = "set-" + heading.textContent.trim().toLowerCase().replace(/[^a-z0-9]+/g, "-");
    }
    // A hidden section (the terminal group on a machine that already has
    // the command) must not appear in the list pointing at nothing.
    if (group.classList.contains("hidden")) continue;

    const button = document.createElement("button");
    button.type = "button";
    button.textContent = heading.textContent.trim();
    button.addEventListener("click", () => show(group));
    nav.appendChild(button);
    entries.push({ button, group });
  }

  /* One section showing at a time.
   *
   * The left rail exists so the right side shows what you picked. Keeping
   * every section rendered and scrolling to one would be the same long
   * column this replaced, with a table of contents bolted on. */
  function show(group) {
    for (const entry of entries) {
      const on = entry.group === group;
      entry.button.classList.toggle("on", on);
      entry.group.classList.toggle("showing", on);
    }
    const scroll = document.querySelector("#setSheet .set-scroll");
    if (scroll) scroll.scrollTop = 0;
  }

  // Land on the first section rather than on nothing.
  if (entries.length) show(entries[0].group);
}

/* The account options: the name in the greeting, the theme, the folder.
 *
 * All three already existed in Studio and none of them had a home. The name
 * was captured once by onboarding and never editable again, so a typo there
 * was permanent. The theme lived only on a title-bar icon that cycles three
 * states, discoverable by pressing it repeatedly and watching. The folder
 * was reachable but not from the place a person looks for their own things.
 */
function wireAccountOptions() {
  /* What we call you. Same key onboarding writes, so this edits the value
     that is already there rather than introducing a second name that
     disagrees with the greeting. Saved as you type -- a Save button for one
     text field is a button that exists to be forgotten. */
  const nick = $("profNick");
  if (nick && !nick.dataset.wired) {
    nick.dataset.wired = "1";
    try { nick.value = lsGet("krate-name") || ""; } catch (e) {}
    nick.addEventListener("input", () => {
      saveNick(nick.value);
      paintGreeting();
    });
  }

  /* Theme, as three labelled choices rather than a cycling icon.
     Reads and writes krate-theme -- the same key the title-bar button uses
     -- so the two can never drift apart, and pressing either updates both. */
  const seg = $("profTheme");
  if (seg && !seg.dataset.wired) {
    seg.dataset.wired = "1";
    seg.addEventListener("click", (e) => {
      const button = e.target.closest("button[data-theme]");
      if (!button) return;
      // Through the owner, never around it: it holds the current mode in a
      // closure, so writing the key behind its back would leave the
      // title-bar icon showing a theme that is no longer set.
      window.__setTheme?.(button.dataset.theme);
      paintThemeChoice();
    });
  }
  paintThemeChoice();
}

function paintThemeChoice() {
  const seg = $("profTheme");
  if (!seg) return;
  let mode = "system";
  try { mode = lsGet("krate-theme") || "system"; } catch (e) {}
  for (const button of seg.querySelectorAll("button[data-theme]")) {
    button.classList.toggle("on", button.dataset.theme === mode);
  }
}

/* The AI picker's three panes. Same rule as the settings sections: the
 * left list says what you can do, the right side shows the one you picked.
 * Bound once, at the top level, on markup that is never replaced. */
(function aiPanes() {
  const nav = document.getElementById("aiNav");
  if (!nav) return;
  nav.addEventListener("click", (e) => {
    const button = e.target.closest("button[data-ai]");
    if (!button) return;
    const wanted = button.dataset.ai;
    for (const b of nav.querySelectorAll("button[data-ai]")) {
      b.classList.toggle("on", b === button);
    }
    for (const pane of document.querySelectorAll("#aiSheet .ai-pane")) {
      pane.classList.toggle("showing", pane.dataset.ai === wanted);
    }
    const scroll = document.querySelector("#aiSheet .set-scroll");
    if (scroll) scroll.scrollTop = 0;
  });
})();

/* Open and close, and the ways out a person expects from an overlay. */
function openSettings(section) {
  const sheet = $("setSheet");
  if (!sheet) return;
  sheet.classList.remove("hidden");
  loadSettingsPage();
  loadProfilePage();
  // Opened from the avatar, the person means their account -- not whatever
  // section happens to be first. Named rather than indexed, so reordering
  // the sections cannot silently point this somewhere else.
  if (section) {
    const nav = $("setNav");
    const button = [...(nav?.children || [])].find((b) => b.textContent.trim() === section);
    button?.click();
  }
}

function closeSettings() {
  $("setSheet")?.classList.add("hidden");
}

$("setClose")?.addEventListener("click", closeSettings);
// Clicking the dimmed area behind the panel closes it; clicking INSIDE the
// panel must not, which is why this tests the target rather than trusting
// the bubble.
$("setSheet")?.addEventListener("click", (e) => {
  if (e.target === $("setSheet")) closeSettings();
});
document.addEventListener("keydown", (e) => {
  if ((e.key === "Escape" || e.key === "Esc") && !$("setSheet")?.classList.contains("hidden")) {
    closeSettings();
  }
});

async function loadSettingsPage() {
  dressSettings();
  try {
    const settings = await invoke("settings_get");
    const dir = $("setOutDir");
    if (dir) dir.textContent = (settings.out_dir || "").replace(/^\/Users\/[^/]+/, "~");
    const agent = $("setAgent");
    if (agent) agent.textContent = agentLabel();
    paintKeepPrompt(settings.keep_prompt === true);
    paintAiIcon(settings.ai_icon !== false);
  } catch (e) { /* the page still renders without them */ }
  loadUsage();
  paintTerminalSetting();
  checkForUpdate();
}

/* "Keep the request with the app" (IC-954): the request goes into the
 * app's build record, beside the AI and model that made it. Saved the
 * moment it is pressed; the switch shows what is stored, not what was
 * pressed, so a save that failed never looks like it worked. */
function paintKeepPrompt(on) {
  const sw = $("setKeepPrompt");
  if (!sw) return;
  sw.classList.toggle("on", on);
  sw.setAttribute("aria-checked", String(on));
}
$("setKeepPrompt")?.addEventListener("click", async () => {
  const sw = $("setKeepPrompt");
  const want = sw.getAttribute("aria-checked") !== "true";
  try {
    await invoke("settings_set", { settings: { out_dir: state.outDir, agent: state.agent, keep_prompt: want } });
    paintKeepPrompt(want);
  } catch (e) {
    paintKeepPrompt(!want);
    const hint = $("setKeepHint");
    if (hint) hint.textContent = `Could not save that: ${String(e && e.message ? e.message : e).replace(/^error:\s*/i, "")}. Press it again.`;
  }
});

/* "Make an icon for new apps" (IC-1017): on unless turned off. Saved the
 * moment it is pressed, and shows what is stored, like the switch above. */
function paintAiIcon(on) {
  const sw = $("setAiIcon");
  if (!sw) return;
  sw.classList.toggle("on", on);
  sw.setAttribute("aria-checked", String(on));
}
$("setAiIcon")?.addEventListener("click", async () => {
  const sw = $("setAiIcon");
  const want = sw.getAttribute("aria-checked") !== "true";
  try {
    await invoke("settings_set", { settings: { out_dir: state.outDir, agent: state.agent, ai_icon: want } });
    paintAiIcon(want);
  } catch (e) {
    paintAiIcon(!want);
    const hint = $("setAiIconHint");
    if (hint) hint.textContent = `Could not save that: ${String(e && e.message ? e.message : e).replace(/^error:\s*/i, "")}. Press it again.`;
  }
});

/* "Anonymous usage counting" (K-1540). On a computer the engine counts
 * installs, makes, opens and publishes, and only after a yes. It asks in a
 * terminal; Studio runs it with no terminal, so the answer is given here,
 * through the same `krate telemetry on|off`. The switch shows the answer on
 * record, and never answered reads as off, because nothing is counted
 * until it is turned on. In a browser there is no engine, and the row
 * keeps the words in the page. */
const USAGE_HINT = "Counts installs, makes, opens and publishes: a random id, the version, your operating system, whether an AI wrote the app, whether it worked, and if not, one word for why. No names, prompts or files.";
const usageHere = () => Boolean(tauri) || !window.__KRATE_BRIDGE__;
function paintUsage(info) {
  const sw = $("swUsage");
  if (!sw || !info) return;
  const orgOff = info.org_off === true;
  // Never answered counts, so the switch shows on (K-1540).
  const on = !orgOff && info.answer !== "no";
  sw.removeAttribute("data-soon");
  sw.removeAttribute("title");
  sw.disabled = orgOff;
  sw.setAttribute("role", "switch");
  sw.setAttribute("aria-label", "Anonymous usage counting");
  sw.classList.toggle("on", on);
  sw.setAttribute("aria-checked", String(on));
  const hint = $("swUsageHint");
  if (hint) {
    hint.textContent = orgOff
      ? "Off on this computer: your organisation turned it off."
      : USAGE_HINT;
  }
}
async function loadUsage() {
  if (!usageHere()) return;
  try { paintUsage(await invoke("usage_get")); } catch (e) { /* the row keeps its words */ }
}
$("swUsage")?.addEventListener("click", async () => {
  const sw = $("swUsage");
  if (!sw || sw.hasAttribute("data-soon") || sw.disabled) return;
  const want = sw.getAttribute("aria-checked") !== "true";
  try {
    paintUsage(await invoke("usage_set", { on: want }));
  } catch (e) {
    const hint = $("swUsageHint");
    if (hint) hint.textContent = `Could not save that: ${String(e && e.message ? e.message : e).replace(/^error:\s*/i, "")}. Press it again.`;
  }
});

$("setOutBtn")?.addEventListener("click", async () => {
  try {
    const dir = await invoke("pick_folder");
    if (!dir) return;
    state.outDir = dir;
    await invoke("settings_set", { settings: { out_dir: dir, agent: state.agent } });
    const el = $("setOutDir");
    if (el) el.textContent = dir.replace(/^\/Users\/[^/]+/, "~");
  } catch (e) {
    // A cancel returns nothing and never lands here; this is a real
    // failure, and it was silent.
    // Said on the row itself, where the button was pressed.
    const why = `Could not use that folder: ${String(e && e.message ? e.message : e).replace(/^error:\s*/i, "")}`;
    const hint = $("setOutBtn")?.closest(".set-row")?.querySelector(".hint");
    if (hint) { const was = hint.dataset.was || hint.textContent; hint.dataset.was = was; hint.textContent = why; setTimeout(() => { hint.textContent = was; }, 8000); }
    else toastish(why);
  }
});

$("setAgentBtn")?.addEventListener("click", () => {
  // The agent picker already exists as a sheet; reuse it rather than
  // building a second one that can drift.
  const chip = $("builtByChip");
  if (chip) chip.click();
});

// Only the switches wired to something real respond. A control that
// flips and changes nothing is a lie told in one click.
document.querySelectorAll(".sw:not([data-soon])").forEach((sw) => {
  sw.addEventListener("click", () => sw.classList.toggle("on"));
});

/* ---- the updater -------------------------------------------------------
 * Four states, and the words matter as much as the mechanism: a person
 * being asked to restart an app deserves to know what they get, how long
 * it takes, and that their work survives.
 *
 * Downloading and installing are the Studio's job, not a browser's: the
 * old flow opened a download page and left the person to find the file,
 * mount it, and drag it over the running app. */
let updateInfo = null;

function updIcon(kind) {
  const el = $("updIc");
  if (!el) return;
  if (kind === "working") { el.innerHTML = '<span class="upd-spin"></span>'; return; }
  if (kind === "done") {
    el.innerHTML = '<svg width="17" height="17" viewBox="0 0 16 16" fill="none"><path d="M3.5 8.4l3 3 6-6.4" stroke="#6cf4d7" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>';
    return;
  }
  el.innerHTML = '<svg width="17" height="17" viewBox="0 0 16 16" fill="none"><path d="M8 11V3M8 3L4.6 6.4M8 3l3.4 3.4" stroke="#6291ff" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/><path d="M2.8 12.4h10.4" stroke="#6291ff" stroke-width="1.6" stroke-linecap="round"/></svg>';
}

async function checkForUpdate() {
  const card = $("upd");
  if (!card) return;
  card.classList.remove("ready", "done", "working");
  updIcon("working");
  $("updT").textContent = "Checking for updates…";
  $("updAct").innerHTML = "";

  let mine = "";
  try { mine = String(await invoke("studio_version")).replace(/^v/, ""); } catch (e) {}
  // The line is rewritten whole: the span inside it is gone after the first
  // check, and writing into it threw and left "Checking…" spinning (K-991).
  $("updS").textContent = `Version ${mine || "unknown"}`;

  try {
    // Through the shell, not fetch: the webview's CSP blocks the network
    // on purpose, so a direct call here failed every time and Try again
    // could only fail the same way (seen live, with working internet).
    const rel = await invoke("latest_release");
    const latest = String(rel.tag || "").replace(/^v/, "");
    const newer = latest && mine
      && isNewerVersion(latest, mine);

    if (!newer) {
      updIcon("done");
      $("updT").textContent = "You are on the newest version";
      $("updS").textContent = `Version ${mine} · checked just now`;
      $("updAct").innerHTML = '<button class="set-mini" id="updCheckAgain">Check again</button>';
      $("updCheckAgain").addEventListener("click", checkForUpdate);
      $("dockBadge")?.classList.remove("show");
      $("updateChip")?.classList.add("hidden");
      return;
    }

    updateInfo = { latest, notes: rel.body || "" };
    card.classList.add("ready");
    updIcon("ready");
    $("updT").textContent = `Version ${latest} is ready`;
    $("updS").textContent = `You have ${mine}`;
    $("updAct").innerHTML =
      '<button class="set-mini" id="updLater">Later</button>' +
      '<button class="set-mini go" id="updNow">Update now</button>';
    $("updNow").addEventListener("click", () => runUpdate(latest));
    $("updLater").addEventListener("click", () => {
      $("updT").textContent = "Update postponed";
      $("updS").textContent = "It stays here whenever you want it";
      $("updAct").innerHTML = '<button class="set-mini go" id="updUndo">Update now</button>';
      $("updUndo").addEventListener("click", () => runUpdate(latest));
    });
    $("dockBadge")?.classList.add("show");

    // Release notes, trimmed to the lines a person can act on.
    const list = $("updList");
    if (list) {
      // A release body is a CHANGELOG for developers: PR titles, "by
      // @someone", bare GitHub URLs, a full-changelog link. Printed
      // straight into "What changed" it showed the founder four raw PR
      // titles every one of which ended "by @incyashraj" -- our internal
      // commit log, in the one pane meant to tell a person what they are
      // about to install (K-845).
      //
      // Keep sentences, drop the machinery. What survives is a line that
      // reads like prose; what does not is anything carrying a URL, an
      // @handle, a (#123), or the changelog footer.
      const lines = releaseNoteLines(rel.body);
      list.innerHTML = lines.length
        ? lines.map((l) => `<li>${escapeHtml(l)}</li>`).join("")
        : "<li>Fixes and improvements</li>";
    }
  } catch (e) {
    updIcon("ready");
    // The organisation that manages this computer turned checking off
    // (IC-949): say so, and offer nothing to retry.
    if (/^Your organisation/.test(String(e))) {
      $("updT").textContent = "Updates are managed for you";
      $("updS").textContent = String(e);
      $("upd").classList.remove("ready", "working", "done");
      $("updAct").innerHTML = "";
      return;
    }
    // Title first, then the body. Setting them in the other order left
    // "Checking for updates..." sitting above "No internet", which reads
    // as two different states at once.
    $("updT").textContent = "Could not check for updates";
    $("updS").textContent = "No internet, or GitHub is busy. Your Krate still works.";
    $("upd").classList.remove("ready", "working", "done");
    $("updAct").innerHTML = '<button class="set-mini" id="updRetry">Try again</button>';
    $("updRetry").addEventListener("click", checkForUpdate);
  }
}

async function runUpdate(latest) {
  const card = $("upd");
  card.classList.remove("ready");
  card.classList.add("working");
  updIcon("working");
  $("updT").textContent = `Downloading version ${latest}`;
  $("updS").textContent = "Krate keeps working while this happens";
  $("updAct").innerHTML = "";
  const bar = $("updBar");
  bar.style.width = "0%";

  try {
    await installKrateUpdate(latest, (words, share) => {
      $("updT").textContent = words;
      bar.style.width = share == null ? "" : `${Math.round(share * 100)}%`;
      bar.parentElement.classList.toggle("indet", share == null);
    });
    card.classList.remove("working");
    card.classList.add("done");
    updIcon("done");
    $("updT").textContent = `Version ${latest} is ready to install`;
    $("updS").textContent = "Takes about five seconds. Your apps and history stay.";
    $("updAct").innerHTML = '<button class="set-mini go" id="updRestart">Restart Krate</button>';
    $("updRestart").addEventListener("click", () => restartIntoUpdate(latest, "", (words) => {
      // Said where the button is: a failed restart did nothing at all.
      $("updS").textContent = words;
    }));
  } catch (err) {
    // `notify`: the organisation installs updates itself (IC-949). Told,
    // never installed, and no download offered in its place.
    if (/^Your organisation/.test(String(err))) {
      card.classList.remove("working");
      updIcon("ready");
      $("updT").textContent = `Version ${latest} is out`;
      $("updS").textContent = String(err);
      $("updAct").innerHTML = "";
      return;
    }
    // Falling back to the browser is honest, not a failure: the file is
    // real and the person can finish it by hand.
    card.classList.remove("working");
    updIcon("ready");
    $("updT").textContent = "Download it from your browser";
    $("updS").textContent = "The in-app update could not run on this machine.";
    $("updAct").innerHTML = '<button class="set-mini go" id="updOpen">Open the download</button>';
    $("updOpen").addEventListener("click", () => {
      const ua = navigator.userAgent;
      const file = ua.includes("Windows")
        ? `krate-studio-${latest}-windows-x64-setup.exe`
        : ua.includes("Linux") && !ua.includes("Android")
          ? `krate-studio-${latest}-linux-x86_64.AppImage`
          : `krate-studio-${latest}-universal.dmg`;
      invoke("open_external", {
        url: `https://github.com/incyashraj/krate/releases/download/v${latest}/${file}`,
      }).catch(() => {});
    });
  }
}

/* ---- profile page ------------------------------------------------------ */
/* Ways to sign in (IC-996): GitHub, Google, Apple and email, each opening
 * this same account. Listed and removed here; adding one opens the account
 * page in the browser, because the provider comes back there and the page
 * confirms it with the account's own session. */
const WAY_NAMES = { github: "GitHub", google: "Google", apple: "Apple", email: "Email" };
async function loadSignInWays() {
  const box = $("setWays");
  const note = $("setWaysNote");
  if (!box) return;
  const say = (text) => {
    if (!note) return;
    note.textContent = text || "";
    note.classList.toggle("hidden", !text);
  };
  let r;
  try {
    r = await invoke("sign_ins");
  } catch (e) {
    box.innerHTML = `<div class="set-row"><div><div class="lab">This list did not load</div><div class="hint">${escapeHtml(String((e && e.message) || e || "Try again in a minute."))}</div></div></div>`;
    return;
  }
  const ways = (r && r.ways) || [];
  const can = (r && r.can_add) || {};
  const have = new Set(ways.map((w) => w.kind));
  const when = (t) => (t ? `added ${new Date(t * 1000).toLocaleDateString()}` : "");
  const rows = ways.map((w) => {
    const detail = [w.kind === "email" ? "" : w.label, when(w.at)].filter(Boolean).join(" · ");
    const name = w.kind === "email" ? w.label : WAY_NAMES[w.kind] || w.kind;
    return `<div class="set-row"><div><div class="lab">${escapeHtml(name)}</div>${detail ? `<div class="hint">${escapeHtml(detail)}</div>` : w.kind === "email" ? `<div class="hint">Email link</div>` : ""}</div>`
      + `<div class="ctl">${w.removable ? `<button class="set-mini" data-way-remove="${escapeHtml(w.kind)}" data-way-id="${escapeHtml(w.id || "-")}">Remove</button>` : `<span class="set-val">The only way in</span>`}</div></div>`;
  });
  const adds = ["github", "google", "apple"].filter((k) => can[k] && !have.has(k));
  if (can.email) adds.push("email");
  if (adds.length) {
    rows.push(`<div class="set-row"><div><div class="lab">Add a way to sign in</div><div class="hint">Opens your account page in the browser</div></div>`
      + `<div class="ctl">${adds.map((k) => `<button class="set-mini" data-way-add="${k}">${k === "email" ? "Email address" : WAY_NAMES[k]}</button>`).join("")}</div></div>`);
  }
  box.innerHTML = rows.join("");
  box.querySelectorAll("[data-way-add]").forEach((b) => {
    b.addEventListener("click", () => {
      invoke("open_external", { url: `https://krate.tech/account/#add=${b.dataset.wayAdd}` }).catch(() => {});
      say("Finish in your browser, then come back: this list updates when you do.");
    });
  });
  box.querySelectorAll("[data-way-remove]").forEach((b) => {
    b.addEventListener("click", async () => {
      const kind = b.dataset.wayRemove;
      const also = kind === "github" ? " Apps you published with it stay published." : "";
      if (!confirm(`Remove ${WAY_NAMES[kind] || kind} as a way to sign in? Places signed in with it are signed out.${also}`)) return;
      b.disabled = true;
      try {
        await invoke("sign_in_remove", { kind, id: b.dataset.wayId });
        say("Removed.");
        loadSignInWays();
      } catch (e) {
        b.disabled = false;
        say(String((e && e.message) || e || "That did not remove it. Try again."));
      }
    });
  });
}
// Back from the browser: the list may have a new way in it.
window.addEventListener("focus", () => {
  const group = $("setWaysGroup");
  if (group && !group.classList.contains("hidden") && !$("setSheet")?.classList.contains("hidden")) loadSignInWays();
});

async function loadProfilePage() {
  wireAccountOptions();
  // The folder, shown and openable from the account section too. Read from
  // settings rather than remembered separately, so changing it under Output
  // is reflected here without a second source of truth.
  try {
    const settings = await invoke("settings_get");
    const out = $("profOutDir");
    if (out) out.textContent = (settings.out_dir || "").replace(/^\/Users\/[^/]+/, "~");
    const button = $("profOutBtn");
    if (button && !button.dataset.wired) {
      button.dataset.wired = "1";
      button.addEventListener("click", async () => {
        try { await invoke("reveal", { path: settings.out_dir }); } catch (e) {}
      });
    }
  } catch (e) {}
  // Profile's sections live in the settings dialog now, and dressSettings
  // already panels everything in there. Grouping them again from here would
  // be a second owner of the same job -- and the scope it used to name
  // (#viewProfile) no longer exists, so it had quietly stopped doing
  // anything at all.
  let account = null;
  try { account = await invoke("account_status"); } catch (e) { /* signed out */ }
  const signedIn = Boolean(account && account.signed_in);
  // Signed out is a state with its own page, not a "Signed in" heading
  // over zero apps and a Sign out button (K-779). No numbers: the counts
  // below are the account's, and there is no account.
  $("profStats")?.classList.toggle("hidden", !signedIn);
  $("profSignOutRow")?.classList.toggle("hidden", !signedIn);
  $("profSignInRow")?.classList.toggle("hidden", signedIn);
  $("setWaysGroup")?.classList.toggle("hidden", !signedIn);
  if (signedIn) loadSignInWays();
  if (!signedIn) {
    $("profName").textContent = "Not signed in";
    $("profMail").textContent = "";
    $("profInitial").textContent = "?";
    const dockInitial = $("dockInitial");
    if (dockInitial) dockInitial.textContent = "?";
    setAvatar($("profAvImg"), $("profInitial"), null);
    setAvatar($("dockAvImg"), dockInitial, null);
    // Optional, like every other lookup on this path. These two rows are
    // desktop-only and absent from the web build, so a bare $() threw on
    // EVERY page load in a tab -- the signed-in branch below is wrapped in
    // a try and survived, the signed-out one was not. The pane rendered
    // correctly either way, so nothing looked wrong while an unhandled
    // rejection was logged on every load, ready to bury a real error the
    // day somebody debugs the signed-out path (K-813).
    const ghSub = $("connGhSub");
    if (ghSub) ghSub.textContent = "Used when you publish a link";
    const ghAct = $("connGhAct");
    if (ghAct) {
      ghAct.innerHTML = '<button class="set-mini" data-connect="github">Connect</button>';
    }
    return;
  }
  try {
    const name = account?.name || account?.login || "Signed in";
    $("profName").textContent = name;
    $("profMail").textContent = account?.login ? `@${account.login}` : "";
    const initial = (name || "?").trim().charAt(0).toUpperCase();
    $("profInitial").textContent = initial;
    const dockInitial = $("dockInitial");
    if (dockInitial) dockInitial.textContent = initial;
    setAvatar($("profAvImg"), $("profInitial"), account?.avatar_url);
    setAvatar($("dockAvImg"), dockInitial, account?.avatar_url);
    // GitHub is how publishing is authorised, so it is connected by
    // definition once somebody is signed in.
    $("connGhSub").textContent = account?.login
      ? `${account.login} · used for publishing`
      : "Used when you publish a link";
    // Connected, and a way back out. Sign-out used to live only in the
    // account sheet, which nothing opens now that the avatar goes to this
    // page -- so it moves here, beside the account it signs out of.
    // Connected, and nothing else. This row used to carry a Sign out button
    // too -- with the SAME id as the one in Your account below, so the page
    // had two elements sharing an id and offered the same destructive action
    // twice, eight rows apart. Sign out belongs in Your account: it is about
    // the account, not about GitHub, it has room for the sentence that says
    // the apps stay on this computer, and it is still there when no provider
    // is connected at all.
    $("connGhAct").innerHTML = account?.login
      ? '<span class="linked"><svg width="10" height="10" viewBox="0 0 10 10" fill="none"><path d="M2 5.2l2 2L8 3" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>Connected</span>'
      : '<button class="set-mini" data-connect="github">Connect</button>';
  } catch (e) { /* signed out; the page still renders */ }

  // The numbers are the person's own work, read from what the app already
  // knows: finished sessions are apps made, and the cloud listing filtered
  // to this account is what they published. No new backend command, so
  // nothing here can disagree with the rest of the UI.
  try {
    const sessions = await invoke("sessions_list");
    const made = (sessions || []).filter((s) => s.result && s.result.path);
    $("profMade").textContent = String(made.length);
    // result.size is a display string the build wrote ("24 KB", "1.2 MB"),
    // not a number -- summing it raw produced "NaN KB" on the profile.
    const kb = made.reduce((sum, s) => {
      const text = String((s.result && s.result.size) || "");
      const value = parseFloat(text);
      if (!Number.isFinite(value)) return sum;
      return sum + (/mb/i.test(text) ? value * 1024 : value);
    }, 0);
    $("profSize").textContent = kb >= 1024
      ? `${(kb / 1024).toFixed(1)} MB`
      : `${Math.round(kb)} KB`;
  } catch (e) {}
  try {
    const raw = await invoke("cloud_apps");
    const data = JSON.parse(raw || "{}");
    const login = ($("profMail").textContent || "").replace(/^@/, "");
    const mine = (data.apps || []).filter(
      (a) => login && a.meta && a.meta.author_login === login
    );
    { const el = $("profPub"); if (el) el.textContent = String(mine.length); }
  } catch (e) {}
}

// Delegated, because the Connect buttons are drawn after this runs: the
// Settings rows are rebuilt each time the account is painted, and a
// listener bound once at load never reached them -- Connect did nothing.
// It also opened hub.krate.tech/login/<provider>/start, which does not
// exist (404). Connect is the same sign-in every other door uses.
/* A sign-in started from a button somewhere in Studio: the popup, where the
 * person picks GitHub, Google or email and sees it waiting. These buttons
 * opened a browser straight away, with nothing on screen saying why. */
function signInHere(why) {
  if (tauri && window.krSignIn) {
    window.krSignIn({ why, onDone: () => { try { renderAccount(); } catch (e) {} } });
    return;
  }
  beginBrowserSignIn().catch(() => {});
}
document.addEventListener("click", (event) => {
  const button = event.target.closest && event.target.closest("button[data-connect]");
  if (!button) return;
  signInHere("You only need it to publish your apps to Krate Cloud. Making and running them works without signing in.");
});

/* Sign out, bound ONCE.
 *
 * There were two handlers on this button and they disagreed: one repainted
 * the profile page, the other jumped to the sign-in gate. The first was
 * attached inside loadProfilePage, so every visit to the page added another
 * copy -- open profile five times and one click ran five logouts and both
 * destinations. Bound here, at the top level, on the element that is in the
 * markup and never replaced.
 *
 * It ends on the sign-in page, like every other sign-out (signOutToGate). */
$("profSignOut")?.addEventListener("click", signOutToGate);

/* The way in, from the same page that says "Not signed in". In a tab the
 * shell goes to the site's sign-in page and comes back. On a desktop the
 * sign-in is the gate's job: it shows the code and the waiting state, so
 * the dialog gets out of the way and the gate takes over. */
$("profSignIn")?.addEventListener("click", () => {
  if (tauri) {
    // The browser sign-in (GitHub, Google or email), with the gate's
    // waiting card -- not the GitHub-only code flow (K-971).
    closeSettings();
    // The popup first: the person picks GitHub, Google or email before
    // anything opens. This went to the gate and pressed its browser button,
    // which opened a browser before any choice, then a second one (K-992).
    if (window.krSignIn) {
      window.krSignIn({ why: "You only need it to publish your apps to Krate Cloud. Making and running them works without signing in.", onDone: () => { try { renderAccount(); } catch (e) {} } });
      return;
    }
    showView("gate");
    $("loginBrowserBtn").click();
    return;
  }
  invoke("account_login").catch(() => {});
});

function escapeHtml(text) {
  return String(text).replace(/[&<>"']/g, (c) => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
  })[c]);
}


/* ---- the cloud's loading shell -----------------------------------------
 * "Reading Krate Cloud…" on an empty screen reads as a stall. Cards in
 * the shape of the real ones say the same thing without the doubt, and
 * they occupy the space the answer will land in, so nothing jumps. */
function showCloudSkeleton() {
  const grid = $("cloudGrid");
  if (!grid) return;
  grid.innerHTML = Array.from({ length: 8 })
    .map((_, i) => `<div class="skel-card" style="animation-delay:${i * 70}ms">
        <div class="skel-thumb"></div>
        <div class="skel-line"></div>
        <div class="skel-line short"></div>
      </div>`)
    .join("");
}


/* ---- theme ------------------------------------------------------------
 *
 * THREE states, not two: dark, light, and "whatever this computer is set
 * to", which is the state a fresh install starts in.
 *
 * The app used to open dark for everybody. On a machine set to light that
 * is a window that does not belong to the desktop it is sitting on -- and
 * the person has already answered this question once, in their system
 * settings, so asking again with a default that ignores their answer is
 * the wrong first impression.
 *
 * "System" is a real stored state rather than the absence of one. Somebody
 * who flips to light and back to system is choosing to follow the OS, and
 * that has to survive a restart the same way an explicit choice does; if
 * it were just "no key saved" the app could not tell it apart from a first
 * run and could never let them return to it.
 *
 * The button cycles system -> light -> dark -> system. Three clicks is the
 * whole model, and its tooltip always names what the next click does.
 */
(function themeToggle() {
  const button = document.getElementById("themeBtn");
  if (!button) return;

  const KEY = "krate-theme";
  const MODES = ["system", "light", "dark"];
  const systemPrefersLight = () =>
    window.matchMedia && matchMedia("(prefers-color-scheme: light)").matches;

  // "dark" and "light" are what older versions wrote, and they still mean
  // exactly what they used to -- an explicit choice. Anything else, including
  // nothing at all, is a fresh install, which follows the computer.
  const stored = lsGet(KEY);
  let mode = MODES.includes(stored) ? stored : "system";

  function effective() {
    return mode === "system" ? (systemPrefersLight() ? "light" : "dark") : mode;
  }

  /* Where the next click goes. ONE definition, used by both the handler and
   * the tooltip, so the label cannot promise something the button does not
   * do.
   *
   * follow the computer -> the opposite of what that gives -> the same as
   * what that gives -> back to following.
   *
   * Ordered by appearance rather than by a fixed list, because a fixed list
   * gets one machine wrong either way: system -> light -> dark means the
   * first press changes nothing visible on a light machine, and going to the
   * opposite first means "light" is never reachable there at all. This
   * visits all three on both, and only the last step -- the one whose
   * tooltip says it is returning to the computer's setting -- can look
   * unchanged. */
  function nextMode() {
    const os = systemPrefersLight() ? "light" : "dark";
    const away = os === "light" ? "dark" : "light";
    return mode === "system" ? away : mode === away ? os : "system";
  }

  const ICONS = {
    // A sun with a small dot inside: "this follows the machine" rather than
    // a third unrelated glyph nobody can guess the meaning of.
    system:
      '<svg width="15" height="15" viewBox="0 0 16 16" fill="none"><rect x="2.2" y="3.2" width="11.6" height="8" rx="1.6" stroke="currentColor" stroke-width="1.3"/><path d="M6 13.4h4" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/></svg>',
    light:
      '<svg width="15" height="15" viewBox="0 0 16 16" fill="none"><circle cx="8" cy="8" r="3.1" stroke="currentColor" stroke-width="1.35"/><path d="M8 1.4v1.7M8 12.9v1.7M1.4 8h1.7M12.9 8h1.7M3.4 3.4l1.2 1.2M11.4 11.4l1.2 1.2M12.6 3.4l-1.2 1.2M4.6 11.4l-1.2 1.2" stroke="currentColor" stroke-width="1.35" stroke-linecap="round"/></svg>',
    dark:
      '<svg width="15" height="15" viewBox="0 0 16 16" fill="none"><path d="M13.4 9.4A5.6 5.6 0 016.6 2.6a5.6 5.6 0 106.8 6.8z" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round"/></svg>',
  };

  function apply() {
    document.body.classList.toggle("light", effective() === "light");
    // Name the state, then what the next click really does -- from
    // nextMode(), the same rule the handler uses, so the label cannot
    // promise one thing and the button do another.
    const label = (m) => (m === "system" ? "your computer's setting" : m);
    const here =
      mode === "system"
        ? `Matching your computer (${effective()})`
        : `${mode[0].toUpperCase()}${mode.slice(1)}`;
    button.title = `${here}. Click for ${label(nextMode())}.`;
    button.innerHTML = ICONS[mode];
    button.dataset.themeMode = mode;
  }

  button.addEventListener("click", () => {
    mode = nextMode();
    lsSet(KEY, mode);
    apply();
  });
  // "Dark mode" and "Light mode" from a menu or search mean exactly that;
  // pressing the cycling button did nothing on one press in three.
  window.krSetTheme = (m) => { mode = MODES.includes(m) ? m : "system"; lsSet(KEY, mode); apply(); };

  /* The same switch, for the Appearance section in settings.
   *
   * A setter rather than letting that code write the key and repaint the
   * body itself: `mode` is a closure variable here, so an outside writer
   * would change what is stored while this module still believed the old
   * value -- the title-bar icon would keep showing the previous theme until
   * the next click. One owner, two ways in. */
  window.__setTheme = (next) => {
    if (!MODES.includes(next)) return;
    mode = next;
    lsSet(KEY, mode);
    apply();
  };

  // Follow the machine while it is being followed. Somebody on a schedule
  // that turns their desktop light at sunrise expects this window to come
  // with it, without restarting the app.
  if (window.matchMedia) {
    const mq = matchMedia("(prefers-color-scheme: light)");
    const onChange = () => { if (mode === "system") apply(); };
    if (mq.addEventListener) mq.addEventListener("change", onChange);
    else if (mq.addListener) mq.addListener(onChange);   // older webviews
  }

  apply();
})();

/* =======================================================================
 * First run, the greeting, and the examples.
 * ===================================================================== */

/* The examples people actually see.
 *
 * Chosen against what this Studio has really built (the sessions in
 * ~/.krate/studio/builds) rather than invented: each one is a shape Krate
 * is known to do well, each names a concrete outcome instead of a
 * category, and together they cover the three reasons somebody opens
 * this -- keep something, do a small job, play. "A habit tracker" was
 * one of three that all sounded like homework. */
/* Every example has a someone else -- these train the muscle the product
 * sells. Apps-for-me (habit trackers, countdowns, voice memos) train the
 * wrong one and fill the library with things nobody sends.
 *
 * They are also all things a DEVELOPER would build and hand to a teammate,
 * a client or a user. A tip splitter is a fine app and the wrong pitch: a
 * developer reading it concludes this is a toy for non-programmers and
 * closes the window. */
const EXAMPLES = [
  { label: "A JSON payload inspector for my team", sugg: "a JSON inspector: paste a payload, get a collapsible tree, search keys and values, and copy any subtree as JSON. It cannot use the network" },
  { label: "A regex tester my team can keep", sugg: "a regex tester: a pattern box, a test string, live highlighted matches, and a list of capture groups per match. It cannot use the network" },
  { label: "A log viewer for a support engineer", sugg: "a log viewer: open a log file, filter by level and by text, and click a line to see the full entry. It cannot use the network" },
  { label: "A JWT decoder that stays on the machine", sugg: "a JWT decoder: paste a token, see header and payload decoded, and show whether it has expired. It cannot use the network" },
  { label: "An API playground for a client", sugg: "an API playground: set a URL, method, headers and body, send the request, and show the status, timing and pretty-printed response" },
  { label: "A diff viewer for a code review", sugg: "a diff viewer: paste two blocks of text and show a side by side line diff with additions and deletions marked. It cannot use the network" },
  { label: "A cron expression explainer", sugg: "a cron expression explainer: type a cron line, get it in plain English plus the next five run times. It cannot use the network" },
  { label: "A UUID and hash generator for a QA team", sugg: "a small toolbox: generate UUIDs, and hash any text with sha256 and md5, each with a copy button. It cannot use the network" },
];

function pickExamples(n) {
  // Rotate rather than randomise: a person who reopens the app should not
  // feel the ground move, but the set should not be frozen forever either.
  const day = Math.floor(Date.now() / 86400000);
  const out = [];
  for (let i = 0; i < n; i += 1) {
    out.push(EXAMPLES[(day + i * 3) % EXAMPLES.length]);
  }
  return out;
}

function paintExamples() {
  const list = $("suggList");
  if (!list) return;
  const trend = '<span class="trend"><svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="M1.8 11.2L6 7l3 3 5.2-5.6" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg><path d="M10.6 4.4h3.8v3.8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></span>';
  list.innerHTML = pickExamples(3)
    .map((ex) => {
      const shown = ex.label;
      return `<button type="button" data-sugg="${ex.sugg.replace(/"/g, "&quot;")}">
        <span class="trend"><svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="M1.8 11.2L6 7l3 3 5.2-5.6" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/><path d="M10.6 4.4h3.8v3.8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg></span>
        ${shown}
        <svg class="go" width="14" height="14" viewBox="0 0 16 16" fill="none"><path d="M6 3.5L10.5 8 6 12.5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>
      </button>`;
    })
    .join("");
  list.querySelectorAll("button[data-sugg]").forEach((button) => {
    button.addEventListener("click", () => {
      const box = $("homePrompt");
      if (!box) return;
      box.value = button.dataset.sugg;
      box.focus();
      box.dispatchEvent(new Event("input"));
    });
  });
}

/* The greeting: "Hi Y" -- their first name's initial, from whichever
 * source knows it. The name they chose ("What we call you", or the one
 * typed at the welcome) wins: the setting promised to change the greeting
 * and the account's name overrode it. The account's name is the fallback. */
function paintGreeting() {
  const greet = $("homeGreet");
  // The login when there is no display name, as /make already does
  // ("What should we make, carol?"); an email sign-in has neither.
  const fromAccount = state.account && (state.account.name || state.account.login);
  const saved = lsGet("krate-name") || "";
  const name = (saved || fromAccount || "").trim();
  const initial = name ? name.trim().charAt(0).toUpperCase() : "";
  // Greeting and question are two lines doing two jobs, at two weights:
  // the mark and "Hi <name>" small on top, the question at full size
  // under it. Carrying the name inside the headline made one long line
  // that had to shrink to fit, and the question is the part that should
  // be big. Without a name this is just "Hi", which still reads as a
  // greeting rather than a half-filled template.
  if (greet) {
    const first = (name.split(/\s+/)[0] || "").replace(/[<>]/g, "");
    greet.textContent = first ? `Hi ${first}` : "Hi";
  }
  // The drawer's avatar comes from the same name. Nothing filled it before,
  // so it sat as a permanent grey middle dot -- a button that looks broken
  // is worse than no button, and this one opens the account sheet.
  const avatarInitial = $("sideInitial");
  const avatarImg = $("sideAvatarImg");
  const picture = (state.account && (state.account.avatar || state.account.avatar_url)) || "";
  // No name yet (signed out, nothing typed): a quiet person mark, not a
  // gradient coin with a dot in it, which read as a broken avatar.
  if (avatarInitial) {
    avatarInitial.classList.toggle("anon", !initial);
    if (initial) avatarInitial.textContent = initial;
    else avatarInitial.innerHTML = ANON_AVATAR;
  }
  // The initial stays until the photo has really loaded. Hiding it the
  // moment a src was set is what left a broken box on any machine the
  // avatar could not reach.
  setAvatar(avatarImg, avatarInitial, picture);
  const avatarBtn = $("sideAccount");
  if (avatarBtn) {
    avatarBtn.title = name ? `Signed in as ${name}` : "Your account";
  }
  // The question itself is static markup and is never rewritten here.
}

/* ---- onboarding -------------------------------------------------------- */

/* The old home of this answer, kept for one reason only: migration.
 *
 * "Have I been set up" used to live here alone. On macOS WebKit keeps
 * localStorage under the REAL ~/Library/WebKit/dev.krate.studio whatever
 * $HOME says, so the answer sat outside the home the rest of Studio's state
 * lives in and the two could disagree -- a fresh HOME had no sessions and
 * no settings and still skipped onboarding (K-808). It now lives beside
 * them in ~/.krate/studio/, read through invoke.
 *
 * Nothing writes this key any more, and the one read that remains CONSUMES
 * it: see needsOnboarding. */
const ONBOARD_KEY = "krate-onboarded";

/// The step showing, so a skipped step can be stepped over in the direction
/// the person was already going rather than bouncing them forwards.
let obLastStep = 0;

/* Ask the shell whether this person has been through the welcome.
 *
 * The engine is the authority. The old browser key gets exactly one say,
 * and is then thrown away.
 *
 * Migration for anyone mid-flight: somebody who onboarded on an older
 * build has the key and an engine that has never heard of them. Marching
 * them through the welcome again would be a regression, so the key is
 * believed once, written to the engine, and REMOVED. From the next launch
 * the engine answers alone.
 *
 * Consuming it is the point. A key that survived would keep the outside
 * store able to speak forever, and on macOS that store sits in the real
 * ~/Library/WebKit/dev.krate.studio whatever $HOME says -- which is K-808
 * itself. Deleting it on the way past bounds the disagreement to a single
 * launch of a single install rather than leaving it live.
 *
 * Honest limit, stated rather than hidden: during that one launch a fresh
 * HOME on a machine that has run Studio before still reads as onboarded.
 * There is no way around it -- the two facts are indistinguishable from
 * here, and the alternative silently re-onboards every existing user. The
 * trap closes after that launch, and a test HOME stays fresh from then on.
 *
 * If the shell cannot answer at all, fall back to the old key rather than
 * restarting the welcome for somebody whose engine is momentarily unwell,
 * and leave the key alone -- consuming it on a failed read would lose the
 * only record they ever onboarded. */
async function needsOnboarding() {
  try {
    if (await invoke("onboarded_get")) return false;
  } catch (err) {
    return !lsGet(ONBOARD_KEY);
  }
  // Seen in this browser, by the welcome card (redesign.js): either record
  // saying so is the answer, and the shell's is brought in line. The
  // welcome is for a first-time user only (2026-10-06).
  if (lsGet("krate-welcome-v3") === "1") {
    await markOnboarded();
    return false;
  }
  if (lsGet(ONBOARD_KEY)) {
    await markOnboarded();
    lsRemove(ONBOARD_KEY);
    return false;
  }
  return true;
}

/// Record that the welcome is behind them. One place, so every exit from
/// onboarding writes the same thing to the same store.
async function markOnboarded(done = true) {
  try {
    await invoke("onboarded_set", { done });
  } catch (err) {
    // Nothing better to do: the welcome comes back next launch, which is
    // annoying but honest, and is not worth blocking the person here.
  }
}

function obGo(step) {
  // The browser has no locally installed agents, so step 2 asks a question
  // it cannot answer.
  //
  // "Which agent writes the code?" lists Claude, Codex and Gemini as READY
  // or NOT INSTALLED -- a probe of the person's own machine, which is the
  // right question in Studio on a desktop and meaningless in a tab. In the
  // browser the AI is ours and there is nothing to choose, so the step is
  // skipped in whichever direction they were travelling.
  if (step === 2 && !tauri) {
    step = obLastStep >= 2 ? 1 : 3;
  }
  obLastStep = step;
  document.querySelectorAll(".ob-scene").forEach((scene) => {
    const on = Number(scene.dataset.step) === step;
    scene.classList.toggle("on", on);
    if (on) {
      // Re-trigger the entrance: a scene that has already played would
      // otherwise appear fully formed, and the stagger is the point.
      scene.querySelectorAll(".ob-h, .ob-p, .ob-cta, .ob-agents, .ob-input, .ob-quiet, .fan-card")
        .forEach((el) => {
          el.style.animation = "none";
          void el.offsetWidth;
          el.style.animation = "";
        });
    }
  });
  if (step === 2) obLoadAgents();
}

async function obLoadAgents() {
  const box = $("obAgents");
  const next = $("obAgentNext");
  if (!box) return;
  // The probe runs each installed tool for real, and a slow one has taken
  // thirteen seconds on a cold cache. Waiting on it left this screen empty
  // with no sign anything was happening, which reads as a hang. So: draw
  // the rows immediately in a checking state, never block Continue, and
  // let the answers replace the placeholders as they land.
  if (!box.dataset.filled) {
    box.innerHTML = AGENT_ORDER.map(
      (a) => `<button class="ob-agent off" data-agent="${a.name}" disabled>
        <span class="ob-agent-mark">${aiLogo(a.name)}</span>
        <span class="ob-agent-name">${a.label}</span>
        <span class="ob-agent-state">checking…</span>
      </button>`,
    ).join("");
  }
  if (next) next.disabled = false;
  try {
    const agents = await invoke("agents");
    box.dataset.filled = "1";
    const usable = (agents || []).filter((a) => a.state === "working");
    if (!agents || !agents.length) throw new Error("none");
    box.innerHTML = agents
      .map((a) => {
        const ok = a.state === "working";
        // "not installed" was said of every row that was not working,
        // including one that IS installed and only needs a sign-in. Telling
        // someone to install what they already have is how an AI picker
        // becomes a dead end (K-183).
        const label = ok
          ? "ready"
          : a.state === "not-ready"
            ? "needs signing in"
            // An API vendor is never "not installed": there is nothing to
            // install, only a key to paste.
            : a.kind === "api"
              ? "needs a key"
              : "not installed";
        return `<button class="ob-agent${ok ? "" : " off"}" data-agent="${a.name}" ${ok ? "" : "disabled"}>
          <span class="ob-agent-mark">${aiLogo(a.name)}</span>
          <span class="ob-agent-name">${a.label}</span>
          <span class="ob-agent-state">${label}</span>
        </button>`;
      })
      .join("");
    // Preselect the one that works, so the common case is one click.
    if (usable.length) {
      const first = box.querySelector(`[data-agent="${usable[0].name}"]`);
      if (first) first.classList.add("picked");
      state.agent = usable[0].name;
      if (next) next.disabled = false;
    }
    box.querySelectorAll("button[data-agent]").forEach((button) => {
      const info = (agents || []).find((x) => x.name === button.dataset.agent);
      if (info && info.state !== "working") {
        // An unavailable tool is not a dead row: it is one click from
        // being the tool they use.
        button.disabled = false;
        button.classList.remove("off");
        // An API vendor has nothing to install and no terminal sign-in;
        // it needs a key, which is pasted in Settings. Sending it down the
        // install path would run npm for a thing that is not a package.
        if (info.kind === "api") {
          button.addEventListener("click", () => {
            openAiSheet();
            $("aiSheet")?.classList.remove("hidden");
          });
          return;
        }
        button.addEventListener("click", async () => {
          const label = button.querySelector(".ob-agent-state");
          const installing = info.state === "missing" && info.install_package;
          if (label) label.textContent = installing ? "installing" : "starting";
          try {
            if (installing) {
              await invoke("install_agent", { name: info.name });
            }
            const started = await invoke("sign_in_agent", { name: info.name });
            if (!started || started.kind !== "browser") {
              if (label) label.textContent = "finish in terminal";
              return;
            }
            // Finishes in the browser by itself; the row turns ready when
            // the tool exits, with no terminal and nothing to press.
            if (label) label.textContent = "finish in your browser";
            const done = await waitForAiSignIn(info.name);
            if (label) label.textContent = done.ok ? "checking…" : "not signed in";
            if (done.ok) obLoadAgents();
          } catch (err) {
            if (label) label.textContent = installing ? "could not install" : "could not sign in";
          }
        });
        return;
      }
      button.addEventListener("click", async () => {
        box.querySelectorAll("button").forEach((b) => b.classList.remove("picked"));
        button.classList.add("picked");
        state.agent = button.dataset.agent;
        if (next) next.disabled = false;
        try {
          const settings = await invoke("settings_get");
          await invoke("settings_set", {
            settings: { out_dir: settings.out_dir, agent: state.agent },
          });
        } catch (e) {}
      });
    });
    if (!usable.length) {
      // Honest, and actionable: name the tool and how to get it.
      //
      // The name was the missing half. `detail` is a fragment written to
      // follow a tool's name -- "is installed but not signed in" -- and
      // this printed it alone, so the onboarding screen read "No AI tool
      // found yet. is installed but not signed in": a broken sentence on
      // the second screen a new person ever sees (K-805). The comment
      // above has always said to name the tool.
      const help = (agents || [])[0];
      const detail = help && help.detail
        ? `${help.label || help.name} ${help.detail}`
        : "Install one, then come back. Krate will notice it.";
      box.innerHTML += `<p class="ob-none">No AI tool found yet. ${detail}</p>`;
      if (next) next.disabled = false;
    }
  } catch (e) {
    // Keep the rows: they are still the real choices, and each one is
    // clickable to install or sign in. Only the readiness answer is
    // missing, so say that instead of blanking the screen.
    box.querySelectorAll(".ob-agent-state").forEach((s) => {
      s.textContent = "tap to set up";
    });
    box.querySelectorAll("button[data-agent]").forEach((button) => {
      button.disabled = false;
      button.classList.remove("off");
      button.addEventListener("click", () => {
        box.querySelectorAll("button").forEach((b) => b.classList.remove("picked"));
        button.classList.add("picked");
        state.agent = button.dataset.agent;
      });
    });
    if (next) next.disabled = false;
  }
}


/* What we call them, as the profile's name field saves it: emptied, the
 * greeting goes back to the account's own name. */
function saveNick(raw) {
  const value = String(raw || "").trim();
  if (value) personSet("krate-name", value);
  else lsRemove("krate-name");
}

function finishOnboarding() {
  const name = ($("obName") && $("obName").value.trim()) || "";
  if (name) personSet("krate-name", name);
  markOnboarded();
  showView("home");
  paintGreeting();
  paintExamples();
  // Land them on the prompt box with the cursor already in it: the last
  // thing onboarding promised was "make my first app".
  const box = $("homePrompt");
  if (box) setTimeout(() => box.focus(), 260);
}

// Bound by data-go, not by class: the rebuild renamed .ob-next to .ob-cta
// and the old selector matched nothing, so Start did nothing at all.
document.querySelectorAll("[data-go]").forEach((button) => {
  button.addEventListener("click", () => obGo(Number(button.dataset.go)));
});
$("obFinish")?.addEventListener("click", finishOnboarding);
$("obSkipAll")?.addEventListener("click", () => {
  markOnboarded();
  showView("home");
  paintGreeting();
  paintExamples();
});
$("obSignIn")?.addEventListener("click", () => {
  signInHere("You only need it to publish your apps to Krate Cloud. Making and running them works without signing in.");
});
$("obName")?.addEventListener("keydown", (e) => {
  if (e.key === "Enter") finishOnboarding();
});

paintExamples();
paintGreeting();

/* Signing in is not required to make an app -- only to publish one. The
 * gate offered no way past, so anyone who reached it signed out was stuck
 * behind an account wall guarding nothing. */
$("gateSkip")?.addEventListener("click", () => {
  markOnboarded();
  enterHome();
});

/* Replaying the welcome. Onboarding runs once, which makes it the hardest
 * screen in the app to look at again -- including for whoever is building
 * it. This is the honest way to see it, and it belongs in Settings rather
 * than in a console command only we would know. */
$("replayOnboard")?.addEventListener("click", () => {
  // Both stores. Clearing only the engine's would let the old browser key
  // migrate "done" straight back in on the next launch, and the welcome
  // they asked to see again would flash past once and never return.
  lsRemove(ONBOARD_KEY);
  markOnboarded(false);
  showView("onboard");
  obGo(1);
});

/* ---- the `krate` command in a terminal (K-188) -------------------------
 *
 * A person who drags Krate.app into Applications has no `krate` on PATH:
 * the engine lives inside the bundle, and /usr/local/bin is root:wheel on a
 * stock Mac, so first-run setup could never make the symlink. Every support
 * instruction we give starts with a `krate` command, so this was a dead end
 * for exactly the people who most need help.
 *
 * A button, not a prompt on launch: being asked for a password by an app you
 * have just installed is worse than not having the shortcut.
 */
async function paintTerminalSetting() {
  const group = $("setTerminalGroup");
  if (!group) return;
  let info;
  try {
    info = await invoke("terminal_status");
  } catch {
    return;
  }
  if (!info || !info.supported) return;
  const was = group.classList.contains("hidden");
  group.classList.remove("hidden");
  // The nav was built before this answer came back, so it left Terminal
  // out on the first open: built again, on the section that was showing.
  if (was) {
    try {
      const on = (($("setNav") || {}).querySelector?.(".on") || {}).textContent || "";
      dressSettings();
      if (on) [...($("setNav")?.children || [])].find((b) => b.textContent.trim() === on.trim())?.click();
    } catch (e) {}
  }
  const hint = $("setTermHint");
  const btn = $("setTermBtn");
  if (info.linked) {
    hint.textContent = "Ready. Run `krate --version` in a terminal";
    btn.textContent = "Done";
    btn.disabled = true;
  } else {
    hint.textContent = "Not set up yet, it needs your password once";
    btn.textContent = "Set up";
    btn.disabled = false;
  }
}

$("setTermBtn")?.addEventListener("click", async () => {
  const btn = $("setTermBtn");
  const hint = $("setTermHint");
  btn.disabled = true;
  btn.textContent = "Asking…";
  try {
    hint.textContent = await invoke("link_terminal_tool");
    btn.textContent = "Done";
  } catch (err) {
    // A cancelled password box is a decision, not a fault.
    hint.textContent = String(err && err.message ? err.message : err);
    btn.textContent = "Set up";
    btn.disabled = false;
  }
});

/* ---- the AI picker's Refresh (K-194) -----------------------------------
 *
 * A readiness answer is cached for fifteen minutes, keyed on the tool's path
 * and mtime -- and signing in changes neither. Somebody who signed in to
 * Claude in a terminal and came straight back was told it still was not
 * ready, with no way to say "look again". */
$("aiRefresh")?.addEventListener("click", async () => {
  const btn = $("aiRefresh");
  const note = $("aiRefreshNote");
  btn.disabled = true;
  btn.textContent = "Checking…";
  note.textContent = "";
  try {
    state.agents = await invoke("refresh_agents");
    openAiSheet();
    const ready = (state.agents || []).filter((a) => a.state === "working").length;
    note.textContent = ready
      ? `${ready} ready`
      : "Still none ready. Follow a fix above, then press Refresh again.";
  } catch (err) {
    note.textContent = String(err && err.message ? err.message : err);
  }
  btn.disabled = false;
  btn.textContent = "Refresh";
});

/* The field is gone.
 *
 * Studio used to paint a violet dome with blades, stars and per-pixel
 * grain behind every screen. It was the most technically interesting code
 * in the UI and the wrong thing to show: the app someone is building is
 * the subject, and a lit poster behind it competes for the same attention.
 * Every AI product worth copying reaches the same conclusion -- the chrome
 * recedes so the work reads.
 *
 * Removing it also takes a full-window per-pixel paint and a requestAnimationFrame
 * loop off the machine, which is a real saving on a laptop on battery.
 */

/* ---- sessions in the drawer, and the drawer's own width ----------------
 *
 * The work someone is in the middle of is the most likely reason they
 * opened this drawer, so recent sessions live in it rather than two clicks
 * away behind Your apps.
 *
 * Renaming writes through session_save, which takes the whole session and
 * keeps unknown fields losslessly (see the Session struct's `rest`), so a
 * title change cannot quietly drop the build state the way a field-by-field
 * update would.
 */
(function drawerSessions() {
  const list = $("sideSessions");
  const label = $("sideSessLabel");
  if (!list) return;

  // Eight, not fourteen: fourteen long titles read as a wall of text under
  // the menu (2026-11-23). The rest stay one click away.
  const MAX_ROWS = 8;
  let showAll = false;

  function clean(title) {
    return (title || "").replace(/\s+/g, " ").trim();
  }

  async function paint() {
    let sessions = [];
    try { sessions = (await invoke("sessions_list")) || []; } catch (e) { }
    sessions = [...sessions].sort((a, b) => (b.updated || 0) - (a.updated || 0));
    if (!sessions.length) {
      list.innerHTML = `<p class="side-empty">Nothing yet.</p>`;
      if (label) label.classList.remove("hidden");
      return;
    }
    if (label) label.classList.remove("hidden");
    list.innerHTML = "";
    // A handful at a glance; the rest one click away (a draft past the
    // last row shown could not be reached at all before "Show all").
    const rows = showAll ? sessions : sessions.slice(0, MAX_ROWS);
    if (sessions.length > MAX_ROWS) {
      queueMicrotask(() => {
        const more = document.createElement("button");
        more.type = "button"; more.className = "sess-more";
        more.textContent = showAll ? "Show fewer" : `Show all ${sessions.length}`;
        more.addEventListener("click", () => { showAll = !showAll; paint(); });
        list.appendChild(more);
      });
    }
    for (const session of rows) {
      const row = document.createElement("div");
      row.className = "sess-row";
      row.dataset.id = session.id;
      if (state.session && state.session.id === session.id) row.classList.add("on");

      // A dot ONLY where it says something.
      //
      // The first cut gave every row one: green for built, grey for a
      // draft. Then the data was checked -- 21 sessions on this machine,
      // 21 of them built, none a draft. A signal that is the same on every
      // row is not a signal, it is decoration wearing a signal's clothes,
      // and a rail full of green dots is exactly the "colour everywhere"
      // that reads as noise.
      //
      // So the dot marks the one row that is genuinely different: the
      // session open right now. One mark, one meaning.
      const here = !!(state.session && state.session.id === session.id);
      const dot = document.createElement("span");
      dot.className = here ? "sess-dot here" : "sess-dot";
      dot.setAttribute("aria-hidden", "true");

      const name = document.createElement("span");
      name.className = "sess-name";
      name.textContent = clean(session.title) || "Untitled";
      const built = !!(session.result && (session.result.path || session.result.name));
      name.title = (built ? "Built: " : "Draft: ") + name.textContent;

      const rename = document.createElement("button");
      rename.className = "sess-kebab";
      rename.title = "Rename";
      rename.setAttribute("aria-label", `Rename ${name.textContent}`);
      rename.innerHTML =
        '<svg width="13" height="13" viewBox="0 0 16 16" fill="none">' +
        '<path d="M11.2 2.9l1.9 1.9-7.2 7.2-2.4.5.5-2.4 7.2-7.2z" ' +
        'stroke="currentColor" stroke-width="1.3" stroke-linejoin="round"/></svg>';

      row.append(dot, name, rename);
      list.appendChild(row);

      // Open the session. Guarded so a click while renaming does not
      // navigate out from under the edit.
      const startEdit = () => beginRename(session, name, row);
      row.addEventListener("click", (event) => {
        if (name.isContentEditable) return;
        if (event.target === rename || rename.contains(event.target)) return;
        // The first click opened the session and repainted this list, so
        // the second click of a double-click lands on a new row and the
        // dblclick never fires: the click count says it was one.
        if (event.detail >= 2 && state.session && state.session.id === session.id) { startEdit(); return; }
        openSession(session);
      });

      rename.addEventListener("click", (e) => { e.stopPropagation(); startEdit(); });
      name.addEventListener("dblclick", (e) => { e.stopPropagation(); startEdit(); });
    }
  }

  function beginRename(session, name, row) {
    const before = name.textContent;
    name.contentEditable = "plaintext-only";
    // Some engines do not support plaintext-only and silently allow rich
    // paste; fall back rather than leave the field uneditable.
    if (name.contentEditable !== "plaintext-only") name.contentEditable = "true";
    name.focus();
    const range = document.createRange();
    range.selectNodeContents(name);
    const sel = window.getSelection();
    sel.removeAllRanges();
    sel.addRange(range);

    let done = false;
    const finish = async (keep) => {
      if (done) return;
      done = true;
      name.contentEditable = "false";
      const next = clean(name.textContent);
      if (!keep || !next || next === before) {
        name.textContent = before;
        name.title = before;
        return;
      }
      name.textContent = next;
      name.title = next;
      try {
        // Save the whole session back, not a patch: the shell keeps every
        // field it does not know about, and a partial write would lose them.
        await invoke("session_save", { session: { ...session, title: next } });
        if (state.session && state.session.id === session.id) {
          state.session.title = next;
          const heading = $("railTitle");
          if (heading) heading.textContent = next;
        }
      } catch (err) {
        name.textContent = before;
        name.title = before;
      }
    };

    name.addEventListener("keydown", (e) => {
      if (e.key === "Enter") { e.preventDefault(); finish(true); }
      else if (e.key === "Escape") { e.preventDefault(); finish(false); }
      e.stopPropagation();
    });
    name.addEventListener("blur", () => finish(true), { once: true });
  }

  // Repaint when the drawer opens, so it never shows a stale list, and
  // after a build finishes.
  const side = $("side");
  if (side) {
    new MutationObserver((muts) => {
      for (const m of muts) {
        if (m.attributeName === "data-open" && side.dataset.open === "true") paint();
      }
    }).observe(side, { attributes: true });
  }
  paint();
  window.__paintDrawerSessions = paint;

  /* Search, over the rows that are already here.
   *
   * Filtering the DOM rather than asking the backend: every session in this
   * list is already loaded, so a round trip would add latency to something
   * that should feel instant. Repainting re-runs the filter so a session
   * saved while a query is typed does not appear out of nowhere.
   */
  const search = document.getElementById("sideSearch");
  if (search) {
    const applyFilter = () => {
      const q = search.value.trim().toLowerCase();
      let shown = 0;
      for (const row of list.querySelectorAll(".sess-row")) {
        const name = row.querySelector(".sess-name");
        const hit = !q || (name && name.textContent.toLowerCase().includes(q));
        row.classList.toggle("hidden", !hit);
        if (hit) shown++;
      }
      // A query that matches nothing should say so rather than showing an
      // empty space that reads as a bug.
      let none = list.querySelector(".side-noresult");
      if (q && !shown) {
        if (!none) {
          none = document.createElement("p");
          none.className = "side-empty side-noresult";
          list.appendChild(none);
        }
        none.textContent = `Nothing matches "${search.value.trim()}".`;
      } else if (none) {
        none.remove();
      }
    };
    search.addEventListener("input", applyFilter);
    // Escape clears rather than closing the drawer: the drawer is not what
    // the person is finished with, the query is.
    search.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && search.value) {
        e.stopPropagation();
        search.value = "";
        applyFilter();
      }
    });
    const paintThenFilter = async () => { await paint(); applyFilter(); };
    window.__paintDrawerSessions = paintThenFilter;

    /* `/` focuses it, the way the hint in the field promises -- but never
       while the person is already typing somewhere else, or the key would
       be stolen out of the prompt box mid-sentence. */
    document.addEventListener("keydown", (e) => {
      if (e.key !== "/" || e.metaKey || e.ctrlKey || e.altKey) return;
      const el = document.activeElement;
      const typing = el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.isContentEditable);
      if (typing) return;
      if (side.dataset.open !== "true") return;
      e.preventDefault();
      search.focus();
    });
  }
})();

/* The drawer's width, dragged and remembered.
 *
 * Bounded on both sides: narrow enough and the rows become unreadable
 * ellipses, wide enough and the drawer eats the room it is meant to sit
 * beside. Pointer capture means a fast drag that leaves the handle keeps
 * resizing instead of stopping halfway. */
(function drawerResize() {
  const grip = $("sideGrip");
  const side = $("side");
  if (!grip || !side) return;

  const MIN = 190, MAX = 420, KEY = "krateSideWidth";

  function apply(px) {
    const w = Math.max(MIN, Math.min(MAX, Math.round(px)));
    document.documentElement.style.setProperty("--side-w", `${w}px`);
    return w;
  }

  try {
    const saved = parseInt(localStorage.getItem(KEY) || "", 10);
    if (saved) apply(saved);
  } catch (e) { }

  let dragging = false;
  grip.addEventListener("pointerdown", (e) => {
    dragging = true;
    grip.setPointerCapture(e.pointerId);
    document.body.classList.add("side-resizing");
    e.preventDefault();
  });
  grip.addEventListener("pointermove", (e) => {
    if (!dragging) return;
    apply(e.clientX);
  });
  const end = (e) => {
    if (!dragging) return;
    dragging = false;
    try { grip.releasePointerCapture(e.pointerId); } catch (x) { }
    document.body.classList.remove("side-resizing");
    const w = parseInt(getComputedStyle(side).width, 10);
    try { localStorage.setItem(KEY, String(w)); } catch (x) { }
  };
  grip.addEventListener("pointerup", end);
  grip.addEventListener("pointercancel", end);

  // Keyboard: the handle is a real separator, so arrows move it.
  grip.addEventListener("keydown", (e) => {
    const step = e.shiftKey ? 24 : 8;
    const now = parseInt(getComputedStyle(side).width, 10);
    if (e.key === "ArrowLeft") { e.preventDefault(); apply(now - step); }
    else if (e.key === "ArrowRight") { e.preventDefault(); apply(now + step); }
    else return;
    try { lsSet(KEY, String(parseInt(getComputedStyle(side).width, 10))); } catch (x) { }
  });
})();












/* ---- the inbox: what Krate says to you ---------------------------------
 *
 * The founder can write to everyone, to one person, or reply to a report
 * someone sent; it shows up here, on the web and on the desktop, however
 * the person signed in, or with no account at all (a report sent signed out
 * hands back a secret, kept below, that reads its replies). The bell holds
 * it, with the count of what is unread; the drawer's toggle carries a dot
 * when the drawer is shut.
 *
 * Asked for gently: at launch, when the window comes back, and every five
 * minutes while it is in front. Never in the way: a failure, offline or an
 * older shell without the command, is silent and the next try is the same.
 *
 * Every message is set as text, never HTML. */
const INBOX_POLL_MS = 5 * 60 * 1000;
const INBOX_KEYS = "krate-report-keys";
const INBOX_READ = "krate-inbox-read";
const inbox = { data: null, known: null, at: 0, busy: false, open: null };

function inboxKeys() {
  try { return JSON.parse(lsGet(INBOX_KEYS) || "[]").filter((k) => k && k.id && k.key); } catch (e) { return []; }
}

/* A report send answers "sent -- reference <id>" and, from a hub that
 * keeps replies, "reply key <secret>" on its own line. The secret is kept
 * here and never shown; the rest is what the person reads. */
function takeReportKey(said) {
  const text = String(said || "");
  const key = /reply key ([0-9a-f]{32})/.exec(text);
  const id = /\b([0-9a-f]{16})\b/.exec(text.replace(/reply key [0-9a-f]{32}/, ""));
  if (key && id) {
    const keep = [{ id: id[1], key: key[1] }, ...inboxKeys().filter((k) => k.id !== id[1])].slice(0, 20);
    lsSet(INBOX_KEYS, JSON.stringify(keep));
    // Just sent: look again soon, so a reply on the same day shows promptly.
    setTimeout(() => inboxPoll(true), 1500);
  }
  return text.replace(/\s*reply key [0-9a-f]{32}\s*/, " ").trim();
}

function inboxLocalRead() {
  const n = Number(lsGet(INBOX_READ));
  return Number.isFinite(n) ? n : 0;
}

function inboxWhen(ms) {
  const s = Math.max(0, (Date.now() - ms) / 1000);
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  if (s < 86400) return `${Math.round(s / 3600)} h ago`;
  if (s < 7 * 86400) return `${Math.round(s / 86400)} d ago`;
  return new Date(ms).toLocaleDateString(undefined, { day: "numeric", month: "short" });
}

function inboxBadge() {
  const n = (inbox.data && inbox.data.unread) || 0;
  const count = $("inboxCount");
  if (count) {
    count.textContent = n > 9 ? "9+" : String(n);
    count.classList.toggle("hidden", n === 0);
  }
  const bell = $("sideBell");
  if (bell) bell.title = n ? `Inbox, ${n} unread` : "Inbox";
  // The drawer is shut on a phone and on a narrow window: its toggles
  // say there is something inside.
  document.querySelectorAll(".side-toggle").forEach((b) => {
    if (b.id !== "sideCloseToggle") b.classList.toggle("has-unread", n > 0);
  });
}

async function inboxPoll(force) {
  if (inbox.busy) return;
  if (!force && (document.hidden || Date.now() - inbox.at < 60 * 1000)) return;
  inbox.busy = true;
  inbox.at = Date.now();
  try {
    const data = await invoke("inbox_list", { reports: inboxKeys(), read: inboxLocalRead() });
    if (!data || !Array.isArray(data.messages)) return;
    // Signed out, this browser keeps the read mark. Its first visit counts
    // what is already there as read: what was sent to everyone before shows
    // in the list, without a dot. The mark is the hub's own time on the
    // newest message, never this computer's clock, which can be off.
    // Signed in, the account's mark rules.
    if (!data.signed_in && !lsGet(INBOX_READ)) {
      const mark = Math.max(1, ...data.messages.map((m) => m.at || 0));
      lsSet(INBOX_READ, String(mark));
      data.read = Math.max(data.read || 0, mark);
      data.unread = data.messages.filter((m) => m.at > data.read).length;
    }
    const before = inbox.known;
    inbox.data = data;
    inbox.known = new Set(data.messages.map((m) => m.id));
    inboxBadge();
    // Something arrived while Studio was open: say so once, quietly.
    const fresh = before ? data.messages.filter((m) => !before.has(m.id) && m.at > data.read) : [];
    if (fresh.length && window.krToast && $("inboxSheet")?.classList.contains("hidden")) {
      window.krToast(fresh[0].kind === "report" ? "Krate replied to your report. It is in your inbox." : "New message from Krate. It is in your inbox.");
    }
    if (!$("inboxSheet")?.classList.contains("hidden")) inboxRender();
  } catch (e) {
    // Offline, signed out of an old shell, or a hub without the inbox:
    // nothing to show, and nothing to say about it.
  } finally {
    inbox.busy = false;
  }
}

function inboxReport(id) {
  return ((inbox.data && inbox.data.reports) || []).find((r) => r.id === id) || null;
}

function inboxOpen() {
  const sheet = $("inboxSheet");
  if (!sheet) return;
  inbox.open = null;
  sheet.classList.remove("hidden");
  // The read mark this sheet opened with: what is newer than it gets a dot.
  inbox.shownRead = inbox.data ? inbox.data.read : inboxLocalRead();
  inboxRender();
  inboxPoll(true).then(() => inboxMarkRead());
  inboxMarkRead();
}

async function inboxMarkRead() {
  const d = inbox.data;
  if (!d || !d.messages.length) return;
  const newest = Math.max(...d.messages.map((m) => m.at || 0));
  if (newest <= d.read) return;
  lsSet(INBOX_READ, String(Math.max(newest, inboxLocalRead())));
  d.read = newest;
  d.unread = 0;
  inboxBadge();
  try { await invoke("inbox_read", { at: newest }); } catch (e) { /* the browser remembers it */ }
}

function inboxRender() {
  const list = $("inboxList");
  const thread = $("inboxThread");
  if (!list || !thread) return;
  const update = $("inboxUpdate");
  if (update) {
    update.hidden = !window.krInboxUpdate;
    if (window.krInboxUpdate) {
      update.querySelector("b").textContent = window.krInboxUpdate.label;
      update.querySelector("button").onclick = () => { $("inboxSheet").classList.add("hidden"); window.krInboxUpdate.run(); };
    }
  }
  // In a conversation the heading names it; the way back says where it goes.
  $("inboxTitle").textContent = inbox.open ? "Your report" : "Inbox";
  if (inbox.open) {
    list.classList.add("hidden");
    thread.classList.remove("hidden");
    inboxRenderThread(inbox.open);
    return;
  }
  thread.classList.add("hidden");
  list.classList.remove("hidden");
  list.textContent = "";
  const messages = (inbox.data && inbox.data.messages) || [];
  if (!messages.length) {
    const p = document.createElement("p");
    p.className = "inbox-empty";
    p.textContent = inbox.data
      ? "Nothing here yet. When Krate writes to you, or answers a report you sent, it shows up here."
      : "Your messages from Krate show up here. Connect to the internet to see them.";
    list.appendChild(p);
    return;
  }
  // A report's replies are one conversation: one row for it, at its newest.
  const rows = [];
  const seenReports = new Set();
  for (const m of messages) {
    if (m.kind === "report") {
      if (seenReports.has(m.report)) continue;
      seenReports.add(m.report);
    }
    rows.push(m);
  }
  for (const m of rows) {
    const row = document.createElement(m.kind === "report" ? "button" : "div");
    row.className = "inbox-row" + (m.at > (inbox.shownRead || 0) ? " unread" : "") + (m.kind === "report" ? " is-report" : "");
    const head = document.createElement("div");
    head.className = "inbox-row-head";
    const who = document.createElement("b");
    who.textContent = m.kind === "report" ? "Reply to your report" : m.kind === "everyone" ? "Krate, to everyone" : "Krate, to you";
    const when = document.createElement("span");
    when.className = "inbox-when";
    when.textContent = inboxWhen(m.at);
    head.append(who, when);
    const body = document.createElement("p");
    body.className = "inbox-text";
    body.textContent = m.text;
    row.append(head, body);
    if (m.kind === "report") {
      row.type = "button";
      const more = document.createElement("span");
      more.className = "inbox-more";
      more.textContent = inboxReport(m.report) ? "Open the conversation" : "";
      row.appendChild(more);
      row.addEventListener("click", () => { if (inboxReport(m.report)) { inbox.open = m.report; inboxRender(); } });
    }
    list.appendChild(row);
  }
}

function inboxRenderThread(id) {
  const r = inboxReport(id);
  const box = $("inboxThreadMsgs");
  box.textContent = "";
  $("inboxThreadNote").textContent = "";
  if (!r) { inbox.open = null; inboxRender(); return; }
  $("inboxThreadWhen").textContent = `Sent ${inboxWhen((r.received || 0) * 1000)}. Krate reads every answer.`;
  const bubble = (who, text, at) => {
    const b = document.createElement("div");
    b.className = "inbox-bubble " + (who === "krate" ? "from-krate" : "from-you");
    const t = document.createElement("p");
    t.textContent = text;
    const meta = document.createElement("span");
    meta.className = "inbox-when";
    meta.textContent = (who === "krate" ? "Krate" : "You") + " · " + inboxWhen(at);
    b.append(t, meta);
    box.appendChild(b);
  };
  bubble("you", r.note ? `Sent a report: ${r.note}` : "Sent a report with this session.", (r.received || 0) * 1000);
  for (const m of r.thread) bubble(m.who, m.text, m.at);
  box.scrollTop = box.scrollHeight;
}

async function inboxAnswer() {
  const id = inbox.open;
  const field = $("inboxReply");
  const text = field.value.trim();
  const send = $("inboxReplySend");
  // Cmd+Enter reaches here while a send is still going; the button's
  // disabled state alone stopped only the click, so an answer could go twice.
  if (!id || !text || send.disabled) return;
  send.disabled = true;
  $("inboxThreadNote").textContent = "";
  try {
    const ref = inboxKeys().find((k) => k.id === id);
    const out = await invoke("inbox_answer", { report: id, key: ref ? ref.key : "", text });
    const r = inboxReport(id);
    if (r && out && out.report) r.thread = out.report.thread;
    field.value = "";
    inboxRenderThread(id);
    $("inboxThreadNote").textContent = "Sent. Krate gets it now, and the answer comes back here.";
  } catch (e) {
    $("inboxThreadNote").textContent = `It did not send: ${String((e && e.message) || e).replace(/^error:\s*/i, "")}. Try again in a moment.`;
  } finally {
    send.disabled = false;
  }
}

(function inboxStart() {
  if (!$("inboxSheet")) return;
  $("inboxBack")?.addEventListener("click", () => { inbox.open = null; inboxRender(); });
  $("inboxReplySend")?.addEventListener("click", inboxAnswer);
  $("inboxReply")?.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) { e.preventDefault(); inboxAnswer(); }
  });
  setTimeout(() => inboxPoll(true), 2500);
  setInterval(() => inboxPoll(false), INBOX_POLL_MS);
  window.addEventListener("focus", () => inboxPoll(false));
  document.addEventListener("visibilitychange", () => { if (!document.hidden) inboxPoll(false); });
  window.krInbox = { open: inboxOpen, poll: inboxPoll };
})();
