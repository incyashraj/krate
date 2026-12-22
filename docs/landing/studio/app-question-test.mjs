// A question about an app that already exists (K-1509). "How do I share
// this with my sister?" after the first app went straight to a change build:
// the person's build spent, the app rewritten for a question, and no answer.
// Now words that end asking go to the plan step first, told which app exists;
// only its {"reply"} stops the change. make() and the new functions are lifted
// out of the shipped app.js and run against stubs, as plan-reply-test.mjs does.
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";

const app = readFileSync("studio/ui/app.js", "utf8");
function lift(start) {
  const at = app.indexOf(start);
  assert.ok(at >= 0, `${start} is in app.js`);
  const end = app.indexOf("\n}\n", at);
  assert.ok(end > at, `the end of ${start} is found`);
  return app.slice(at, end + 3);
}
const src = [
  "async function make(",
  "function endsAsking(",
  "function aboutTheApp(",
  "async function answerOrChange(",
  "function showAppReply(",
].map(lift).join("\n");

const APP = { path: "/apps/packing.krate", name: "Packing List" };
const REPLY = { reply: "Press Share for a link she can open in any browser, her phone too." };

function world({ answer, fail, app = APP, phase = "done", switchTo } = {}) {
  const els = {};
  const el = (id) => (els[id] ||= { id, value: "", placeholder: "", disabled: false, textContent: "" });
  const S = { id: "s1", title: "Packing List", messages: [], result: app };
  const log = { said: [], builds: [], asked: [], planned: [], shown: [], saved: [], persisted: 0 };
  const state = { session: S, phase, attachments: [], agent: "claude", buildingSession: null, planning: null };
  const deps = {
    $: el, state, tauri: false,
    portNow: () => assert.fail("no port here"),
    refreshAgents: async () => {}, openAiSheet: () => {},
    clip: (s) => s, newSession: () => {}, renderAttachments: () => {}, renderBuilding: () => {},
    say: (who, body, files, extra) => { log.said.push({ who, body, extra }); state.session.messages.push({ who, body }); },
    show: (what) => { state.phase = what; log.shown.push(what); },
    persist: () => { log.persisted += 1; },
    persistSession: (s) => log.saved.push(s),
    currentApp: () => { const r = state.session && state.session.result; return r && r.path ? r : null; },
    buildNow: (request, files, revising) => { log.builds.push({ request, revising }); },
    diagnoseCurrent: () => assert.fail("not a problem report"),
    continuePlanning: () => log.planned.push("continue"),
    startPlanning: (request) => log.planned.push(request),
    ensureUsableAgent: async () => true,
    invoke: async (cmd, args) => {
      if (cmd === "dbg_log") return;
      assert.equal(cmd, "plan_request");
      log.asked.push(args.request);
      if (switchTo) state.session = switchTo;
      if (fail) throw new Error(fail);
      return JSON.stringify(answer);
    },
    clearAnsweredActions: () => {},
    unlockComposer: (p) => { el("prompt").disabled = false; el("prompt").placeholder = p; },
    window: {},
  };
  const names = Object.keys(deps);
  const fns = new Function(...names, `${src}; return { make, endsAsking, aboutTheApp };`)(...names.map((n) => deps[n]));
  return { ...fns, log, state, S, el };
}

// The question gate: a question mark at the end, in any script, past a
// closing quote or a space. Not one in the middle, not none.
{
  const { endsAsking } = world();
  for (const yes of ["how do I share this?", "¿puedo usarla en mi teléfono?", "هل يعمل على الهاتف؟", "手机上能用吗？", 'is it "done"? ', "really?)"]) {
    assert.ok(endsAsking(yes), `asks: ${yes}`);
  }
  for (const no of ["make the title bigger", "what? make it blue", "", "add a camping list."]) {
    assert.ok(!endsAsking(no), `does not ask: ${no}`);
  }
}
console.log("ok  words that end asking are told apart in Latin, Arabic and Chinese script");

// A question with an app on screen: answered, nothing built, the app back on
// screen, the box open for a change.
for (const phase of ["done", "failed"]) {
  const w = world({ answer: REPLY, phase });
  await w.make("how do I share this with my sister?");
  assert.equal(w.log.builds.length, 0, "a question builds nothing");
  assert.equal(w.log.asked.length, 1, "the plan step is asked once");
  assert.match(w.log.asked[0], /"Packing List"/, "the plan step is told which app exists");
  assert.match(w.log.asked[0], /how do I share this with my sister\?$/, "and given the person's words");
  const krate = w.log.said.filter((m) => m.who === "KRATE");
  assert.equal(krate[krate.length - 1].body, REPLY.reply, "the answer is said in the AI's words");
  assert.deepEqual(krate[krate.length - 1].extra.actions, [], "with no button");
  assert.equal(w.state.phase, phase, `what was on screen (${phase}) comes back`);
  assert.equal(w.el("send").disabled, false, "Send works again");
  assert.match(w.el("prompt").placeholder, /change/, "the box asks for a change");
  assert.equal(w.state.planning, null, "no new app is being planned");
}
console.log("ok  a question about the app is answered, builds nothing, and leaves the app on screen");

// A change asked as a question still changes the app, with the person's own
// words (never the framing sent to the plan step).
{
  const w = world({ answer: { plan: "Add a dark mode to Packing List.", points: [] } });
  await w.make("can you add a dark mode?");
  assert.deepEqual(w.log.builds, [{ request: "can you add a dark mode?", revising: true }]);
}
console.log("ok  a change asked as a question is still the change, in the person's words");

// No question mark: straight to the change, no plan call, as before.
{
  const w = world({ answer: REPLY });
  await w.make("make the title bigger");
  assert.equal(w.log.asked.length, 0, "no plan call");
  assert.deepEqual(w.log.builds, [{ request: "make the title bigger", revising: true }]);
}
console.log("ok  a change that does not ask goes straight to the build");

// The plan step failing, or answering an empty reply, is the change it would
// have been: a question never ends in silence.
for (const w of [world({ fail: "the plan step failed" }), world({ answer: { reply: "  " } }), world({ answer: { ask: ["Which list?"] } })]) {
  await w.make("can it remember a camping list too?");
  assert.equal(w.log.builds.length, 1, "it builds the change");
  assert.equal(w.log.builds[0].request, "can it remember a camping list too?");
}
console.log("ok  a failed or empty answer falls back to the change");

// With no app yet, a question is the first message's business: the plan step
// through startPlanning, as K-1502 covers.
{
  const w = world({ answer: REPLY, app: null, phase: "idle" });
  await w.make("how do I build without AI?");
  assert.deepEqual(w.log.planned, ["how do I build without AI?"]);
  assert.equal(w.log.asked.length, 0);
  assert.equal(w.log.builds.length, 0);
}
console.log("ok  with no app yet, a question goes to the first-message plan step");

// The person moved to another session while the AI read the question: the
// answer is kept in the session that asked, and nothing builds anywhere.
{
  const other = { id: "s2", title: "Other", messages: [], result: null };
  const w = world({ answer: REPLY, switchTo: other });
  await w.make("how do I share this with my sister?");
  assert.equal(w.log.builds.length, 0);
  assert.equal(w.S.messages[w.S.messages.length - 1].body, REPLY.reply, "the answer lands where it was asked");
  assert.ok(w.log.saved.includes(w.S), "and that session is saved");
  assert.equal(other.messages.length, 0, "the session on screen gets nothing");
}
console.log("ok  an answer that arrives after the person moved on is kept where it was asked");
