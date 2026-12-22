package tech.krate.player;

import android.content.res.ColorStateList;
import android.text.InputFilter;
import android.text.InputType;
import android.view.Gravity;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.Switch;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.File;
import java.util.ArrayList;

/**
 * Sync across your devices (IC-981 S2), from the Account tab: the same
 * apps' data on every phone and computer the person signs in on. It was
 * the canvas home's page (apps/krate-home); now it is the Account tab's
 * own list, in the look of the other Account pages.
 *
 * What it shows is `home-ui/sync.txt`, the contract the player writes
 * (crates/player-android/src/home.rs, sync_file), read again while a look
 * at the hub is under way. What the person does goes back as the home's
 * sync lines: home:sync:on|off, app-on|app-off:<n>, approve:<id>,
 * recover:<code>, code-kept, resolve:<c>:<this|other|both|merge>, check.
 */
final class SyncPage extends Page {
    /** One record of sync.txt. */
    static final class Sync {
        String state = "signed-out";
        String words = "";
        boolean checking;
        String device = "";
        String last = "";
        final ArrayList<String[]> devices = new ArrayList<>();
        final ArrayList<String[]> apps = new ArrayList<>();
        final ArrayList<String[]> kept = new ArrayList<>();
        final ArrayList<String[]> conflicts = new ArrayList<>();
    }

    private String text = "";
    private boolean polling;

    SyncPage() {
        title = "Sync across your devices";
    }

    @Override
    boolean usesLibrary() {
        return true;
    }

    @Override
    boolean usesAccount() {
        return true;
    }

    static String dash(String s) {
        return s == null || "-".equals(s) ? "" : s;
    }

    static Sync parse(String text) {
        Sync s = new Sync();
        for (String line : text.split("\n")) {
            String[] f = line.split("\t", -1);
            if (f.length == 0) {
                continue;
            }
            switch (f[0]) {
                case "state":
                    if (f.length > 2) {
                        s.state = f[1];
                        s.words = dash(f[2]);
                    }
                    break;
                case "checking":
                    s.checking = true;
                    break;
                case "this":
                    if (f.length > 2) {
                        s.device = dash(f[1]);
                        s.last = dash(f[2]);
                    }
                    break;
                case "device":
                    if (f.length > 3) {
                        s.devices.add(new String[] {f[1], dash(f[2]), f[3]});
                    }
                    break;
                case "app":
                    if (f.length > 3) {
                        s.apps.add(new String[] {f[1], f[2], dash(f[3])});
                    }
                    break;
                case "kept":
                    if (f.length > 2) {
                        s.kept.add(new String[] {f[1], dash(f[2])});
                    }
                    break;
                case "conflict":
                    if (f.length > 7) {
                        s.conflicts.add(new String[] {f[1], dash(f[2]), dash(f[3]), dash(f[4]), dash(f[5]), f[6], f[7]});
                    }
                    break;
                default:
                    break;
            }
        }
        return s;
    }

    /** What sync.txt says now: the file the player keeps current, else the state's. */
    private String read() {
        File f = new File(new File(c.getFilesDir(), "home-ui"), "sync.txt");
        try (java.io.FileInputStream in = new java.io.FileInputStream(f)) {
            byte[] b = new byte[(int) Math.min(f.length(), 1 << 20)];
            int got = 0;
            while (got < b.length) {
                int n = in.read(b, got, b.length - got);
                if (n < 0) {
                    break;
                }
                got += n;
            }
            return new String(b, 0, got, "UTF-8");
        } catch (Exception e) {
            return home.state.optString("sync", "");
        }
    }

    /** While a look at the hub is under way, read the file again until it ends. */
    private void poll() {
        if (polling) {
            return;
        }
        polling = true;
        Home.main().postDelayed(() -> {
            polling = false;
            if (view == null || !view.isAttachedToWindow()) {
                return;
            }
            String now = read();
            if (!now.equals(text)) {
                refill();
            } else if (parse(now).checking) {
                poll();
            }
        }, 1200);
    }

    @Override
    void shown() {
        refill();
    }

    private String appName(int n) {
        JSONArray apps = home.state.optJSONArray("apps");
        for (int i = 0; apps != null && i < apps.length(); i++) {
            JSONObject a = apps.optJSONObject(i);
            if (a != null && a.optInt("n", -1) == n) {
                return a.optString("name", "An app");
            }
        }
        return "An app";
    }

