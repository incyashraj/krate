/* What the case record keeps as the reason a build failed (K-1500).
 *
 * All eight AI failures in the hub's case records said only "error: author
 * command failed": the builder kept the LAST line, and the engine's wrapper
 * always comes last. The cause, printed just above it, was lost.
 *
 *   node cloud/builder/test/failure-reason.test.mjs
 */
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";

const src = readFileSync("cloud/builder/src/server.js", "utf8");
const m = /function failureReason\(tail\)\s*\{/.exec(src);
assert.ok(m, "failureReason exists in the builder");
let depth = 0, body = "";
for (let i = m.index + m[0].length - 1; i < src.length; i++) {
  if (src[i] === "{") depth++;
  else if (src[i] === "}" && --depth === 0) { body = src.slice(m.index, i + 1); break; }
}
const failureReason = new Function(`${body}; return failureReason;`)();

// The shape a real failed build's tail has: cargo noise, the author-agent's
// own error, then the wrapper.
assert.equal(
  failureReason("   Compiling app v0.1.0\nwarning: unused variable\nerror: the app did not pass check-app within 40 rounds\nerror: author command failed\n"),
  "error: the app did not pass check-app within 40 rounds",
);
assert.equal(
  failureReason("error: Anthropic is rate limiting this key right now.\n\nerror: author command failed:\n"),
  "error: Anthropic is rate limiting this key right now.",
);
// Nothing better than the wrapper: keep it rather than nothing.
assert.equal(failureReason("error: author command failed\n"), "error: author command failed");
// A failure that is not the wrapper is kept as it is.
assert.equal(failureReason("foo\nError: Krate cannot build that: x\n"), "Error: Krate cannot build that: x");
assert.equal(failureReason(""), "");
console.log("failure-reason: ok");
