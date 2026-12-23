// A failed build's Details says what happened and how far it got (K-962).
//
// The failure card says "Details shows how far it got", and Details said
// "Details appear once the app is built": the engine's logs were deleted on
// every ending and the session kept only the words to retry. This runs the
// SHIPPED failBuild, paintFailed, finishBuild, fillDetails and the session
// reopen branch out of studio/ui/app.js, against a stand-in DOM, with the
// engine output of a real failure shape, and checks:
//
//   - after a failure Details has the sentence, the step it reached, its
//     last steps and the engine's last lines, cleaned (no colour codes, no
//     timestamps, no compiler progress or source carets, home as ~);
//   - on a computer the kept log is asked for and offered as a file;
//   - the reason survives the session file (a restart), and the reopened
//     card says it again with Try again, not "interrupted";
//   - a tab (the web Studio, same code) shows the lines it heard and the
//     build service's sentence, offers no file, and the bridge answers
//     failed_log;
//   - a tab gets the build service's own last readable lines through the
//     bridge's watchJob, not only the ones its polls caught (K-1535);
//   - the conversation's failure line never points at Details, which a
//     phone's Chat screen does not have, and offers Try again (K-1536);
//   - a build that then works clears the reason.
//
//   node docs/landing/studio/failure-details-test.mjs
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import vm from "node:vm";

const app = readFileSync("studio/ui/app.js", "utf8");
const bridge = readFileSync("docs/landing/studio/bridge.js", "utf8");

function topFn(name) {
  const m = new RegExp(`\\n(async )?function ${name}\\(`).exec(app);
  assert.ok(m, `${name} is in app.js`);
  const end = app.indexOf("\n}\n", m.index + 1);
  return app.slice(m.index, end + 3);
}
function between(from, to) {
  const a = app.indexOf(from);
  assert.ok(a >= 0, `${from} is in app.js`);
  const b = app.indexOf(to, a + from.length);
  assert.ok(b > a, `${to} follows ${from}`);
  return app.slice(a, b);
}

/* ---- a stand-in DOM -------------------------------------------------- */
function Node() {}
function element(tag) {
  const el = {
    tagName: String(tag).toUpperCase(), children: [], parent: null, listeners: {}, attrs: {},
    className: "", type: "", title: "", _text: "", open: false,
    get textContent() { return this._text + this.children.map((c) => c.textContent).join(""); },
    set textContent(v) { this._text = String(v); this.children = []; },
    get lastChild() { return this.children[this.children.length - 1] || null; },
    set innerHTML(v) { this._text = String(v); this.children = []; },
    appendChild(c) { c.parent = this; this.children.push(c); return c; },
    replaceChildren() { this.children = []; this._text = ""; },
    setAttribute(k, v) { this.attrs[k] = String(v); },
    addEventListener(k, fn) { this.listeners[k] = fn; },
    click() { return this.listeners.click && this.listeners.click(); },
    classList: null,
    all(pred) { const out = []; const walk = (n) => n.children.forEach((c) => { if (pred(c)) out.push(c); walk(c); }); walk(this); return out; },
  };
  const set = new Set();
  el.classList = {
    add: (c) => set.add(c), remove: (c) => set.delete(c), contains: (c) => set.has(c),
    toggle: (c, on) => { const v = on === undefined ? !set.has(c) : Boolean(on); if (v) set.add(c); else set.delete(c); return v; },
  };
  Object.setPrototypeOf(el, Node.prototype);
  return el;
}
const texts = (root) => root.all(() => true).map((n) => n._text).filter(Boolean);
const button = (root, text) => root.all((n) => n.tagName === "BUTTON" && n.textContent === text)[0];

/* ---- the shipped code, in one context ------------------------------- */
const CODE = [
  between("const STAGES = [", "\nconst state = {"),
  between("/* ---- why a build failed, kept on the session (K-962)", "/// The raw engine tail is evidence"),
  topFn("setFailRaw"),
  topFn("failBuild"),
  topFn("paintFailed"),
  topFn("finishBuild"),
  topFn("failureDetails"),
  topFn("fillDetails"),
  // The reopen branch of openSession, as a function of the session.
  "function reopen(s, msgs) { if (false) {\n" +
    between("  } else if (s.failedRequest || msgs.some((m) => m.who === \"YOU\")) {", "\n  showView(\"session\");") +
    "}",
  "globalThis.api = { meaningfulTail, failBuild, finishBuild, fillDetails, reopen };",
].join("\n");

