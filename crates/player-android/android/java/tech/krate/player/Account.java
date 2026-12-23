package tech.krate.player;

import android.app.Activity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.net.Uri;
import android.os.Bundle;
import android.util.Log;

import org.json.JSONObject;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.util.ArrayList;
import java.util.List;

/**
 * Signing in to Krate on Android (IC-1015): the hub's own pages in a Custom
 * Tab of the phone's browser -- Google refuses a WebView -- started at
 * /login/start?from=phone&nonce=<n> (GitHub), /login/google/start or
 * /login/apple/start, and handed back as krate-player://signed-in#token=...,
 * which the manifest names, so the browser returns to Krate and the tab
 * closes (singleTask). Or an emailed six-digit code: POST /login/email, then
 * /login/email/code answers the session as JSON.
 *
 * The session is kept where the Rust player keeps it, `account.json` in
 * Krate's private files ({login, name, avatar_url, token}), so sync and an
 * organisation's apps sign in with the same one. A hand-back counts only
 * with a nonce this phone made (K-909).
 */
final class Account {
    private Account() {}

    static final String BACK = "krate-player";

    interface Changed {
        void changed();
    }

    static Changed onChange;
    /** What a sign-in that did not finish said, for the sheet; "" for a cancel. */
    static String problem;

    private static File file() {
        return new File(Net.app.getFilesDir(), "account.json");
    }

    static JSONObject kept() {
        try (FileInputStream in = new FileInputStream(file())) {
            return new JSONObject(new String(Net.read(in, 1 << 20), "UTF-8"));
        } catch (Exception e) {
            return null;
        }
    }

    static String token() {
        JSONObject k = kept();
        String t = k == null ? "" : k.optString("token", "");
        return t.isEmpty() ? null : t;
    }

    static boolean signedIn() {
        return token() != null;
    }

    /** What the account is called, its handle, email and picture. */
    static JSONObject me() {
        JSONObject k = kept();
        return k == null ? new JSONObject() : k;
    }

    private static void write(JSONObject o) {
        File f = file();
        File part = new File(f.getPath() + ".part");
        try (FileOutputStream out = new FileOutputStream(part)) {
            out.write(o.toString().getBytes("UTF-8"));
        } catch (Exception e) {
            Log.e(KrateActivity.TAG, "could not keep the sign-in: " + e);
            return;
        }
        part.renameTo(f);
    }

    /** Signed in: the session kept, every screen told. */
    static void finish(String token, String login, String name, String avatar, String email) {
        String was = token();
        JSONObject o = new JSONObject();
        try {
            o.put("token", token);
            o.put("login", login);
            o.put("name", name);
            o.put("avatar_url", avatar);
            if (email != null && !email.isEmpty()) {
                o.put("email", email);
            }
            o.put("since", System.currentTimeMillis());
        } catch (Exception e) {
            return;
        }
        write(o);
        endReplaced(was, token);
        Log.i(KrateActivity.TAG, "signin: signed in as " + login);
        if (onChange != null) {
            onChange.changed();
        }
    }

    /**
     * A sign-in over another one ends the one it replaced on the hub
     * (K-1560). Writing the new session over account.json left the old
     * token working on the hub for the rest of its 90 days -- a GitHub
     * token for good -- with nothing on the phone that could end it any
     * more. It is ended as signing out ends one (K-1558): DELETE
     * /account/sessions/<its id>, its own token as the proof, so only that
     * sign-in can end and never the new one. The new sign-in is already
     * kept and never waits on it: offline, refused or silent, nothing is
     * said.
     */
    static void endReplaced(String was, String now) {
        if (was == null || was.isEmpty() || was.equals(now)) {
            return;
        }
        String id = sessionIdOf(was);
        if (id == null) {
            return;
        }
        Net.jsonAs("DELETE", "/account/sessions/" + id, was, END_SESSION_WAIT_MS, (code, o) -> { });
    }

    static void forget() {
        file().delete();
        if (onChange != null) {
            onChange.changed();
        }
    }

    // ---- the nonce ------------------------------------------------------

    static String newNonce() {
        byte[] b = new byte[24];
        new SecureRandom().nextBytes(b);
        StringBuilder s = new StringBuilder();
        for (byte x : b) {
            s.append(String.format("%02x", x));
        }
        String n = s.toString();
        String held = Net.prefs.getString("nonces", "");
        List<String> list = new ArrayList<>();
        for (String one : held.split(",")) {
            if (!one.isEmpty()) {
                list.add(one);
            }
        }
        list.add(n);
        while (list.size() > 5) {
            list.remove(0);
        }
        Net.prefs.edit().putString("nonces", android.text.TextUtils.join(",", list)).apply();
        return n;
    }

