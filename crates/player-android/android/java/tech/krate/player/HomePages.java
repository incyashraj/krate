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
 * iPhone Player has them: the person's apps, Discover's picks, a link
 * copied from a chat, and every app this phone keeps, with what each may
 * use and what it keeps here.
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
                        share(home, a);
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

    /**
     * Share an app the way the person it goes to can open it: an app
     * Discover lists goes as its link, which opens in Krate, or in any
     * browser where Krate is not there yet; any other goes as the file.
     */
    static void share(final Home home, final JSONObject a) {
        String link = link(a);
        if (link == null) {
            Home.send("home:share:" + a.optInt("n"));
        } else {
            StorePages.shareLink(home.activity, a.optString("name"), link);
        }
    }

    /**
     * The app's Discover link, the page a browser shows with Open it, if
     * Discover lists these bytes. (The hub's /a/ with the full hash serves
     * the bare file, which a browser only downloads, so it is never sent.)
     */
    static String link(JSONObject a) {
        JSONObject card = storeCard(a);
        String url = card == null ? "" : card.optString("url", "");
        return url.isEmpty() ? null : url;
    }

    /** The store's card for this app, if the store lists its bytes. */
    static JSONObject storeCard(JSONObject a) {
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

    /**
     * A frame whose children float a few dp up and down, each on its own slow
     * beat. The float is drawn, not set on the views: moving a view tells
     * accessibility it moved, sixty times a second, which floods a screen
     * reader and keeps every tool that waits for the screen to settle
     * waiting. A child takes part when its tag is its place, 0 to 3.
     */
    static final class Floating extends FrameLayout {
        private long start = -1;
        private long after;
        private boolean on;

        Floating(Context c) {
            super(c);
        }

        /** Start floating, the first icon `delay` ms from the first frame. */
        void floatFrom(long delay) {
            after = delay;
            on = true;
            invalidate();
        }

        @Override
        protected boolean drawChild(android.graphics.Canvas canvas, View child, long time) {
            if (!on || !(child.getTag() instanceof Integer)) {
                return super.drawChild(canvas, child, time);
            }
            long now = android.os.SystemClock.uptimeMillis();
            if (start < 0) {
                start = now;
            }
            int n = (Integer) child.getTag();
            long t = now - start - after - 450L * n;
            float dy = 0;
            if (t > 0) {
                // Down and back up again, easing at each end, as an
                // accelerate-decelerate animator played back and forth.
                double period = 2.0 * (2400 + 350L * n);
                dy = (float) (-Ui.dp(2.5f) * Math.cos(2 * Math.PI * (t % (long) period) / period));
            }
            int saved = canvas.save();
            canvas.translate(0, dy);
            boolean more = super.drawChild(canvas, child, time);
            canvas.restoreToCount(saved);
            return more;
        }

        @Override
        protected void dispatchDraw(android.graphics.Canvas canvas) {
            super.dispatchDraw(canvas);
            if (on && isAttachedToWindow()) {
                postInvalidateOnAnimation();
            }
        }

        @Override
        protected void onAttachedToWindow() {
            super.onAttachedToWindow();
            if (on) {
                invalidate();
            }
        }
    }

    /**
     * Home, as the iPhone has it: Krate's mark and name at the start of the
     * bar, a file button and the person's picture at its end, no greeting.
     * A link the person copied comes first. Before anything was opened one
     * card shows what Krate holds -- mini apps and games, a few of the
     * index's own icons fanned out over it -- and the way to Discover; once
     * something was opened that card is gone and Your apps leads, set out
     * as a home screen sets out apps. Discover's picks come after.
     */
    static final class Front extends Page {
        boolean pasteable;
        /** The fan's icons have eased in once this run: later fills just show them. */
        static boolean fanArrived;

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
            header();
            pasteable = linkCopied();
            if (pasteable) {
                body.addView(pasteCard(), Ui.margins(Ui.fill(), 0, Ui.dp(8), 0, 0));
            }
            JSONObject front = StorePages.store;
            if (front == null && !StorePages.offline) {
                StorePages.load(false, this::refill);
            }
            ArrayList<JSONObject> apps = library(home);
            if (apps.isEmpty()) {
                body.addView(welcomeCard(fan(front)), Ui.margins(Ui.fill(), 0, Ui.dp(pasteable ? 12 : 8), 0, 0));
            } else {
                yourApps(apps);
            }
            picks(front);
        }

        /** Krate's mark and name; Open a file and the account at the end. */
        private void header() {
            LinearLayout bar = Ui.row(c);
            bar.setPadding(0, 0, 0, Ui.dp(4));
            bar.setMinimumHeight(Ui.dp(52));
            StackMark mark = new StackMark(c, 28);
            bar.addView(mark, new LinearLayout.LayoutParams(Ui.dp(28), Ui.dp(28)));
            TextView name = Ui.oneLine(Ui.text(c, "Krate", 24, 700, Ui.ink()));
            name.setLetterSpacing(-0.015f);
            name.setPadding(Ui.dp(10), 0, 0, 0);
            name.setAccessibilityHeading(true);
            bar.addView(name, Ui.weight());
            View file = Ui.iconButton(c, new Ui.Glyph(Ui.FOLDER, 24, Ui.ink()), "Open a file",
                    v -> Home.send("home:files"));
            file.setTag("home:file");
            bar.addView(file);
            bar.addView(accountButton());
            body.addView(bar, Ui.fill());
            if (!home.hasLayers()) {
                mark.stackIn();
            }
        }

        /** The person's picture, or the person glyph, 34 dp in a 48 dp touch. */
        private View accountButton() {
            JSONObject me = Account.me();
            View face;
            String said;
            if (Account.signedIn()) {
                String who = me.optString("name", me.optString("login"));
                face = Page.avatar(c, who, me.optString("avatar_url"), 34);
                said = "Account, signed in as " + who;
            } else {
                FrameLayout f = new FrameLayout(c);
                f.setBackground(Ui.round(Ui.surface2(), 17));
                android.widget.ImageView g = new android.widget.ImageView(c);
                g.setImageDrawable(new Ui.Glyph(Ui.PERSON, 20, Ui.ink2()));
                f.addView(g, new FrameLayout.LayoutParams(Ui.dp(20), Ui.dp(20), Gravity.CENTER));
                face = f;
                said = "Account, signed out";
            }
            face.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
            FrameLayout touch = new FrameLayout(c);
            touch.addView(face, new FrameLayout.LayoutParams(Ui.dp(34), Ui.dp(34), Gravity.CENTER));
            touch.setContentDescription(said);
            touch.setOnClickListener(v -> home.select(3));
            touch.setBackground(Ui.pressable(Ui.round(0, 24), 24));
            Ui.squish(touch, 0.92f);
            touch.setLayoutParams(new LinearLayout.LayoutParams(Ui.dp(48), Ui.dp(48)));
            return touch;
        }

        /** Up to four of the index's apps, the first pick in the middle. */
        private static ArrayList<JSONObject> fan(JSONObject front) {
            ArrayList<JSONObject> out = new ArrayList<>();
            JSONArray sections = front == null ? null : front.optJSONArray("sections");
            java.util.HashSet<String> seen = new java.util.HashSet<>();
            for (int i = 0; sections != null && i < sections.length() && out.size() < 4; i++) {
                JSONObject sec = sections.optJSONObject(i);
                for (JSONObject a : StorePages.visible(sec == null ? null : sec.optJSONArray("apps"))) {
                    if (out.size() < 4 && seen.add(StorePages.hash(a))) {
                        out.add(a);
                    }
                }
            }
            return out;
        }

        /**
         * Each icon's side, its middle from the fan's middle and top, and its
         * tilt in degrees: the first two in the middle a size larger and
         * nearly upright, the outer two lower and tilted out -- one even arc.
         */
        private static final float[][] SPOTS = {
            {80, -46, 58, -4.6f}, {80, 46, 58, 4.6f}, {64, -132, 74, -12.6f}, {64, 132, 74, 12.6f},
        };

        /** The first card before anything was opened. */
        private View welcomeCard(ArrayList<JSONObject> apps) {
            LinearLayout card = Ui.card(c);
            card.setClipToOutline(false);
            card.setPadding(Ui.dp(20), Ui.dp(18), Ui.dp(20), Ui.dp(20));
            if (!apps.isEmpty() || !StorePages.offline) {
                card.addView(fanView(apps), new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, Ui.dp(118)));
            }
            TextView t = Ui.title2(c, "Mini apps and games");
            t.setAccessibilityHeading(true);
            t.setPadding(0, Ui.dp(14), 0, Ui.dp(6));
            card.addView(t);
            TextView w = Ui.sub(c, "Made by people with Krate. Each one is checked before it is listed, and runs right in Krate.");
            w.setLineSpacing(0, 1.32f);
            card.addView(w);
            TextView go = Ui.darkPill(c, "Discover", v -> home.select(1));
            go.setContentDescription("Discover mini apps and games");
            card.addView(go, Ui.margins(Ui.fill(), 0, Ui.dp(18), 0, 0));
            card.setTag("tour:welcome");
            Ui.rise(card, 10, 600, 60);
            return card;
        }

        /** The fan of icons: drawn back to front, so the middle pair lies on top. */
        private View fanView(final ArrayList<JSONObject> apps) {
            final Floating fan = new Floating(c);
            fan.setClipChildren(false);
            fan.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
            final boolean arriving = !fanArrived && !apps.isEmpty() && !Ui.still(c);
            if (!apps.isEmpty()) {
                fanArrived = true;
            }
            final ArrayList<View> holders = new ArrayList<>();
            for (int n = SPOTS.length - 1; n >= 0; n--) {
                if (n >= apps.size()) {
                    continue;
                }
                float[] spot = SPOTS[n];
                FrameLayout icon = Page.icon(c, StorePages.hash(apps.get(n)), (int) spot[0]);
                icon.setElevation(Ui.dp(n < 2 ? 8 : 5));
                FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(Ui.dp(spot[0]), Ui.dp(spot[0]),
                        Gravity.TOP | Gravity.CENTER_HORIZONTAL);
                lp.topMargin = Ui.dp(spot[2] - spot[0] / 2);
                fan.addView(icon, lp);
                icon.setRotation(spot[3]);
                icon.setTag(n);
                holders.add(icon);
            }
            // The fan was set out for a 360 dp card; a narrower one draws it
            // closer, so the outer icons always stay inside.
            fan.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, or, ob) -> {
                float k = Math.min(1f, (r - l) / (float) Ui.dp(360));
                for (View h : holders) {
                    h.setTranslationX(Ui.dp(SPOTS[(Integer) h.getTag()][1] * k));
                }
            });
            if (arriving) {
                for (View h : holders) {
                    int n = (Integer) h.getTag();
                    h.setAlpha(0f);
                    h.setScaleX(0.92f);
                    h.setScaleY(0.92f);
                    h.setTranslationY(Ui.dp(10));
                    h.animate().alpha(1f).scaleX(1f).scaleY(1f).translationY(0).setStartDelay(60L * n)
                            .setDuration(520).setInterpolator(Ui.rise()).start();
                }
            }
            // A slow float, each icon on its own beat; none when the phone's
            // animations are off.
            if (!Ui.still(c)) {
                fan.floatFrom(arriving ? 700 : 0);
            }
            return fan;
        }

        /** The person's apps, four across (six on a wide screen), two rows at most. */
        private void yourApps(ArrayList<JSONObject> apps) {
            heading("Your apps", null, "See all", v -> home.select(2));
            int side = Ui.margin(home.width());
            int inner = home.width() - home.insetLeft - home.insetRight - 2 * side;
            int cols = inner / Ui.density >= 560 ? 6 : 4;
            LinearLayout grid = Ui.column(c);
            int shown = Math.min(apps.size(), 2 * cols);
            for (int i = 0; i < shown; i += cols) {
                LinearLayout row = Ui.row(c);
                row.setGravity(Gravity.TOP);
                for (int k = i; k < i + cols; k++) {
                    if (k < shown) {
                        row.addView(gridCell(apps.get(k)), Ui.weight());
                    } else {
                        // An empty place: a bare View told to wrap takes all
                        // the height it is offered, so it is given none.
                        row.addView(new View(c), new LinearLayout.LayoutParams(0, 0, 1f));
                    }
                }
                grid.addView(row, Ui.margins(Ui.fill(), 0, i == 0 ? 0 : Ui.dp(14), 0, 0));
            }
            grid.setTag("tour:recent");
            body.addView(grid, Ui.fill());
        }

        private View gridCell(final JSONObject a) {
            LinearLayout t = Ui.column(c);
            t.setGravity(Gravity.CENTER_HORIZONTAL);
            t.setPadding(Ui.dp(2), Ui.dp(4), Ui.dp(2), Ui.dp(4));
            t.addView(Page.icon(c, a.optString("sha"), 64));
            TextView n = Ui.lines(Ui.text(c, a.optString("name"), 13, 500, Ui.ink()), 2);
            n.setGravity(Gravity.CENTER);
            n.setPadding(0, Ui.dp(7), 0, 0);
            t.addView(n, Ui.fill());
            t.setBackground(Ui.pressable(Ui.round(0, 16), 16));
            t.setOnClickListener(v -> home.open(a));
            t.setOnLongClickListener(v -> {
                actions(home, a);
                return true;
            });
            t.setContentDescription("Open " + a.optString("name"));
            Ui.squish(t, 0.94f);
            return t;
        }

        /** Discover's own picks; before there are any, its first list. */
        private void picks(JSONObject front) {
            JSONArray sections = front == null ? null : front.optJSONArray("sections");
            JSONObject pick = null;
            ArrayList<JSONObject> list = null;
            for (int i = 0; sections != null && i < sections.length(); i++) {
                JSONObject sec = sections.optJSONObject(i);
                ArrayList<JSONObject> l = StorePages.visible(sec == null ? null : sec.optJSONArray("apps"));
                if (l.isEmpty()) {
                    continue;
                }
                if ("hero".equals(sec.optString("kind"))) {
                    pick = sec;
                    list = l;
                    break;
                }
                if (pick == null) {
                    pick = sec;
                    list = l;
                }
            }
            if (pick == null) {
                return;
            }
            boolean hero = "hero".equals(pick.optString("kind"));
            heading(hero ? pick.optString("title", "Start here") : "From Discover",
                    hero ? pick.optString("subtitle", "") : pick.optString("title"), "See all", v -> home.select(1));
            View more = body.getChildAt(body.getChildCount() - 1);
            if (more instanceof LinearLayout && ((LinearLayout) more).getChildCount() > 1) {
                ((LinearLayout) more).getChildAt(1).setContentDescription("See more in Discover");
            }
            ArrayList<JSONObject> five = new ArrayList<>(list.subList(0, Math.min(5, list.size())));
            StorePages.bleed(this, StorePages.heroes(this, five));
        }

        private View pasteCard() {
            LinearLayout card = Ui.row(c);
            card.setBackground(Ui.pressable(Ui.outlined(Ui.surface(), Ui.CARD, Ui.lineStrong()), Ui.CARD));
            card.setPadding(Ui.dp(14), Ui.dp(12), Ui.dp(12), Ui.dp(12));
            card.addView(Page.tile(c, Ui.LINK, Ui.accent()));
            LinearLayout words = Ui.column(c);
            words.setPadding(Ui.dp(12), 0, Ui.dp(10), 0);
            words.addView(Ui.headline(c, "Open the link you copied"));
            TextView s = Ui.sub(c, "It runs right here in Krate.");
            s.setPadding(0, Ui.dp(3), 0, 0);
            words.addView(s);
            card.addView(words, Ui.weight());
            TextView open = Ui.text(c, "Open", 15, 600, Ui.btnInk());
            open.setGravity(Gravity.CENTER);
            open.setMinWidth(Ui.dp(76));
            open.setPadding(Ui.dp(16), 0, Ui.dp(16), 0);
            open.setBackground(Ui.pressable(Ui.round(Ui.btn(), 20), 20));
            open.setOnClickListener(v -> pasteLink());
            Ui.tall(open, 40);
            open.setContentDescription("Open the link you copied");
            FrameLayout touch = new FrameLayout(c);
            touch.setMinimumHeight(Ui.dp(48));
            touch.addView(open, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.CENTER));
            card.addView(touch);
            card.setOnClickListener(v -> pasteLink());
            card.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
            Ui.squish(card, 0.98f);
            Ui.rise(card, 8, 500, 80);
            return card;
        }

        /**
         * A link on the clipboard, by the clipboard's own description: on
         * Android 12 and later it is never read until the person taps, so the
         * phone shows no "pasted from your clipboard" notice. A clip the
         * person already used or turned down does not bring the card back.
         */
        private boolean linkCopied() {
            ClipboardManager cm = (ClipboardManager) c.getSystemService(Context.CLIPBOARD_SERVICE);
            ClipDescription d = cm == null ? null : cm.getPrimaryClipDescription();
            if (d == null || !d.hasMimeType(ClipDescription.MIMETYPE_TEXT_PLAIN)
                    || d.getTimestamp() == Net.prefs.getLong("pasteSeen", -1)) {
                return false;
            }
            if (Build.VERSION.SDK_INT < 31) {
                // No classifier and no notice before Android 12: read it.
                return !krateLink(clipText(cm)).isEmpty();
            }
            try {
                return d.getClassificationStatus() == ClipDescription.CLASSIFICATION_COMPLETE
                        && d.getConfidenceScore(android.view.textclassifier.TextClassifier.TYPE_URL) > 0.5f;
            } catch (Exception e) {
                return false;
            }
        }

        private static String clipText(ClipboardManager cm) {
            ClipData clip = cm == null ? null : cm.getPrimaryClip();
            return clip == null || clip.getItemCount() == 0 || clip.getItemAt(0).getText() == null ? ""
                    : clip.getItemAt(0).getText().toString().trim();
        }

        /** The first Krate link in the words, or "". */
        static String krateLink(String text) {
            java.util.regex.Matcher m = java.util.regex.Pattern.compile("(https?|krate)://\\S+").matcher(text);
            while (m.find()) {
                String link = m.group();
                if (link.contains("krate.tech") || link.startsWith("krate://") || link.endsWith(".krate")) {
                    return link;
                }
            }
            return "";
        }

        private void pasteLink() {
            ClipboardManager cm = (ClipboardManager) c.getSystemService(Context.CLIPBOARD_SERVICE);
            ClipDescription d = cm == null ? null : cm.getPrimaryClipDescription();
            if (d != null) {
                Net.prefs.edit().putLong("pasteSeen", d.getTimestamp()).apply();
            }
            String link = krateLink(clipText(cm));
            refill();
            if (link.isEmpty()) {
                home.alert("That isn't a Krate link",
                        "The link you copied goes somewhere else. Krate opens links to mini apps and games made with Krate, like hub.krate.tech/a/\u2026",
                        null, "OK", false, null);
                return;
            }
            home.activity.krateOpenLink(link);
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
                // Two ways on: what Discover holds, or a file. Side by side
                // where both read in full, else one above the other.
                boolean stack = home.width() / Ui.density < 400 || Ui.fontScale > 1.15f;
                LinearLayout ways = stack ? Ui.column(c) : Ui.row(c);
                ways.setMinimumWidth(Ui.dp(stack ? 240 : 0));
                ways.addView(Ui.darkPill(c, "Discover", v -> home.select(1)), stack
                        ? Ui.margins(Ui.fill(), 0, 0, 0, Ui.dp(10)) : Ui.margins(Ui.wrap(), 0, 0, Ui.dp(10), 0));
                ways.addView(Ui.outlinePill(c, "Open a file", v -> Home.send("home:files")),
                        stack ? Ui.fill() : Ui.wrap());
                body.addView(StorePages.emptyState(c, Ui.LIBRARY, "Apps you open stay here",
                        "Mini apps and games you open from Discover, a Krate link or a .krate file wait here, one tap away.",
                        ways), Ui.fill());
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
            row(info, Ui.DISCOVER, Ui.ink2(), "From", null, a.optBoolean("from_hub") ? "Discover" : "A link or file", false, null);

            groupHeading("Manage");
            LinearLayout acts = group();
            final JSONObject card = storeCard(a);
            if (card != null) {
                row(acts, Ui.DISCOVER, Ui.accent(), "See it in Discover", null, null, true,
                        x -> home.push(new StorePages.AppPage(card)));
            }
            if (a.optBoolean("from_hub") || card != null) {
                row(acts, Ui.REFRESH, Ui.accent(), "Check for updates", null, null, false, x -> {
                    home.toast("Checking for a newer version\u2026");
                    Home.send("home:update:" + a.optInt("n"));
                });
            }
            final String link = link(a);
            if (link != null) {
                row(acts, Ui.SHARE, Ui.accent(), "Share link", "Opens in Krate, or in any browser", null, false,
                        x -> StorePages.shareLink(home.activity, a.optString("name"), link));
            }
            row(acts, Ui.DOC, Ui.accent(), link != null ? "Send the file" : "Share this app",
                    "The app itself, so it opens in Krate without the internet", null, false,
                    x -> Home.send("home:share:" + a.optInt("n")));
            row(acts, Ui.ERASER, Ui.danger(), "Clear its data", null, null, false, x -> clear(home, a));
            row(acts, Ui.TRASH, Ui.danger(), "Remove from Library", null, null, false, x -> remove(home, a));
        }

    }
}
