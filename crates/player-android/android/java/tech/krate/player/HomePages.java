package tech.krate.player;

import android.content.ClipData;
import android.content.ClipDescription;
import android.content.ClipboardManager;
import android.content.Context;
import android.os.Build;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.Collections;

/**
 * The Home and Library tabs, and an app's own page in the library, as the
 * iPhone Player has them: what was opened lately, the Store's picks, a
 * link copied from a chat, and every app this phone keeps, with what each
 * may use and what it keeps here.
 */
final class HomePages {
    private HomePages() {}

    /** The glyph for something an app may use, by its words. */
    static String useGlyph(String words) {
        String s = words == null ? "" : words.toLowerCase();
        if (s.contains("camera")) {
            return Ui.CAMERA;
        }
        if (s.contains("microphone") || s.contains("record")) {
            return Ui.MIC;
        }
        if (s.contains("where you are") || s.contains("location")) {
            return Ui.PIN;
        }
        if (s.contains("internet") || s.contains("network") || s.contains("online") || s.contains("connection")) {
            return Ui.GLOBE;
        }
        if (s.contains("file") || s.contains("folder")) {
            return Ui.FOLDER;
        }
        if (s.contains("remind") || s.contains("notif")) {
            return Ui.BELL;
        }
        if (s.contains("clipboard") || s.contains("copy")) {
            return Ui.CLIP;
        }
        if (s.contains("sound") || s.contains("speech") || s.contains("audio")) {
            return Ui.SPEAKER;
        }
        if (s.contains("bluetooth")) {
            return Ui.BLUETOOTH;
        }
        if (s.contains("print")) {
            return Ui.PRINTER;
        }
        if (s.contains("photo") || s.contains("picture")) {
            return Ui.PHOTO;
        }
        if (s.contains("motion") || s.contains("shake")) {
            return Ui.MOTION;
        }
        if (s.contains("secret")) {
            return Ui.KEY;
        }
        if (s.contains("sharing") || s.contains("people") || s.contains("organisation")) {
            return Ui.PEOPLE;
        }
        if (s.contains("data")) {
            return Ui.DRIVE;
        }
        return Ui.SHIELD_OK;
    }

    /** The library's apps, opened most lately first. */
    static ArrayList<JSONObject> library(Home home) {
        ArrayList<JSONObject> out = new ArrayList<>();
        JSONArray a = home.apps();
        for (int i = 0; i < a.length(); i++) {
            JSONObject o = a.optJSONObject(i);
            if (o != null) {
                out.add(o);
            }
        }
        final Home h = home;
        Collections.sort(out, (x, y) -> Long.compare(h.openedAt(y), h.openedAt(x)));
        return out;
    }

    /** A library app's row: icon, name, when it was opened, Open. */
    static LinearLayout appRow(final Page p, final JSONObject a, boolean rule) {
        Context c = p.c;
        LinearLayout col = Ui.column(c);
        LinearLayout r = Ui.row(c);
        r.setPadding(0, Ui.dp(10), 0, Ui.dp(10));
        r.addView(Page.icon(c, a.optString("sha"), 52));
        LinearLayout words = Ui.column(c);
        words.setPadding(Ui.dp(12), 0, Ui.dp(10), 0);
        words.addView(Ui.oneLine(Ui.text(c, a.optString("name", "App"), 16.5f, 600, Ui.ink())));
        long at = p.home.openedAt(a);
        String when = Net.prefs.contains("opened:" + a.optString("id")) ? "Opened " + Page.ago(at).toLowerCase()
                : Page.size(a.optLong("size"));
        TextView w = Ui.oneLine(Ui.sub(c, when));
        w.setTextSize(14);
        w.setPadding(0, Ui.dp(3), 0, 0);
        words.addView(w);
        r.addView(words, Ui.weight());
        r.addView(Ui.openPill(c, a.optString("name"), v -> p.home.open(a)));
        col.addView(r, Ui.fill());
        if (rule) {
            View line = Ui.hairline(c);
            ((LinearLayout.LayoutParams) line.getLayoutParams()).leftMargin = Ui.dp(64);
            col.addView(line);
        }
        col.setBackground(Ui.rowPress());
        col.setOnClickListener(v -> p.home.push(new LocalApp(a.optString("id"), a.optString("name"))));
        col.setOnLongClickListener(v -> {
            actions(p.home, a);
            return true;
        });
        col.setContentDescription(a.optString("name") + ", " + when);
        return col;
    }

