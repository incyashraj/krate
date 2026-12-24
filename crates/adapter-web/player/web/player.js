// The Krate Player page: a .krate link opened in this tab (IC-956 Phase 1).
//
// What happens, in order, each step saying so in words:
//   1. fetch the app (the bundle and the glue the hub made for it at
//      publish) -- with this tab's sign-in for an organisation's app;
//   2. check it: the bytes are the ones the link names (SHA-256), and the
//      bundle passes crates/validator-wasm -- the same rules the hub's door
//      and `krate run` apply, signature included; every core module about
//      to run is one of the judged component's own;
//   3. ask the person, with the desktop's own words for each capability;
//   4. run it in a Web Worker, answering its async work (fetch, storage,
//      the clipboard) over the bridge and putting its frames on the canvas.
//
// Nothing here decides a rule; the Player module (crates/adapter-web) and the
// validator do. window.__krate carries the timings the proofs read.

import init, { consent, Grants, scene3d_gpu } from './krate_web.js';
import { makeBridgeMemory, pageBridge } from './bridge.js';
import { makeRing, pageRing, browserKeepsKey } from './ring.js';
import { makeAudioMemory, pageAudio } from './audio.js';
import { TeamData } from './org-data.js';
import { SharedStore, SharedFail } from './shared-store.js';
import { SecretStore, SecretFail } from './secret-store.js';
import { pageSenses, primeSpeech } from './senses.js';
import { pageDevices, pagePrint, browserHas } from './devices.js';
import { pageVideo } from './media.js';
import { startFiles, folderPicker, sizeWords } from './folders.js';
import { gpuFacts, makeSceneMemory, pageScenes } from './scene3d.js';
import { gpuPageFacts, makeGpuMemory, pageGpu } from './gpu.js';
// The browser as an organisation's device (window.KrateSigning): the same
// file the console uses on krate.tech, served here beside the Player.
import './org-device.js';