function studio({ tauri = true, logPath = "/Users/someone/.krate/studio/logs/1-2-failed.log" } = {}) {
  const ids = {};
  const $ = (id) => (ids[id] ||= element("div"));
  const calls = [];
  const saved = [];
  const retried = [];
  const shown = [];
  const ctx = {
    console, Date, Math, Number, String, Array, Object, JSON, Promise, Node, setTimeout,
    clearInterval: () => {},
    document: { createElement: element, querySelectorAll: () => [] },
    navigator: {},
    $,
    tauri: tauri ? {} : null,
    state: { session: null, buildingSession: null, buildSettled: false, stageIndex: -1, builds: new Map() },
    panel: { pane: "preview" },
    clip: (t, n) => Array.from(String(t == null ? "" : t)).slice(0, n).join(""),
    clearProgress: () => {},
    settleChipBad: () => {},
    settleChipOk: () => {},
    settleResultIcon: () => {},
    countMake: () => {},
    changeNotApplied: () => false,
    fillDone: () => {},
    setRevisePlaceholders: () => {},
    sayTo: (s, who, body) => s && s.messages.push({ who, body }),
    persistSession: (s) => { saved.push(JSON.parse(JSON.stringify(s))); },
    unlockComposer: () => {},
    showFailReporting: () => {},
    show: (name) => shown.push(name),
    setPane: (name) => { ctx.panel.pane = name; },
    fillPane: () => {},
    retryFailed: (again) => retried.push(again),
    toastish: () => {},
    plainWords: (e) => String(e && e.message ? e.message : e),
    buildRecord: (id) => ctx.state.builds.get(id) || null,
    invoke: async (cmd, args) => {
      calls.push([cmd, args]);
      if (cmd === "failed_log") return logPath;
      if (cmd === "app_info") throw new Error("not in this test");
      return null;
    },
  };
  vm.createContext(ctx);
  vm.runInContext(CODE, ctx);
  return { ctx, ids, calls, saved, retried, shown, ...ctx.api };
}
// Arrays made inside the context have its own prototypes; compare as data.
const plain = (v) => JSON.parse(JSON.stringify(v));
const settle = async () => { for (let i = 0; i < 10; i++) await new Promise((r) => setTimeout(r, 0)); };

// What a desktop build's stderr looks like when it fails at the compile:
// colour codes, a timestamp, cargo's progress, rustc's carets, a path in
// the person's home, and the engine's closing line.
const STDERR = [
  "\x1b[1m\x1b[32m==> reading Krate's API\x1b[0m",
  "2026-12-23T10:41:07.512Z writing src/lib.rs",
  "   Compiling checklist v0.1.0 (/Users/someone/.krate/studio/builds/s-1/checklist)",
  "\x1b[0m\x1b[1m\x1b[38;5;9merror[E0425]\x1b[0m: cannot find value `undefined_thing` in this scope",
  " --> src/lib.rs:3:18",
  "  |",
  "3 | fn zz() -> u32 { undefined_thing + 1 }",
  "  |                  ^^^^^^^^^^^^^^^ not found in this scope",
  "",
  "[10:41:30] error: could not compile `checklist` (lib) due to 1 previous error",
  "error: the app could not be built. Workspace: /Users/someone/.krate/studio/builds/s-1",
].join("\n");