    /** Touch and hold an app: everything Krate can do with it. */
    static void actions(final Home home, final JSONObject a) {
        final Context c = home.activity;
        Haptics.play(home.activity, Haptics.LIGHT, 1f);
        LinearLayout col = Ui.column(c);
        col.setPadding(Ui.dp(12), 0, Ui.dp(12), Ui.dp(4));
        LinearLayout head = Ui.row(c);
        head.setPadding(Ui.dp(8), Ui.dp(4), Ui.dp(8), Ui.dp(12));
        head.addView(Page.icon(c, a.optString("sha"), 44));
        TextView n = Ui.oneLine(Ui.headline(c, a.optString("name")));
        n.setPadding(Ui.dp(12), 0, 0, 0);
        head.addView(n, Ui.weight());
        col.addView(head, Ui.fill());
        final Home.Layer[] layer = new Home.Layer[1];
        String[][] rows = {
            {Ui.PLAY, "Open"}, {Ui.INFO, "About this app"}, {Ui.SHARE, "Share this app"},
            {Ui.ERASER, "Clear its data"}, {Ui.TRASH, "Remove from Library"},
        };
        for (int i = 0; i < rows.length; i++) {
            final int which = i;
            boolean danger = i >= 3;
            LinearLayout r = Ui.row(c);
            r.setMinimumHeight(Ui.dp(52));
            r.setPadding(Ui.dp(10), 0, Ui.dp(10), 0);
            android.widget.ImageView g = new android.widget.ImageView(c);
            g.setImageDrawable(new Ui.Glyph(rows[i][0], 22, danger ? Ui.danger() : Ui.ink()));
            r.addView(g, new LinearLayout.LayoutParams(Ui.dp(22), Ui.dp(22)));
            TextView t = Ui.body(c, rows[i][1]);
            t.setTextColor(danger ? Ui.danger() : Ui.ink());
            t.setPadding(Ui.dp(16), 0, 0, 0);
            r.addView(t, Ui.weight());
            r.setBackground(Ui.pressable(Ui.round(0, 14), 14));
            r.setOnClickListener(v -> {
                home.leave(layer[0]);
                switch (which) {
                    case 0:
                        home.open(a);
                        break;
                    case 1:
                        home.push(new LocalApp(a.optString("id"), a.optString("name")));
                        break;
                    case 2:
                        Home.send("home:share:" + a.optInt("n"));
                        break;
                    case 3:
                        clear(home, a);
                        break;
                    default:
                        remove(home, a);
                        break;
                }
            });
            col.addView(r, Ui.fill());
        }
        layer[0] = home.sheet(col);
    }

    static void clear(final Home home, final JSONObject a) {
        home.alert("Clear " + a.optString("name") + "'s data?",
                "Everything it keeps on this phone is deleted: its settings, saved work and files. This can't be undone.",
                "Cancel", "Clear data", true, () -> {
                    Home.send("home:clear:" + a.optInt("n"));
                    home.toast("Cleared " + a.optString("name") + "'s data");
                });
    }

    static void remove(final Home home, final JSONObject a) {
        home.alert("Remove " + a.optString("name") + "?",
                "It leaves your Library, with everything it keeps on this phone. Open its link again to get it back.",
                "Cancel", "Remove", true, () -> {
                    Home.send("home:remove:" + a.optInt("n"));
                    home.toast("Removed " + a.optString("name"));
                });
    }

    // ---- Home -------------------------------------------------------------

    static final class Front extends Page {
        boolean pasteable;

        Front() {
            title = "Home";
        }

        @Override
        boolean usesLibrary() {
            return true;
        }

        @Override
        boolean usesAccount() {
            return true;
        }

        @Override
        void shown() {
            boolean now = linkCopied();
            if (now != pasteable) {
                refill();
            }
        }

