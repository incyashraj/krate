#!/usr/bin/env node
// The invite-only cofounders page on krate.tech (cloud/site/invite.js).
//
//   node scripts/cofounders-page.mjs secret            print a new secret (once; keep it private)
//   node scripts/cofounders-page.mjs link <name>       the link to send one person, e.g. "maya"
//   node scripts/cofounders-page.mjs seal <page.html>  encrypt the page into cloud/site/cofounders.sealed.js
//
// The secret is read from COFOUNDERS_SECRET, or from the file named by
// COFOUNDERS_SECRET_FILE. The same secret must be the krate-site Worker's
// (cd cloud/site && npx wrangler secret put COFOUNDERS_SECRET). The page's
// source stays out of this public repository; only the sealed text is
// committed. Turn one link off by adding its name to INVITES_REVOKED in
// cloud/site/wrangler.toml.

import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { inviteFor, seal, unseal } from "../cloud/site/invite.js";

const here = dirname(fileURLToPath(import.meta.url));
const [cmd, arg] = process.argv.slice(2);

function secret() {
  const s = process.env.COFOUNDERS_SECRET
    || (process.env.COFOUNDERS_SECRET_FILE && readFileSync(process.env.COFOUNDERS_SECRET_FILE, "utf8").trim());
  if (!s || s.length < 32) {
    console.error("cofounders-page: set COFOUNDERS_SECRET or COFOUNDERS_SECRET_FILE (a secret from `secret`).");
    process.exit(2);
  }
  return s;
}

if (cmd === "secret") {
  const bytes = crypto.getRandomValues(new Uint8Array(32));
  console.log(Buffer.from(bytes).toString("base64url"));
} else if (cmd === "link" && arg) {
  console.log(`https://krate.tech/cofounders/?i=${await inviteFor(secret(), arg)}`);
} else if (cmd === "seal" && arg) {
  const s = secret();
  const html = readFileSync(arg, "utf8");
  const sealed = await seal(s, html);
  if ((await unseal(s, sealed)) !== html) throw new Error("sealed page does not open again");
  const out = join(here, "..", "cloud", "site", "cofounders.sealed.js");
  writeFileSync(out,
    "// The invite-only cofounders page, encrypted (cloud/site/invite.js).\n" +
    "// Written by scripts/cofounders-page.mjs seal; the page's source is not in this repository.\n" +
    `export const SEALED = ${JSON.stringify(sealed)};\n`);
  console.log(`sealed ${html.length} bytes into ${out}`);
} else {
  console.error("usage: cofounders-page.mjs secret | link <name> | seal <page.html>");
  process.exit(2);
}