/* ---- 1. a desktop build fails: Details says why, and how far ------- */
{
  const s = studio();
  const session = { id: "s-1", title: "Checklist", messages: [{ who: "YOU", body: "a checklist" }] };
  s.ctx.state.session = session;
  s.ctx.state.buildingSession = session;
  s.ctx.state.builds.set("s-1", {
    lines: STDERR.split("\n"),
    steps: ["reading Krate's API", "writing src/lib.rs", "writing src/lib.rs", "checking it builds"],
    stageIndex: 1,
  });
  s.failBuild("The generated code did not compile. Press Details for the compiler output.", "a checklist", STDERR);
  s.ctx.state.buildingSession = null;
  await settle();

  const f = session.failure;
  assert.ok(f, "the session keeps why it failed");
  assert.equal(f.why, "The generated code did not compile. Press Details for the compiler output.");
  assert.equal(f.stage, 2, "it reached step 2, writing the code");
  assert.deepEqual(plain(f.steps), ["reading Krate's API", "writing src/lib.rs", "checking it builds"], "its last steps, once each");
  const tail = f.tail.join("\n");
  assert.ok(!/\x1b/.test(tail), "no colour codes");
  assert.ok(!/2026-12-23T|\[10:41:30\]/.test(tail), "no timestamps");
  assert.ok(!/Compiling checklist|^\s*\||\^\^\^|-->/m.test(tail), "no compiler progress, source excerpts or carets");
  assert.ok(!/\/Users\/someone/.test(tail), "the home folder reads as ~");
  assert.match(tail, /error\[E0425\]: cannot find value `undefined_thing`/, "the compiler's own error is kept");
  assert.match(tail, /error: the app could not be built\. Workspace: ~\/\.krate/, "and the engine's last word");
  assert.ok(f.tail.length <= 12, "short");
  assert.deepEqual(s.calls.filter(([c]) => c === "failed_log").length, 1, "the kept log is asked for once");
  assert.equal(f.log, "/Users/someone/.krate/studio/logs/1-2-failed.log", "and remembered");
  assert.ok(s.saved.at(-1).failure && s.saved.at(-1).failure.log, "and saved with the log path");

  // The conversation says it without sending anyone to Details (K-1536): on
  // a phone the Chat screen has no Details, and the line is read back on any
  // screen. It offers the Try again on the receipt above it instead.
  const line = session.messages.at(-1);
  assert.equal(line.kind, "fail", "the chat line is the failure");
  assert.equal(line.body, "That build didn't come together. The generated code did not compile. Press Try again for another go, or say it another way.",
    `the chat line says what happened and offers the fix:\n${line.body}`);
  assert.ok(!/details/i.test(line.body), "and does not point at Details");

  // The card's fold shows the same cleaned lines, not a raw 400 characters.
  assert.equal(s.ids.failRaw.textContent, tail, "the card's fold is the cleaned tail");

  await s.fillDetails(null);
  const host = s.ids.detailsHost;
  const words = texts(host);
  assert.ok(!words.some((t) => /Details appear once the app is built/.test(t)), "Details is not the empty line");
  assert.ok(!words.some((t) => /Press Details/.test(t)), "Details does not send the person to Details");
  for (const want of ["What happened", "Why", "The generated code did not compile.", "How far it got", "It got to step 2 of 4: writing the code.", "Last steps", "checking it builds", "The last thing the engine said"]) {
    assert.ok(words.includes(want), `Details shows: ${want}\n${words.join("\n")}`);
  }
  assert.ok(words.includes(tail), "and the engine's last lines");
  const full = button(host, "Show the full log");
  assert.ok(full, "the whole log is one click away");
  full.click();
  await settle();
  assert.deepEqual(plain(s.calls.at(-1)), ["reveal", { path: f.log }], "and that click shows the kept file");
  const again = button(host, "Try again");
  assert.ok(again, "Details offers Try again");
  s.ctx.state.lastFailed = "a checklist";
  again.click();
  assert.deepEqual(s.retried, ["a checklist"], "which retries the same request");
  console.log("ok  a failed build's Details says why, how far it got, and the last lines, cleaned");

  /* ---- 2. after a restart: the session file still says why ---------- */
  const fromDisk = JSON.parse(JSON.stringify(s.saved.at(-1)));
  const r = studio();
  r.ctx.state.session = fromDisk;
  r.reopen(fromDisk, fromDisk.messages);
  assert.equal(r.ids.failTitle.textContent, "That one didn't come together.", "the reopened card is the failure card");
  assert.equal(r.ids.failWhy.textContent, f.why, "with the reason, not \"nothing was lost\"");
  assert.equal(r.ids.retryBtn.textContent, "Try again");
  assert.equal(r.ids.failRaw.textContent, tail, "and the engine's last lines in its fold");
  await r.fillDetails(null);
  const again2 = texts(r.ids.detailsHost);
  assert.ok(again2.includes("It got to step 2 of 4: writing the code.") && again2.includes("The generated code did not compile."), "Details after a restart says the same");
  assert.ok(button(r.ids.detailsHost, "Show the full log"), "and still offers the log");
  console.log("ok  the reason survives a restart, on the card and in Details");

  /* ---- 3. the next build works: nothing left to explain ------------- */
  const w = studio();
  const live = JSON.parse(JSON.stringify(fromDisk));
  w.ctx.state.session = live;
  w.ctx.state.buildingSession = live;
  w.finishBuild({ path: "/x/checklist.krate", name: "checklist.krate", size: "120 KB" });
  assert.equal(live.failure, undefined, "a build that worked clears the reason");
  assert.equal(w.saved.at(-1).failure, undefined, "on disk too");
  console.log("ok  a build that works clears the old reason");

  /* ---- 4. a stop is the person's choice, not a failure to explain --- */
  const st = studio();
  const stopped = JSON.parse(JSON.stringify(fromDisk));
  st.ctx.state.session = stopped;
  st.ctx.state.buildingSession = stopped;
  st.failBuild("stopped", "a checklist");
  assert.equal(stopped.failure, undefined, "Stop leaves no reason behind");
  console.log("ok  Stop leaves no failure in Details");
}

