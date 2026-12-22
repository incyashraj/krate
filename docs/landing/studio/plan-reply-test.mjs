// The plan step's fourth answer (K-1502). Words that ask for no app -- a
// question about Krate, a greeting, "start the design" -- used to go through
// the plan questions into a build that nobody asked for, judged "not what
// was asked" and spending the person's free app. `krate plan` now answers
// them with {"reply": "..."}; Studio says the reply and builds nothing.
// The plan step is executed here, lifted out of the shipped app.js, against
// stubs, the same way plan-cannot-test.mjs checks the refusal.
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
  "function showReply(",
  "function cannotMessage(",
  "function showCannot(",
  "function planMessage(",
  "function planAnsweredAway(",
  "async function runPlanInner(",
].map(lift).join("\n");

const REPLY = {
  reply: "Krate makes the app for you with an AI, so there is nothing to code. What would you like to make?",
  shape: "none",
};

function world(mode, answer, planning) {
  const els = {};
  const el = (id) => (els[id] ||= { id, value: "", placeholder: "", disabled: true, textContent: "", focus() {} });
  const S = { id: "s1", title: "How to build without AI?", messages: [] };
  const log = { said: [], built: 0, submitted: [], shown: [], persisted: 0, saved: [], idle: [] };
  const state = {
    session: S,
    planning: planning || { request: "How to build without AI?", files: [], qa: [], rounds: 0 },
    agent: "claude",
  };
  const deps = {
    $: el, state,
    ensureUsableAgent: async () => {},
    invoke: async () => JSON.stringify(answer),
    planContext: () => state.planning.request,
    say: (who, body, files, extra) => { log.said.push({ who, body, extra }); S.messages.push({ who, body }); },
    showPlanning: () => log.shown.push("planning"),
    finishPlanningAndBuild: () => { log.built += 1; },
    composerMode: () => mode,
    clearAnsweredActions: () => {},
    capWords: (c) => c,
    persist: () => { log.persisted += 1; },
    persistSession: (s) => log.saved.push(s),
    setIdleNote: (n) => log.idle.push(n),
    show: (what) => log.shown.push(what),
    unlockComposer: (p) => { el("prompt").disabled = false; el("prompt").placeholder = p; },
    submitInSession: () => log.submitted.push(el("prompt").value),
    wallActions: () => [], resumeWhenKeyed: () => {}, runPlan: () => {},
    looksLikeAQuestion: () => false, plainWords: (e) => String(e),
    window: {},
  };
  const names = Object.keys(deps);
  const fns = new Function(...names, `${src}; return { runPlanInner, planAnsweredAway };`)(...names.map((n) => deps[n]));
  return { ...fns, log, state, S, el };
}

// A first message that asks for no app: answered, nothing built, the box free.
for (const mode of ["plan", "build"]) {
  const w = world(mode, REPLY);
  await w.runPlanInner();
  assert.equal(w.log.built, 0, `${mode} mode: a reply starts no build`);
  const said = w.log.said.filter((m) => m.who === "KRATE");
  assert.equal(said.length, 1, `${mode} mode: one answer is said`);
  assert.equal(said[0].body, REPLY.reply, "the reply is said in the AI's own words");
  assert.deepEqual(said[0].extra.actions, [], "no Build it, and no other button");
  assert.equal(w.state.planning, null, "nothing is left waiting to be built");
  assert.equal(w.el("send").disabled, false, "Send works again");
  assert.equal(w.el("prompt").disabled, false, "the box is free to type in");
  assert.match(w.el("prompt").placeholder, /app to make/, "the box asks for an app");
  assert.ok(w.log.shown.includes("idle"), "the stage leaves the planning card");
  assert.ok(w.log.persisted > 0, "the answer is kept with the session");
}
console.log("ok  words that ask for no app get an answer, with no Build it, and nothing is built (Plan and Build mode)");

// A reply after one round of questions (the person's answer turned out not
// to name an app either) is said the same way.
{
  const planning = {
    request: "start the design",
    files: [], rounds: 1,
    qa: [{ q: "What should it do?", a: "start" }],
  };
  const w = world("build", REPLY, planning);
  await w.runPlanInner();
  assert.equal(w.log.built, 0, "a reply on the second round starts no build either");
  assert.equal(w.state.planning, null);
}
console.log("ok  a reply after the questions builds nothing too");

// Answered while the person was in another session: written there, and no
// plan kept to resume (which would bring Build it back on reopening).
{
  const w = world("plan", REPLY);
  const P = { request: "How to build without AI?", rounds: 0 };
  w.S.planningSaved = { request: "How to build without AI?" };
  w.planAnsweredAway(w.S, P, REPLY, null);
  const last = w.S.messages[w.S.messages.length - 1];
  assert.equal(last.who, "KRATE");
  assert.equal(last.body, REPLY.reply);
  assert.notEqual(last.kind, "ask", "not recorded as a question, so reopening adds no Build it");
  assert.equal(w.S.planningSaved, null, "nothing waits to be built in that session");
  assert.equal(w.log.built, 0);
  assert.ok(w.log.saved.includes(w.S), "that session is saved with the answer");
}
console.log("ok  a reply that lands in another session is kept there, with no Build it to come back");

// The other arms are unchanged: a refusal is still a refusal, a plan a plan,
// and an answer with a reply AND a refusal is read as the refusal (the
// stronger statement: Krate cannot make it).
{
  const w = world("plan", { cannot: "Krate cannot build that: it would need a GPU compute shader." });
  await w.runPlanInner();
  assert.match(w.log.said.find((m) => m.who === "KRATE").body, /GPU compute shader/);
  const b = world("build", { plan: "A habit tracker.", points: [], name: "Habits" });
  await b.runPlanInner();
  assert.equal(b.log.built, 1, "Build mode still builds a plan straight away");
  const both = world("build", { cannot: "Krate cannot build that: it would read other apps' windows.", reply: "Hi!" });
  await both.runPlanInner();
  assert.match(both.log.said.find((m) => m.who === "KRATE").body, /Krate cannot build that/);
  assert.equal(both.log.built, 0);
}
console.log("ok  a refusal and a plan are read as before");

// An empty reply is no answer: it must not leave the person with a blank
// message and nothing else. It falls through to the plan or the questions.
{
  const w = world("build", { reply: "", plan: "A habit tracker.", points: [], name: "Habits" });
  await w.runPlanInner();
  assert.equal(w.log.built, 1, "an empty reply is ignored and the plan is used");
}
console.log("ok  an empty reply is not said");