        @Override
        void fill() {
            // Krate's name and mark, and the account at the end.
            LinearLayout bar = Ui.row(c);
            bar.setPadding(0, Ui.dp(4), 0, Ui.dp(6));
            StackMark mark = new StackMark(c, 30);
            bar.addView(mark, new LinearLayout.LayoutParams(Ui.dp(30), Ui.dp(30)));
            TextView name = Ui.text(c, "Krate", 24, 700, Ui.ink());
            name.setPadding(Ui.dp(10), 0, 0, 0);
            name.setAccessibilityHeading(true);
            bar.addView(name, Ui.weight());
            JSONObject me = Account.me();
            View who;
            if (Account.signedIn()) {
                who = Page.avatar(c, me.optString("name", me.optString("login")), me.optString("avatar_url"), 36);
            } else {
                FrameLayout f = new FrameLayout(c);
                f.setBackground(Ui.round(Ui.surface2(), 18));
                android.widget.ImageView g = new android.widget.ImageView(c);
                g.setImageDrawable(new Ui.Glyph(Ui.PERSON, 20, Ui.ink2()));
                f.addView(g, new FrameLayout.LayoutParams(Ui.dp(20), Ui.dp(20), Gravity.CENTER));
                f.setLayoutParams(new LinearLayout.LayoutParams(Ui.dp(36), Ui.dp(36)));
                who = f;
            }
            who.setContentDescription("Account");
            who.setOnClickListener(v -> home.select(3));
            who.setFocusable(true);
            Ui.squish(who, 0.92f);
            bar.addView(who);
            body.addView(bar, Ui.fill());
            if (!home.hasLayers()) {
                mark.stackIn();
            }

            pasteable = linkCopied();
            if (pasteable) {
                body.addView(pasteCard(), Ui.margins(Ui.fill(), 0, Ui.dp(12), 0, 0));
            }

            ArrayList<JSONObject> apps = library(home);
            if (apps.isEmpty()) {
                body.addView(welcomeCard(), Ui.margins(Ui.fill(), 0, Ui.dp(14), 0, 0));
            } else {
                heading("Recently opened", null, "See all", v -> home.select(2));
                Snap row = new Snap(c, Ui.dp(14), Ui.margin(home.width()));
                for (int i = 0; i < Math.min(10, apps.size()); i++) {
                    final JSONObject a = apps.get(i);
                    LinearLayout t = Ui.column(c);
                    t.setGravity(Gravity.CENTER_HORIZONTAL);
                    t.addView(Page.icon(c, a.optString("sha"), 64));
                    TextView n = Ui.lines(Ui.text(c, a.optString("name"), 13.5f, 500, Ui.ink()), 2);
                    n.setGravity(Gravity.CENTER);
                    n.setPadding(0, Ui.dp(8), 0, 0);
                    t.addView(n);
                    t.setOnClickListener(v -> home.open(a));
                    t.setOnLongClickListener(v -> {
                        actions(home, a);
                        return true;
                    });
                    t.setContentDescription("Open " + a.optString("name"));
                    Ui.squish(t, 0.94f);
                    row.add(t, Ui.dp(76), ViewGroup.LayoutParams.WRAP_CONTENT);
                }
                StorePages.bleed(this, row);
                row.setTag("tour:recent");
            }

            // The Store's picks, then its first shelf.
            JSONObject front = StorePages.store;
            if (front == null) {
                if (!StorePages.offline) {
                    StorePages.load(false, this::refill);
                }
                return;
            }
            JSONArray sections = front.optJSONArray("sections");
            boolean picks = false;
            for (int i = 0; sections != null && i < sections.length(); i++) {
                JSONObject sec = sections.optJSONObject(i);
                ArrayList<JSONObject> list = StorePages.visible(sec == null ? null : sec.optJSONArray("apps"));
                if (list.isEmpty()) {
                    continue;
                }
                if (!picks && "hero".equals(sec.optString("kind"))) {
                    heading(sec.optString("title", "Start here"), sec.optString("subtitle", "Picked by Krate"),
                            "See all", v -> home.select(1));
                    StorePages.bleed(this, StorePages.heroes(this, list));
                    picks = true;
                } else if (!"hero".equals(sec.optString("kind"))) {
                    heading("From the Store", sec.optString("title"), "See all", v -> home.select(1));
                    StorePages.bleed(this, StorePages.shelf(this, list));
                    break;
                }
            }
        }