    private String appHash(int n) {
        JSONArray apps = home.state.optJSONArray("apps");
        for (int i = 0; apps != null && i < apps.length(); i++) {
            JSONObject a = apps.optJSONObject(i);
            if (a != null && a.optInt("n", -1) == n) {
                return a.optBoolean("from_hub") ? a.optString("sha") : "";
            }
        }
        return "";
    }

    @Override
    void fill() {
        text = read();
        Sync s = parse(text);
        if (s.checking) {
            poll();
        }
        TextView big = Ui.title2(c, "Sync across your devices");
        big.setAccessibilityHeading(true);
        big.setPadding(0, Ui.dp(4), 0, 0);
        body.addView(big, Ui.fill());

        if ("signed-out".equals(s.state) || !Account.signedIn()) {
            LinearLayout card = Ui.card(c);
            card.setPadding(Ui.dp(20), Ui.dp(22), Ui.dp(20), Ui.dp(20));
            card.setGravity(Gravity.CENTER_HORIZONTAL);
            card.addView(tile(c, Ui.SYNC, Ui.accent()));
            TextView t = Ui.title3(c, "The same apps, everywhere");
            t.setGravity(Gravity.CENTER);
            t.setPadding(0, Ui.dp(14), 0, Ui.dp(6));
            card.addView(t, Ui.fill());
            TextView w = Ui.sub(c, s.words.isEmpty()
                    ? "Sign in to keep your apps' data the same on every device you use." : s.words);
            w.setGravity(Gravity.CENTER);
            card.addView(w, Ui.fill());
            card.addView(Ui.darkPill(c, "Sign in", v -> AccountPages.signIn(home, null)),
                    Ui.margins(Ui.fill(), 0, Ui.dp(18), 0, 0));
            body.addView(card, Ui.margins(Ui.fill(), 0, Ui.dp(14), 0, 0));
            return;
        }

        String code = home.state.optString("sync_code", "");
        if (!code.isEmpty()) {
            recoveryCode(code);
        }

        if (!s.conflicts.isEmpty()) {
            groupHeading("Changed on two devices \u00b7 " + s.conflicts.size());
            for (int i = 0; i < s.conflicts.size(); i++) {
                conflict(i, s.conflicts.get(i));
            }
            groupFoot("Until you choose, both are kept and each device goes on using its own.");
        }

        boolean on = !"off".equals(s.state);
        groupHeading("Sync");
        LinearLayout g = group();
        LinearLayout r = row(g, Ui.SYNC, Ui.accent(), "Sync your apps' data", null, null, false, null);
        r.addView(toggle(on, now -> Home.send(now ? "home:sync:on" : "home:sync:off")));
        if (("on".equals(s.state) || "off".equals(s.state)) && !s.words.isEmpty()) {
            groupFoot(s.words);
        }
        switch (s.state) {
            case "waiting":
                stand(Ui.SHIELD, "Waiting for a yes", s.words, "Use a recovery code",
                        v -> home.push(new Recover()));
                break;
            case "offline":
                stand(Ui.SYNC, "Out of reach for now", s.words, "Try again", v -> Home.send("home:sync:check"));
                break;
            case "error":
                stand(Ui.INFO, "Sync needs a look", s.words, "Try again", v -> Home.send("home:sync:check"));
                break;
            case "checking":
                stand(Ui.SYNC, "Checking", s.words, null, null);
                break;
            default:
                break;
        }
        if (!on) {
            return;
        }

        String last = s.checking && s.last.isEmpty() ? "Checking\u2026"
                : s.last.isEmpty() ? "Not yet" : capital(s.last);
        groupHeading("This phone");
        LinearLayout phone = group();
        row(phone, Ui.PHONE, Ui.ink2(), "Name", null, s.device, false, null);
        row(phone, Ui.SYNC, Ui.ink2(), "Last synced", null, last, false, null);

        groupHeading("Your other devices");
        LinearLayout devices = group();
        if (s.devices.isEmpty()) {
            note(devices, "No other devices yet");
        }
        for (final String[] d : s.devices) {
            final String name = d[1].isEmpty() ? "A device" : d[1];
            String glyph = name.toLowerCase().matches(".*(mac|pc|windows|linux|book|desktop|laptop|computer).*")
                    ? Ui.COMPUTER : Ui.PHONE;
            String how = "ask".equals(d[2]) ? "Waiting for your yes"
                    : "reads".equals(d[2]) ? "Reads your apps' data" : "Waiting for a yes from one of your devices";
            LinearLayout dr = row(devices, glyph, Ui.ink2(), name, how, null, false, null);
            if ("ask".equals(d[2])) {
                TextView yes = Ui.openPill(c, "Approve", v -> home.alert("Let " + name + " read your apps' data?",
                        "It will see everything your apps keep, the same as this phone does. Say yes only if it is yours and you signed in on it just now.",
                        "Cancel", "Let it read", false, () -> Home.send("home:sync:approve:" + d[0])));
                yes.setText("Approve");
                yes.setContentDescription("Approve " + name);
                dr.addView(yes);
            }
        }
        groupFoot("Sign in to Krate on your other phones and computers. Each new one waits for a yes from a device that already syncs.");

        ArrayList<String[]> apps = new ArrayList<>();
        for (String[] a : s.apps) {
            if (!"none".equals(a[1])) {
                apps.add(a);
            }
        }
        if (!apps.isEmpty()) {
            groupHeading("Apps");
            LinearLayout ag = group();
            for (final String[] a : apps) {
                final int n = parseInt(a[0]);
                boolean appOn = "on".equals(a[1]);
                String sub = !appOn ? "Stays on this phone"
                        : a[2].isEmpty() ? "Not synced yet" : "Last synced " + a[2];
                for (String[] k : s.kept) {
                    if (k[0].equals(a[0]) && !k[1].isEmpty()) {
                        sub = sub + ". " + k[1];
                    }
                }
                LinearLayout ar = appRow(ag, appHash(n), appName(n), sub);
                ar.addView(toggle(appOn, now -> Home.send((now ? "home:sync:app-on:" : "home:sync:app-off:") + n)));
            }
            groupFoot("Apps that keep no data of their own have nothing to sync.");
        }
    }