/* ---- 5. a failed change keeps the app's facts under the reason ------- */
{
  const s = studio();
  const session = { id: "s-2", title: "Timer", messages: [], result: { path: "/x/timer.krate", name: "timer.krate" } };
  s.ctx.state.session = session;
  s.ctx.state.buildingSession = session;
  s.ctx.state.builds.set("s-2", { lines: ["writing src/lib.rs"], steps: ["writing src/lib.rs"], stageIndex: 2 });
  s.failBuild("The agent ran out of time. Details shows how far it got; a retry resumes from the code already written.", "make it blue", "timed out after 20 minutes");
  s.ctx.state.buildingSession = null;
  await settle();
  await s.fillDetails(session.result);
  const kids = s.ids.detailsHost.children;
  assert.ok(kids.length >= 2, "the reason, then the app");
  assert.ok(texts(kids[0]).includes("It got to step 3 of 4: testing it."), "a timed-out change says how far it got");
  assert.ok(texts(kids[0]).includes("The agent ran out of time. A retry resumes from the code already written."), "in its own words, minus the pointer to Details");
  assert.ok(texts(kids[1]).includes("Details"), "and the app it changes is still described below");
  assert.equal(session.messages.at(-1).body, "That build didn't come together. The agent ran out of time. A retry resumes from the code already written.",
    "a sentence that already offers the retry keeps it, without the Details part");
  console.log("ok  a failed change shows the reason above the app it was changing");
}

/* ---- 6. the web Studio: the same code, the lines the tab heard ------- */
{
  const s = studio({ tauri: false });
  const session = { id: "w-1", title: "Budget", messages: [] };
  s.ctx.state.session = session;
  s.ctx.state.buildingSession = session;
  // What a tab hears: the build service's job.line, one sentence a poll.
  s.ctx.state.builds.set("w-1", {
    lines: ["reading Krate's API", "writing the budget screen", "testing it"],
    steps: ["reading Krate's API", "writing the budget screen", "testing it"],
    stageIndex: 2,
  });
  const err = new Error("The model tried and did not get there. A smaller ask usually works.");
  s.failBuild(err.message, "a budget app", err);
  s.ctx.state.buildingSession = null;
  await settle();
  assert.equal(s.calls.filter(([c]) => c === "failed_log").length, 0, "a tab has no file to ask for");
  assert.deepEqual(plain(session.failure.tail), [
    "reading Krate's API", "writing the budget screen", "testing it",
    "The model tried and did not get there. A smaller ask usually works.",
  ], "the lines the tab heard, then the service's sentence");
  await s.fillDetails(null);
  const words = texts(s.ids.detailsHost);
  assert.ok(words.includes("It got to step 3 of 4: testing it."), "Details says how far it got in a tab too");
  assert.ok(!button(s.ids.detailsHost, "Show the full log"), "and offers no file it does not have");
  assert.ok(button(s.ids.detailsHost, "Copy"), "but the lines can be copied");
  // The bridge answers the command, so the UI's ask never hits "needs the app".
  const at = bridge.indexOf("const COMMANDS = {");
  assert.ok(/\n  async failed_log\(\) \{ return null; \},/.test(bridge.slice(at)), "the bridge answers failed_log");
  console.log("ok  the web Studio's Details says why with the same code");
}