const $ = (id) => document.getElementById(id);
const report = (window.__krate = { marks: {}, frames: 0, latencies: [], paintLatencies: [], notices: [], out: '', state: 'loading', dialogs: [], saved: [] });
const mark = (name) => { report.marks[name] = performance.now(); };
const SITE = 'https://krate.tech';
const params = new URLSearchParams(location.search);
// Inside the Krate Player on a phone (the iOS 4.7 Player's web view says
// `KratePlayer/` in its user agent, K-1446): the host draws the bar, Report
// and Block, so this page draws only the app and its permission sheet.
const IN_PLAYER = /\bKratePlayer\//.test(navigator.userAgent) || params.get('host') === 'player';
if (IN_PLAYER) document.documentElement.classList.add('in-player');
// Inside the Player there is no tab: say what is true there.
if (IN_PLAYER) {
  const fine = document.getElementById('consentFine');
  if (fine) fine.textContent = 'It gets nothing else, and it stops when you close it.';
}
// /run/<hash> opens one release; /run/org/<slug>/<app-id> opens an
// organisation's app as it is now, and /run/v<line> a public app as it is
// now (IC-976): the addresses a home screen keeps, so an update reaches it.
// /run/file opens a .krate file the person has, without sending it anywhere.
const RUN = location.pathname.match(/^\/run\/(?:([0-9a-f]{64})|org\/([a-z][a-z0-9-]{1,38})\/([a-z0-9][a-z0-9._-]{0,127})|(v[0-9a-f]{11})|(file))\/?$/) || [];
let HASH = RUN[1];
const ORG_APP = RUN[2] ? { slug: RUN[2], app: RUN[3] } : null;
const LINE = RUN[4] || null;
const FILE = RUN[5] === 'file';
const FROM = ORG_APP ? `player:org/${ORG_APP.slug}/${ORG_APP.app}` : `player:${HASH || LINE}`;
// The post a link came from (`?via=reddit`), carried to the open's count.
const VIA = ((params.get('via') || '').toLowerCase().match(/^[a-z0-9][a-z0-9_-]{0,31}$/) || [''])[0];
// Run from Studio in this same tab (a phone's Run, 2026-11-23): the way
// back is one press, to the session it came from. Back in history when
// Studio is the page before this one, so its state comes back as it was;
// Studio's own address otherwise.
if (VIA === 'studio') {
  const back = document.getElementById('backStudio');
  if (back) {
    back.hidden = false;
    back.onclick = (e) => {
      let fromStudio = false;
      try { fromStudio = new URL(document.referrer).origin === SITE; } catch (_) { /* no referrer */ }
      if (fromStudio && history.length > 1) { e.preventDefault(); history.back(); }
    };
  }
}
// A phone or a tablet: nothing here may tell it to use "your computer".
const PHONE = /Android|iPhone|iPad|iPod|Mobile/i.test(navigator.userAgent) || (navigator.maxTouchPoints > 1 && /Macintosh/.test(navigator.userAgent));
// A chat or social app's own browser (Instagram, Facebook, LinkedIn,
// TikTok, Snapchat, LINE, X): it may not give a tab what an app needs, and
// the way out is the phone's own browser, never a computer.
const IN_APP = (() => {
  const ua = navigator.userAgent;
  for (const [name, re] of [['Instagram', /Instagram/], ['Facebook', /FBAN|FBAV|FB_IAB|FBIOS/], ['LinkedIn', /LinkedInApp/],
    ['TikTok', /TikTok|musical_ly|BytedanceWebview/], ['Snapchat', /Snapchat/], ['LINE', /\bLine\//], ['X', /Twitter for/]]) {
    if (re.test(ua)) return name;
  }
  return /; wv\)/.test(ua) ? 'this app' : null;
})();
const SESSION_KEY = 'krate-player-session';
const NONCE_KEY = 'krate-player-nonce';

// ------------------------------------------------------------ look and words
const forced = params.get('theme');
if (forced === 'dark' || forced === 'light') document.documentElement.dataset.theme = forced;
const dark = () => (forced ? forced === 'dark' : matchMedia('(prefers-color-scheme: dark)').matches);

const STATES = ['loading', 'file', 'consent', 'signin', 'refused', 'app'];
function show(state) {
  report.state = state;
  for (const s of STATES) $(s).hidden = s !== state;
  immersive();
}
function say(words) { $('loadingWords').textContent = words; }
// An app's tab bytes, kept by the page itself (K-1406). A public app's
// answer carries a version tag (its hash and the pack version); the kept
// copy is asked about each time with it, and when the hub says "not
// changed" -- after its takedown and access checks -- the copy is used and
// nothing is downloaded. Kept in Cache Storage, not left to the browser's
// HTTP cache, which WebKit did not keep it in. A team's private app has no
// tag and is never kept.
const APP_CACHE = 'krate-app-bytes-v1';
async function appBytes(url, headers) {
  let store = null, kept = null;
  try { store = await caches.open(APP_CACHE); kept = await store.match(url); } catch { store = null; }
  const tag = kept && kept.headers.get('etag');
  const res = await fetch(url, { headers: tag ? { ...headers, 'if-none-match': tag } : headers, cache: 'no-store' });
  if (res.status === 304 && kept) { report.appBytes = 'kept'; return kept; }
  if (store && res.ok && res.headers.get('etag')) {
    report.appBytes = 'downloaded';
    // Written beside the page's own read of the same download, not before it.
    store.put(url, res.clone()).catch(() => { /* no room: downloaded again next time */ });
  }
  return res;
}

// The app's worker, started while the person reads the permission card: it
// only loads its own scripts (~0.3 s, more on a slow line) and waits for
// 'start', so nothing of the app runs before Allow (K-1406).
let earlyWorker = null;
function warmWorker() {
  if (earlyWorker || typeof Worker !== 'function') return;
  try { earlyWorker = new Worker('/player/app-worker.js', { type: 'module' }); } catch { earlyWorker = null; }
}
function refuse(title, words, { act = 'krate', detail } = {}) {
  $('refusedTitle').textContent = title;
  $('refusedWords').textContent = words;
  $('refusedDetails').hidden = !detail;
  $('refusedDetail').textContent = detail || '';
  const a = $('refusedAct');
  a.onclick = null;
  // A file is not on the hub: the way on is another file, or (on a
  // computer) Krate itself.
  if (FILE && (act === 'home' || (act === 'krate' && PHONE))) act = 'another';
  if (act === 'another') { a.textContent = 'Choose another file'; a.href = '/run/file'; }
  else if (act === 'browser' && /Android/.test(navigator.userAgent)) {
    // Android hands an intent: link to Chrome, out of the app's browser.
    a.textContent = 'Open in Chrome';
    a.href = `intent://${location.host}${location.pathname}${location.search}#Intent;scheme=${location.protocol.replace(':', '')};package=com.android.chrome;end`;
  } else if (act === 'browser') { a.textContent = 'Copy the link'; a.href = '#'; a.onclick = copyLink; }
  else if (act === 'krate' && PHONE) { a.textContent = 'Send it to a computer'; a.href = '#'; a.onclick = sendToComputer; }
  else if (act === 'krate') { a.textContent = 'Open in Krate'; a.href = openInKrate(); }
  else if (act === 'home') { a.textContent = 'Go to krate.tech'; a.href = SITE + '/'; }
  report.refused = { title, words, detail };
  show('refused');
}
/// A phone cannot keep the app as one: hand the link to the share sheet
/// (AirDrop, a note, a message to oneself), or copy it.
async function sendToComputer(e) {
  if (e) e.preventDefault();
  const button = e && e.currentTarget;
  const url = `${location.origin}/a/${HASH}`;
  if (navigator.share) {
    try { await navigator.share({ title: (report.app && report.app.name) || 'A Krate app', url }); return; }
    catch (err) { if (err && err.name === 'AbortError') return; }
  }
  try {
    await navigator.clipboard.writeText(url);
    if (button) { const was = button.textContent; button.textContent = 'Link copied'; setTimeout(() => { button.textContent = was; }, 1500); }
  } catch { prompt('Copy this link:', url); }
}
/// This page's address on the clipboard, to paste into the phone's browser.
async function copyLink(e) {
  if (e) e.preventDefault();
  const button = e && e.currentTarget;
  const url = location.origin + location.pathname + location.search;
  try {
    await navigator.clipboard.writeText(url);
    report.copied = url;
    if (button) { const was = button.textContent; button.textContent = 'Link copied'; setTimeout(() => { button.textContent = was; }, 1500); }
  } catch { prompt('Copy this link:', url); }
}
function openInKrate() {
  // A file opens in Krate by a double-click once it is installed.
  if (FILE) return `${SITE}/open/`;
  return HASH ? `${SITE}/open/?a=${HASH}${report.private ? '&private=1' : ''}` : `${SITE}/open/`;
}

// ------------------------------------------------------------ get Krate
// The bar's one button (IC-1016). On a computer it downloads Krate for
// this computer with this app in the same file (the hub's /get/<app>/<it>,
// cloud/worker/src/get-krate.js), so the first thing Krate opens is this
// app, not Studio; on Android it is the Player (its APK, then Play); on an
// iPhone the App Store once Krate is there, and until then the Home Screen,
// which keeps the app and its data. A team's app, a file and a sign-in go
// to krate.tech/open, which knows those.

/// The computer or phone this is: mac, windows, linux, android, ios.
function systemOf() {
  const ua = navigator.userAgent;
  if (isIos()) return 'ios';
  if (/Android/.test(ua)) return 'android';
  if (/CrOS/.test(ua)) return null;
  if (/Windows/.test(ua)) return 'windows';
  if (/Macintosh|Mac OS X/.test(ua)) return 'mac';
  if (/Linux|X11/.test(ua)) return 'linux';
  return null;
}
/// 'arm' or 'x86' where the browser says, else null (most Macs since 2020
/// and nearly every PC are the first guess; the card offers the other).
async function chipOf(system) {
  // A Mac is Apple Silicon unless its graphics clearly name an Intel Mac's
  // (Intel, AMD or NVIDIA): Safari has no userAgentData, and Chrome's can
  // follow the user agent, which still says "Intel Mac OS X" on every Mac.
  if (system === 'mac') {
    try {
      const gl = document.createElement('canvas').getContext('webgl');
      const info = gl && gl.getExtension('WEBGL_debug_renderer_info');
      const gpu = info ? String(gl.getParameter(info.UNMASKED_RENDERER_WEBGL)) : '';
      if (/\b(Intel|AMD|Radeon|NVIDIA|GeForce)\b/i.test(gpu) && !/Apple/.test(gpu)) return 'x86';
    } catch { /* not told */ }
    return 'arm';
  }
  try {
    const d = navigator.userAgentData;
    if (d && d.getHighEntropyValues) {
      const v = await d.getHighEntropyValues(['architecture']);
      if (v && v.architecture) return v.architecture === 'arm' ? 'arm' : 'x86';
    }
  } catch { /* not told */ }
  if (system === 'linux' && /aarch64|arm64|armv8/i.test(`${navigator.userAgent} ${navigator.platform || ''}`)) return 'arm';
  return null;
}
const OTHER_CHIP = { mac: 'mac-intel', 'mac-intel': 'mac', windows: 'windows-arm', 'windows-arm': 'windows', linux: 'linux-arm', 'linux-arm': 'linux' };
const CHIP_WORDS = { mac: 'Apple Silicon Mac', 'mac-intel': 'Intel Mac', windows: 'Windows PC', 'windows-arm': 'Windows on ARM', linux: 'Linux PC', 'linux-arm': 'Linux on ARM' };
/// The app's name as the hub names its files (get-krate.js fileName).
function fileWords(name) {
  const clean = String(name || '').normalize('NFKC').replace(/[^\p{L}\p{N} ._()-]+/gu, ' ').replace(/\s+/g, ' ').replace(/^[\s.]+|[\s.]+$/g, '').slice(0, 48).trim();
  return clean || 'App';
}
let storeOptions = null;
function stores() {
  if (!storeOptions) storeOptions = fetch('/get/options').then((r) => (r.ok ? r.json() : {})).catch(() => ({}));
  return storeOptions;
}
let offering = 0;
async function offerKrate() {
  const turn = ++offering;
  const b = $('getKrate');
  const system = systemOf();
  // A link anyone may open; a team's app, a file and a sign-in are not
  // put into a download.
  const shareable = Boolean(HASH) && !FILE && !report.private && !ORG_APP;
  const set = (href, words, onclick) => {
    if (turn !== offering) return;
    b.href = href;
    b.textContent = words;
    b.onclick = onclick || null;
    b.hidden = false;
    report.getKrate = { system, href: b.href, words };
  };
  b.hidden = true;
  // Inside the Krate Player the person already has Krate: no "Get Krate"
  // and no Home Screen card in its web view (guideline 4.7.2's host draws
  // its own bar, and an app store's pages never point to another download).
  if (IN_PLAYER) return;
  if (system === 'ios') {
    if (standalone()) return;
    const o = await stores();
    if (o.ios && shareable) return set(`/get/${HASH}/ios`, 'Get Krate');
    // No App Store page yet: the Home Screen keeps the app, full screen,
    // with its data (Safari deletes a website's after seven days unused).
    if (!report.install) return;
    return set('#', 'Keep it', (e) => { e.preventDefault(); report.keep = report.keep || {}; showKeep(); });
  }
  if (system === 'android') {
    const o = await stores();
    if (!o.android || !shareable) return;
    return set(`/get/${HASH}/android`, 'Get Krate', () => gotKrate('android'));
  }
  if (!system || !shareable) return set(openInKrate(), 'Get Krate');
  const chip = await chipOf(system);
  const target = system === 'mac' ? (chip === 'x86' ? 'mac-intel' : 'mac')
    : system === 'windows' ? (chip === 'arm' ? 'windows-arm' : 'windows')
      : (chip === 'arm' ? 'linux-arm' : 'linux');
  set(`/get/${HASH}/${target}`, 'Get Krate', () => gotKrate(target));
  report.getKrate.target = target;
}
/// The card beside the download: what to do with it on this device.
function gotKrate(target) {
  const name = fileWords((report.app && report.app.name) || '');
  const words = {
    mac: `Open the download, then double-click ${name}. Your Mac asks once, because it came from the internet: click Open.`,
    windows: `Open the download, run Krate Setup, then double-click ${name}. If Windows says it protected your PC, click More info, then Run anyway.`,
    linux: 'Then run it in a terminal:',
    android: 'When it has installed, open this app in Krate.',
  };
  const kind = target.replace(/-.*$/, '');
  $('gotTitle').textContent = kind === 'android' ? 'Getting Krate for Android' : `Krate is downloading, with ${name}`;
  $('gotHow').textContent = words[kind];
  const act = $('gotAct');
  act.hidden = true;
  act.onclick = null;
  if (kind === 'linux') {
    const command = `sh ~/Downloads/${name.replace(/\s+/g, '-')}-Krate.sh`;
    const code = document.createElement('code');
    code.textContent = command;
    $('gotHow').append(' ', code);
    act.textContent = 'Copy';
    act.href = '#';
    act.onclick = async (e) => {
      e.preventDefault();
      try { await navigator.clipboard.writeText(command); act.textContent = 'Copied'; } catch { prompt('Copy this:', command); }
    };
    act.hidden = false;
  } else if (kind === 'android') {
    // The Player by name, so the link opens in it and not in Chrome
    // (an unverified app link stays in the browser on Android 12+, K-1437).
    act.textContent = 'Open in Krate';
    act.href = `intent://${location.host}/run/${HASH}#Intent;scheme=${location.protocol.replace(':', '')};package=tech.krate.player;end`;
    act.hidden = false;
  }
  const other = OTHER_CHIP[target];
  $('gotAltLine').hidden = !other;
  if (other) {
    $('gotAlt').textContent = `${CHIP_WORDS[other]}? Get this one`;
    $('gotAlt').href = `/get/${HASH}/${other}`;
    $('gotAlt').onclick = () => gotKrate(other);
  }
  $('got').hidden = false;
  report.got = { target, title: $('gotTitle').textContent, how: $('gotHow').textContent };
}
$('gotClose').onclick = () => { $('got').hidden = true; };

// What a tab cannot do yet, in the words a person uses.
const WHAT = {
  'krate:gfx/canvas2d': 'drawing its own screen',
  'krate:gfx/canvas-images': 'drawing pictures',
  'krate:speech/transcription': 'speech',
  'krate:fs/files': 'your files',
  'krate:fs/watch': 'your files',
  'krate:store/sql': 'its own database',
  'krate:store/org': "your team's shared data",
  'krate:store/secret': 'saved sign-in details',
  'krate:store/shared': 'data shared by invite code',
  'krate:store/group': 'data shared with other apps',
  'krate:net/ws': 'live connections',
  'krate:net/sockets': 'network connections',
  'krate:ui/dialog': 'choosing a folder',
  'krate:ui/reminders': 'reminders',
  'krate:ui/menu': 'its own menus',
  'krate:ui/bluetooth': 'Bluetooth',
  'krate:ui/photos': 'your photos',
  'krate:ui/sign-in': 'signing in to another service',
  'krate:ui/web-page': 'web pages inside it',
  'krate:process/processes': 'programs and a terminal on your computer',
};
const whatOf = (iface) => WHAT[iface.replace(/@.*$/, '')] || 'something only Krate on a computer has';

function notice(words, act = true) {
  $('noticeWords').textContent = words;
  // On a phone the button would lead to a computer's install page.
  $('noticeAct').hidden = !act || PHONE;
  $('noticeAct').href = openInKrate();
  $('notice').hidden = false;
}
$('noticeClose').onclick = () => { $('notice').hidden = true; };

// ------------------------------------------------------- around the app
// One small line under the app, for as long as it is open: who made the
// thing it runs on and how to make one (the receiver is the next maker),
// and a way to report it that needs no account. Not on a team's private
// app: a coworker is not a lead, and the team answers for its own apps.
function beacon(event) {
  // A file opened here is the person's own business: the hub never hears of
  // it, not even its digest.
  if (!HASH || FILE) return Promise.resolve(null);
  const me = session();
  return fetch('/tab', {
    method: 'POST',
    keepalive: true,
    headers: { 'content-type': 'application/json', ...(me && me.token ? { authorization: `Bearer ${me.token}` } : {}) },
    // A proof run says so: the hub counts it as nobody and mails nobody.
    body: JSON.stringify({ event, app: HASH, via: VIA, ...(params.get('probe') === '1' ? { probe: true } : {}) }),
  }).then((r) => (r.status === 200 ? r.json() : { ok: r.ok })).catch(() => ({ ok: false }));
}
/// The app is on the screen: count one open (K-1132), once.
function opened() {
  if (report.counted !== undefined) return;
  report.counted = null;
  beacon('open').then((b) => { report.counted = b; });
  keepLater();
  askLater();
}

// ------------------------------------------------------------ keep it
// A phone that used the app for a while is offered a way to keep it: one
// card, once per app, with the home screen steps for that phone. A home
// screen app also keeps its own data, which Safari otherwise deletes after
// seven days without a visit. `?keep_after=<ms>` shortens the wait for proofs.
let installPrompt = null;
addEventListener('beforeinstallprompt', (e) => { e.preventDefault(); installPrompt = e; });
const standalone = () => matchMedia('(display-mode: standalone)').matches || navigator.standalone === true;
const isIos = () => /iPhone|iPad|iPod/.test(navigator.userAgent) || (navigator.maxTouchPoints > 1 && /Macintosh/.test(navigator.userAgent));
const KEEP_AFTER = (() => {
  const n = Number(new URLSearchParams(location.search).get('keep_after'));
  return Number.isFinite(n) && n >= 0 && n <= 120000 && new URLSearchParams(location.search).has('keep_after') ? n : 30000;
})();
const SHARE_GLYPH = '<svg viewBox="0 0 24 24" aria-label="Share"><path d="M12 15V3.5M8 7.5l4-4 4 4M6.5 11H5.5v9.5h13V11h-1" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>';
function keepKey() { return `krate-kept:${(report.install && report.install.base) || HASH}`; }
function keepLater() {
  report.keep = { offered: false };
  if (!PHONE || standalone() || !report.install) return;
  try { if (localStorage.getItem(keepKey())) { report.keep.already = true; return; } } catch { /* private mode: offer it */ }
  setTimeout(showKeep, KEEP_AFTER);
}
function keepDone(how) {
  $('keep').hidden = true;
  report.keep.answer = how;
  try { localStorage.setItem(keepKey(), how); } catch { /* nothing to remember it in */ }
}
function showKeep() {
  if (document.visibilityState !== 'visible' || !$('reportSheet').hidden || !$('notice').hidden || !$('ask').hidden) {
    // Not now: the person is looking elsewhere or reading something else.
    setTimeout(showKeep, 15000);
    return;
  }
  const name = report.install.name || 'this app';
  $('keepTitle').textContent = `Keep ${name}`;
  const icon = document.querySelector('link[rel="apple-touch-icon"]');
  if (icon) $('keepIcon').src = icon.href; else $('keepIcon').hidden = true;
  const how = $('keepHow');
  if (installPrompt) {
    how.textContent = 'It opens like an app, without the browser around it.';
    $('keepAdd').hidden = false;
    report.keep.kind = 'prompt';
  } else if (isIos()) {
    how.innerHTML = `Tap ${SHARE_GLYPH} Share, then <b>Add to Home Screen</b>.`;
    report.keep.kind = 'ios';
  } else {
    how.innerHTML = 'Open your browser\'s menu, then <b>Add to Home screen</b>.';
    report.keep.kind = 'menu';
  }
  $('keep').hidden = false;
  report.keep.offered = true;
}
$('keepAdd').onclick = async () => {
  if (!installPrompt) return keepDone('added');
  installPrompt.prompt();
  const choice = await installPrompt.userChoice.catch(() => ({ outcome: 'dismissed' }));
  installPrompt = null;
  keepDone(choice.outcome === 'accepted' ? 'added' : 'not-now');
};
$('keepClose').onclick = () => keepDone('not-now');
addEventListener('appinstalled', () => { if (report.keep) keepDone('added'); });

// ------------------------------------------------------- the ad question
// Someone who came from an ad (`?via=ad-1`, Plan/growth/ADS-PLAN-2026-12-22)
// is asked one thing, once per app, after using it for a while: what they
// would make. The answer goes to the hub as a /tab event with the ad's tag,
// beside the open the same tag already counted. Nobody else is ever asked.
// `?ask_after=<ms>` shortens the wait for proofs.
const FROM_AD = /^ad([-_]|$)/.test(VIA);
const ASK_AFTER = (() => {
  const q = new URLSearchParams(location.search);
  const n = Number(q.get('ask_after'));
  return q.has('ask_after') && Number.isFinite(n) && n >= 0 && n <= 120000 ? n : 20000;
})();
function askKey() { return `krate-asked:${HASH}`; }
function askLater() {
  report.asked = 'not-asked';
  if (!FROM_AD || !HASH || FILE) return;
  try { if (localStorage.getItem(askKey())) { report.asked = 'before'; return; } } catch { /* private mode: ask */ }
  setTimeout(showAsk, ASK_AFTER);
}
function showAsk() {
  if (document.visibilityState !== 'visible' || !$('reportSheet').hidden || !$('notice').hidden || !$('keep').hidden || !$('got').hidden) {
    // Not now: the person is looking elsewhere or reading something else.
    setTimeout(showAsk, 15000);
    return;
  }
  $('ask').hidden = false;
  report.asked = 'shown';
}
function askDone(how) {
  $('ask').hidden = true;
  report.asked = how;
  try { localStorage.setItem(askKey(), how); } catch { /* nothing to remember it in */ }
}
$('askClose').onclick = () => askDone(report.asked === 'sent' ? 'sent' : 'not-now');
$('ask').onsubmit = async (e) => {
  e.preventDefault();
  const words = $('askWords').value.trim();
  if (!words) { $('askWords').focus(); return; }
  const send = $('askSend');
  send.disabled = true;
  const me = session();
  const res = await fetch('/tab', {
    method: 'POST',
    headers: { 'content-type': 'application/json', ...(me && me.token ? { authorization: `Bearer ${me.token}` } : {}) },
    body: JSON.stringify({ event: 'opinion', app: HASH, via: VIA, words, ...(params.get('probe') === '1' ? { probe: true } : {}) }),
  }).catch(() => null);
  send.disabled = false;
  if (res && res.ok) {
    report.asked = 'sent';
    try { localStorage.setItem(askKey(), 'sent'); } catch { /* nothing to remember it in */ }
    $('askBarTitle').textContent = 'Thank you.';
    $('askHow').textContent = 'You can make it with Krate, in one sentence.';
    $('askRow').hidden = true;
    const make = $('askMake');
    make.href = makeHref({ idea: words });
    make.onclick = () => { beacon('make'); askDone('sent'); };
    make.hidden = false;
  } else {
    $('askHow').textContent = res && res.status === 429
      ? 'Too many from here just now. Try again in a minute.'
      : 'It did not send. Check the connection and try again.';
  }
};

/// Ask the browser to keep what the app stores. Granted quietly by Chrome
/// for a site the person uses, and by Safari for a home screen app.
function keepData() {
  if (!navigator.storage || !navigator.storage.persist) return;
  navigator.storage.persist().then((ok) => { report.persisted = ok; }).catch(() => { report.persisted = false; });
}
/// A signed-in person's apps keep the same data on every device they run
/// Krate on (IC-981) -- but not yet in a tab: a running app here reads its
/// data from the tab's own copy, which nothing from another device reaches
/// while it runs. Said once per app, in plain words, with the way to the
/// same data everywhere.
function localOnlyNote(storeKey) {
  const me = session();
  if (!me || !me.token) return;
  const seen = `krate-local-only:${JSON.stringify(storeKey)}`;
  try {
    if (localStorage.getItem(seen)) return;
    localStorage.setItem(seen, '1');
  } catch (_) {
    return;
  }
  notice('This browser keeps this app\'s data here only. Open it in Krate on your computer or phone to have the same data on every device you sign in on.');
}
/// What the notch, the corners and the home bar cover, in CSS pixels: what
/// the app is told to keep its controls out of.
function safeInsets() {
  const raw = deviceInsets();
  if (!phoneScreen()) return raw;
  // A strip of the Krate button's own is taken off the app's window, so
  // the edge it covered is no longer the app's to keep clear.
  const room = cubeRoom();
  if (room.strip === 'bottom') raw.bottom = 0;
  if (room.strip === 'left') raw.left = 0;
  return raw;
}
/// Where the one Krate button sits on a phone running an app. It never
/// covers the app, whether or not the app keeps to its insets (the button
/// over Hush's title, 2026-12-20): it goes in a band the app already keeps
/// its controls out of, the home bar's or a notch's held sideways, and
/// where there is none, in a thin strip of its own along the edge, which
/// the app's window does not include.
const CUBE = 28;
function cubeRoom() {
  const raw = deviceInsets();
  const w = innerWidth, h = innerHeight;
  if (raw.bottom >= CUBE) return { x: raw.left + 22, y: h - raw.bottom / 2, strip: null, band: 'bottom' };
  if (raw.left >= CUBE) return { x: raw.left / 2, y: raw.top + 24, strip: null, band: 'left' };
  if (raw.right >= CUBE) return { x: w - raw.right / 2, y: raw.top + 24, strip: null, band: 'right' };
  return w > h
    ? { x: CUBE / 2, y: raw.top + 24, strip: 'left', band: null }
    : { x: raw.left + 22, y: h - CUBE / 2, strip: 'bottom', band: null };
}
function deviceInsets() {
  // A probe may stand in a phone's notch and home bar (a headless browser
  // has none): ?probe=1&safe=top,right,bottom,left in CSS pixels.
  if (params.get('probe') === '1' && params.get('safe')) {
    const [top, right, bottom, left] = params.get('safe').split(',').map((v) => Math.max(0, Number(v) || 0));
    return { top, right, bottom, left };
  }
  let probe = document.getElementById('safeProbe');
  if (!probe) {
    probe = document.createElement('div');
    probe.id = 'safeProbe';
    probe.style.cssText = 'position:fixed;left:0;top:0;width:0;height:0;visibility:hidden;pointer-events:none;padding:env(safe-area-inset-top,0px) env(safe-area-inset-right,0px) env(safe-area-inset-bottom,0px) env(safe-area-inset-left,0px)';
    document.body.appendChild(probe);
  }
  const cs = getComputedStyle(probe);
  const n = (v) => Math.round(parseFloat(v) || 0);
  return { top: n(cs.paddingTop), right: n(cs.paddingRight), bottom: n(cs.paddingBottom), left: n(cs.paddingLeft) };
}
/// On a phone or a tablet (a touch screen), either way round, a running
/// app takes the whole screen, edge to edge: Krate's bar and the Made with
/// line give way to one small button.
/// True when this browser can give an app no GPU at all: no WebGPU, or
/// WebGPU with no adapter (an old phone, a locked-down browser).
async function noGpuHere() {
  try { return !(navigator.gpu && await navigator.gpu.requestAdapter()); } catch { return true; }
}
/// What a 3D app says when the browser has no 3D for it, and where it does run.
function no3dWords(name) {
  const why = `${name} needs 3D graphics, and this browser can't give it any.`;
  if (/Android/i.test(navigator.userAgent)) return `${why} Open it in the Krate app instead.`;
  if (isIos()) return `${why} Update your iPhone in Settings, or open it on a computer.`;
  return `${why} Open it in Krate, or in a newer Chrome, Edge or Safari.`;
}
function phoneScreen() {
  return matchMedia('(pointer: coarse)').matches;
}
function immersive() {
  const on = report.state === 'app' && phoneScreen() && !report.no3d;
  document.body.classList.toggle('immersive', on);
  const b = $('immersiveMenu');
  if (b) b.hidden = !on;
  if (!on) return;
  const room = cubeRoom();
  const st = document.body.style;
  st.setProperty('--cube-x', `${room.x}px`);
  st.setProperty('--cube-y', `${room.y}px`);
  st.setProperty('--strip-b', room.strip === 'bottom' ? `${CUBE}px` : '0px');
  st.setProperty('--strip-l', room.strip === 'left' ? `${CUBE}px` : '0px');
  report.cube = { ...room, safe: safeInsets() };
}

/// The one tap a browser wants before a copy (Safari): the words, and Copy.
function copyAsk(text) {
  const box = $('copyAsk');
  $('copyAskWords').textContent = text.length > 60 ? `${text.slice(0, 57)}...` : text;
  $('copyAskGo').textContent = 'Copy';
  box.hidden = false;
  $('copyAskGo').onclick = async () => {
    try { await navigator.clipboard.writeText(text); } catch { /* the words stay to copy by hand */ return; }
    $('copyAskGo').textContent = 'Copied';
    setTimeout(() => { box.hidden = true; }, 1200);
  };
  $('copyAskClose').onclick = () => { box.hidden = true; };
}

/// Krate Studio, ready to make one like this: the app's name (or the
/// person's own words from the ad ask) rides in the fragment, which no
/// server sees, and Studio puts it in its box without sending anything.
function makeHref(words) {
  const base = `${SITE}/app/?via=player&from=${HASH}`;
  if (words && words.idea) return `${base}#idea=${encodeURIComponent(String(words.idea).slice(0, 400))}`;
  const name = report.app && report.app.name;
  return name && name !== 'This app' ? `${base}#like=${encodeURIComponent(String(name).slice(0, 60))}` : base;
}

function madeWith(teamApp) {
  if (teamApp || !HASH) return;
  if (FILE) {
    // Nothing about the file goes with the link, and there is nothing on
    // the hub to report: a file is taken down by not sending it.
    $('makeOwn').href = `${SITE}/app/?via=player-file`;
    $('reportOpen').hidden = true;
  } else {
    $('makeOwn').href = makeHref();
    $('makeOwn').onclick = () => { beacon('make'); };
  }
  $('made').hidden = false;
  document.body.classList.add('has-made');
}
function reportSheet(open) {
  const sheet = $('reportSheet');
  sheet.hidden = !open;
  if (open) {
    $('reportSay').textContent = '';
    const first = sheet.querySelector('input[name="why"]');
    if (first) first.focus();
  } else {
    $('reportOpen').focus();
  }
}
$('reportOpen').onclick = () => reportSheet(true);
$('reportCancel').onclick = () => reportSheet(false);
$('reportSheet').addEventListener('click', (e) => { if (e.target === $('reportSheet')) reportSheet(false); });
document.addEventListener('keydown', (e) => { if (e.key === 'Escape' && !$('reportSheet').hidden) reportSheet(false); });
$('reportForm').onsubmit = async (e) => {
  e.preventDefault();
  const picked = $('reportForm').querySelector('input[name="why"]:checked');
  if (!picked) { $('reportSay').textContent = 'Choose what is wrong first.'; return; }
  const send = $('reportSend');
  send.disabled = true;
  $('reportSay').textContent = 'Sending...';
  const me = session();
  const res = await fetch(`/report/app/${HASH}`, {
    method: 'POST',
    headers: { 'content-type': 'application/json', ...(me && me.token ? { authorization: `Bearer ${me.token}` } : {}) },
    body: JSON.stringify({ why: picked.value, note: $('reportNote').value }),
  }).catch(() => null);
  send.disabled = false;
  if (res && res.ok) {
    report.reported = picked.value;
    $('reportTitle').textContent = 'Sent. Thank you.';
    $('reportLede').textContent = 'An app that breaks Krate’s rules is taken down, and anyone who opens it is told why.';
    $('reportWhy').hidden = true;
    $('reportNote').hidden = true;
    $('reportSay').textContent = '';
    send.hidden = true;
    $('reportCancel').textContent = 'Close';
    $('reportCancel').focus();
    $('reportOpen').textContent = 'Reported';
    $('reportOpen').disabled = true;
  } else {
    $('reportSay').textContent = res && res.status === 429
      ? 'Too many reports from here just now. Wait a minute and send it again.'
      : 'It did not send. Check the connection and try again.';
  }
};

// ------------------------------------------------------------------ sign-in
function session() {
  try { return JSON.parse(localStorage.getItem(SESSION_KEY) || 'null'); } catch { return null; }
}
// The proof that this browser started a sign-in (K-909), as the site keeps
// it (docs/landing/login/signin.js): a few nonces in this origin's
// localStorage, each used once and dropped after an hour. localStorage, not
// sessionStorage, because an emailed link opens in a new tab.
const NONCE_MAX_MS = 60 * 60 * 1000;
function nonces() {
  try {
    const list = JSON.parse(localStorage.getItem(NONCE_KEY) || '[]');
    return Array.isArray(list) ? list.filter((e) => e && typeof e.n === 'string' && Date.now() - e.at < NONCE_MAX_MS) : [];
  } catch { return []; }
}
function keepNonces(list) {
  try { localStorage.setItem(NONCE_KEY, JSON.stringify(list.slice(-5))); } catch {}
}
function beginSignIn() {
  const n = Array.from(crypto.getRandomValues(new Uint8Array(18)), (b) => b.toString(16).padStart(2, '0')).join('');
  keepNonces([...nonces(), { n, at: Date.now() }]);
  return n;
}
function acceptSignIn(n) {
  if (!n) return false;
  const list = nonces();
  const at = list.findIndex((e) => e.n === n);
  if (at >= 0) { list.splice(at, 1); keepNonces(list); return true; }
  // A sign-in started before this Player kept its nonces here.
  let legacy = null;
  try { legacy = sessionStorage.getItem(NONCE_KEY); sessionStorage.removeItem(NONCE_KEY); } catch {}
  return legacy === n;
}
// A finished sign-in comes back in the fragment (it never leaves the
// browser), with a nonce this browser made: taken only when it matches.
function takeSignIn() {
  if (!location.hash.includes('token=')) return;
  const got = new URLSearchParams(location.hash.slice(1));
  history.replaceState(null, '', location.pathname + location.search);
  if (!acceptSignIn(got.get('nonce'))) return;
  try {
    localStorage.setItem(SESSION_KEY, JSON.stringify({ token: got.get('token'), login: got.get('login') || '', name: got.get('name') || '' }));
  } catch {}
}
function signIn(words) {
  const nonce = beginSignIn();
  const q = (path, extra = {}) => `${path}?${new URLSearchParams({ ...extra, from: FROM, nonce })}`;
  $('signinGithub').href = q('/login/start');
  $('signinGoogle').href = q('/login/google/start');
  // An organisation's app: its own sign-in first (Okta, Entra, Google
  // Workspace, SAML -- the hub sends it on to whichever the company set
  // up), with GitHub stepping back beside Google, as on krate.tech/login.
  if (ORG_APP) {
    $('signinCompany').href = q('/login/oidc/start', { org: ORG_APP.slug });
    $('signinCompany').hidden = false;
    $('signinGithub').className = 'btn ghost';
  }
  if (words) $('signinWords').textContent = words;
  show('signin');
}
// Sign in by a link in an email: the hub mails it, and opening it on this
// device comes back here signed in.
$('signinMail').onsubmit = async (e) => {
  e.preventDefault();
  const email = $('signinEmail').value.trim();
  const said = $('signinSaid');
  said.hidden = false;
  if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email)) {
    said.textContent = 'Type the email address your team invited.';
    $('signinEmail').focus();
    return;
  }
  $('signinSend').disabled = true;
  said.textContent = 'Sending…';
  const res = await fetch('/login/email', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ email, from: FROM, nonce: beginSignIn() }),
  }).catch(() => null);
  $('signinSend').disabled = false;
  if (res && res.ok) {
    said.textContent = `We sent a link to ${email}. Open it on this device to sign in; it works for 15 minutes.`;
  } else if (res && res.status === 429) {
    said.textContent = 'Too many links asked for just now. Wait a minute and try again.';
  } else {
    said.textContent = res ? ((await res.text().catch(() => '')) || 'The link did not send. Try again.') : 'Krate could not be reached. Check the connection and try again.';
  }
};