    /** How sync stands in a word or two, beside the Account tab's row. */
    static String word(String text) {
        Sync s = parse(text);
        if (!s.conflicts.isEmpty() && !"signed-out".equals(s.state)) {
            return s.conflicts.size() + " to choose";
        }
        switch (s.state) {
            case "off":
                return "Off";
            case "checking":
                return "Checking";
            case "on":
                return "On";
            case "waiting":
                return "Needs a yes";
            case "offline":
                return "Offline";
            case "error":
                return "Needs a look";
            default:
                return null;
        }
    }

    private static int parseInt(String s) {
        try {
            return Integer.parseInt(s.trim());
        } catch (NumberFormatException e) {
            return -1;
        }
    }

    private static String capital(String s) {
        return s.isEmpty() ? s : Character.toUpperCase(s.charAt(0)) + s.substring(1);
    }

    interface Flip {
        void to(boolean on);
    }

    /** Android's switch, in Krate's accent. */
    private Switch toggle(boolean on, final Flip flip) {
        Switch sw = new Switch(c);
        sw.setChecked(on);
        int[][] states = {{android.R.attr.state_checked}, {}};
        sw.setThumbTintList(new ColorStateList(states, new int[] {0xffffffff, Ui.dark ? 0xffd4d4d8 : 0xffffffff}));
        sw.setTrackTintList(new ColorStateList(states, new int[] {Ui.accent(), Ui.raised()}));
        sw.setOnCheckedChangeListener((b, now) -> flip.to(now));
        return sw;
    }

    /** A row with an app's icon in place of a tile. */
    private LinearLayout appRow(LinearLayout group, String hash, String name, String sub) {
        if (group.getChildCount() > 0) {
            View line = Ui.hairline(c);
            ((LinearLayout.LayoutParams) line.getLayoutParams()).leftMargin = Ui.dp(60);
            group.addView(line);
        }
        LinearLayout r = Ui.row(c);
        r.setMinimumHeight(Ui.dp(60));
        r.setPadding(Ui.dp(14), Ui.dp(10), Ui.dp(12), Ui.dp(10));
        View icon = Page.icon(c, hash, 32);
        r.addView(icon);
        ((LinearLayout.LayoutParams) icon.getLayoutParams()).rightMargin = Ui.dp(14);
        LinearLayout col = Ui.column(c);
        col.addView(Ui.oneLine(Ui.body(c, name)));
        TextView d = Ui.sub(c, sub);
        d.setTextSize(13.5f);
        d.setPadding(0, Ui.dp(3), 0, 0);
        col.addView(d);
        r.addView(col, Ui.weight());
        r.setFocusable(true);
        group.addView(r, Ui.fill());
        return r;
    }