/* ---- 7. the web Studio: the service's own last lines (K-1535) -------- */
{
  // The bridge's shipped watchJob, polling a build service whose build
  // failed. The tab heard two of its lines; the service kept the rest.
  const m = /\nfunction watchJob\(/.exec(bridge);
  assert.ok(m, "watchJob is in bridge.js");
  const src = bridge.slice(m.index, bridge.indexOf("\n}\n", m.index) + 3);
  const KEPT = [
    "reading what krate can do",
    "writing src/main.rs",
    "checking it builds",
    "error[E0308]: mismatched types",
    "fixing the type of total",
    "the app did not pass check-app within 3 rounds",
  ];
  const SAID = "That one did not come together in the time we allow. A smaller first version usually does -- you can add to it afterwards.";
  const polls = [
    { state: "working", line: "reading what krate can do" },
    { state: "working", line: "checking it builds" },
    { state: "failed", line: "the app did not pass check-app within 3 rounds", error: SAID, tail: KEPT },
  ];
  const heard = [];
  const timers = [];
  const ctx = {
    bridge: {}, console, Promise, Error, Array, Date,
    rememberRunningJob: () => {}, forgetRunningJob: () => {},
    builder: async () => polls.shift(),
    isFinalPollError: () => false, withStatus: (e) => e, goSignIn: () => {},
    POLL_GIVE_UP_MS: 60000, TOKEN_KEY: "k", localStorage: { removeItem() {} },
    resultFromJob: () => null, saveResultToSession: () => {},
    setInterval: (fn) => { timers.push(fn); return timers.length; },
    clearInterval: () => { timers.length = 0; },
    window: { onEngineLine: (l) => heard.push(l) },
  };
  vm.createContext(ctx);
  vm.runInContext(`${src}; globalThis.watchJob = watchJob;`, ctx);
  const watching = ctx.watchJob("job-1", "a tip splitter", "w-2");
  for (let i = 0; i < 5 && timers.length; i++) { await settle(); if (timers[0]) await timers[0](); }
  const err = await watching.then(() => null, (e) => e);
  assert.ok(err, "a failed build rejects");
  assert.equal(err.message, SAID, "with the service's sentence");
  assert.ok(Array.isArray(err.tail), "the rejected error carries the service's lines (err.tail)");
  assert.deepEqual(plain(err.tail), KEPT, "and they are the lines the service kept");
  assert.ok(heard.length < KEPT.length, `the tab heard only ${heard.length} of them`);

  // The same error, through Studio's own failBuild: Details gets them all.
  const s = studio({ tauri: false });
  const session = { id: "w-2", title: "Tip splitter", messages: [] };
  s.ctx.state.session = session;
  s.ctx.state.buildingSession = session;
  s.ctx.state.builds.set("w-2", { lines: heard.slice(), steps: ["checking it builds"], stageIndex: 2 });
  s.failBuild(err.message, "a tip splitter", err);
  s.ctx.state.buildingSession = null;
  await settle();
  assert.deepEqual(plain(session.failure.tail), [...KEPT, SAID], "Details has every line the service kept, then its sentence");
  await s.fillDetails(null);
  const words = texts(s.ids.detailsHost);
  assert.ok(words.includes([...KEPT, SAID].join("\n")), `Details shows them:\n${words.join("\n")}`);

  // An older service sends no tail: the lines the tab heard, as before.
  const o = studio({ tauri: false });
  const old = { id: "w-3", title: "Tip splitter", messages: [] };
  o.ctx.state.session = old;
  o.ctx.state.buildingSession = old;
  o.ctx.state.builds.set("w-3", { lines: heard.slice(), steps: [], stageIndex: 2 });
  o.failBuild(SAID, "a tip splitter", new Error(SAID));
  assert.deepEqual(plain(old.failure.tail), [...heard, SAID], "without a tail it falls back to what the tab heard");
  console.log("ok  the web Studio's Details has the build service's last lines, not only what the tab heard");
}

/* ---- 8. the cleaner on its own -------------------------------------- */
{
  const { meaningfulTail } = studio();
  assert.deepEqual(plain(meaningfulTail("a\r50%\r100% done\n\n\nb\nb\n{\"type\":\"x\"}\nthread 'main' panicked at src/x.rs:1:1\n   0: 0xdeadbeef\nc")), ["100% done", "b", "c"],
    "carriage-return progress keeps its last state; blanks, repeats, JSON and stack frames go");
  assert.deepEqual(plain(meaningfulTail("C:\\Users\\Someone\\.krate\\x failed")), ["~\\.krate\\x failed"], "a Windows home reads as ~");
  assert.equal(meaningfulTail(Array.from({ length: 40 }, (_, i) => `line ${i}`).join("\n")).length, 12, "twelve lines at most");
  console.log("ok  the engine's lines are cleaned before a person reads them");
}