// ------------------------------------------------------------------ the app
const hex = (buf) => Array.from(new Uint8Array(buf), (b) => b.toString(16).padStart(2, '0')).join('');
const sha256 = async (bytes) => hex(await crypto.subtle.digest('SHA-256', bytes));

/// Who signed an app, in words, from its signature's namespace (IC-983):
/// `krate.tech/<account>/<id>` was made on krate.tech (the account's login
/// follows, from the hub); `<org>/<id>` is an organisation's; a bare app id
/// is the key on the computer it was made on.
function signedLine(namespace) {
  if (/^krate\.tech\//.test(namespace)) return 'Made on krate.tech';
  if (namespace.includes('/')) return `Signed by ${namespace.split('/')[0]}`;
  return 'Signed by its maker';
}

/// [u32 bundle length][bundle][u32 header length][header JSON][files...]
function unpack(buf) {
  const dv = new DataView(buf);
  const blen = dv.getUint32(0, true);
  const bundle = new Uint8Array(buf, 4, blen);
  let at = 4 + blen;
  const hlen = dv.getUint32(at, true);
  const meta = JSON.parse(new TextDecoder().decode(new Uint8Array(buf, at + 4, hlen)));
  at += 4 + hlen;
  const files = new Map();
  for (const f of meta.files || []) {
    files.set(f.name, new Uint8Array(buf, at, f.size));
    at += f.size;
  }
  return { bundle, meta, files };
}

async function judge(validatorModule, bytes) {
  const v = (await WebAssembly.instantiate(validatorModule, {})).exports;
  const input = v.krate_alloc(bytes.length);
  new Uint8Array(v.memory.buffer, input, bytes.length).set(bytes);
  const out = v.krate_judge_for_tab(input, bytes.length);
  const len = new DataView(v.memory.buffer).getUint32(out, true);
  const text = new TextDecoder().decode(new Uint8Array(v.memory.buffer, out + 4, len));
  v.krate_free(out, 4 + len);
  v.krate_free(input, bytes.length);
  return JSON.parse(text);
}

/// The release an organisation's app opens now, with the person's session.
/// True when HASH is set; otherwise the page already says what to do.
async function resolveOrgApp() {
  const me = session();
  if (!me || !me.token) {
    report.private = true;
    signIn(`It belongs to ${ORG_APP.slug}. Sign in with the account your team invited.`);
    return false;
  }
  const res = await fetch(`/orgs/${ORG_APP.slug}/apps/${encodeURIComponent(ORG_APP.app)}/current`, {
    headers: { accept: 'application/json', authorization: `Bearer ${me.token}` },
    cache: 'no-store',
  }).catch(() => null);
  if (!res) {
    refuse('This app did not open', 'Krate could not be reached. Check the connection and try again.', { act: 'home' });
    return false;
  }
  const body = await res.json().catch(() => ({}));
  if (res.ok && /^[0-9a-f]{64}$/.test(body.digest || '')) {
    HASH = body.digest;
    report.private = true;
    return true;
  }
  if (res.status === 401) { signIn(); return false; }
  if (body.error === 'removed') refuse('You are no longer in this team', body.message || 'Ask the team to add you again.', { act: 'home' });
  else if (res.status === 403) refuse('This app was not shared with you', body.message || 'Ask whoever sent the link to invite you.', { act: 'home' });
  else refuse('This app is not on Krate', body.message || 'The link may be mistyped, or the app was removed.', { act: 'home' });
  return false;
}

/// A public app's own address (/run/v<line>): the release it opens now.
/// True when HASH is set; otherwise the page already says what to do.
let lineOf = Promise.resolve(null);
async function resolveLine() {
  const res = await fetch(`/meta/${LINE}`, { cache: 'no-store' }).catch(() => null);
  if (!res) {
    refuse('This app did not open', 'Krate could not be reached. Check the connection and try again.', { act: 'home' });
    return false;
  }
  const body = await res.json().catch(() => ({}));
  if (res.ok && /^[0-9a-f]{64}$/.test(body.id || '')) { HASH = body.id; return true; }
  if (res.status === 451) refuse('This app was taken down', body.reason ? `Krate took it down: ${body.reason}` : 'Krate took it down, and it does not open.', { act: 'home' });
  else refuse('This app is not on Krate', 'The link may be mistyped, or the app was removed.', { act: 'home' });
  return false;
}

/// Make the page addable to a home screen as the app: its name, its icon,
/// and for an organisation's app the address that always opens the version
/// the team released last.
async function installable(name, slug, appId, iconHref) {
  const id = String(appId || '').toLowerCase();
  const line = LINE || (await lineOf);
  const base = slug && /^[a-z0-9][a-z0-9._-]{0,127}$/.test(id) ? `/run/org/${slug}/${id}` : line ? `/run/${line}` : `/run/${HASH}`;
  const link = (rel, href) => {
    let el = document.querySelector(`link[rel="${rel}"]`);
    if (!el) { el = document.createElement('link'); el.rel = rel; document.head.appendChild(el); }
    el.href = href;
  };
  link('manifest', `${base}/app.webmanifest?name=${encodeURIComponent(name)}`);
  let meta = document.querySelector('meta[name="apple-mobile-web-app-title"]');
  if (!meta) { meta = document.createElement('meta'); meta.name = 'apple-mobile-web-app-title'; document.head.appendChild(meta); }
  meta.content = name;
  report.install = { base, name };
  // An iPhone takes its home screen picture from here, not the manifest:
  // the app's own icon (IC-1017), else the Krate document icon on white, as
  // the hub serves it (web-player.js).
  try {
    const img = new Image();
    img.src = iconHref || '/player/krate-document-icon.png';
    await img.decode();
    const c = document.createElement('canvas');
    c.width = c.height = 180;
    const g = c.getContext('2d');
    g.fillStyle = '#ffffff';
    g.fillRect(0, 0, 180, 180);
    g.imageSmoothingQuality = 'high';
    g.drawImage(img, 0, 0, 180, 180);
    link('apple-touch-icon', c.toDataURL('image/png'));
  } catch { /* the page still works; the home screen takes a picture of it */ }
}

/// The icon a bundle carries (IC-1017), as an object URL, or null: the one
/// Krate's AI drew or the maker chose (ext/krate/icon/icon.png), else one
/// shipped by hand (assets/icon.png). Read from the zip's own directory; a
/// deflated entry goes through the browser's DecompressionStream.
async function iconOfBundle(bundle) {
  const b = bundle instanceof Uint8Array ? bundle : new Uint8Array(bundle);
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let end = -1;
  for (let i = b.length - 22; i >= Math.max(0, b.length - 22 - 65535); i--) {
    if (v.getUint32(i, true) === 0x06054b50) { end = i; break; }
  }
  if (end < 0) return null;
  const count = v.getUint16(end + 10, true);
  let at = v.getUint32(end + 16, true);
  const found = new Map();
  const dec = new TextDecoder();
  for (let n = 0; n < count && at + 46 <= b.length; n++) {
    if (v.getUint32(at, true) !== 0x02014b50) break;
    const method = v.getUint16(at + 10, true);
    const size = v.getUint32(at + 20, true);
    const nameLen = v.getUint16(at + 28, true);
    const skip = nameLen + v.getUint16(at + 30, true) + v.getUint16(at + 32, true);
    const local = v.getUint32(at + 42, true);
    const name = dec.decode(b.subarray(at + 46, at + 46 + nameLen));
    if (name === 'ext/krate/icon/icon.png' || name === 'assets/icon.png') found.set(name, { method, size, local });
    at += 46 + skip;
  }
  const entry = found.get('ext/krate/icon/icon.png') || found.get('assets/icon.png');
  if (!entry || entry.size > 512 * 1024 || v.getUint32(entry.local, true) !== 0x04034b50) return null;
  const start = entry.local + 30 + v.getUint16(entry.local + 26, true) + v.getUint16(entry.local + 28, true);
  const raw = b.slice(start, start + entry.size);
  let png;
  if (entry.method === 0) png = raw;
  else if (entry.method === 8 && typeof DecompressionStream === 'function') {
    png = new Uint8Array(await new Response(new Blob([raw]).stream().pipeThrough(new DecompressionStream('deflate-raw'))).arrayBuffer());
  } else return null;
  if (png.length < 24 || png[0] !== 0x89 || png[1] !== 0x50 || png[2] !== 0x4e || png[3] !== 0x47) return null;
  return URL.createObjectURL(new Blob([png], { type: 'image/png' }));
}

/// Every file the bundle carries under assets/, by its path below assets/
/// (krate:resources/assets, K-1525), read from the zip's own directory as
/// iconOfBundle reads the icon. A stored entry is a view of the bundle; a
/// deflated one goes through DecompressionStream. Past 64 MB an entry is
/// left out and reads as too-large, as on a computer.
const ASSET_MOST = 64 * 1024 * 1024;
async function assetsOfBundle(bundle) {
  const b = bundle instanceof Uint8Array ? bundle : new Uint8Array(bundle);
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let end = -1;
  for (let i = b.length - 22; i >= Math.max(0, b.length - 22 - 65535); i--) {
    if (v.getUint32(i, true) === 0x06054b50) { end = i; break; }
  }
  const files = new Map();
  const large = new Set();
  if (end < 0) return { files, large };
  const count = v.getUint16(end + 10, true);
  let at = v.getUint32(end + 16, true);
  const dec = new TextDecoder();
  for (let n = 0; n < count && at + 46 <= b.length; n++) {
    if (v.getUint32(at, true) !== 0x02014b50) break;
    const method = v.getUint16(at + 10, true);
    const size = v.getUint32(at + 20, true);
    const usize = v.getUint32(at + 24, true);
    const nameLen = v.getUint16(at + 28, true);
    const skip = nameLen + v.getUint16(at + 30, true) + v.getUint16(at + 32, true);
    const local = v.getUint32(at + 42, true);
    const name = dec.decode(b.subarray(at + 46, at + 46 + nameLen));
    at += 46 + skip;
    if (!name.startsWith('assets/') || name.endsWith('/') || name.length <= 7) continue;
    const path = name.slice(7);
    if (usize > ASSET_MOST) { large.add(path); continue; }
    if (local + 30 > b.length || v.getUint32(local, true) !== 0x04034b50) continue;
    const start = local + 30 + v.getUint16(local + 26, true) + v.getUint16(local + 28, true);
    const raw = b.subarray(start, start + size);
    if (method === 0) files.set(path, raw.slice());
    else if (method === 8 && typeof DecompressionStream === 'function') {
      try {
        files.set(path, new Uint8Array(await new Response(new Blob([raw]).stream().pipeThrough(new DecompressionStream('deflate-raw'))).arrayBuffer()));
      } catch { /* a broken entry reads as not there */ }
    }
  }
  return { files, large };
}

/// The tab can run an app: it is cross-origin isolated (the shared memory
/// the app's worker needs). Otherwise the page says what to do, and false.
function isolated() {
  if (self.crossOriginIsolated && typeof SharedArrayBuffer === 'function') return true;
  const android = /Android/.test(navigator.userAgent);
  const browser = android ? 'Chrome' : 'Safari';
  const whose = IN_APP && IN_APP !== 'this app' ? `${IN_APP}'s browser` : 'This in-app browser';
  if (PHONE) {
    refuse(`Open this in ${browser}`,
      `${whose} cannot run Krate apps. ` + (android
        ? 'Tap Open in Chrome, or tap ⋮ and choose Open in Chrome.'
        : 'Tap ⋯ or the share button and choose Open in Safari, or copy the link and paste it there.'),
      { act: 'browser', detail: `crossOriginIsolated=${self.crossOriginIsolated}` });
  } else {
    refuse('This browser cannot open Krate apps in a tab',
      'It does not allow the shared memory a Krate app needs here. The app opens in Krate on this computer.',
      { detail: `crossOriginIsolated=${self.crossOriginIsolated}` });
  }
  return false;
}

// ------------------------------------------------------------ a file
// /run/file: a .krate the person has -- from a chat, AirDrop, an email, a
// download -- opened in this tab without being sent anywhere. The page does
// here what the hub does for a link (web-player.js ensureWebPack): the
// validator judges the file and hands over its component exactly as judged,
// and the transpiler the hub uses makes the web pack from it. From there it
// is the link's own path (openChecked): the same checks, the same consent
// card, the same hosts. Its storage is keyed by its own bytes.

/// The hub's limit for making a web pack (MAX_PACK_SOURCE_BYTES), and its
/// words for a bundle past it.
const MAX_FILE_BYTES = 16 * 1024 * 1024;
let fileModules = null;
/// The Player, the validator and the transpiler, fetched and compiled once,
/// from the moment the page knows it is for a file.
function loadForFile() {
  if (!fileModules) {
    const compiled = (path, name) => WebAssembly.compileStreaming(fetch(path)).then((m) => { mark(`${name}Compiled`); return m; });
    fileModules = Promise.all([
      compiled('/player/krate_web_bg.wasm', 'player'),
      compiled('/player/validator.wasm', 'validator'),
      compiled('/player/transpiler.wasm', 'transpiler'),
    ]);
  }
  return fileModules;
}
/// The component of a bundle exactly as the validator judged it, as the hub
/// asks for it (index.js judgedComponent): `{ ok, bytes }` or `{ ok, problem }`.
async function judgedComponent(validatorModule, bytes) {
  const v = (await WebAssembly.instantiate(validatorModule, {})).exports;
  const input = v.krate_alloc(bytes.length);
  new Uint8Array(v.memory.buffer, input, bytes.length).set(bytes);
  const out = v.krate_judged_component(input, bytes.length);
  const length = new DataView(v.memory.buffer).getUint32(out, true);
  const body = new Uint8Array(v.memory.buffer, out + 4, length).slice();
  v.krate_free(out, 4 + length);
  v.krate_free(input, bytes.length);
  return body[0] === 1 ? { ok: true, bytes: body.subarray(1) } : { ok: false, problem: new TextDecoder().decode(body.subarray(1)) };
}
/// The web pack for a judged component, as the hub makes it
/// (web-player.js transpileComponent): `{ header, bytes }`.
async function transpileHere(transpilerModule, component) {
  const t = (await WebAssembly.instantiate(transpilerModule, {})).exports;
  const input = t.krate_alloc(component.length);
  new Uint8Array(t.memory.buffer, input, component.length).set(component);
  const out = t.krate_transpile(input, component.length);
  const length = new DataView(t.memory.buffer).getUint32(out, true);
  const bytes = new Uint8Array(t.memory.buffer, out + 4, length).slice();
  t.krate_free(out, 4 + length);
  t.krate_free(input, component.length);
  const hlen = new DataView(bytes.buffer).getUint32(0, true);
  return { header: JSON.parse(new TextDecoder().decode(bytes.subarray(4, 4 + hlen))), bytes };
}

let opening = false;
/// Open one file the person chose, dropped, shared or double-clicked.
function openFile(file) {
  return openFileNow(file).catch(failed);
}
async function openFileNow(file) {
  if (opening || !file) return;
  opening = true;
  report.file = { name: String(file.name || 'app.krate'), size: file.size };
  mark('fileChosen');
  say('Opening the file...');
  show('loading');
  if (file.size > MAX_FILE_BYTES) {
    refuse('This app opens in Krate, not in a tab yet', 'This app is too big to open in a tab. It opens in Krate on a computer.');
    return;
  }
  let bytes;
  try { bytes = new Uint8Array(await file.arrayBuffer()); } catch (e) {
    refuse('This file did not open', 'The browser could not read it. Choose it again.', { act: 'another', detail: String((e && e.message) || e) });
    return;
  }
  const [playerModule, validatorModule, transpilerModule] = await loadForFile();
  await init({ module_or_path: playerModule });
  HASH = await sha256(bytes);
  say('Checking it...');
  // The validator's verdict first, in its own words, before anything of the
  // file is made into something to run -- as the hub's door refuses a bad
  // upload before it is ever a link.
  const first = await judge(validatorModule, bytes);
  if (!first.ok) {
    refuse('This app did not pass Krate’s checks', 'It was not opened.', { act: 'home', detail: first.problem });
    return;
  }
  say('Getting it ready for this tab...');
  const component = await judgedComponent(validatorModule, bytes);
  if (!component.ok) {
    refuse('This app did not pass Krate’s checks', 'It was not opened.', { act: 'home', detail: component.problem });
    return;
  }
  const started = performance.now();
  const pack = await transpileHere(transpilerModule, component.bytes);
  report.transpileMs = performance.now() - started;
  mark('transpiled');
  if (!pack.header.ok) {
    refuse('This app opens in Krate, not in a tab yet', 'This app opens in Krate, not in a tab yet.', { detail: pack.header.problem });
    return;
  }
  // [u32 bundle length][bundle][pack]: what /a/<hash>/web answers.
  const buf = new Uint8Array(4 + bytes.length + pack.bytes.length);
  new DataView(buf.buffer).setUint32(0, bytes.length, true);
  buf.set(bytes, 4);
  buf.set(pack.bytes, 4 + bytes.length);
  say('Checking it is the app in the file...');
  await openChecked(buf.buffer, { told: '', validatorModule, playerModule, me: session() });
}

/// The file card, and every way a file reaches it.
async function fileMode() {
  document.title = 'Open a .krate file - Krate';
  offerKrate();
  // The Player as an app that opens .krate files (file_handlers,
  // share_target), and the worker that takes a shared file in the browser.
  const manifest = document.createElement('link');
  manifest.rel = 'manifest';
  manifest.href = '/run/file/app.webmanifest';
  document.head.appendChild(manifest);
  report.launchQueue = 'launchQueue' in window;
  if (!isolated()) return;
  // A file double-clicked on a computer that installed the Player. The
  // browser holds the launch until a consumer is set.
  if (report.launchQueue) {
    window.launchQueue.setConsumer(async (launch) => {
      const handle = launch && launch.files && launch.files[0];
      if (!handle) return;
      report.launched = true;
      let file;
      try { file = await handle.getFile(); } catch (e) {
        refuse('This file did not open', 'The browser could not read it. Choose it again.', { act: 'another', detail: String((e && e.message) || e) });
        return;
      }
      openFile(file);
    });
  }
  if ('serviceWorker' in navigator) {
    navigator.serviceWorker.register('/player/file-sw.js', { scope: '/run/file' })
      .then(() => { report.fileWorker = true; }).catch((e) => { report.fileWorker = String((e && e.message) || e); });
  }
  loadForFile().catch((e) => { report.error = String((e && e.stack) || e); });

  // A file shared to the installed Player (Android): file-sw.js kept it in
  // this origin's cache. Read once, then gone; nothing else is kept there.
  const sharedId = params.get('shared');
  if (window.caches) {
    try {
      const cache = await caches.open('krate-file-share');
      const keys = await cache.keys();
      let shared = null;
      for (const key of keys) {
        if (sharedId && new URL(key.url).pathname === `/run/file/shared/${sharedId}`) {
          const res = await cache.match(key);
          if (res) shared = new File([await res.blob()], decodeURIComponent(res.headers.get('x-krate-name') || 'app.krate'));
        }
        await cache.delete(key);
      }
      if (sharedId) history.replaceState(null, '', location.pathname);
      if (shared) { report.shared = true; openFile(shared); return; }
    } catch { /* the card below */ }
  }

  const input = $('fileInput');
  // An iPhone or an Android phone greys out every file whose type it does
  // not know when told to accept .krate, so a phone is not told.
  if (!PHONE) input.accept = '.krate,application/x-krate';
  input.addEventListener('change', () => { const f = input.files && input.files[0]; input.value = ''; openFile(f); });
  $('filePick').onclick = () => input.click();
  const zone = $('fileDrop');
  const dragging = (e) => Boolean(e.dataTransfer && Array.from(e.dataTransfer.types || []).includes('Files'));
  // Dropped anywhere on the card's page, the file opens here; the browser
  // never opens it in place of the page.
  document.addEventListener('dragover', (e) => {
    if (!dragging(e)) return;
    e.preventDefault();
    if (report.state === 'file') { e.dataTransfer.dropEffect = 'copy'; zone.classList.add('over'); }
  });
  document.addEventListener('dragleave', (e) => { if (!e.relatedTarget) zone.classList.remove('over'); });
  document.addEventListener('drop', (e) => {
    if (!dragging(e)) return;
    e.preventDefault();
    zone.classList.remove('over');
    if (report.state !== 'file') return;
    report.dropped = true;
    openFile(e.dataTransfer.files && e.dataTransfer.files[0]);
  });

  // What this device can do beyond the picker, in its own words.
  if (PHONE) $('fileDropSay').hidden = true;
  const tip = $('fileTip');
  const android = /Android/.test(navigator.userAgent);
  const chromium = /Chrome\/|Chromium\//.test(navigator.userAgent) && !/Edg\/|OPR\//.test(navigator.userAgent);
  if (params.get('share') === 'lost' || params.get('share') === 'empty') {
    tip.textContent = 'The shared file did not reach this page. Choose it here instead.';
  } else if (isIos()) {
    tip.textContent = 'Got it in Messages, Mail or WhatsApp? Save it to Files first, then choose it here.';
  } else if (android && chromium) {
    tip.textContent = standalone()
      ? 'From any app, share a .krate and choose Krate.'
      : 'Add this page to your home screen, and sharing a .krate from any app opens it here.';
  } else if (!PHONE && report.launchQueue) {
    tip.textContent = standalone()
      ? 'A .krate file on this computer opens here: choose Open With, then Krate.'
      : 'Install this page, and a .krate file on this computer opens here like any other app.';
    const offer = () => { $('fileInstall').hidden = !installPrompt || standalone(); };
    addEventListener('beforeinstallprompt', () => setTimeout(offer));
    $('fileInstall').onclick = async () => {
      if (!installPrompt) return;
      installPrompt.prompt();
      await installPrompt.userChoice.catch(() => null);
      installPrompt = null;
      offer();
    };
    offer();
  }
  $('fileFine').hidden = !tip.textContent;
  show('file');
  mark('fileCard');
}

async function main() {
  mark('start');
  takeSignIn();
  if (FILE) return fileMode();
  if (ORG_APP && self.crossOriginIsolated && !(await resolveOrgApp())) return;
  if (LINE && !(await resolveLine())) return;
  if (!HASH) {
    refuse('This is not an app link', 'A Krate app link ends in the app’s 64-character address.', { act: 'home' });
    return;
  }
  report.private = params.get('private') === '1';
  offerKrate();
  // The app's own link, for the home screen (IC-976). Asked now, beside the
  // fetches below; nothing waits on it but the home screen.
  if (!LINE && !ORG_APP) lineOf = fetch(`/meta/${HASH}`, { cache: 'no-store' }).then((r) => (r.ok ? r.json() : null)).then((m) => {
    const v = m && m.version;
    const line = v && !v.newer && /\/a\/(v[0-9a-f]{11})$/.exec(String(v.app_url || ''));
    return line ? line[1] : null;
  }).catch(() => null);
  if (!isolated()) return;

  say('Opening the app...');
  const slow = setTimeout(() => say('Still opening... a slow connection'), 4000);
  const me = session();
  const headers = me && me.token ? { authorization: `Bearer ${me.token}` } : {};
  const [playerModule, validatorModule, res] = await Promise.all([
    WebAssembly.compileStreaming(fetch('/player/krate_web_bg.wasm')),
    WebAssembly.compileStreaming(fetch('/player/validator.wasm')),
    appBytes(`/a/${HASH}/web`, headers),
  ]);
  mark('fetched');
  clearTimeout(slow);
  await init({ module_or_path: playerModule });

  if (!res.ok) {
    const body = await res.json().catch(() => ({}));
    const reason = body.error || '';
    if (reason === 'not-signed-in' || res.status === 401) {
      report.private = true;
      offerKrate();
      signIn();
    } else if (reason === 'not-a-member' || reason === 'not-in-audience') {
      refuse('This app was not shared with you', body.message || 'Ask whoever sent the link to invite you.', { act: 'home' });
    } else if (reason === 'removed') {
      refuse('You are no longer in this team', body.message || 'Ask the team to add you again.', { act: 'home' });
    } else if (res.status === 410) {
      refuse('This version was withdrawn', body.message || 'Ask whoever sent it for the current link.', { act: 'home' });
    } else if (res.status === 451) {
      refuse('This app was taken down', body.reason ? `Krate took it down: ${body.reason}` : 'Krate took it down, and it does not open.', { act: 'home' });
    } else if (res.status === 404) {
      refuse('This app is not on Krate', 'The link may be mistyped, or the app was removed.', { act: 'home' });
    } else if (reason === 'no-tab') {
      refuse('This app opens in Krate, not in a tab yet', body.message || 'It opens in Krate on a computer.', { detail: body.detail });
    } else {
      refuse('This app did not open', body.message || `The hub answered ${res.status}. Try again in a moment.`, { act: 'home' });
    }
    return;
  }

  say('Checking it is the app that was sent...');
  await openChecked(await res.arrayBuffer(), { told: res.headers.get('x-krate-store') || '', validatorModule, playerModule, me });
}

/// Steps 2 to 4 for what the hub sent for a link, or for a file the person
/// opened made into the same thing in this page: the same checks, the same
/// consent card, the same hosts.
async function openChecked(buf, { told, validatorModule, playerModule, me }) {
  const { bundle, meta, files } = unpack(buf);
  // The bytes are the ones the link names.
  const digest = await sha256(bundle);
  if (digest !== HASH) {
    refuse('This app was changed on the way', 'What arrived is not the app the link names, so it was not opened.',
      { act: 'home', detail: `expected ${HASH}\nreceived ${digest}` });
    return;
  }
  // The bundle passes the same rules the hub and `krate run` apply.
  const judged = await judge(validatorModule, bundle);
  mark('judged');
  if (!judged.ok) {
    refuse('This app did not pass Krate’s checks', 'It was not opened.', { act: 'home', detail: judged.problem });
    return;
  }
  const j = judged.judgement;
  const sig = j.signature.state;
  if (sig !== 'absent' && sig !== 'valid') {
    refuse('This app was changed after it was signed', 'It was not opened: a signed app that no longer matches its signature could be anyone’s.',
      { act: 'home', detail: `${sig}: ${j.signature.detail || ''}` });
    return;
  }
  // Every core module about to run is one of the judged component's own.
  const modules = [];
  for (const [name, bytes] of files) {
    if (!name.endsWith('.wasm')) continue;
    const d = await sha256(bytes);
    if (!judged.modules.includes(d)) {
      refuse('This app opens in Krate, not in a tab yet', 'Part of what a tab would run could not be matched to the checked app, so it was not run.',
        { detail: `${name} ${d} is not a module of the judged component` });
      return;
    }
    modules.push([name, bytes.slice()]);
  }
  const glue = files.get('app.js');
  if (!glue) {
    refuse('This app opens in Krate, not in a tab yet', 'The hub has nothing for a tab to run for it.');
    return;
  }

  const app = j.manifest.app;
  const name = app.name || 'This app';
  // An app that speaks: the person's first tap readies an iPhone's voice.
  if ((meta.imports || []).some((n) => /^krate:speech\/synthesis(@|$)/.test(n))) primeSpeech();
  document.title = `${name} - Krate`;
  $('whoName').textContent = name;
  // The app's own icon beside its name (IC-1017), read from the bundle this
  // page already holds, so a team's private app and a file opened here wear
  // theirs too. None: the Krate document icon.
  const appIcon = await iconOfBundle(bundle).catch(() => null);
  const iconHref = appIcon || '/player/krate-document-icon.png';
  $('whoIcon').src = iconHref;
  $('whoIcon').hidden = false;
  const release = sig === 'valid' && j.release;
  const from = FILE ? ', from a file' : '';
  $('whoSig').textContent = (release ? signedLine(release.namespace) : 'Not signed') + from;
  // A krate.tech build names its account by id; the hub knows its login.
  const account = release && /^krate\.tech\/([0-9a-f-]{36})\//.exec(release.namespace);
  if (account) {
    fetch(`/made-for/${account[1]}`).then((r) => (r.ok ? r.json() : null)).then((who) => {
      if (who && who.login) $('whoSig').textContent = `Made on krate.tech for ${who.login}${from}`;
    }).catch(() => {});
  }
  $('who').hidden = false;
  report.app = { id: app.id, name, world: app.world, signature: sig };
  madeWith(report.private || Boolean(sig === 'valid' && j.org_mark));
  // A file has no address to keep on a home screen; the page stays the
  // Player that opens files.
  if (!FILE) installable(name, sig === 'valid' ? j.org_mark : null, app.id, iconHref).then(offerKrate, () => {});
  else offerKrate();

  // ---- consent: the desktop's words, the tab's reach
  const rows = JSON.parse(consent(JSON.stringify(j.manifest.capabilities || []))).rows || [];
  // A team's data comes with the team's link, which the hub opens only for
  // a member; a file has no one to ask, so it opens without it.
  const TEAM_LINK = 'opens from your team’s link, not from a file';
  if (FILE) for (const r of rows) if (r.cap === 'store.org' && r.in_tab) { r.in_tab = false; r.away = TEAM_LINK; }
  // A serial or USB device needs the browser's Web Serial or WebUSB, which
  // Chrome and Edge have and Safari and Firefox do not (IC-992).
  const ELSEWHERE = 'works in Chrome or Edge, or in Krate on a computer';
  for (const r of rows) if (r.in_tab && r.needs && !browserHas(r.needs)) { r.in_tab = false; r.away = ELSEWHERE; }
  const blocked = rows.filter((r) => r.required && !r.in_tab);
  const granted = rows.filter((r) => r.in_tab).map((r) => r.cap);
  // Storage belongs to the publisher the hub vouched for (x-krate-store, a
  // digest of the signed-in owner), never to the manifest's id alone: the
  // author picks that id, every app shares this origin, and another
  // publisher's app declaring the same id read this one's data, secrets
  // included. With no tag, the build itself -- never the bare id.
  const owner = /^k[0-9a-f]{16}$/.test(told) ? told : `h${HASH.slice(0, 16)}`;
  // A file's storage is its own bytes' (`f`), whoever signed it: no link
  // keys anything with `f`, and an app id cannot hold `~` or `@`, so a file
  // never reaches a published app's data -- not even the same build's
  // opened from its link -- and the same file always finds its own.
  const storeKey = FILE ? `${app.id}~f${HASH.slice(0, 16)}`
    : release ? `${app.id}@${release.authority.slice(0, 16)}` : `${app.id}~${owner}`;
  report.storeKey = storeKey;
  // A yes is remembered for this app in this browser (K-1316, founder
  // 2026-11-21): a daily app on a phone asked "save its own settings and
  // data" on every open. Kept under the same key its data is (one publisher's
  // app, never another's that claims the id), and asked again the moment the
  // app wants anything the person has not said yes to, or cannot have here.
  // A yes counts only when one was given, for at least what is asked now,
  // with the same things greyed out here: an app whose asks this browser
  // cannot give at all still shows the card that says so, and the first
  // open always asks.
  const consentKey = `krate.consent.${storeKey}`;
  const awayCaps = rows.filter((r) => !r.in_tab).map((r) => r.cap);
  const yesBefore = (() => {
    try { return JSON.parse(localStorage.getItem(consentKey) || 'null'); } catch { return null; }
  })();
  // Inside the App Store Player the sheet opens every time (guideline
  // 4.7: consent for each mini app's use of data), so nothing is reused.
  const alreadyAllowed = !IN_PLAYER && !blocked.length && yesBefore !== null && typeof yesBefore === 'object'
    && Array.isArray(yesBefore.granted) && Array.isArray(yesBefore.away)
    && granted.every((cap) => yesBefore.granted.includes(cap))
    && awayCaps.length === yesBefore.away.length && awayCaps.every((cap) => yesBefore.away.includes(cap));
  report.consentRemembered = rows.length > 0 && alreadyAllowed;
  if (rows.length && !alreadyAllowed) {
    $('consentTitle').textContent = `“${name}” wants to:`;
    const list = $('consentRows');
    list.textContent = '';
    for (const r of rows) {
      const li = document.createElement('li');
      if (!r.in_tab) li.className = 'away';
      li.innerHTML = '<i><svg viewBox="0 0 16 16" fill="none"><path d="M3.5 8.5l3 3 6-6.5" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg></i><span><b></b><em></em></span>';
      li.querySelector('b').textContent = r.plain;
      li.querySelector('em').textContent = r.in_tab ? r.rationale : `${r.rationale ? r.rationale + ' - ' : ''}${r.away || 'works in Krate on a computer'}`;
      list.appendChild(li);
    }
    const teamOnly = (list) => list.length > 0 && list.every((r) => r.away === TEAM_LINK);
    const elsewhereOnly = (list) => list.length > 0 && list.every((r) => r.away === ELSEWHERE);
    if (blocked.length) {
      $('consentNote').textContent = teamOnly(blocked)
        ? `${name} needs your team’s shared data, which ${TEAM_LINK}.`
        : elsewhereOnly(blocked)
          ? `${name} needs to ${blocked.map((r) => r.plain).join(' and ')}. This browser cannot reach one: open the app in Chrome or Edge, or in Krate on a computer.`
          : `${name} needs ${blocked.map((r) => r.plain).join(', ')}, which works in Krate on a computer, not in a tab yet.`;
      if (FILE && PHONE) {
        $('consentAllow').textContent = 'Choose another file';
        $('consentAllow').onclick = () => { location.href = '/run/file'; };
      } else {
        $('consentAllow').textContent = PHONE ? 'Send it to a computer' : 'Open in Krate';
        $('consentAllow').onclick = PHONE ? sendToComputer : () => { location.href = openInKrate(); };
      }
    } else {
      const away = rows.filter((r) => !r.in_tab);
      $('consentNote').textContent = !away.length ? ''
        : teamOnly(away) ? 'Greyed out: it opens from your team’s link. The app opens here without it.'
          : elsewhereOnly(away) ? 'Greyed out: works in Chrome or Edge, or in Krate on a computer. The app opens here without it.'
            : 'Greyed out: works in Krate on a computer. The app opens here without it.';
      $('consentAllow').textContent = 'Allow and open';
    }
    if (FILE) {
      $('consentFine').textContent = `Opened from the file “${report.file.name}” on this device. Nothing was uploaded. It gets nothing else, runs in this tab and stops when you close it.`;
    }
    $('consentCancel').onclick = () => {
      if (earlyWorker) { earlyWorker.terminate(); earlyWorker = null; }
      refuse('Not opened', `${name} did not open. Nothing was allowed.`, { act: 'home' });
    };
    if (!blocked.length) warmWorker();
    show('consent');
    mark('consent');
    if (blocked.length) return;
    await new Promise((resolve) => { $('consentAllow').onclick = resolve; });
    try { localStorage.setItem(consentKey, JSON.stringify({ granted, away: awayCaps })); } catch {}
    mark('allowed');
  } else {
    mark('allowed');
  }

  say(`Starting ${name}...`);
  show('loading');
  // An organisation's app, signed and marked for it, opened by a signed-in
  // member: its team data, as on a computer (store.org).
  const org = { slug: (!FILE && sig === 'valid' && j.org_mark) || null, appId: app.id, digest: HASH, session: me, validatorModule };
  await start({ meta, modules, glue: new TextDecoder().decode(glue), granted, storeKey, playerModule, world: app.world, name, org, bundle });
}

// ------------------------------------------------------------- team data
const SYNC_WORDS = {
  synced: 'Synced',
  syncing: 'Syncing',
  offline: 'Offline',
  'waiting-for-key': 'Waiting for the team key',
  'no-key': 'Team data not set up',
  refused: 'No team data',
};
const isSafari = () => /Safari\//.test(navigator.userAgent) && !/Chrome\/|Chromium\/|Edg\/|Android/.test(navigator.userAgent);

/// What the chip by the app's name says, and the line under it when it is
/// opened.
function showSync(state) {
  report.sync = state;
  const chip = $('sync');
  chip.hidden = false;
  chip.dataset.link = state.link;
  const n = state.pending;
  let words = SYNC_WORDS[state.link] || 'Syncing';
  if (state.link === 'offline' && n) words = `Offline, ${n} change${n === 1 ? '' : 's'} kept here`;
  $('syncWords').textContent = words;
  const org = state.org || 'your team';
  const say = {
    synced: `Your changes reach everyone in ${org}, and theirs show up here.`,
    syncing: n ? `Sending ${n} change${n === 1 ? '' : 's'} to ${org}.` : `Checking with ${org} for changes.`,
    offline: 'You can keep working. Changes are kept in this browser and go to your team when you are back online.',
    'waiting-for-key': `This browser is new to ${org}. A teammate's Krate gives it the team key by itself the next time it is open. Until then your changes are kept here.`,
    'no-key': `${org} has not set up its team key yet. An owner sets it up once in Krate. Until then your changes are kept here.`,
    refused: (state.refused && state.refused.message) || 'Your team did not give this app its data. Ask an owner.',
  }[state.link] || '';
  $('syncSay').textContent = say;
  // WebKit deletes what a site keeps after seven days of Safari use without
  // a visit; said where it matters, in the person's words.
  $('syncSafari').hidden = !(isSafari() && (n > 0 || state.link === 'offline' || state.link === 'waiting-for-key'));
}
$('sync').onclick = () => {
  const open = $('syncInfo').hidden;
  $('syncInfo').hidden = !open;
  $('sync').setAttribute('aria-expanded', String(open));
};

/// This tab as one of the organisation's devices, and its copy of the app's
/// team data. `mode`: on, not-org (no team data, as on a computer), or
/// unsupported (this browser cannot keep the team key).
async function openTeam({ slug, appId, digest, session: me, validatorModule }, windowed) {
  if (!slug || !me || !me.token) return { mode: 'not-org' };
  const S = window.KrateSigning;
  try {
    await crypto.subtle.generateKey({ name: 'X25519' }, false, ['deriveBits']);
    if (!window.indexedDB) throw new Error('no IndexedDB');
  } catch {
    return { mode: 'unsupported' };
  }
  const mod = await S.loadModule(validatorModule);
  const store = S.indexedStore('krate-org');
  const device = await S.openDevice({ store });
  // The organisation's own name, for the words the page shows before the
  // first sync says it.
  const named = await fetch(`/orgs/${slug}`, { headers: { accept: 'application/json', authorization: `Bearer ${me.token}` } })
    .then((r) => (r.ok ? r.json() : null)).catch(() => null);
  const orgName = (named && named.org && named.org.name) || slug;
  const team = new TeamData({ mod, signing: S, hub: location.origin, token: me.token, slug, appId, digest, me: me.login || me.name || '', store, device, windowed, orgName, onState: showSync });
  await team.open();
  team.start();
  // For the proofs: the tab's team data, outside the report they serialise.
  window.__krateTeam = team;
  return { mode: 'on', team };
}

// ------------------------------------------------------------- storage
const DB = 'krate-player';
function db() {
  return new Promise((resolve, reject) => {
    const open = indexedDB.open(DB, 1);
    open.onupgradeneeded = () => open.result.createObjectStore('kv');
    open.onsuccess = () => resolve(open.result);
    open.onerror = () => reject(open.error);
  });
}
const tx = (d, mode, fn) => new Promise((resolve, reject) => {
  const t = d.transaction('kv', mode);
  const out = fn(t.objectStore('kv'));
  t.oncomplete = () => resolve(out && out.result);
  t.onerror = () => reject(t.error);
  t.onabort = () => reject(t.error || new Error('the browser stopped the write'));
});
const range = (store) => IDBKeyRange.bound([store, ''], [store, '￿']);
async function loadKv(d, store) {
  const keys = await tx(d, 'readonly', (s) => s.getAllKeys(range(store)));
  const values = await tx(d, 'readonly', (s) => s.getAll(range(store)));
  return keys.map((k, i) => [k[1], new Uint8Array(values[i])]);
}

// ------------------------------------------------------------- running
async function start({ meta, modules, glue, granted, storeKey, playerModule, world, name, org, bundle }) {
  const gui = /\/gui@/.test(world || '');
  const keeps = ['store.kv', 'store.sql', 'store.shared', 'store.secret'].some((c) => granted.includes(c));
  const d = gui || keeps ? await db().catch(() => null) : null;
  if (d && keeps) keepData();
  if (d && keeps && !granted.includes('store.org')) localOnlyNote(storeKey);
  // The app's database, as the browser kept it: one value per app under a
  // number, which no key-value key (always a string) can be or reach, so
  // store.kv's clear never touches it.
  const sqlKey = [storeKey, 0];
  const sqlImage = d && granted.includes('store.sql') ? await tx(d, 'readonly', (s) => s.get(sqlKey)).catch(() => null) : null;
  // The app's shared store (store.shared) and secrets (store.secret), under
  // numbers of their own beside the database's, for the same reason.
  const NO_STORAGE = 'this browser keeps no storage for this tab';
  const slot = (n) => ({
    get: () => (d ? tx(d, 'readonly', (s) => s.get([storeKey, n])) : Promise.reject(new Error(NO_STORAGE))),
    put: (v) => (d ? tx(d, 'readwrite', (s) => s.put(v, [storeKey, n])) : Promise.reject(new Error(NO_STORAGE))),
    add: (v) => (d ? tx(d, 'readwrite', (s) => s.add(v, [storeKey, n])) : Promise.reject(new Error(NO_STORAGE))),
  });
  const shared = granted.includes('store.shared')
    ? await new SharedStore({ hub: location.origin, windowed: gui, load: slot(1).get, save: slot(1).put }).open()
    : null;
  const secrets = granted.includes('store.secret')
    ? await new SecretStore({ storeKey, getKey: slot(3).get, addKey: slot(3).add, getSealed: slot(2).get, putSealed: slot(2).put }).open()
    : null;
  const team = granted.includes('store.org') ? await openTeam(org, gui).catch((e) => {
    report.teamError = String((e && e.message) || e);
    return { mode: 'unsupported' };
  }) : { mode: 'off' };
  report.teamMode = team.mode;
  const teamCall = (fn) => async (args) => {
    if (!team.team) return { json: { err: { tag: team.mode === 'unsupported' ? 'unsupported' : 'not-an-org-app' } } };
    const out = await fn(team.team, args);
    return { json: out.err ? { err: out.err } : { ok: out.ok === undefined ? null : out.ok } };
  };
  if (team.team) {
    // Once more when the tab goes away, so what the person did last reaches
    // the team; what does not make it waits here for the next open.
    document.addEventListener('visibilitychange', () => { if (document.visibilityState === 'hidden') team.team.kick(); });
  }
  const kv = d && granted.includes('store.kv') ? await loadKv(d, storeKey).catch(() => []) : [];
  // The app's own folder and the folders the person picks (IC-1010): only
  // for an app that imports krate:fs, in the browser's private storage for
  // this site, kept like its other data (asked to persist).
  const wantsFiles = (meta.imports || []).some((n) => /^krate:fs\/files(@|$)/.test(n));
  const files = wantsFiles && navigator.storage && navigator.storage.getDirectory
    ? await startFiles(storeKey).catch((e) => { report.filesError = String((e && e.message) || e); return null; })
    : null;
  if (files) {
    report.files = { ok: files.ok, why: files.why };
    if (granted.some((c) => /^fs\.write:/.test(c))) keepData();
    // Said once, plainly, rather than left to the app's own error.
    if (!files.ok && granted.some((c) => /^fs\./.test(c))) {
      notice(`${name} keeps its files in this browser, and this window keeps none (a private window does not). Open it in an ordinary window, or in Krate on a computer.`);
    }
    // ?probe=1 (the proofs): which of its files the app read.
    if (params.get('probe') === '1') report.filesOpened = () => files.opened();
  }

  const ringBuf = makeRing();
  const ring = pageRing(ringBuf);
  const bridgeMem = makeBridgeMemory();
  // Sound (K-1134): heard from the person's first tap or key.
  const audioMem = makeAudioMemory();
  const audio = pageAudio({ memory: audioMem, probe: params.get('probe') === '1', report });
  // 3D (krate:gfx/scene3d, scene3d.js): only for an app that imports it,
  // so no other app asks the browser for its graphics card.
  const wantsScene = (meta.imports || []).some((n) => /^krate:gfx\/scene3d(@|$)/.test(n));
  const sceneFacts = wantsScene ? await gpuFacts() : null;
  const sceneMem = wantsScene ? makeSceneMemory() : null;
  if (sceneFacts) report.webgpu = { ok: sceneFacts.ok, why: sceneFacts.why };
  const worker = earlyWorker || new Worker('/player/app-worker.js', { type: 'module' });
  earlyWorker = null;
  const canvas = $('screen');
  // An app asking for text (a name, a code, a chat line). A computer types
  // into the hidden field at once. A phone's browser opens its keyboard only
  // for a focus inside a tap, and the app's ask arrives from the worker after
  // the tap is over, so iPhone Safari kept the keyboard shut (K-1424). While
  // the app wants text on a touch screen: the next tap on the app focuses the
  // field inside that tap, and a "Tap to type" button stays up until the
  // keyboard is.
  let wantsText = false;
  const coarse = () => matchMedia('(pointer: coarse)').matches || navigator.maxTouchPoints > 0;
  const keyboardUp = () => {
    const vv = window.visualViewport;
    return document.activeElement === $('ime') && !!vv && vv.height < window.innerHeight * 0.85;
  };
  const typeKey = () => { const b = $('typeKey'); if (b) b.hidden = !(wantsText && coarse() && !keyboardUp()); };
  function typing(on) {
    // A field starts empty, and one put away leaves nothing behind.
    if (!!on !== wantsText) resetIme();
    wantsText = !!on;
    if (on) $('ime').focus({ preventScroll: true }); else { $('ime').blur(); canvas.focus(); }
    typeKey();
    setTimeout(typeKey, 400);
  }
  if (window.visualViewport) window.visualViewport.addEventListener('resize', typeKey);
  const scenes = wantsScene
    ? pageScenes({ facts: sceneFacts, memory: sceneMem, host: $('frame'), under: canvas, report, info: JSON.parse(scene3d_gpu()) })
    : null;
  // An app's own GPU device (krate:gpu, gpu.js), likewise only when imported.
  const wantsGpu = (meta.imports || []).some((n) => /^krate:gpu\/gpu(@|$)/.test(n));
  // For the phone Player (IC-1015): an app that stops on a phone with no
  // 3D device is told apart from one that broke, and said so in words.
  report.needs3d = wantsGpu || wantsScene;
  const gpuFactsHere = wantsGpu ? await gpuPageFacts() : null;
  const gpuMem = wantsGpu ? makeGpuMemory() : null;
  const gpu = wantsGpu ? pageGpu({ facts: gpuFactsHere, memory: gpuMem, host: $('frame'), under: canvas, report }) : null;
  // The frame comes up with the app's window, and its first picture after:
  // for a 3D or GPU app, after the graphics card is set up. Until then the
  // frame keeps the loading words over it, never an empty box (K-1406).
  // It lifts at the first picture -- the window's and, for an app that
  // draws on the GPU, the GPU's too -- or 1.5 s after the window's first
  // frame if the GPU has not drawn yet (an app may open on a 2D menu), and
  // never later than 20 s after it went up.
  let veiled = false;
  const unveil = () => { veiled = false; $('veil').hidden = true; report.marks.unveiled = report.marks.unveiled ?? performance.now(); };
  const veil = () => {
    if (veiled) return;
    veiled = true;
    $('veilWords').textContent = `Starting ${name}...`;
    $('veil').hidden = false;
    const up = performance.now();
    const look = () => {
      if (!veiled) return;
      const at = performance.now();
      const first = report.marks.firstFrame;
      const drew = first !== undefined
        && (!wantsGpu || (report.gpu && report.gpu.presents > 0))
        && (!wantsScene || (report.scene3d && report.scene3d.frames > 0));
      if (drew || (first !== undefined && at - first > 1500) || at - up > 20000) unveil();
      else requestAnimationFrame(look);
    };
    requestAnimationFrame(look);
  };
  const ctx2d = canvas.getContext('2d');
  const term = $('term');
  const windows = new Map();
  // Where each window's text fields are, for the phone's keyboard.
  const textRects = new Map();
  let current = null;
  const now = () => performance.timeOrigin + performance.now();

  // ---- async host work, answered over the bridge
  const fetches = new Map();
  let nextFetch = 1;
  const MAX = 1024 * 1024;
  const CORS = 'the server did not answer this tab. It may not allow requests from a browser tab (CORS), or be unreachable from here; the app reaches it from Krate on a computer.';
  const doFetch = async ({ method, url, headers, body, timeout }) => {
    if (location.protocol === 'https:' && /^http:/i.test(url)) {
      return { json: { err: { tag: 'connect-failure', val: 'a page on https cannot reach a plain http address; the app reaches it from Krate on a computer.' } } };
    }
    const abort = new AbortController();
    const timer = timeout ? setTimeout(() => abort.abort('timeout'), timeout) : null;
    try {
      const res = await fetch(url, {
        method,
        headers: (headers || []).map((h) => [h.name, h.value]),
        body: body && method !== 'GET' && method !== 'HEAD' ? body : undefined,
        // Redirects are not followed, as on desktop: a granted host must not
        // be able to send the app's request anywhere it likes. A tab cannot
        // even see where a redirect points, so the request stops here.
        redirect: 'manual',
        credentials: 'omit',
        cache: 'no-store',
        referrerPolicy: 'no-referrer',
        signal: abort.signal,
      });
      if (res.type === 'opaqueredirect') {
        return { json: { err: { tag: 'other', val: 'the server answered with a redirect, which a browser tab does not follow or show; the app can follow it from Krate on a computer.' } } };
      }
      const reader = res.body ? res.body.getReader() : null;
      const parts = [];
      let total = 0;
      while (reader) {
        const { done, value } = await reader.read();
        if (done) break;
        total += value.length;
        if (total > MAX) { abort.abort('too-large'); return { json: { err: { tag: 'body-too-large' } } }; }
        parts.push(value);
      }
      const out = new Uint8Array(total);
      let at = 0;
      for (const p of parts) { out.set(p, at); at += p.length; }
      return { json: { ok: { status: res.status, headers: [...res.headers].map(([n, v]) => ({ name: n, value: v })) } }, body: out };
    } catch (e) {
      if (abort.signal.aborted && abort.signal.reason === 'timeout') return { json: { err: { tag: 'timeout' } } };
      return { json: { err: { tag: 'connect-failure', val: CORS } } };
    } finally {
      if (timer) clearTimeout(timer);
    }
  };
  const kvKey = (key) => [storeKey, key];
  // One store.shared or store.secret call: the store's own answer, its
  // WIT error, or -- for anything it did not expect -- io in words, so the
  // app always hears one of its own error cases. Without the grant there
  // is no store, and the answer is denied, as on desktop.
  const storeOp = (which, Fail, fn) => async (args) => {
    const store = which();
    if (!store) return { json: { err: { tag: 'denied' } } };
    try {
      const out = await fn(store, args || {});
      if (out && typeof out === 'object' && 'bytes' in out) return out.bytes ? { json: { ok: true }, body: out.bytes } : { json: { ok: false } };
      return { json: { ok: out === undefined ? null : out } };
    } catch (e) {
      if (e instanceof Fail) return { json: { err: e.payload } };
      return { json: { err: { tag: 'io', val: String((e && e.message) || e) } } };
    }
  };
  const kvWrite = async (fn) => {
    try { await tx(d, 'readwrite', fn); return { json: { ok: null } }; }
    catch (e) { return { json: { err: { tag: 'io', val: `the browser did not save it (${(e && e.message) || e})` } } }; }
  };
  const sockets = new Map();
  let nextSocket = 1;

  // ---- the app's dialogs, and the files the person hands it (IC-974)
  // A file is held here by token, never by path: the browser's own File
  // for one picked or dropped (read only when the app reads it), a Blob for
  // what the app wrote. The list dies with the tab, so a token is good for
  // this run only, and a run holds at most 64, as on desktop
  // (crates/runtime/src/chosen_files.rs).
  const chosen = new Map();
  let issued = 0;
  const remember = (fileName, blob, kind) => {
    if (chosen.size >= 64) return null;
    issued += 1;
    const token = `chosen-${issued}`;
    chosen.set(token, { name: fileName, blob, kind, modified: (blob && blob.lastModified) || Date.now() });
    return token;
  };
  const TOO_MANY = { err: { tag: 'unsupported', val: 'too many files chosen in one run' } };
  // Whether this moment is inside the person's own tap or key: a browser
  // opens a file picker or starts a download only then. Without a way to
  // tell, the answer is no, and the person is asked to tap.
  const inGesture = () => Boolean(navigator.userActivation && navigator.userActivation.isActive);
  // A press still held: the picker opens inside its release, which is a
  // gesture on every browser (the app hears the press first).
  let held = 0;
  let onRelease = null;
  const released = () => {
    held = Math.max(0, held - 1);
    if (held === 0 && onRelease) { const go = onRelease; onRelease = null; go(); }
  };
  // What a browser allows only inside the person's own tap: a file picker,
  // the share sheet, asking about notifications. From a press still held,
  // inside its release; from a tap, at once; otherwise one tap on the sheet
  // away (`ask`).
  const withTap = (go, ask) => {
    if (held) onRelease = () => (inGesture() || !navigator.userActivation ? go('release') : ask());
    else if (inGesture()) go('direct');
    else ask();
  };
  // One sheet for every question: a message, a yes/no, "choose a file",
  // "save this file". Escape or a tap outside answers no.
  let answerSheet = null;
  // A third answer, `alt`, is 'alt' (the folder dialog's "Use a .zip of it").
  const sheet = (title, body, yes, no, alt) => new Promise((resolve) => {
    $('askTitle').textContent = title || name;
    $('askBody').textContent = body || '';
    $('askBody').hidden = !body;
    $('askYes').textContent = yes;
    $('askNo').textContent = no || '';
    $('askNo').hidden = !no;
    $('askAlt').textContent = alt || '';
    $('askAlt').hidden = !alt;
    const done = (answer) => {
      if (answerSheet !== done) return;
      answerSheet = null;
      $('askSheet').hidden = true;
      canvas.focus({ preventScroll: true });
      resolve(answer);
    };
    answerSheet = done;
    $('askYes').onclick = () => done(true);
    $('askNo').onclick = () => done(false);
    $('askAlt').onclick = () => done('alt');
    $('askSheet').hidden = false;
    $('askYes').focus();
  });
  $('askSheet').addEventListener('click', (e) => { if (e.target === $('askSheet') && answerSheet) answerSheet(false); });
  document.addEventListener('keydown', (e) => { if (e.key === 'Escape' && answerSheet) { e.preventDefault(); answerSheet(false); } });
  // A filter is "png,jpg": the picker is told .png,.jpg, as a hint.
  const accepts = (filter) => String(filter || '').split(',').map((e) => e.trim().replace(/^\./, ''))
    .filter((e) => /^[A-Za-z0-9]+$/.test(e)).map((e) => `.${e}`).join(',');
  const pickFile = ({ title, filter }) => new Promise((resolve) => {
    const input = document.createElement('input');
    input.type = 'file';
    input.className = 'pick';
    input.tabIndex = -1;
    const accept = accepts(filter);
    if (accept) input.accept = accept;
    document.body.appendChild(input);
    let settled = false;
    const finish = (file) => {
      if (settled) return;
      settled = true;
      input.remove();
      if (answerSheet) answerSheet(false);
      // Cancelling is a normal answer, not a failure.
      if (!file) { resolve({ json: { ok: null } }); return; }
      const token = remember(file.name, file, 'open');
      resolve({ json: token ? { ok: { name: file.name, token } } : TOO_MANY });
    };
    input.addEventListener('change', () => finish(input.files && input.files[0]));
    input.addEventListener('cancel', () => finish(null));
    const open = (how) => { report.dialogs.push({ kind: 'open', how }); input.click(); };
    const ask = () => sheet(title || `${name} wants a file`, `${name} gets only the file you choose.`, 'Choose a file', 'Cancel')
      .then((yes) => (yes ? open('sheet') : finish(null)));
    withTap(open, ask);
  });
  // The folder dialog (IC-1010, folders.js).
  const folders = folderPicker({ name, files, sheet, report, phone: PHONE });
  // What the app keeps in this browser, said plainly, with the one control
  // that removes it (IC-1010): a game's copied data is hundreds of MB, and
  // a person must be able to see that and take it back.
  const space = $('space');
  let kept = null;
  const showSpace = async () => {
    if (!files || !files.ok) return null;
    kept = await files.usage();
    report.kept = kept;
    space.hidden = kept.bytes === 0;
    space.textContent = `${sizeWords(kept.bytes)} kept`;
    space.title = `${name} keeps ${sizeWords(kept.bytes)} in this browser`;
    return kept;
  };
  if (files && files.ok) {
    setTimeout(showSpace, 1500);
    space.onclick = async () => {
      const now = await showSpace();
      if (!now) return;
      const yes = await sheet(`${name} keeps ${sizeWords(now.bytes)} here`,
        `What it saved in this browser, ${now.files} file${now.files === 1 ? '' : 's'}, so it opens without asking again. Nothing of it was uploaded. Removing it closes ${name}; the next time it opens it starts afresh.`,
        'Remove it', 'Keep it');
      if (!yes) return;
      if (report.exit === undefined && !report.trap) finish(`${name} closed so its files could be removed.`);
      const gone = await files.forget();
      report.forgotten = gone.why || 'yes';
      space.hidden = false;
      space.textContent = gone.why ? 'Could not remove' : 'Removed';
      space.onclick = null;
    };
  }
  // Where a save goes in a tab: the name the app suggested, cleaned as the
  // phone's save cleans it (export_path in crates/runtime), with the
  // filter's first extension when it has none.
  const saveName = (suggested, filter) => {
    let n = String(suggested || '').replace(/[\/\\\u0000-\u001f\u007f-\u009f]/g, '-').trim().replace(/^\.+/, '');
    if (!n) n = 'Untitled';
    const ext = String(filter || '').split(',').map((e) => e.trim().replace(/^\./, '')).find((e) => e && /^[A-Za-z0-9]+$/.test(e));
    if (ext && !/.\./.test(n)) n = `${n}.${ext}`;
    return n;
  };
  const download = (fileName, blob) => {
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = fileName;
    a.className = 'pick';
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 60000);
    report.saved.push({ name: fileName, size: blob.size });
  };
  // The app let go of a file it wrote: hand it to the person. Inside their
  // tap it downloads at once; otherwise one tap on the sheet saves it.
  const deliver = (fileName, blob) => {
    if (inGesture()) { report.dialogs.push({ kind: 'save', how: 'direct' }); download(fileName, blob); return Promise.resolve(); }
    return sheet(`${name} saved ${fileName}`, 'Save it to this device.', 'Save', 'Not now').then((yes) => {
      report.dialogs.push({ kind: 'save', how: yes ? 'sheet' : 'declined' });
      if (yes) download(fileName, blob);
    });
  };
  // A file dropped on the app reaches it only under its ui.dropzone grant,
  // judged as the desktop judges it (by the file's name); a drag over it
  // is said only to an app that takes anything, as on desktop.
  const dropGrants = new Grants(JSON.stringify(granted));
  const dragging = (e) => Boolean(e.dataTransfer && Array.from(e.dataTransfer.types || []).includes('Files'));
  let over = false;
  const hover = (now) => {
    if (now === over) return;
    over = now;
    if (dropGrants.allows_drop('')) ring.push({ type: 'hover', window: win(), over: now });
  };
  // A file let go of anywhere else on the page is not opened by the browser
  // in place of the app.
  document.addEventListener('dragover', (e) => { if (dragging(e)) e.preventDefault(); });
  document.addEventListener('drop', (e) => { if (dragging(e)) e.preventDefault(); });

  // The device's senses (IC-974): notifications, location, share, speech,
  // the camera and the microphone (senses.js).
  const devices = pageSenses({ name, report, probe: params.get('probe') === '1', phone: PHONE, sheet, withTap });
  // Serial and USB devices the person picks (IC-992, devices.js).
  const picked = pageDevices({ name, report, granted, sheet, withTap });
  // Video and sound files the app plays (krate:gfx/video, K-1348, media.js).
  const media = pageVideo({ bundle, report });

  const bridge = pageBridge(bridgeMem, {
    // krate:gpu's questions (gpu.js), answered after every command before.
    gpu: (args) => (gpu ? gpu.answer(args) : { json: { err: { tag: 'unsupported', val: 'this app did not import krate:gpu' } } }),
    ...devices.handlers,
    ...picked.handlers,
    ...media.handlers,
    // Printing what the window shows (krate:ui/print, IC-992).
    ...pagePrint({ name, report }),
    'http.fetch': doFetch,
    'http.begin': (args) => {
      const id = nextFetch++;
      const entry = { state: 'pending' };
      entry.done = doFetch(args).then((a) => { entry.answer = a; entry.state = 'done'; });
      fetches.set(String(id), entry);
      return { json: { ok: id } };
    },
    'http.poll': ({ handle }) => {
      const entry = fetches.get(handle);
      if (!entry) return { json: { state: 'unknown' } };
      if (entry.state === 'pending') return { json: { state: 'pending' } };
      fetches.delete(handle);
      return entry.answer;
    },
    'http.cancel': ({ handle }) => { fetches.delete(handle); return { json: { ok: null } }; },
    // A live connection (krate:net/ws, IC-974): events queue here until the
    // app polls; a terminal one retires the handle once it is read.
    'ws.open': ({ url }) => {
      // The desktop's limits (crates/runtime/src/async_ws.rs).
      if (sockets.size >= 16) return { json: { err: { tag: 'other', val: 'too many live connections: this app already holds 16' } } };
      let sock;
      try { sock = new WebSocket(url); } catch (e) { return { json: { err: { tag: 'invalid-url' } } }; }
      sock.binaryType = 'arraybuffer';
      const entry = { sock, queue: [], out: [], closing: false, failed: false };
      sock.onopen = () => {
        entry.queue.push({ state: 'opened' });
        for (const m of entry.out) sock.send(m);
        entry.out = [];
      };
      sock.onmessage = (ev) => {
        entry.queue.push(typeof ev.data === 'string' ? { state: 'text', text: ev.data } : { state: 'binary', bytes: new Uint8Array(ev.data) });
      };
      sock.onerror = () => { entry.failed = true; };
      sock.onclose = (ev) => {
        entry.queue.push(entry.failed || (!ev.wasClean && !entry.closing)
          ? { state: 'failed', why: `could not keep a connection to ${(() => { try { return new URL(url).host; } catch { return url; } })()}${ev.code && ev.code !== 1006 ? ` (code ${ev.code})` : ''}` }
          : { state: 'closed' });
      };
      const id = String(nextSocket++);
      sockets.set(id, entry);
      report.sockets = (report.sockets || 0) + 1;
      return { json: { ok: id } };
    },
    'ws.send': ({ handle, text, data }) => {
      const entry = sockets.get(handle);
      if (!entry || entry.closing || entry.sock.readyState > 1) return { json: { err: { tag: 'other', val: 'the connection is not open' } } };
      const message = text !== undefined ? text : data;
      const size = text !== undefined ? new TextEncoder().encode(text).length : data.byteLength;
      if (size > 1048576) return { json: { err: { tag: 'other', val: `message is ${size} bytes; the limit is 1048576` } } };
      if (entry.sock.readyState === 0) entry.out.push(message);
      else entry.sock.send(message);
      return { json: { ok: null } };
    },
    'ws.poll': ({ handle }) => {
      const entry = sockets.get(handle);
      if (!entry) return { json: { state: 'unknown' } };
      const next = entry.queue.shift();
      if (!next) return { json: { state: 'pending' } };
      if (next.state === 'closed' || next.state === 'failed') sockets.delete(handle);
      if (next.state === 'binary') return { json: { state: 'binary' }, body: next.bytes };
      return { json: next };
    },
    'ws.close': ({ handle }) => {
      const entry = sockets.get(handle);
      if (entry && !entry.closing) {
        entry.closing = true;
        try { entry.sock.close(1000); } catch (e) {}
      }
      return { json: { ok: null } };
    },
    'dialog.ask': async ({ kind, title, body }) => {
      report.dialogs.push({ kind, title });
      const yes = await sheet(title, body, kind === 'confirm' ? 'Yes' : 'OK', kind === 'confirm' ? 'No' : '');
      return { json: { ok: kind === 'confirm' ? yes : null } };
    },
    'dialog.open': pickFile,
    'dialog.folder': (args) => folders.handler(args),
    // Nothing to ask yet: a tab cannot choose a folder of theirs, so the
    // file goes to the person once the app has written it and let go.
    'dialog.save': ({ suggested, filter }) => {
      const fileName = saveName(suggested, filter);
      const token = remember(fileName, null, 'save');
      return { json: token ? { ok: { name: fileName, token } } : TOO_MANY };
    },
    'file.open': async ({ token, mode }) => {
      const entry = chosen.get(token);
      // A token nobody was handed, or a save not yet written, is not found.
      if (!entry || (mode === 'read' && !entry.blob)) return { json: { err: { tag: 'not-found' } } };
      const whole = (mode === 'read-write' || mode === 'append') && entry.blob;
      const body = whole ? new Uint8Array(await entry.blob.arrayBuffer()) : undefined;
      return { json: { ok: { size: entry.blob ? entry.blob.size : 0, modified: entry.modified, kind: entry.kind } }, body };
    },
    'file.read': async ({ token, at, len }) => {
      const entry = chosen.get(token);
      if (!entry || !entry.blob) return { json: { err: { tag: 'not-found' } } };
      try {
        return { json: { ok: null }, body: new Uint8Array(await entry.blob.slice(at, at + len).arrayBuffer()) };
      } catch (e) {
        // A picked file changed or moved since it was chosen.
        return { json: { err: { tag: 'io', val: `the browser could not read ${entry.name} again; choose it once more` } } };
      }
    },
    'file.close': ({ token, data, offer }) => {
      const entry = chosen.get(token);
      if (!entry) return { json: { ok: null } };
      entry.blob = new Blob([data], { type: 'application/octet-stream' });
      entry.modified = Date.now();
      // The app goes on while the person decides.
      if (offer) deliver(entry.name, entry.blob);
      return { json: { ok: null } };
    },
    'sql.save': ({ image }) => (d ? kvWrite((s) => s.put(image, sqlKey)) : { json: { err: { tag: 'io', val: 'this browser keeps no storage for this tab' } } }),
    'kv.set': ({ key, value }) => (d ? kvWrite((s) => s.put(value, kvKey(key))) : { json: { err: { tag: 'io', val: 'this browser keeps no storage for this tab' } } }),
    'kv.delete': ({ key }) => (d ? kvWrite((s) => s.delete(kvKey(key))) : { json: { ok: null } }),
    'kv.clear': () => (d ? kvWrite((s) => s.delete(range(storeKey))) : { json: { ok: null } }),
    'shared.code': storeOp(() => shared, SharedFail, (s) => s.code()),
    'shared.create': storeOp(() => shared, SharedFail, (s) => s.create()),
    'shared.join': storeOp(() => shared, SharedFail, (s, { code }) => s.join(code)),
    'shared.leave': storeOp(() => shared, SharedFail, (s) => s.leave()),
    'shared.get': storeOp(() => shared, SharedFail, (s, { key }) => ({ bytes: s.get(key) })),
    'shared.set': storeOp(() => shared, SharedFail, (s, { key, value }) => s.set(key, value)),
    'shared.delete': storeOp(() => shared, SharedFail, (s, { key }) => s.delete(key)),
    'shared.keys': storeOp(() => shared, SharedFail, (s) => s.keys()),
    'shared.sync': storeOp(() => shared, SharedFail, (s) => s.sync()),
    'secret.get': storeOp(() => secrets, SecretFail, (s, { name: n }) => ({ bytes: s.get(n) })),
    'secret.set': storeOp(() => secrets, SecretFail, (s, { name: n, value }) => s.set(n, value)),
    'secret.delete': storeOp(() => secrets, SecretFail, (s, { name: n }) => s.delete(n)),
    'secret.names': storeOp(() => secrets, SecretFail, (s) => s.names()),
    'clipboard.read': async () => {
      try { return { json: { ok: await navigator.clipboard.readText() } }; }
      catch { return { json: { err: { tag: 'platform', val: 'the browser did not let this tab read the clipboard' } } }; }
    },
    'clipboard.write': async ({ text }) => {
      try { await navigator.clipboard.writeText(text); return { json: { ok: null } }; }
      catch {
        // Safari copies only inside the tap itself, and the app's answer to
        // a tap comes a moment later: one Copy button finishes it.
        copyAsk(text);
        return { json: { ok: null } };
      }
    },
    'org.put': teamCall((t, a) => t.put(a.collection, a.id, a.fields)),
    'org.delete': teamCall((t, a) => t.delete(a.collection, a.id)),
    'org.get': teamCall((t, a) => t.get(a.collection, a.id)),
    'org.records': teamCall((t, a) => t.records(a.collection, a.since)),
    'org.sync': teamCall((t) => t.sync()),
    'org.who': teamCall((t) => t.who()),
    'org.members': teamCall((t) => t.members()),
    'org.status': teamCall((t) => t.standing()),
    'open-url': ({ url }) => {
      const opened = window.open(url, '_blank', 'noopener,noreferrer');
      if (!opened) notice(`${name} wants to open ${url}. Your browser held it back.`, false);
      report.opened = (report.opened || []).concat(url);
      return { json: { ok: null } };
    },
  }, (op, e) => { report.bridgeErrors = (report.bridgeErrors || []).concat(`${op}: ${e}`); });

  // ---- frames
  let scratch = null;
  // The worker bumps a shared counter after each frame and the page wakes on
  // it (Atomics.waitAsync), so a frame reaches the canvas as soon as it is
  // painted; the 'frame' message that follows carries only what it was for.
  const signalBuf = new SharedArrayBuffer(8);
  const signal = new Int32Array(signalBuf);
  const blitted = new Map();
  // The window last put on the canvas: another window, or a new frame
  // buffer after a resize, is copied whole, because the canvas and the
  // scratch hold what that one painted.
  let onCanvas = null;
  // A last safety for K-1455 (the root fix is the runtime's: a canvas
  // takes the window it grows into, and a design's bands continue its
  // edges). On a phone the window reaches under the clock and the home
  // bar; an app that paints only inside its safe area leaves those few
  // rows as a canvas's blank white. Those rows, and no others, take the
  // colour of the app's first drawn row when it is one flat colour.
  const blank = (w, y) => {
    const row = y * w.pw * 4;
    for (let i = 0; i < 8; i++) {
      const o = row + Math.floor((i + 0.5) * w.pw / 8) * 4;
      if (scratch[o] !== 255 || scratch[o + 1] !== 255 || scratch[o + 2] !== 255) return false;
    }
    return true;
  };
  // The app's ground at row y: one flat colour across the row, or null
  // when the row has content in it (text, a picture), never stretched.
  const ground = (w, y) => {
    const row = y * w.pw * 4;
    let first = null;
    for (let i = 0; i < 8; i++) {
      const o = row + Math.floor((i + 0.5) * w.pw / 8) * 4;
      const c = [scratch[o], scratch[o + 1], scratch[o + 2]];
      if (!first) first = c;
      else if (Math.abs(c[0] - first[0]) > 6 || Math.abs(c[1] - first[1]) > 6 || Math.abs(c[2] - first[2]) > 6) return null;
    }
    return `rgb(${first[0]},${first[1]},${first[2]})`;
  };
  const bleed = (w, top, bottom) => {
    if (!phoneScreen()) return;
    const s = safeInsets();
    const r = canvas.getBoundingClientRect();
    if (!r.width) return;
    const k = w.pw / r.width;
    // The safe area's rows, and a few more for rounding.
    const reachTop = Math.min(w.ph >> 1, Math.round((Math.max(0, s.top - r.top) + 8) * k));
    const reachBottom = Math.min(w.ph >> 1, Math.round((Math.max(0, r.bottom - (innerHeight - s.bottom)) + 8) * k));
    if (top <= reachTop && blank(w, 0)) {
      let y = 0;
      while (y < reachTop && blank(w, y)) y++;
      const c = y < reachTop && ground(w, y);
      if (c) { ctx2d.fillStyle = c; ctx2d.fillRect(0, 0, w.pw, y); }
    }
    if (bottom >= w.ph - reachBottom && blank(w, w.ph - 1)) {
      let y = w.ph - 1;
      while (y >= w.ph - reachBottom && blank(w, y)) y--;
      const c = y >= w.ph - reachBottom && ground(w, y);
      if (c) { ctx2d.fillStyle = c; ctx2d.fillRect(0, y + 1, w.pw, w.ph - 1 - y); }
    }
  };
  const blit = (id) => {
    const w = windows.get(id);
    if (!w || !scratch) return now();
    // The rows the worker changed since the last blit, taken and reset in
    // one step (app-worker.js packs them top << 16 | bottom).
    const packed = w.rowsCell ? Atomics.exchange(w.rowsCell, 0, 0x7fff0000) : 0xffff;
    let top = (packed >>> 16) & 0x7fff, bottom = Math.min(packed & 0xffff, w.ph);
    if (onCanvas !== w || !w.rowsCell || bottom === 0xffff) { top = 0; bottom = w.ph; onCanvas = w; }
    if (bottom <= top) return now();
    // ImageData cannot wrap shared memory, so one copy out of it: of the
    // changed rows only, and only those rows are put on the canvas.
    const start = top * w.pw * 4, len = (bottom - top) * w.pw * 4;
    scratch.set(new Uint8Array(w.frame, start, len), start);
    ctx2d.putImageData(new ImageData(scratch, w.pw, w.ph), 0, 0, 0, top, w.pw, bottom - top);
    bleed(w, top, bottom);
    report.frames += 1;
    if (report.marks.firstFrame === undefined) { report.marks.firstFrame = performance.now(); opened(); }
    return now();
  };
  // ?probe=1: how many bytes of the canvas differ from the frame the
  // worker painted -- 0 when copying only the changed rows lost none.
  if (params.get('probe') === '1') {
    report.canvasDiffersFromFrame = () => {
      const w = onCanvas;
      if (!w) return null;
      const shown = ctx2d.getImageData(0, 0, w.pw, w.ph).data;
      const frame = new Uint8Array(w.frame);
      let differ = 0;
      for (let i = 0; i < frame.length; i++) if (shown[i] !== frame[i]) differ += 1;
      return differ;
    };
  }
  let seen = 0;
  const listen = () => {
    if (typeof Atomics.waitAsync !== 'function') return;
    const r = Atomics.waitAsync(signal, 0, seen);
    (r.async ? r.value : Promise.resolve()).then(() => {
      const seq = Atomics.load(signal, 0);
      if (seq !== seen) {
        seen = seq;
        blitted.set(seq, blit(String(Atomics.load(signal, 1))));
      }
      listen();
    });
  };
  listen();
  worker.onmessage = ({ data }) => {
    switch (data.t) {
      case 'call':
      case 'more':
        bridge.onMessage(data);
        break;
      case 'window': {
        windows.set(data.id, { ...data, rowsCell: data.rows ? new Int32Array(data.rows) : null });
        current = data.id;
        canvas.width = data.pw;
        canvas.height = data.ph;
        canvas.style.width = `${data.lw}px`;
        canvas.style.height = `${data.lh}px`;
        scratch = new Uint8ClampedArray(data.pw * data.ph * 4);
        if (report.state !== 'app') { show('app'); $('frame').hidden = false; veil(); canvas.focus(); }
        break;
      }
      case 'frame': {
        if (!windows.get(data.id)) break;
        const done = blitted.get(data.seq) ?? blit(data.id);
        blitted.delete(data.seq);
        if (data.inputAt !== undefined) {
          report.latencies.push(done - data.inputAt);
          // The worker's half: input to the frame painted in shared memory.
          (report.paintLatencies = report.paintLatencies || []).push(data.paintedAt - data.inputAt);
        }
        if (data.screen) report.screen = JSON.parse(data.screen);
        if (data.fields) textRects.set(data.id, data.fields);
        break;
      }
      case 'title': document.title = `${data.title} - Krate`; break;
      case 'out': {
        report.out += data.text;
        if (!gui || data.fd === 2) {
          if (term.hidden) { term.hidden = false; if (!gui) show('app'); }
          const span = document.createElement('span');
          if (data.fd === 2) span.className = 'err';
          span.textContent = data.text;
          term.appendChild(span);
          if (report.marks.firstOutput === undefined) { report.marks.firstOutput = performance.now(); opened(); }
        }
        break;
      }
      case 'notice': {
        report.notices.push({ iface: data.iface, fname: data.fname });
        notice(`${name} wanted to use ${whatOf(data.iface)}, which works in Krate on a computer, not in a tab yet.`);
        break;
      }
      case 'audio': audio.onMessage(data); break;
      case 'scene-frame':
      case 'scene-texture':
        if (scenes) scenes.onMessage(data);
        break;
      case 'gpu':
        if (gpu) gpu.onBatch(data.cmds);
        break;
      case 'scene-refused':
        report.sceneRefused = data.why;
        notice(`${name} draws in 3D. ${data.why}`);
        break;
      case 'text-entry': typing(data.on); break;
      case 'pointer-lock': onLockWanted(data.on); break;
      case 'marks': report.workerMarks = data.marks; report.views = data.views; break;
      case 'closed': windows.delete(data.id); break;
      case 'exit':
        report.exit = data.code;
        showSpace();
        if (data.code !== 0 && report.needs3d) {
          // A 3D app that stopped where the browser has no 3D device: said
          // as that, with the way on, never as a bare exit code.
          noGpuHere().then((none) => {
            if (!none) return finish(`${name} stopped (exit ${data.code}).`);
            // The page around it comes back, the empty frame goes, and on
            // Android the same app opens in the Krate app in one tap.
            report.no3d = true;
            immersive();
            finish(no3dWords(name));
            $('frame').hidden = true;
            if (/Android/i.test(navigator.userAgent) && HASH) {
              const a = $('another');
              a.textContent = 'Open in Krate';
              a.href = `intent://${location.host}/run/${HASH}#Intent;scheme=${location.protocol.replace(':', '')};package=tech.krate.player;end`;
              a.hidden = false;
            }
          });
          break;
        }
        finish(data.code === 0 ? `${name} finished.` : `${name} stopped (exit ${data.code}).`);
        break;
      case 'trap':
        report.trap = data.message;
        finish(data.stopped ? data.message : `${name} stopped: ${data.message}`, !data.stopped);
        break;
      default: break;
    }
  };
  worker.onerror = (e) => { report.trap = `worker: ${e.message}`; finish(`${name} stopped: ${e.message}`); };
  function finish(words, crashed) {
    unveil();
    wantLock = false;
    if (document.pointerLockElement) document.exitPointerLock();
    if (report.state !== 'app') show('app');
    $('frame').hidden = !gui || windows.size === 0;
    const ended = $('ended');
    ended.textContent = words;
    ended.hidden = false;
    if (FILE) $('another').hidden = false;
    if (crashed) notice(words);
    worker.terminate();
    audio.close();
    devices.close();
    picked.close();
    media.close();
  }

  // ---- mouse-look (krate:ui/pointer capture, IC-1010): the motion while
  // the pointer is held, in 1/64 pixels, whether it is held, and whether the
  // app wants it (hosts.js reads and takes these).
  const lockMem = new SharedArrayBuffer(16);
  const lock = new Int32Array(lockMem);
  let wantLock = false;
  const tryLock = () => {
    try {
      const p = canvas.requestPointerLock();
      if (p && p.catch) p.catch((e) => { report.lockRefused = String((e && e.message) || e); });
    } catch (e) { report.lockRefused = String((e && e.message) || e); }
  };
  const onLockWanted = (on) => {
    wantLock = on;
    report.lockWanted = on;
    if (on && document.pointerLockElement !== canvas) tryLock();
    if (!on && document.pointerLockElement === canvas) document.exitPointerLock();
  };
  document.addEventListener('pointerlockchange', () => {
    const on = document.pointerLockElement === canvas;
    Atomics.store(lock, 2, on ? 1 : 0);
    report.pointerLocked = on;
    // Given back by the person (Escape, another window): released, as on a
    // computer, until the app captures it again.
    if (!on && wantLock) { wantLock = false; Atomics.store(lock, 3, 0); }
  });

  // ---- input, in logical pixels, to the app's ring
  const mods = (e) => (e.shiftKey ? 1 : 0) | (e.ctrlKey ? 2 : 0) | (e.altKey ? 4 : 0) | (e.metaKey ? 8 : 0);
  const at = (e) => performance.timeOrigin + e.timeStamp;
  const win = () => current;
  // A finger is not a mouse: the Player module maps it as a phone does (a
  // tap presses, a drag scrolls, a canvas follows the finger).
  const touchPhase = { pointerdown: 'start', pointermove: 'move', pointerup: 'end', pointercancel: 'cancel' };
  const touch = (e) => {
    ring.push({ type: 'touch', window: win(), phase: touchPhase[e.type], finger: e.pointerId, x: e.offsetX, y: e.offsetY, at: at(e) });
    // The keyboard comes up only inside the tap itself, so the page raises
    // it here when the finger lifts on a text field.
    if (e.type === 'pointerup') {
      const r = textRects.get(win()) || [];
      for (let i = 0; i + 3 < r.length; i += 4) {
        if (e.offsetX >= r[i] && e.offsetX < r[i] + r[i + 2] && e.offsetY >= r[i + 1] && e.offsetY < r[i + 1] + r[i + 3]) {
          resetIme();
          ime.focus({ preventScroll: true });
          break;
        }
      }
    }
    e.preventDefault();
  };
  // A press held, for a file picker the app asks for while it is down.
  canvas.addEventListener('pointerdown', () => { held += 1; }, true);
  canvas.addEventListener('pointerup', released);
  canvas.addEventListener('pointercancel', () => { onRelease = null; released(); });
  canvas.addEventListener('pointerdown', (e) => {
    if (e.pointerType === 'touch') {
      if (wantsText) $('ime').focus({ preventScroll: true });
      canvas.setPointerCapture(e.pointerId);
      touch(e);
      return;
    }
    // A game that wants mouse-look gets it from this click (a browser locks
    // the pointer only inside one), and still hears the press.
    if (wantLock && document.pointerLockElement !== canvas) tryLock();
    canvas.focus();
    // Not while the pointer is locked: Chromium locks inside the call above
    // and then refuses the capture with an InvalidStateError, which threw out
    // of this handler before the press reached the app -- the click that
    // starts mouse-look was lost (K-1415).
    if (document.pointerLockElement !== canvas) {
      try { canvas.setPointerCapture(e.pointerId); } catch { /* locked meanwhile */ }
    }
    ring.push({ type: 'down', window: win(), x: e.offsetX, y: e.offsetY, button: e.button, mods: mods(e), at: at(e) });
    e.preventDefault();
  });
  canvas.addEventListener('pointerup', (e) => {
    if (e.pointerType === 'touch') return touch(e);
    ring.push({ type: 'up', window: win(), x: e.offsetX, y: e.offsetY, button: e.button, mods: mods(e), at: at(e) });
    // A click on a text field on a computer takes the same route a tap
    // does: the hidden field, where dictation, the emoji picker and an
    // input method put their text. The canvas only hears keys, so text
    // that arrives as an insert reached no field (K-1299).
    if (e.button === 0) {
      const r = textRects.get(win()) || [];
      for (let i = 0; i + 3 < r.length; i += 4) {
        if (e.offsetX >= r[i] && e.offsetX < r[i] + r[i + 2] && e.offsetY >= r[i + 1] && e.offsetY < r[i + 1] + r[i + 3]) {
          resetIme();
          ime.focus({ preventScroll: true });
          break;
        }
      }
    }
  });
  canvas.addEventListener('pointercancel', (e) => { if (e.pointerType === 'touch') touch(e); });
  // A tap on the app while its keyboard is up keeps the keyboard up. The
  // mouse events a phone sends after the finger lifts would focus the
  // canvas, take the focus from the field the keyboard types into, and
  // shut the keyboard in the middle of a word (K-1485).
  let lastTouch = -Infinity;
  canvas.addEventListener('pointerdown', (e) => { if (e.pointerType === 'touch') lastTouch = performance.now(); }, true);
  canvas.addEventListener('mousedown', (e) => {
    if (document.activeElement === ime && performance.now() - lastTouch < 1000) e.preventDefault();
  });
  canvas.addEventListener('pointermove', (e) => {
    if (e.pointerType === 'touch') return touch(e);
    // The mouse's motion adds up for take-motion, held or not, as the WIT
    // says ("how far the mouse moved since the last call"); held for
    // mouse-look the pointer itself is not moving and is not reported.
    Atomics.add(lock, 0, Math.round((e.movementX || 0) * 64));
    Atomics.add(lock, 1, Math.round((e.movementY || 0) * 64));
    if (document.pointerLockElement === canvas) return;
    ring.push({ type: 'move', window: win(), x: e.offsetX, y: e.offsetY });
  });
  canvas.addEventListener('pointerleave', (e) => { if (e.pointerType !== 'touch') ring.push({ type: 'leave', window: win() }); });
  canvas.addEventListener('dragenter', (e) => { if (dragging(e)) { e.preventDefault(); hover(true); } });
  canvas.addEventListener('dragover', (e) => { if (dragging(e)) { e.preventDefault(); e.dataTransfer.dropEffect = 'copy'; } });
  canvas.addEventListener('dragleave', () => hover(false));
  canvas.addEventListener('drop', (e) => {
    if (!dragging(e)) return;
    e.preventDefault();
    over = false;
    // One event per file, in the order the browser gave them.
    for (const file of Array.from(e.dataTransfer.files || [])) {
      if (!dropGrants.allows_drop(file.name)) continue;
      const token = remember(file.name, file, 'drop');
      if (token) ring.push({ type: 'drop', window: win(), name: file.name, token });
    }
  });
  canvas.addEventListener('contextmenu', (e) => { if (matchMedia('(pointer: coarse)').matches) e.preventDefault(); });
  canvas.addEventListener('wheel', (e) => {
    const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? canvas.clientHeight : 1;
    ring.push({ type: 'wheel', window: win(), x: e.offsetX, y: e.offsetY, dx: e.deltaX * unit, dy: e.deltaY * unit, mods: mods(e), at: at(e) });
    e.preventDefault();
  }, { passive: false });
  const key = (pressed) => (e) => {
    if (current === null) return;
    const typed = pressed && e.key.length === 1 && !e.ctrlKey && !e.metaKey ? e.key : undefined;
    ring.push({ type: 'key', window: win(), key: e.key, pressed, mods: mods(e), text: typed, at: at(e) });
    // Keys the app takes stay with the app; the browser's own shortcuts
    // stay the browser's (browserKeepsKey says which).
    if (!browserKeepsKey(e)) e.preventDefault();
  };
  canvas.addEventListener('keydown', key(true));
  canvas.addEventListener('keyup', key(false));
  canvas.addEventListener('paste', (e) => {
    const text = e.clipboardData && e.clipboardData.getData('text/plain');
    if (text) ring.push({ type: 'text', window: win(), text, at: performance.timeOrigin + performance.now() });
    e.preventDefault();
  });
  // A phone's keyboard types into the hidden field; its text goes to the
  // app. One placeholder character stays at the front so Backspace always
  // has something to delete (an empty field sends no event for it).
  //
  // The field keeps what was typed, as a real one does, and after each
  // change the app is sent the difference: Backspaces for what went, then
  // the text that came. So the keyboard sees the word it is working on: a
  // predictive suggestion, an autocorrection, dictation, an emoji, a paste,
  // a word composed in Japanese or on Android's keyboard each reach the
  // app as exactly the change they made. Emptying the field after every
  // key hid the word from the keyboard, and a suggestion tapped after
  // "Hel" typed "HelHello" (K-1485).
  const ime = $('ime');
  const HOLD = ' ';
  // The characters the app has been sent since the field was last emptied.
  let imeSent = [];
  function resetIme() {
    ime.value = HOLD;
    imeSent = [];
    try { ime.setSelectionRange(1, 1); } catch {}
  }
  resetIme();
  const imeSync = (e) => {
    const v = ime.value;
    const held = v.startsWith(HOLD);
    let now = Array.from(held ? v.slice(HOLD.length) : v);
    let back = 0;
    if (held) {
      let same = 0;
      while (same < imeSent.length && same < now.length && imeSent[same] === now[same]) same += 1;
      back = imeSent.length - same;
      now = now.slice(same);
    } else {
      // The placeholder itself went (Backspace at the front): one of the
      // app's own characters goes too.
      back = imeSent.length + 1;
    }
    for (let i = 0; i < back; i += 1) press('Backspace', e);
    // A line break from the keyboard is the Return key; from a paste it is
    // part of the text.
    const lineKey = e && /^insert(LineBreak|Paragraph)$/.test(e.inputType || '');
    const added = now.join('');
    if (lineKey && added.includes('\n')) {
      added.split('\n').forEach((piece, i) => { if (i > 0) press('Enter', e); typed(piece, e); });
      resetIme();
      return;
    }
    typed(added, e);
    imeSent = Array.from(held ? v.slice(HOLD.length) : v);
    if (!held || imeSent.length > 400) {
      // Put the placeholder back (and keep a long field short).
      resetIme();
    }
  };
  // The tap on "Tap to type" is the gesture a phone needs to open its keyboard.
  $('typeKey').addEventListener('click', (e) => {
    e.preventDefault();
    ime.focus({ preventScroll: true });
    setTimeout(typeKey, 400);
  });
  ime.addEventListener('focus', () => setTimeout(typeKey, 400));
  ime.addEventListener('blur', () => setTimeout(typeKey, 100));
  let composing = false;
  const typed = (text, e) => { if (text) ring.push({ type: 'text', window: win(), text, at: at(e) }); };
  const press = (name, e) => {
    ring.push({ type: 'key', window: win(), key: name, pressed: true, mods: 0, at: at(e) });
    ring.push({ type: 'key', window: win(), key: name, pressed: false, mods: 0, at: at(e) });
  };
  // A word being composed goes as it changes too, so the app's field shows
  // it while it is typed, as the marked text of a native field does.
  ime.addEventListener('compositionstart', () => { composing = true; });
  ime.addEventListener('compositionend', (e) => { composing = false; imeSync(e); });
  ime.addEventListener('input', imeSync);
  // Keys sent as keys rather than text: Enter, Tab, arrows, Escape, the
  // keys that move in a line, and a computer's shortcuts (Cmd or Ctrl with a
  // key: select all, copy, cut), so an app's own text field still answers
  // them while the hidden field holds the focus. Typing itself arrives as
  // text, through input.
  const asKey = (e) => /^(Enter|Tab|Escape|Arrow\w+|Home|End|PageUp|PageDown|Delete)$/.test(e.key)
    || ((e.metaKey || e.ctrlKey) && e.key.length === 1 && !/^[vV]$/.test(e.key));
  ime.addEventListener('keydown', (e) => {
    if (composing || e.isComposing || !asKey(e)) return;
    ring.push({ type: 'key', window: win(), key: e.key, pressed: true, mods: mods(e), at: at(e) });
    if (!browserKeepsKey(e)) e.preventDefault();
    // Return ends the line: the next word starts in an empty field.
    if (e.key === 'Enter') resetIme();
  });
  ime.addEventListener('keyup', (e) => {
    if (composing || e.isComposing || !asKey(e)) return;
    ring.push({ type: 'key', window: win(), key: e.key, pressed: false, mods: mods(e), at: at(e) });
  });
  matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => {
    if (!forced) ring.push({ type: 'theme', dark: dark() });
  });
  window.addEventListener('blur', () => ring.push({ type: 'blur' }));
  // The window takes the room the tab has, up to what the app asked for:
  // on a phone, above the keyboard when it is up (the visual viewport).
  const room = () => {
    const stage = $('stage');
    const s = stage.getBoundingClientRect();
    const cs = getComputedStyle(stage);
    const padX = parseFloat(cs.paddingLeft) + parseFloat(cs.paddingRight);
    const padY = parseFloat(cs.paddingTop) + parseFloat(cs.paddingBottom);
    const vv = window.visualViewport;
    const bottom = vv ? Math.min(s.bottom, vv.offsetTop + vv.height) : s.bottom;
    return { width: Math.max(1, Math.floor(s.width - padX)), height: Math.max(1, Math.floor(bottom - s.top - padY)) };
  };
  const resized = () => { immersive(); if (current !== null) ring.push({ type: 'resize', window: win(), ...room(), safe: safeInsets(), fill: phoneScreen() }); };
  window.addEventListener('orientationchange', () => setTimeout(resized, 250));
  new ResizeObserver(resized).observe($('stage'));
  if (window.visualViewport) window.visualViewport.addEventListener('resize', resized);
  $('immersiveMenu').onclick = () => {
    const open = document.body.classList.toggle('peek');
    $('immersiveMenu').setAttribute('aria-expanded', String(open));
    // With the bar out, the button takes the place of the bar's own Krate
    // mark, so it sits in the bar and covers nothing of the app.
    if (open) {
      const mark = document.querySelector('.bar .brand img').getBoundingClientRect();
      document.body.style.setProperty('--peek-x', `${mark.left + mark.width / 2}px`);
      document.body.style.setProperty('--peek-y', `${mark.top + mark.height / 2}px`);
    }
    // iPad and Android can go truly full screen; an iPhone cannot (no
    // Element.requestFullscreen there), so its Add to Home Screen steps
    // are offered: from the home screen it opens with no Safari bars.
    if (!open) return;
    const el = document.documentElement;
    if (el.requestFullscreen && !document.fullscreenElement) el.requestFullscreen({ navigationUI: 'hide' }).catch(() => {});
    else if (!el.requestFullscreen && !standalone() && report.install && $('keep').hidden) {
      // An iPhone: the Keep card, with its Add to Home Screen steps, unless
      // it was answered before.
      let answered = false;
      try { answered = !!localStorage.getItem(keepKey()); } catch { /* offer it */ }
      if (!answered) { report.keep = report.keep || {}; showKeep(); }
    }
  };
  // Closing the app as Krate's own Close does (IC-934). The bar's Close
  // became Get Krate (IC-1016); a tab closes with the tab, and the proofs
  // still close an app through here.
  report.close = () => {
    if (current === null) { worker.terminate(); finish(`${name} closed.`); return; }
    ring.push({ type: 'close', window: win() });
    // An app that does not answer its close is ended, as Krate's own Close
    // ends one (IC-934).
    setTimeout(() => { if (report.exit === undefined && !report.trap) finish(`${name} closed.`); }, 2000);
  };

  // The app's own pictures and files (krate:resources/assets), only for an
  // app that asks for them: read once here, handed over, never fetched.
  const wantsAssets = (meta.imports || []).some((i) => /^krate:resources\/assets(@|$)/.test(i));
  const assets = wantsAssets && bundle ? await assetsOfBundle(bundle).catch(() => null) : null;
  report.marks.workerStarted = performance.now();
  worker.postMessage({
    assets,
    t: 'start',
    playerModule,
    meta,
    modules,
    glue,
    granted,
    kv,
    sqlImage,
    storeKey,
    org: team.mode,
    senses: devices.facts,
    devices: picked.facts,
    // A window app is also told the address it was opened from, as the
    // last line, krate-link=<address>: what it puts in a link to send a
    // friend (with ?arg=... after it, to open straight where they are).
    args: params.getAll('arg').concat(gui && !FILE && !params.getAll('arg').some((l) => l.startsWith('krate-link=')) ? [`krate-link=${location.origin}${location.pathname}`] : []).join('\n'),
    scale: Math.min(4, Math.max(1, window.devicePixelRatio || 1)),
    dark: dark(),
    touch: matchMedia('(pointer: coarse)').matches,
    probe: params.get('probe') === '1',
    profile3d: params.get('profile3d') === '1',
    avail: room(),
    safe: safeInsets(),
    fill: phoneScreen(),
    ring: ringBuf,
    signal: signalBuf,
    bridge: bridgeMem,
    audio: audioMem,
    scene3d: wantsScene ? { ok: sceneFacts.ok, why: sceneFacts.why, memory: sceneMem } : null,
    gpu: wantsGpu ? { facts: gpuFactsHere, memory: gpuMem } : null,
    fs: files ? { memory: files.memory, port: files.port } : null,
    pointerLock: lockMem,
  }, files ? [files.port] : []);
}

function failed(e) {
  report.error = String((e && e.stack) || e);
  refuse('This app did not open', 'Something went wrong in this tab. Reload to try again.', { act: 'home', detail: String((e && e.message) || e) });
}
main().catch(failed);