    /** How sync stands when it needs saying: a card with words and its one way on. */
    private void stand(String glyph, String head, String words, String go, View.OnClickListener tap) {
        LinearLayout card = Ui.card(c);
        card.setPadding(Ui.dp(16), Ui.dp(16), Ui.dp(16), Ui.dp(16));
        LinearLayout top = Ui.row(c);
        top.addView(tile(c, glyph, Ui.accent()));
        TextView t = Ui.headline(c, head);
        t.setPadding(Ui.dp(12), 0, 0, 0);
        top.addView(t, Ui.weight());
        card.addView(top, Ui.fill());
        if (words != null && !words.isEmpty()) {
            TextView w = Ui.sub(c, words);
            w.setLineSpacing(0, 1.3f);
            w.setPadding(0, Ui.dp(10), 0, 0);
            card.addView(w, Ui.fill());
        }
        if (go != null) {
            card.addView(Ui.outlinePill(c, go, tap), Ui.margins(Ui.fill(), 0, Ui.dp(14), 0, 0));
        }
        body.addView(card, Ui.margins(Ui.fill(), 0, Ui.dp(14), 0, 0));
    }

    /** The recovery code, shown once on the device that made the account's key. */
    private void recoveryCode(String code) {
        groupHeading("Your recovery code");
        LinearLayout card = Ui.card(c);
        card.setPadding(Ui.dp(16), Ui.dp(16), Ui.dp(16), Ui.dp(16));
        StringBuilder shown = new StringBuilder();
        for (int i = 0; i < code.length(); i++) {
            if (i > 0 && i % 5 == 0 && code.charAt(i) != '-' && code.charAt(i - 1) != '-') {
                shown.append('-');
            }
            shown.append(code.charAt(i));
        }
        TextView t = Ui.text(c, shown.toString(), 19, 600, Ui.ink());
        t.setTypeface(android.graphics.Typeface.MONOSPACE, android.graphics.Typeface.BOLD);
        t.setTextIsSelectable(true);
        t.setGravity(Gravity.CENTER);
        card.addView(t, Ui.fill());
        TextView w = Ui.sub(c, "Write it down and keep it safe. If you lose every device that syncs, this code is the only way back to your apps' data. Krate shows it this once.");
        w.setLineSpacing(0, 1.3f);
        w.setPadding(0, Ui.dp(12), 0, 0);
        card.addView(w, Ui.fill());
        card.addView(Ui.darkPill(c, "I wrote it down", v -> Home.send("home:sync:code-kept")),
                Ui.margins(Ui.fill(), 0, Ui.dp(14), 0, 0));
        body.addView(card, Ui.fill());
    }

    /** A change made on two devices, and the ways to settle it. */
    private void conflict(final int at, String[] f) {
        // f: app n, key, this value, other value, other device, more, flags
        String flags = "," + f[6] + ",";
        boolean merge = flags.contains(",merge,");
        boolean oneOnly = flags.contains(",one-only,");
        boolean file = flags.contains(",file,");
        String device = f[4].isEmpty() ? "Your other device" : f[4];
        LinearLayout card = Ui.card(c);
        card.setPadding(Ui.dp(16), Ui.dp(14), Ui.dp(16), Ui.dp(14));
        TextView app = Ui.headline(c, appName(parseInt(f[0])));
        card.addView(app, Ui.fill());
        TextView key = Ui.foot(c, (file ? "File " : "") + f[1]);
        key.setPadding(0, Ui.dp(2), 0, Ui.dp(10));
        card.addView(key, Ui.fill());
        card.addView(side("This phone", flags.contains(",this-deleted,") ? "Deleted here" : f[2]), Ui.fill());
        String more = "0".equals(f[5]) || f[5].isEmpty() ? "" : " and " + f[5] + " more";
        card.addView(side(device + more, flags.contains(",other-deleted,") ? "Deleted there" : f[3]),
                Ui.margins(Ui.fill(), 0, Ui.dp(8), 0, 0));
        LinearLayout ways = Ui.row(c);
        ways.addView(Ui.outlinePill(c, "Keep this", v -> Home.send("home:sync:resolve:" + at + ":this")),
                Ui.margins(Ui.weight(), 0, 0, Ui.dp(8), 0));
        ways.addView(Ui.outlinePill(c, "Keep theirs", v -> Home.send("home:sync:resolve:" + at + ":other")),
                Ui.weight());
        card.addView(ways, Ui.margins(Ui.fill(), 0, Ui.dp(14), 0, 0));
        if (merge || !oneOnly) {
            LinearLayout more2 = Ui.row(c);
            if (!oneOnly) {
                more2.addView(Ui.outlinePill(c, "Keep both", v -> Home.send("home:sync:resolve:" + at + ":both")),
                        merge ? Ui.margins(Ui.weight(), 0, 0, Ui.dp(8), 0) : Ui.weight());
            }
            if (merge) {
                more2.addView(Ui.darkPill(c, "Put together", v -> Home.send("home:sync:resolve:" + at + ":merge")),
                        Ui.weight());
            }
            card.addView(more2, Ui.margins(Ui.fill(), 0, Ui.dp(8), 0, 0));
        }
        body.addView(card, Ui.margins(Ui.fill(), 0, 0, 0, Ui.dp(10)));
    }