        private View pasteCard() {
            LinearLayout card = Ui.row(c);
            card.setBackground(Ui.pressable(Ui.outlined(Ui.accentSoft(), Ui.CARD, Ui.withAlpha(Ui.accent(), 0.25f)), Ui.CARD));
            card.setPadding(Ui.dp(14), Ui.dp(14), Ui.dp(14), Ui.dp(14));
            card.addView(Page.tile(c, Ui.LINK, Ui.accent()));
            LinearLayout words = Ui.column(c);
            words.setPadding(Ui.dp(12), 0, Ui.dp(8), 0);
            words.addView(Ui.headline(c, "Open the link you copied"));
            TextView s = Ui.sub(c, "Someone sent you a Krate app? It opens right here.");
            s.setTextSize(14);
            s.setPadding(0, Ui.dp(3), 0, 0);
            words.addView(s);
            card.addView(words, Ui.weight());
            android.widget.ImageView ch = new android.widget.ImageView(c);
            ch.setImageDrawable(new Ui.Glyph(Ui.ARROW_RIGHT, 20, Ui.accent()));
            card.addView(ch, new LinearLayout.LayoutParams(Ui.dp(20), Ui.dp(20)));
            card.setOnClickListener(v -> pasteLink());
            Ui.squish(card, 0.98f);
            Ui.rise(card, 8, 500, 80);
            return card;
        }

        /** A copied link, by the clipboard's own label: read only when tapped. */
        private boolean linkCopied() {
            if (Build.VERSION.SDK_INT < 31) {
                return false;
            }
            ClipboardManager cm = (ClipboardManager) c.getSystemService(Context.CLIPBOARD_SERVICE);
            ClipDescription d = cm == null ? null : cm.getPrimaryClipDescription();
            if (d == null || !d.hasMimeType(ClipDescription.MIMETYPE_TEXT_PLAIN)) {
                return false;
            }
            try {
                return d.getClassificationStatus() == ClipDescription.CLASSIFICATION_COMPLETE
                        && d.getConfidenceScore(android.view.textclassifier.TextClassifier.TYPE_URL) > 0.5f;
            } catch (Exception e) {
                return false;
            }
        }

        private void pasteLink() {
            ClipboardManager cm = (ClipboardManager) c.getSystemService(Context.CLIPBOARD_SERVICE);
            ClipData clip = cm == null ? null : cm.getPrimaryClip();
            String text = clip == null || clip.getItemCount() == 0 || clip.getItemAt(0).getText() == null ? ""
                    : clip.getItemAt(0).getText().toString().trim();
            java.util.regex.Matcher m = java.util.regex.Pattern.compile("https?://\\S+").matcher(text);
            String link = m.find() ? m.group() : "";
            if (!link.contains("krate.tech") && !link.endsWith(".krate")) {
                home.alert("That isn't a Krate link",
                        "The link you copied goes somewhere else. Krate opens links to Krate apps, like hub.krate.tech/a/...",
                        null, "OK", false, null);
                return;
            }
            home.activity.krateOpenLink(link);
        }