    private static boolean spend(String nonce) {
        String held = Net.prefs.getString("nonces", "");
        List<String> list = new ArrayList<>();
        boolean found = false;
        for (String one : held.split(",")) {
            if (one.isEmpty()) {
                continue;
            }
            if (one.equals(nonce)) {
                found = true;
            } else {
                list.add(one);
            }
        }
        Net.prefs.edit().putString("nonces", android.text.TextUtils.join(",", list)).apply();
        return found;
    }

    // ---- GitHub, Google and Apple, in a Custom Tab ----------------------

    /** The browser that would open a web page, if any. */
    private static String browser(Activity a) {
        Intent web = new Intent(Intent.ACTION_VIEW, Uri.parse("https://example.com"));
        ResolveInfo found = a.getPackageManager().resolveActivity(web, PackageManager.MATCH_DEFAULT_ONLY);
        if (found == null || found.activityInfo == null || "android".equals(found.activityInfo.packageName)) {
            List<ResolveInfo> all = a.getPackageManager().queryIntentActivities(web, 0);
            return all.isEmpty() ? null : all.get(0).activityInfo.packageName;
        }
        return found.activityInfo.packageName;
    }

    /** Open the way in; null once open, else why it could not. */
    static String start(Activity a, String way) {
        String path = "google".equals(way) ? "/login/google/start"
                : "apple".equals(way) ? "/login/apple/start" : "/login/start";
        String url = Net.hub() + path + "?from=phone&nonce=" + newNonce();
        String pkg = browser(a);
        if (pkg == null) {
            return "This phone has no browser to sign in with.";
        }
        Intent open = new Intent(Intent.ACTION_VIEW, Uri.parse(url)).setPackage(pkg);
        // A Custom Tab: the browser's own page over Krate, its address bar
        // showing where the person really is.
        Bundle session = new Bundle();
        session.putBinder("android.support.customtabs.extra.SESSION", null);
        open.putExtras(session);
        open.putExtra("android.support.customtabs.extra.TOOLBAR_COLOR", Ui.surface());
        open.putExtra("android.support.customtabs.extra.TITLE_VISIBILITY", 1);
        try {
            a.startActivity(open);
        } catch (Exception e) {
            try {
                a.startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
            } catch (Exception again) {
                return "This phone's browser would not open.";
            }
        }
        Log.i(KrateActivity.TAG, "signin: " + way + " opened in " + pkg);
        // A test hub only (Version tapped seven times, a hub set by hand):
        // the address, so the browser's part can be walked from a computer.
        if (Net.prefs.getBoolean("testing", false) && !Net.HUB.equals(Net.hub())) {
            Log.i(KrateActivity.TAG, "signin: test hub " + url);
        }
        problem = null;
        return null;
    }

    /** Whether `intent` is the hub handing a sign-in back. */
    static boolean isHandBack(Intent intent) {
        Uri u = intent == null ? null : intent.getData();
        return u != null && BACK.equals(u.getScheme()) && "signed-in".equals(u.getHost());
    }

    /**
     * krate-player://signed-in#token=...&nonce=...: kept only with a nonce
     * this phone made, so a link someone else made cannot sign it in. A
     * sign-in that did not finish comes back as #error=<why>.
     */
    static void take(Uri u) {
        String frag = u.getEncodedFragment();
        if (frag == null) {
            frag = u.getEncodedQuery();
        }
        Uri fields = Uri.parse("x://y?" + (frag == null ? "" : frag));
        String error = fields.getQueryParameter("error");
        if (error != null) {
            problem = "cancelled".equals(error) ? ""
                    : "expired".equals(error) ? "That took a while, so the sign-in expired. Try again."
                    : "Signing in didn't finish. Try again.";
            Log.i(KrateActivity.TAG, "signin: came back with " + error);
            if (onChange != null) {
                onChange.changed();
            }
            return;
        }
        String token = fields.getQueryParameter("token");
        String nonce = fields.getQueryParameter("nonce");
        if (token == null || token.isEmpty() || nonce == null || !spend(nonce)) {
            Log.i(KrateActivity.TAG, "signin: refused, no matching nonce");
            problem = "That sign-in wasn't the one Krate started. Try again.";
            if (onChange != null) {
                onChange.changed();
            }
            return;
        }
        finish(token, opt(fields, "login"), opt(fields, "name"), opt(fields, "avatar_url"), null);
    }