    private View side(String who, String what) {
        LinearLayout col = Ui.column(c);
        col.setBackground(Ui.round(Ui.surface2(), 12));
        col.setPadding(Ui.dp(12), Ui.dp(10), Ui.dp(12), Ui.dp(10));
        col.addView(Ui.text(c, who, 12.5f, 600, Ui.ink3()));
        TextView v = Ui.lines(Ui.body(c, what.isEmpty() ? "Empty" : what), 4);
        v.setPadding(0, Ui.dp(3), 0, 0);
        col.addView(v);
        return col;
    }

    // ---- typing the recovery code -----------------------------------------

    /** When no other device can let this one in: the code Krate showed once. */
    static final class Recover extends Page {
        Recover() {
            title = "Use a recovery code";
        }

        @Override
        void fill() {
            LinearLayout card = Ui.card(c);
            card.setPadding(Ui.dp(20), Ui.dp(22), Ui.dp(20), Ui.dp(20));
            card.setGravity(Gravity.CENTER_HORIZONTAL);
            card.addView(tile(c, Ui.SHIELD, Ui.accent()));
            TextView t = Ui.title3(c, "Use a recovery code");
            t.setGravity(Gravity.CENTER);
            t.setPadding(0, Ui.dp(14), 0, Ui.dp(6));
            card.addView(t, Ui.fill());
            TextView w = Ui.sub(c, "Krate showed it once, on the first device you set up. Type it here and this phone can read your apps' data.");
            w.setGravity(Gravity.CENTER);
            w.setLineSpacing(0, 1.3f);
            card.addView(w, Ui.fill());
            final EditText field = AccountPages.field(c, "26 letters and numbers");
            field.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS
                    | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
            field.setFilters(new InputFilter[] {new InputFilter.LengthFilter(40)});
            field.setImeOptions(EditorInfo.IME_ACTION_DONE);
            field.setMinHeight(Ui.dp(52));
            card.addView(field, Ui.margins(Ui.fill(), 0, Ui.dp(18), 0, 0));
            final TextView say = Ui.foot(c, "Dashes and spaces do not matter, and neither do capitals.");
            say.setPadding(Ui.dp(4), Ui.dp(8), Ui.dp(4), 0);
            card.addView(say, Ui.fill());
            final TextView go = Ui.darkPill(c, "Use this code", null);
            go.setOnClickListener(v -> {
                String typed = field.getText().toString().replaceAll("[^A-Za-z0-9]", "").toUpperCase();
                if (typed.length() != 26) {
                    say.setText("That is " + typed.length() + " of 26. A recovery code is 26 letters and numbers.");
                    say.setTextColor(Ui.danger());
                    Ui.shake(field);
                    return;
                }
                Home.send("home:sync:recover:" + typed);
            });
            field.setOnEditorActionListener((v, id, e) -> {
                go.performClick();
                return true;
            });
            card.addView(go, Ui.margins(Ui.fill(), 0, Ui.dp(18), 0, 0));
            body.addView(card, Ui.margins(Ui.fill(), 0, Ui.dp(8), 0, 0));
        }
    }
}
