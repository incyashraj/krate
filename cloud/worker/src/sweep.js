// A one-time pass over every key under a prefix, a page a run.
//
// For moving data written the old way into the new one (K-1537's case
// words, K-1543's GitHub index and Apple tokens): each run reads one page,
// remembers where it stopped under `sweep:<name>`, and once the listing is
// complete marks itself done, so every later run costs one KV read and no
// listing at all.

/// Visit one page of keys under `prefix`. Answers {done, visited}.
export async function sweepPage(env, name, prefix, page, visit) {
  const mark = `sweep:${name}`;
  let state = null;
  try {
    state = JSON.parse((await env.APPS.get(mark)) || "null");
  } catch (_) {
    state = null;
  }
  if (state && state.done) return { done: true, visited: 0 };
  const listing = await env.APPS.list({ prefix, limit: page, cursor: (state && state.cursor) || undefined });
  let visited = 0;
  for (const key of listing.keys || []) {
    await visit(key);
    visited += 1;
  }
  const done = Boolean(listing.list_complete || !listing.cursor);
  await env.APPS.put(mark, JSON.stringify(done ? { done: true, at: Date.now() } : { cursor: listing.cursor }));
  return { done, visited };
}