        private View welcomeCard() {
            LinearLayout card = Ui.card(c);
            card.setPadding(Ui.dp(20), Ui.dp(22), Ui.dp(20), Ui.dp(20));
            FrameLayout ic = new FrameLayout(c);
            android.widget.ImageView doc = new android.widget.ImageView(c);
            doc.setImageDrawable(Page.docIcon(c));
            ic.addView(doc, new FrameLayout.LayoutParams(Ui.dp(56), Ui.dp(56)));
            card.addView(ic, new LinearLayout.LayoutParams(Ui.dp(56), Ui.dp(56)));
            TextView t = Ui.title3(c, "Open an app someone sent you");
            t.setPadding(0, Ui.dp(14), 0, Ui.dp(6));
            card.addView(t);
            TextView w = Ui.sub(c, "Tap a Krate link in Messages, WhatsApp or Gmail, or open a .krate file from Files. It opens here in seconds.");
            w.setLineSpacing(0, 1.35f);
            card.addView(w);
            // Side by side where both read in full, else one above the other.
            boolean narrow = home.width() < Ui.dp(440);
            LinearLayout buttons = narrow ? Ui.column(c) : Ui.row(c);
            buttons.setPadding(0, Ui.dp(18), 0, 0);
            TextView browse = Ui.darkPill(c, "Browse the Store", v -> home.select(1));
            TextView file = Ui.outlinePill(c, "Open a file", v -> Home.send("home:files"));
            if (narrow) {
                buttons.addView(browse, Ui.margins(Ui.fill(), 0, 0, 0, Ui.dp(10)));
                buttons.addView(file, Ui.fill());
            } else {
                buttons.addView(browse, Ui.margins(Ui.weight(), 0, 0, Ui.dp(10), 0));
                buttons.addView(file, Ui.weight());
            }
            card.addView(buttons, Ui.fill());
            card.setTag("tour:welcome");
            Ui.rise(card, 10, 600, 60);
            return card;
        }
    }

    // ---- Library ---------------------------------------------------------

    static final class Library extends Page {
        Library() {
            title = "Library";
        }

        @Override
        boolean usesLibrary() {
            return true;
        }

        @Override
        void fill() {
            View file = Ui.iconButton(c, new Ui.Glyph(Ui.DOC_PLUS, 24, Ui.ink()), "Open a file",
                    v -> Home.send("home:files"));
            View gear = Ui.iconButton(c, new Ui.Glyph(Ui.SLIDERS, 24, Ui.ink()), "Apps and permissions",
                    v -> home.push(new AccountPages.Apps()));
            largeTitle("Library", file, gear);
            ArrayList<JSONObject> apps = library(home);
            if (apps.isEmpty()) {
                body.addView(StorePages.emptyState(c, Ui.LIBRARY, "Apps you open show up here",
                        "Open a Krate link someone sent you, or a .krate file from Files, Messages or WhatsApp.",
                        Ui.outlinePill(c, "Open a file", v -> Home.send("home:files"))), Ui.fill());
                return;
            }
            TextView n = Ui.sub(c, Page.plural(apps.size(), "app", "apps") + " on this phone");
            n.setPadding(0, 0, 0, Ui.dp(4));
            body.addView(n);
            for (int i = 0; i < apps.size(); i++) {
                View r = appRow(this, apps.get(i), i < apps.size() - 1);
                body.addView(r, Ui.fill());
                if (i == 0) {
                    r.setTag("tour:first");
                }
            }
            TextView tip = Ui.foot(c, "Touch and hold an app to share it, clear its data or remove it.");
            tip.setGravity(Gravity.CENTER);
            tip.setPadding(0, Ui.dp(22), 0, 0);
            body.addView(tip, Ui.fill());
        }
    }

    // ---- one app this phone keeps -------------------------------------------

    static final class LocalApp extends Page {
        final String id;

        LocalApp(String appId, String name) {
            id = appId;
            title = name;
        }

        @Override
        boolean usesLibrary() {
            return true;
        }

        JSONObject app() {
            JSONArray a = home.apps();
            for (int i = 0; i < a.length(); i++) {
                JSONObject o = a.optJSONObject(i);
                if (o != null && id.equals(o.optString("id"))) {
                    return o;
                }
            }
            return null;
        }