    private static String opt(Uri u, String k) {
        String v = u.getQueryParameter(k);
        return v == null ? "" : v;
    }

    // ---- email ----------------------------------------------------------

    interface Said {
        /** null when it worked, else words to show. */
        void said(String problem);
    }

    static final String OFFLINE = "Krate can't reach the internet. Check Wi-Fi or mobile data.";

    static void email(String address, Said said) {
        JSONObject body = new JSONObject();
        try {
            body.put("email", address);
            body.put("from", "phone");
            body.put("nonce", newNonce());
        } catch (Exception e) {
            return;
        }
        Net.json("POST", "/login/email", body, false, (code, o) -> {
            if (code == 0) {
                said.said(OFFLINE);
            } else if (code >= 200 && code < 300) {
                said.said(null);
            } else {
                said.said(o.optString("message", "That email didn't work. Check it and try again."));
            }
        });
    }

    static void code(final String address, String digits, Said said) {
        JSONObject body = new JSONObject();
        try {
            body.put("email", address);
            body.put("code", digits);
        } catch (Exception e) {
            return;
        }
        Net.json("POST", "/login/email/code", body, false, (code, o) -> {
            if (code == 0) {
                said.said(OFFLINE);
                return;
            }
            String token = o.optString("token", "");
            if (code >= 200 && code < 300 && !token.isEmpty()) {
                finish(token, o.optString("login"), o.optString("name"), o.optString("avatar_url"), address);
                said.said(null);
            } else {
                said.said(o.optString("message", "That code didn't work. Send a new one."));
            }
        });
    }

    /** Which ways in this hub offers ({github, google, apple, email}); null offline. */
    static void ways(Net.Done done) {
        Net.get("/login/ways", done);
    }

    /** The person as the hub knows them now; a 401 ends the sign-in here. */
    static void refresh(final Runnable after) {
        if (!signedIn()) {
            return;
        }
        Net.json("GET", "/me", null, true, (code, o) -> {
            if (code == 401) {
                forget();
            } else if (code == 200) {
                JSONObject u = o.optJSONObject("user");
                JSONObject k = kept();
                if (u != null && k != null) {
                    try {
                        for (String key : new String[] {"name", "login", "email", "avatar_url"}) {
                            if (!u.isNull(key)) {
                                k.put(key, u.optString(key, k.optString(key)));
                            }
                        }
                        write(k);
                    } catch (Exception e) {
                        // Kept as it was.
                    }
                }
            }
            if (after != null) {
                after.run();
            }
        });
    }

    /** How long signing out waits for the hub before signing out here anyway. */
    static final int END_SESSION_WAIT_MS = 4000;

    /**
     * The id the hub shows a sign-in by and ends it by (sessionId in
     * cloud/worker/src/account-sessions.js): the first 16 hex of the token's
     * SHA-256, for a Krate session and a GitHub token alike. It names the
     * session and cannot be turned back into the token.
     */
    static String sessionIdOf(String token) {
        try {
            byte[] d = MessageDigest.getInstance("SHA-256").digest(token.getBytes("UTF-8"));
            char[] hex = "0123456789abcdef".toCharArray();
            StringBuilder id = new StringBuilder(16);
            for (int i = 0; i < 8; i++) {
                id.append(hex[(d[i] >> 4) & 0xf]).append(hex[d[i] & 0xf]);
            }
            return id.toString();
        } catch (Exception e) {
            return null;
        }
    }

    /**
     * Sign out here: the hub ends this session (DELETE
     * /account/sessions/<id>, the token as the proof), then the phone
     * forgets it (K-1558). One call, by the id worked out here, waiting at
     * most END_SESSION_WAIT_MS to connect and as long to hear back: offline,
     * refused or silent, the person is signed out here all the same, with
     * nothing said. It asked for the session list first and waited up to 35
     * seconds a call, twice, before the phone forgot the token.
     */
    static void signOut(final Runnable after) {
        String token = token();
        String id = token == null ? null : sessionIdOf(token);
        if (id == null) {
            forget();
            after.run();
            return;
        }
        Net.json("DELETE", "/account/sessions/" + id, null, true, END_SESSION_WAIT_MS, (code, o) -> {
            forget();
            after.run();
        });
    }
}
