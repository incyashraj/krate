// What a build case keeps of the person's words, and for how long.
//
// The privacy page promises a build's record for 30 days, then only that it
// happened, whose, when and how it went. A case record (index.js, the
// funded-case ledger) stays for good, because the free-app count is a count
// of records, so anything typed lives apart from it, in keys KV deletes 30
// days after the case opened, under the account only:
//
//   casereq:acct:<userId>:<caseId>        what the person asked for (K-1537)
//   casenote:acct:<userId>:<caseId>:<n>   why attempt n went as it did (K-1551)
//
// An attempt's note comes from the builder (its verdict or failure reason,
// up to 200 characters) and can repeat the request: "does not serve the
// request: a packing list for ...". The hub's own notes are fixed words
// about where a case came from, and stay on the record.

export const CASE_WORDS_DAYS = 30;

/// The notes the hub itself writes on a case it mints.
export const HUB_NOTES = new Set(["migrated from the counter", "made offline, mirrored later"]);

/// A note that came from outside the hub, so it may hold the person's words.
export const isWireNote = (note) => Boolean(note) && !HUB_NOTES.has(String(note));

/// When a case's words go, in KV's seconds; null once that has passed (KV
/// refuses an expiry less than a minute away).
export function caseWordsExpiry(record) {
  const opened = Date.parse((record && record.opened) || "");
  if (!Number.isFinite(opened)) return null;
  const until = Math.floor(opened / 1000) + CASE_WORDS_DAYS * 24 * 3600;
  return until > Math.floor(Date.now() / 1000) + 60 ? until : null;
}
