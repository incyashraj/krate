/* The proof that THIS browser started a sign-in (K-909).
 *
 * A finished sign-in is a session handed to /login/done in the URL
 * fragment. Nothing used to tie it to the browser that asked, so a link
 * carrying somebody else's finished sign-in -- an attacker's own, started
 * and completed on their own machine -- signed the visitor into the
 * attacker's account, and whatever they then made landed where the
 * attacker could read it.
 *
 * So every door that starts a sign-in (the /login page, the /make sheet)
 * asks for a nonce here first. It is kept in this origin's storage, sent to
 * the hub, carried through GitHub, Google or the email link untouched, and
 * handed back beside the session. /login/done takes the session only when
 * the nonce is one this browser is holding, and uses it up.
 *
 * localStorage rather than sessionStorage because an email link opens in a
 * new tab. Another site cannot write here, which is the whole point.
 */
(function (root) {
  var KEY = "krate_signin";
  // Long enough to read an email and click the link (the link itself
  // expires in 15 minutes), short enough that a stale one is not a key.
  var MAX_AGE_MS = 60 * 60 * 1000;
  // A few at once: two tabs, or a page loaded twice.
  var KEEP = 5;

  function read() {
    try {
      var list = JSON.parse(root.localStorage.getItem(KEY) || "[]");
      var now = Date.now();
      return Array.isArray(list)
        ? list.filter(function (e) { return e && typeof e.n === "string" && now - e.at < MAX_AGE_MS; })
        : [];
    } catch (e) {
      return [];
    }
  }

  function write(list) {
    try { root.localStorage.setItem(KEY, JSON.stringify(list.slice(-KEEP))); } catch (e) {}
  }

  function fresh() {
    var bytes = new Uint8Array(16);
    root.crypto.getRandomValues(bytes);
    var out = "";
    for (var i = 0; i < bytes.length; i++) out += (bytes[i] + 256).toString(16).slice(1);
    return out;
  }

  /// Start a sign-in: a new nonce, remembered here.
  function begin() {
    var n = fresh();
    var list = read();
    list.push({ n: n, at: Date.now() });
    write(list);
    return n;
  }

  /// Did this browser start the sign-in that came back with `n`? Yes at
  /// most once: a match is used up, so the same link cannot be replayed.
  function accept(n) {
    if (!n || !/^[A-Za-z0-9_-]{16,64}$/.test(n)) return false;
    var list = read();
    var at = -1;
    for (var i = 0; i < list.length; i++) if (list[i].n === n) at = i;
    if (at < 0) return false;
    list.splice(at, 1);
    write(list);
    return true;
  }

  /// Where a finished sign-in may continue to, from `?next=`: a path on
  /// this site, or "" (IC-947). Never another site: "//evil.example",
  /// "/\\evil.example", "https://evil.example", "javascript:..." and anything
  /// the URL parser would turn into one (it drops tabs and newlines, and
  /// reads a backslash as a slash) all come back "". The answer is the
  /// parsed path, never the raw string, so what is checked is what is used.
  function safeNext(next, origin) {
    var s = String(next || "");
    if (!s || s.length > 2048 || s.charAt(0) !== "/") return "";
    if (/[\u0000-\u001f\u007f\\]/.test(s) || s.charAt(1) === "/") return "";
    var u;
    try { u = new URL(s, origin); } catch (e) { return ""; }
    if (u.origin !== origin) return "";
    var out = u.pathname + u.search + u.hash;
    return out.charAt(0) === "/" && out.charAt(1) !== "/" ? out : "";
  }

  /// Keep a finished sign-in as this browser's session, ending the one it
  /// replaces (K-1560). A sign-in over another one -- the login page used
  /// without signing out, another account, or the same person again --
  /// used to overwrite krate_tok and nothing else, so the token it
  /// replaced kept working on the hub for the rest of its 90 days (a
  /// GitHub token for good), and nothing left in this browser could end
  /// it. It is ended the way signing out ends one (K-1552): DELETE
  /// /account/sessions/<its id>, its own token as the proof, so it can
  /// only ever end that one sign-in and never the new one.
  ///
  /// The new sign-in never waits on the hub: offline, refused or silent,
  /// it is kept all the same. Returns a promise that settles once the hub
  /// has been asked (not answered) -- keepalive carries the request past
  /// the page leaving -- or null when nothing was replaced.
  var TOKEN_KEY = "krate_tok";
  var HUB = "https://hub.krate.tech";
  function sessionIdOf(token) {
    return root.crypto.subtle.digest("SHA-256", new root.TextEncoder().encode(String(token))).then(function (d) {
      var b = new Uint8Array(d), out = "";
      for (var i = 0; i < 8; i++) out += (b[i] + 256).toString(16).slice(1);
      return out;
    });
  }
  function keep(token) {
    var was = null;
    try { was = root.localStorage.getItem(TOKEN_KEY); } catch (e) {}
    try { root.localStorage.setItem(TOKEN_KEY, token); } catch (e) {}
    if (!was || was === token) return null;
    try {
      return sessionIdOf(was).then(function (id) {
        root.fetch(HUB + "/account/sessions/" + id, {
          method: "DELETE",
          headers: { authorization: "Bearer " + was },
          keepalive: true,
        }).catch(function () {});
      }).catch(function () {});
    } catch (e) {
      return null;
    }
  }

  root.KrateSignIn = { begin: begin, accept: accept, safeNext: safeNext, keep: keep };
})(typeof window !== "undefined" ? window : globalThis);