        @Override
        void fill() {
            final JSONObject a = app();
            if (a == null) {
                // Removed: back to where the person was.
                Home.main().post(() -> {
                    if (home.top() == this) {
                        home.pop();
                    }
                });
                return;
            }
            LinearLayout head = Ui.row(c);
            head.setGravity(Gravity.TOP);
            FrameLayout ic = Page.icon(c, a.optString("sha"), 96);
            head.addView(ic);
            LinearLayout words = Ui.column(c);
            words.setPadding(Ui.dp(16), Ui.dp(2), 0, 0);
            TextView n = Ui.lines(Ui.title2(c, a.optString("name")), 3);
            n.setAccessibilityHeading(true);
            words.addView(n);
            String v = a.optString("version", "");
            words.addView(Ui.foot(c, (v.isEmpty() ? "" : "Version " + v + " \u00b7 ") + Page.size(a.optLong("size"))));
            TextView open = Ui.darkPill(c, "Open", x -> home.open(a));
            open.setMinHeight(0);
            Ui.tall(open, 40);
            open.setPadding(Ui.dp(28), 0, Ui.dp(28), 0);
            open.setContentDescription("Open " + a.optString("name"));
            LinearLayout.LayoutParams op = Ui.wrap();
            op.topMargin = Ui.dp(8);
            words.addView(open, op);
            head.addView(words, Ui.weight());
            body.addView(head, Ui.fill());
            String line = a.optString("line", "");
            if (!line.isEmpty()) {
                TextView l = Ui.body(c, line);
                l.setLineSpacing(0, 1.3f);
                l.setPadding(0, Ui.dp(16), 0, 0);
                body.addView(l);
            }

            groupHeading("What it can use");
            LinearLayout uses = group();
            JSONArray list = a.optJSONArray("uses");
            if (list == null || list.length() == 0) {
                row(uses, Ui.SHIELD_OK, Ui.green(), "Nothing beyond its own screen", null, null, false, null);
            } else {
                for (int i = 0; i < list.length(); i++) {
                    JSONObject u = list.optJSONObject(i);
                    if (u == null) {
                        continue;
                    }
                    row(uses, useGlyph(u.optString("words")), Ui.accent(), u.optString("words"),
                            u.optBoolean("needed") ? "It needs this to open" : "It asks when it wants this", null, false, null);
                }
            }
            groupFoot("Before it opens, Krate shows what it wants to use, and you decide. It asks every time.");

            groupHeading("On this phone");
            LinearLayout info = group();
            row(info, Ui.DOC, Ui.ink2(), "The app", null, Page.size(a.optLong("size")), false, null);
            row(info, Ui.DRIVE, Ui.ink2(), "What it keeps", null, Page.size(a.optLong("data")), false, null);
            row(info, Ui.STORE, Ui.ink2(), "From", null, a.optBoolean("from_hub") ? "The Store" : "A link or file", false, null);

            groupHeading("Manage");
            LinearLayout acts = group();
            final JSONObject card = storeCard(a);
            if (card != null) {
                row(acts, Ui.STORE, Ui.accent(), "See it in the Store", null, null, true,
                        x -> home.push(new StorePages.AppPage(card)));
            }
            if (a.optBoolean("from_hub") || card != null) {
                row(acts, Ui.REFRESH, Ui.accent(), "Check for updates", null, null, false, x -> {
                    home.toast("Checking for a newer version\u2026");
                    Home.send("home:update:" + a.optInt("n"));
                });
            }
            row(acts, Ui.SHARE, Ui.accent(), "Share this app", "Sends the app itself, so it opens without the internet",
                    null, false, x -> Home.send("home:share:" + a.optInt("n")));
            row(acts, Ui.ERASER, Ui.danger(), "Clear its data", null, null, false, x -> clear(home, a));
            row(acts, Ui.TRASH, Ui.danger(), "Remove from Library", null, null, false, x -> remove(home, a));
        }

        /** The store's card for this app, if the store lists its bytes. */
        private JSONObject storeCard(JSONObject a) {
            JSONObject front = StorePages.store;
            JSONArray sections = front == null ? null : front.optJSONArray("sections");
            String sha = a.optString("sha");
            for (int i = 0; sections != null && i < sections.length(); i++) {
                JSONArray apps = sections.optJSONObject(i).optJSONArray("apps");
                for (int k = 0; apps != null && k < apps.length(); k++) {
                    JSONObject o = apps.optJSONObject(k);
                    if (o != null && sha.equals(StorePages.hash(o))) {
                        return o;
                    }
                }
            }
            return null;
        }
    }
}
