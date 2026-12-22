package tech.krate.player;

import android.content.Context;
import android.content.Intent;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.text.Editable;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.ArrayList;

/**
 * The Store tab, as the iPhone Player has it (crates/player-ios-web,
 * Store.swift): the hub's phone routes drawn as sections -- the picks one
 * card a page, shelves three apps a column -- category chips, search, a
 * full list, each app's page with its phone pictures, and each maker's page.
 * Open is the one button: nothing on Krate is bought.
 */
final class StorePages {
    private StorePages() {}

    // ---- the store's front page, kept for the session -----------------------

    static JSONObject store;
    static boolean loading;
    static boolean offline;
    private static final ArrayList<Runnable> WAITING = new ArrayList<>();

    /** The age or the hub changed: Home and the Store load again. */
    static void reload(Home home) {
        store = null;
        offline = false;
        for (ArrayList<Page> stack : home.stacks) {
            for (Page p : stack) {
                if (p instanceof Front || p instanceof HomePages.Front) {
                    p.refill();
                }
            }
        }
    }

    static void load(boolean again, Runnable then) {
        if (then != null) {
            WAITING.add(then);
        }
        if (loading || (store != null && !again)) {
            if (!loading) {
                tell();
            }
            return;
        }
        loading = true;
        Net.store("/phone/store", (code, o) -> {
            loading = false;
            if (code == 200 && o.has("sections")) {
                store = o;
                offline = false;
            } else {
                offline = store == null;
            }
            tell();
        });
    }

    private static void tell() {
        ArrayList<Runnable> now = new ArrayList<>(WAITING);
        WAITING.clear();
        for (Runnable r : now) {
            r.run();
        }
    }

    static final String[][] CATEGORIES = {
        {"games", "Games", Ui.GAME}, {"productivity", "Productivity", Ui.LIST},
        {"tools", "Tools", Ui.WRENCH}, {"media", "Media", Ui.PLAY},
        {"learning", "Learning", Ui.BOOK}, {"apps", "Other", Ui.GRID},
    };

    static String categoryGlyph(String id) {
        for (String[] c : CATEGORIES) {
            if (c[0].equals(id)) {
                return c[2];
            }
        }
        return Ui.GRID;
    }

    static String categoryWords(JSONObject a) {
        String w = a.optString("category_words", "");
        if (!w.isEmpty()) {
            return w;
        }
        for (String[] c : CATEGORIES) {
            if (c[0].equals(a.optString("category"))) {
                return c[1];
            }
        }
        return "App";
    }

    static String age(JSONObject a) {
        String g = a.optString("age", "");
        if (g.isEmpty() || "null".equals(g)) {
            return "";
        }
        return g.endsWith("+") ? g : g + "+";
    }

    static String hash(JSONObject a) {
        String h = a.optString("hash", "");
        return h.isEmpty() ? a.optString("id", "") : h;
    }

    // ---- the person's own filters ---------------------------------------

    /** Makers this phone blocked: [{id, name}], in the home's settings. */
    static JSONArray blocked() {
        try {
            return new JSONArray(Net.prefs.getString("blocked", "[]"));
        } catch (Exception e) {
            return new JSONArray();
        }
    }

    static boolean isBlocked(JSONObject a) {
        JSONObject m = a.optJSONObject("maker");
        String id = m == null ? "" : m.optString("id", "");
        String name = m == null ? a.optString("author", "") : m.optString("name", a.optString("author", ""));
        JSONArray b = blocked();
        for (int i = 0; i < b.length(); i++) {
            JSONObject o = b.optJSONObject(i);
            if (o == null) {
                continue;
            }
            if (!id.isEmpty() && id.equals(o.optString("id"))) {
                return true;
            }
            if (id.isEmpty() && !name.isEmpty() && name.equals(o.optString("name"))) {
                return true;
            }
        }
        return false;
    }

    static ArrayList<JSONObject> visible(JSONArray list) {
        ArrayList<JSONObject> out = new ArrayList<>();
        for (int i = 0; list != null && i < list.length(); i++) {
            JSONObject a = list.optJSONObject(i);
            if (a != null && !isBlocked(a)) {
                out.add(a);
            }
        }
        return out;
    }

    /** The age this phone opens apps up to: 4, 9, 13, 16 or 18. */
    static int ageLimit() {
        try {
            return Integer.parseInt(Net.age().replace("+", ""));
        } catch (Exception e) {
            return 18;
        }
    }

    static boolean aboveAge(JSONObject a) {
        try {
            return Integer.parseInt(age(a).replace("+", "")) > ageLimit();
        } catch (Exception e) {
            return false;
        }
    }

    // ---- cells ----------------------------------------------------------

    /** An app in a shelf, a list or a result: icon, name, one line, Open. */
    static LinearLayout appRow(final Page p, final JSONObject a, boolean rule) {
        Context c = p.c;
        LinearLayout col = Ui.column(c);
        LinearLayout r = Ui.row(c);
        r.setPadding(0, Ui.dp(10), 0, Ui.dp(10));
        r.addView(Page.icon(c, hash(a), 60));
        LinearLayout words = Ui.column(c);
        words.setPadding(Ui.dp(12), 0, Ui.dp(10), 0);
        words.addView(Ui.oneLine(Ui.text(c, a.optString("name", "App"), 16.5f, 600, Ui.ink())));
        String line = a.optString("summary", "");
        if (!line.isEmpty()) {
            TextView s = Ui.lines(Ui.sub(c, line), 2);
            s.setTextSize(14);
            s.setPadding(0, Ui.dp(2), 0, 0);
            words.addView(s);
        }
        String meta = categoryWords(a) + (age(a).isEmpty() ? "" : " \u00b7 " + age(a));
        TextView m = Ui.oneLine(Ui.foot(c, meta));
        m.setPadding(0, Ui.dp(3), 0, 0);
        words.addView(m);
        r.addView(words, Ui.weight());
        r.addView(Ui.openPill(c, a.optString("name"), v -> p.home.openCard(a)));
        col.addView(r, Ui.fill());
        if (rule) {
            View line2 = Ui.hairline(c);
            ((LinearLayout.LayoutParams) line2.getLayoutParams()).leftMargin = Ui.dp(72);
            col.addView(line2);
        }
        col.setBackground(Ui.rowPress());
        col.setOnClickListener(v -> p.home.push(new AppPage(a)));
        col.setContentDescription(a.optString("name") + ", " + line + ", " + meta);
        return col;
    }

    /** A small tile for "More from" and "You might also like". */
    static LinearLayout tile(final Page p, final JSONObject a) {
        Context c = p.c;
        LinearLayout t = Ui.column(c);
        t.addView(Page.icon(c, hash(a), 76));
        TextView n = Ui.lines(Ui.text(c, a.optString("name", "App"), 14.5f, 500, Ui.ink()), 2);
        n.setPadding(0, Ui.dp(8), 0, 0);
        t.addView(n);
        t.addView(Ui.oneLine(Ui.foot(c, categoryWords(a))));
        t.setOnClickListener(v -> p.home.push(new AppPage(a)));
        t.setContentDescription(a.optString("name"));
        Ui.squish(t, 0.96f);
        return t;
    }

    /** The picks' card: its own picture blurred behind its phone picture, then its row. */
    static FrameLayout hero(final Page p, final JSONObject a, int width) {
        Context c = p.c;
        FrameLayout card = new FrameLayout(c);
        card.setBackground(Ui.outlined(Ui.surface(), 20, Ui.lineStrong()));
        card.setClipToOutline(true);
        LinearLayout col = Ui.column(c);
        FrameLayout top = new FrameLayout(c);
        Backdrop.behind(top, a);
        int washH = Ui.dp(212);
        JSONObject shot = firstShot(a, true);
        if (shot != null) {
            ImageView pic = Page.roundPic(c, 16);
            int h = washH - Ui.dp(28);
            int w = Math.round(h * ratio(shot));
            FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(w, h, Gravity.CENTER_HORIZONTAL | Gravity.BOTTOM);
            lp.bottomMargin = -Ui.dp(14);
            top.addView(pic, lp);
            pic.setElevation(Ui.dp(6));
            Net.into(pic, shot.optString("url"), Math.max(w, h));
        } else {
            FrameLayout ic = Page.icon(c, hash(a), 96);
            ic.setElevation(Ui.dp(8));
            top.addView(ic, new FrameLayout.LayoutParams(Ui.dp(96), Ui.dp(96), Gravity.CENTER));
        }
        col.addView(top, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, washH));
        LinearLayout r = Ui.row(c);
        r.setPadding(Ui.dp(14), Ui.dp(14), Ui.dp(14), Ui.dp(14));
        r.addView(Page.icon(c, hash(a), 48));
        LinearLayout words = Ui.column(c);
        words.setPadding(Ui.dp(12), 0, Ui.dp(10), 0);
        words.addView(Ui.oneLine(Ui.text(c, a.optString("name", "App"), 16.5f, 600, Ui.ink())));
        TextView s = Ui.oneLine(Ui.sub(c, a.optString("summary", categoryWords(a))));
        s.setTextSize(14);
        words.addView(s);
        r.addView(words, Ui.weight());
        r.addView(Ui.openPill(c, a.optString("name"), v -> p.home.openCard(a)));
        col.addView(r, Ui.fill());
        card.addView(col);
        card.setOnClickListener(v -> p.home.push(new AppPage(a)));
        card.setContentDescription(a.optString("name") + ", " + a.optString("summary"));
        Ui.squish(card, 0.98f);
        return card;
    }

    static JSONObject firstShot(JSONObject a, boolean phone) {
        JSONArray shots = a.optJSONArray("shots");
        for (int i = 0; shots != null && i < shots.length(); i++) {
            JSONObject s = shots.optJSONObject(i);
            if (s != null && isPhone(s) == phone && !s.optString("url").isEmpty()) {
                return s;
            }
        }
        return null;
    }

    static boolean isPhone(JSONObject s) {
        String kind = s.optString("kind", "");
        if (kind.isEmpty() || "null".equals(kind)) {
            return s.optDouble("h", 0) > s.optDouble("w", 0);
        }
        return "phone".equals(kind);
    }

    /** Width over height; a phone's 0.46 when the hub did not say. */
    static float ratio(JSONObject s) {
        double w = s.optDouble("w", 0);
        double h = s.optDouble("h", 0);
        if (w <= 0 || h <= 0) {
            return isPhone(s) ? 0.46f : 1.6f;
        }
        return (float) (w / h);
    }

    static TextView chip(Context c, String words, String glyph, View.OnClickListener tap) {
        TextView t = Ui.text(c, words, 14.5f, 500, Ui.ink());
        t.setGravity(Gravity.CENTER_VERTICAL);
        t.setCompoundDrawablesRelativeWithIntrinsicBounds(new Ui.Glyph(glyph, 18, Ui.ink2()), null, null, null);
        t.setCompoundDrawablePadding(Ui.dp(8));
        t.setPadding(Ui.dp(14), 0, Ui.dp(16), 0);
        t.setBackground(Ui.pressable(Ui.outlined(Ui.surface(), 20, Ui.lineStrong()), 20));
        t.setOnClickListener(tap);
        Ui.tall(t, 40);
        Ui.squish(t, 0.96f);
        return t;
    }

    /** A grey block that shines while the store loads. */
    static View skeleton(Context c, int w, int h, float radius) {
        View v = new View(c);
        v.setBackground(Ui.round(Ui.raised(), radius));
        v.setLayoutParams(new LinearLayout.LayoutParams(w, h));
        if (!Ui.still(c)) {
            android.animation.ObjectAnimator a = android.animation.ObjectAnimator.ofFloat(v, "alpha", 1f, 0.45f);
            a.setDuration(900);
            a.setRepeatMode(android.animation.ValueAnimator.REVERSE);
            a.setRepeatCount(android.animation.ValueAnimator.INFINITE);
            a.setInterpolator(Ui.io());
            a.start();
        }
        return v;
    }

    /** Words in the middle of an empty page, and a button. */
    static LinearLayout emptyState(Context c, String glyph, String title, String words, View button) {
        LinearLayout col = Ui.column(c);
        col.setGravity(Gravity.CENTER_HORIZONTAL);
        col.setPadding(Ui.dp(12), Ui.dp(56), Ui.dp(12), Ui.dp(24));
        FrameLayout disc = new FrameLayout(c);
        GradientDrawable g = new GradientDrawable();
        g.setShape(GradientDrawable.OVAL);
        g.setColor(Ui.accentSoft());
        disc.setBackground(g);
        ImageView i = new ImageView(c);
        i.setImageDrawable(new Ui.Glyph(glyph, 28, Ui.accent()).stroke(1.9f));
        disc.addView(i, new FrameLayout.LayoutParams(Ui.dp(28), Ui.dp(28), Gravity.CENTER));
        col.addView(disc, new LinearLayout.LayoutParams(Ui.dp(64), Ui.dp(64)));
        TextView t = Ui.title3(c, title);
        t.setGravity(Gravity.CENTER);
        t.setPadding(0, Ui.dp(18), 0, Ui.dp(6));
        col.addView(t);
        TextView w = Ui.sub(c, words);
        w.setGravity(Gravity.CENTER);
        w.setLineSpacing(0, 1.35f);
        col.addView(w);
        if (button != null) {
            LinearLayout.LayoutParams bp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT);
            bp.topMargin = Ui.dp(22);
            col.addView(button, bp);
        }
        Ui.rise(col, 10, 500, 0);
        return col;
    }

    /** Shelves: three apps a column, a column a stop, the next one peeking. */
    static Snap shelf(Page p, ArrayList<JSONObject> apps) {
        int side = Ui.margin(p.home.width());
        int colW = Math.min(p.home.width() - 2 * side - Ui.dp(28), Ui.dp(420));
        Snap s = new Snap(p.c, Ui.dp(16), side);
        for (int i = 0; i < apps.size(); i += 3) {
            LinearLayout col = Ui.column(p.c);
            for (int k = i; k < Math.min(i + 3, apps.size()); k++) {
                col.addView(appRow(p, apps.get(k), k < Math.min(i + 3, apps.size()) - 1), Ui.fill());
            }
            s.add(col, apps.size() > 3 ? colW : p.home.width() - 2 * side, ViewGroup.LayoutParams.WRAP_CONTENT);
        }
        return s;
    }

    static Snap tiles(Page p, ArrayList<JSONObject> apps) {
        int side = Ui.margin(p.home.width());
        Snap s = new Snap(p.c, Ui.dp(14), side);
        for (JSONObject a : apps) {
            s.add(tile(p, a), Ui.dp(96), ViewGroup.LayoutParams.WRAP_CONTENT);
        }
        return s;
    }

    static Snap heroes(Page p, ArrayList<JSONObject> apps) {
        int side = Ui.margin(p.home.width());
        int w = Math.min(p.home.width() - 2 * side, Ui.dp(560)) - (apps.size() > 1 ? Ui.dp(24) : 0);
        Snap s = new Snap(p.c, Ui.dp(12), side);
        for (JSONObject a : apps) {
            s.add(hero(p, a, w), w, ViewGroup.LayoutParams.WRAP_CONTENT);
        }
        return s;
    }

    /** A row that runs edge to edge though the page has margins. */
    static void bleed(Page p, View v) {
        int side = Ui.margin(p.home.width());
        LinearLayout.LayoutParams lp = Ui.fill();
        lp.leftMargin = -side;
        lp.rightMargin = -side;
        p.body.addView(v, lp);
    }

    static void open(Context c, String url) {
        try {
            c.startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
        } catch (Exception e) {
            // Nothing opens links on this phone.
        }
    }

    static void shareLink(Context c, String name, String url) {
        Intent send = new Intent(Intent.ACTION_SEND);
        send.setType("text/plain");
        send.putExtra(Intent.EXTRA_TEXT, url);
        send.putExtra(Intent.EXTRA_SUBJECT, name);
        try {
            c.startActivity(Intent.createChooser(send, "Share " + name));
        } catch (Exception e) {
            // No app takes a link.
        }
    }

    // ---- the Store tab --------------------------------------------------

    static final class Front extends Page {
        Front() {
            title = "Discover";
        }

        @Override
        void fill() {
            largeTitle("Discover");
            // The search box: tapping it opens search with the keyboard up.
            TextView box = Ui.oneLine(Ui.text(c, "Apps, makers and categories", 16, 400, Ui.ink3()));
            box.setGravity(Gravity.CENTER_VERTICAL);
            box.setMinHeight(Ui.dp(48));
            box.setCompoundDrawablesRelativeWithIntrinsicBounds(new Ui.Glyph(Ui.SEARCH, 20, Ui.ink3()), null, null, null);
            box.setCompoundDrawablePadding(Ui.dp(10));
            box.setPadding(Ui.dp(14), 0, Ui.dp(14), 0);
            box.setBackground(Ui.pressable(Ui.round(Ui.fieldFill(), Ui.RADIUS), Ui.RADIUS));
            box.setOnClickListener(v -> home.push(new Search()));
            box.setContentDescription("Search Discover");
            body.addView(box, Ui.fill());
            if (store == null) {
                if (offline && !loading) {
                    body.addView(emptyState(c, Ui.DISCOVER, "Discover needs the internet",
                            "Krate can't reach it right now. Check Wi-Fi or mobile data. Apps in your Library still open.",
                            Ui.outlinePill(c, "Try again", v -> {
                                offline = false;
                                refill();
                                load(true, this::refill);
                            })), Ui.fill());
                } else {
                    skeletons();
                    load(false, this::refill);
                }
                return;
            }
            JSONArray cats = store.optJSONArray("categories");
            if (cats != null && cats.length() > 0) {
                Snap chips = new Snap(c, Ui.dp(8), Ui.margin(home.width()));
                for (int i = 0; i < cats.length(); i++) {
                    final JSONObject cat = cats.optJSONObject(i);
                    if (cat == null) {
                        continue;
                    }
                    chips.add(chip(c, cat.optString("title"), categoryGlyph(cat.optString("id")),
                            v -> home.push(new Listing(cat.optString("title"), cat.optString("id"), null))),
                            ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                }
                bleed(this, chips);
                ((LinearLayout.LayoutParams) chips.getLayoutParams()).topMargin = Ui.dp(14);
            }
            JSONArray sections = store.optJSONArray("sections");
            int shownSections = 0;
            for (int i = 0; sections != null && i < sections.length(); i++) {
                final JSONObject sec = sections.optJSONObject(i);
                if (sec == null) {
                    continue;
                }
                final ArrayList<JSONObject> apps = visible(sec.optJSONArray("apps"));
                if (apps.isEmpty()) {
                    continue;
                }
                boolean isHero = "hero".equals(sec.optString("kind"));
                boolean more = !isHero && (sec.optBoolean("more") || apps.size() > 3);
                heading(sec.optString("title"), sec.optString("subtitle", ""), more ? "See all" : null,
                        v -> home.push(new Listing(sec.optString("title"), sec.optString("category", ""), sec)));
                Snap row = isHero ? heroes(this, apps) : shelf(this, apps);
                bleed(this, row);
                Ui.rise(row, 12, 600, 60L * Math.min(shownSections, 4));
                if (isHero && shownSections == 0) {
                    row.setTag("tour:hero");
                }
                shownSections++;
            }
            if (shownSections == 0) {
                body.addView(emptyState(c, Ui.DISCOVER, "Nothing listed yet",
                        "New mini apps and games show up here as soon as they're listed. Check back soon.", null), Ui.fill());
            }
            TextView foot = Ui.foot(c, "Every app on Krate is checked before it's listed.");
            foot.setGravity(Gravity.CENTER);
            foot.setPadding(0, Ui.dp(28), 0, 0);
            body.addView(foot, Ui.fill());
        }

        private void skeletons() {
            body.addView(Ui.space(c, 18));
            int w = home.width() - 2 * Ui.margin(home.width());
            body.addView(skeleton(c, Ui.dp(150), Ui.dp(20), 6));
            body.addView(Ui.space(c, 12));
            body.addView(skeleton(c, w, Ui.dp(270), 20));
            body.addView(Ui.space(c, 26));
            body.addView(skeleton(c, Ui.dp(120), Ui.dp(20), 6));
            for (int i = 0; i < 3; i++) {
                LinearLayout r = Ui.row(c);
                r.setPadding(0, Ui.dp(14), 0, 0);
                r.addView(skeleton(c, Ui.dp(60), Ui.dp(60), 13));
                LinearLayout col = Ui.column(c);
                col.setPadding(Ui.dp(12), 0, 0, 0);
                col.addView(skeleton(c, Ui.dp(140), Ui.dp(14), 5));
                col.addView(Ui.space(c, 8));
                col.addView(skeleton(c, Ui.dp(200), Ui.dp(12), 5));
                r.addView(col);
                body.addView(r);
            }
        }

        /** The tour's Store step: the first pick, else the first app. */
        JSONObject firstApp() {
            JSONArray sections = store == null ? null : store.optJSONArray("sections");
            for (int i = 0; sections != null && i < sections.length(); i++) {
                ArrayList<JSONObject> apps = visible(sections.optJSONObject(i).optJSONArray("apps"));
                if (!apps.isEmpty()) {
                    return apps.get(0);
                }
            }
            return null;
        }
    }

    // ---- a list: See all, a category ------------------------------------

    static final class Listing extends Page {
        final String category;
        final JSONObject section;
        JSONArray apps;
        boolean failed;

        Listing(String t, String cat, JSONObject sec) {
            title = t;
            category = cat;
            section = sec;
        }

        @Override
        void fill() {
            TextView t = Ui.title2(c, title);
            t.setAccessibilityHeading(true);
            t.setPadding(0, Ui.dp(4), 0, Ui.dp(6));
            body.addView(t);
            if (apps == null && (category == null || category.isEmpty()) && section != null) {
                apps = section.optJSONArray("apps");
            }
            if (apps == null) {
                if (failed) {
                    body.addView(emptyState(c, Ui.DISCOVER, "This list didn't load",
                            "Check Wi-Fi or mobile data, then try again.",
                            Ui.outlinePill(c, "Try again", v -> {
                                failed = false;
                                refill();
                            })), Ui.fill());
                    return;
                }
                for (int i = 0; i < 5; i++) {
                    LinearLayout r = Ui.row(c);
                    r.setPadding(0, Ui.dp(14), 0, 0);
                    r.addView(skeleton(c, Ui.dp(60), Ui.dp(60), 13));
                    body.addView(r);
                }
                Net.store("/phone/apps?category=" + Net.enc(category), (code, o) -> {
                    if (code == 200) {
                        apps = o.optJSONArray("apps");
                        if (apps == null) {
                            apps = new JSONArray();
                        }
                    } else {
                        failed = true;
                    }
                    refill();
                });
                return;
            }
            ArrayList<JSONObject> list = visible(apps);
            TextView n = Ui.sub(c, Page.plural(list.size(), "app", "apps"));
            n.setPadding(0, 0, 0, Ui.dp(6));
            body.addView(n);
            if (list.isEmpty()) {
                body.addView(emptyState(c, categoryGlyph(category), "Nothing here yet",
                        "Apps in " + title + " show up here as soon as they're listed.", null), Ui.fill());
            }
            for (int i = 0; i < list.size(); i++) {
                View r = appRow(this, list.get(i), i < list.size() - 1);
                body.addView(r, Ui.fill());
                Ui.rise(r, 8, 500, Math.min(i, 8) * 40L);
            }
        }
    }

    // ---- search -----------------------------------------------------------

    static final class Search extends Page {
        EditText field;
        String query = "";
        JSONArray results;
        LinearLayout list;
        int asked;

        Search() {
            title = "Search";
        }

        @Override
        void fill() {
            field = new EditText(c);
            field.setHint("Apps, makers and categories");
            field.setHintTextColor(Ui.ink3());
            field.setTextColor(Ui.ink());
            field.setTextSize(16);
            field.setSingleLine(true);
            field.setImeOptions(EditorInfo.IME_ACTION_SEARCH);
            field.setInputType(android.text.InputType.TYPE_CLASS_TEXT | android.text.InputType.TYPE_TEXT_VARIATION_FILTER);
            field.setCompoundDrawablesRelativeWithIntrinsicBounds(new Ui.Glyph(Ui.SEARCH, 20, Ui.ink3()), null, null, null);
            field.setCompoundDrawablePadding(Ui.dp(10));
            field.setPadding(Ui.dp(14), 0, Ui.dp(14), 0);
            field.setBackground(Ui.round(Ui.fieldFill(), Ui.RADIUS));
            field.setText(query);
            field.setContentDescription("Search Discover");
            field.setMinHeight(Ui.dp(48));
            body.addView(field, Ui.fill());
            list = Ui.column(c);
            body.addView(list, Ui.fill());
            field.addTextChangedListener(new TextWatcher() {
                @Override
                public void beforeTextChanged(CharSequence s, int a, int b, int d) {}

                @Override
                public void onTextChanged(CharSequence s, int a, int b, int d) {}

                @Override
                public void afterTextChanged(Editable s) {
                    query = s.toString();
                    final int mine = ++asked;
                    Home.main().postDelayed(() -> {
                        if (mine == asked) {
                            ask();
                        }
                    }, 280);
                }
            });
            field.setOnEditorActionListener((v, id, e) -> {
                if (id == EditorInfo.IME_ACTION_SEARCH || (e != null && e.getKeyCode() == KeyEvent.KEYCODE_ENTER)) {
                    hideKeys();
                    return true;
                }
                return false;
            });
            // A scroll puts the keyboard away.
            scroll.setOnTouchListener((v, e) -> {
                if (e.getActionMasked() == MotionEvent.ACTION_MOVE) {
                    hideKeys();
                }
                return false;
            });
            show();
        }

        @Override
        void shown() {
            field.requestFocus();
            field.postDelayed(() -> {
                InputMethodManager im = (InputMethodManager) c.getSystemService(Context.INPUT_METHOD_SERVICE);
                im.showSoftInput(field, InputMethodManager.SHOW_IMPLICIT);
            }, 260);
        }

        @Override
        boolean back() {
            hideKeys();
            return false;
        }

        void hideKeys() {
            InputMethodManager im = (InputMethodManager) c.getSystemService(Context.INPUT_METHOD_SERVICE);
            im.hideSoftInputFromWindow(field.getWindowToken(), 0);
        }

        void ask() {
            final String q = query.trim();
            if (q.isEmpty()) {
                results = null;
                show();
                return;
            }
            Net.store("/phone/search?q=" + Net.enc(q), (code, o) -> {
                if (!q.equals(query.trim())) {
                    return;
                }
                results = code == 200 ? o.optJSONArray("apps") : null;
                if (results == null && code != 200) {
                    results = new JSONArray();
                    list.setTag("offline");
                } else {
                    list.setTag(null);
                }
                show();
            });
        }

        /**
         * The categories Discover has apps in, as its own index lists them;
         * the whole list only before the index has loaded. A category with
         * nothing in it would be a tap to an empty page.
         */
        void categories() {
            TextView h = Ui.title3(c, "Categories");
            h.setPadding(0, Ui.dp(24), 0, Ui.dp(8));
            list.addView(h);
            LinearLayout g = Ui.card(c);
            list.addView(g, Ui.fill());
            JSONArray listed = store == null ? null : store.optJSONArray("categories");
            if (listed != null && listed.length() > 0) {
                for (int i = 0; i < listed.length(); i++) {
                    final JSONObject cat = listed.optJSONObject(i);
                    if (cat == null) {
                        continue;
                    }
                    row(g, categoryGlyph(cat.optString("id")), Ui.accent(), cat.optString("title"), null, null, true,
                            v -> home.push(new Listing(cat.optString("title"), cat.optString("id"), null)));
                }
                return;
            }
            for (final String[] cat : CATEGORIES) {
                row(g, cat[2], Ui.accent(), cat[1], null, null, true,
                        v -> home.push(new Listing(cat[1], cat[0], null)));
            }
        }

        void show() {
            list.removeAllViews();
            if (query.trim().isEmpty() || results == null) {
                categories();
                return;
            }
            ArrayList<JSONObject> found = visible(results);
            if (found.isEmpty()) {
                boolean off = "offline".equals(list.getTag());
                list.addView(emptyState(c, Ui.SEARCH, off ? "Krate can't reach the internet" : "No apps match \u201c" + query.trim() + "\u201d",
                        off ? "Check Wi-Fi or mobile data, then try again." : "Try another word, or pick a category.", null), Ui.fill());
                if (!off) {
                    categories();
                }
                return;
            }
            for (int i = 0; i < found.size(); i++) {
                JSONObject a = found.get(i);
                list.addView(appRow(this, a, false), Ui.fill());
                // Up to three phone pictures under a result, or one from a computer.
                ArrayList<JSONObject> pics = new ArrayList<>();
                JSONArray shots = a.optJSONArray("shots");
                for (int k = 0; shots != null && k < shots.length() && pics.size() < 3; k++) {
                    JSONObject s = shots.optJSONObject(k);
                    if (s != null && isPhone(s)) {
                        pics.add(s);
                    }
                }
                if (pics.isEmpty()) {
                    JSONObject d = firstShot(a, false);
                    if (d != null) {
                        pics.add(d);
                    }
                }
                if (!pics.isEmpty()) {
                    LinearLayout r = Ui.row(c);
                    int w = (home.width() - 2 * Ui.margin(home.width()) - Ui.dp(16)) / 3;
                    for (JSONObject s : pics) {
                        ImageView pic = Page.roundPic(c, 12);
                        boolean phone = isPhone(s);
                        int pw = phone ? w : home.width() - 2 * Ui.margin(home.width());
                        int ph = phone ? Math.round(w / ratio(s)) : Math.round(pw / ratio(s));
                        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(pw, ph);
                        if (r.getChildCount() > 0) {
                            lp.leftMargin = Ui.dp(8);
                        }
                        r.addView(pic, lp);
                        Net.into(pic, s.optString("url"), Math.max(pw, ph));
                    }
                    list.addView(r);
                }
                if (i < found.size() - 1) {
                    View line = Ui.hairline(c);
                    ((LinearLayout.LayoutParams) line.getLayoutParams()).topMargin = Ui.dp(12);
                    list.addView(line);
                }
            }
        }
    }

    // ---- an app's page ---------------------------------------------------

    static final class AppPage extends Page {
        final JSONObject card;
        JSONObject page;
        boolean failed;
        boolean longAbout;
        View openButton;

        AppPage(JSONObject a) {
            card = a;
            title = a.optString("name", "App");
        }

        JSONObject app() {
            JSONObject a = page == null ? null : page.optJSONObject("app");
            return a == null ? card : a;
        }

        @Override
        boolean usesLibrary() {
            return true;
        }

        @Override
        void fill() {
            if (page == null && !failed) {
                Net.store("/phone/app/" + Net.enc(hash(card)), (code, o) -> {
                    if (code == 200 && o.optJSONObject("app") != null) {
                        page = o;
                    } else {
                        failed = true;
                    }
                    refill();
                });
            }
            final JSONObject a = app();
            header(a);
            strip(a);
            gallery(a);
            if (page == null) {
                if (failed) {
                    body.addView(emptyState(c, Ui.DISCOVER, "This page didn't load",
                            "Check Wi-Fi or mobile data, then try again.",
                            Ui.outlinePill(c, "Try again", v -> {
                                failed = false;
                                refill();
                            })), Ui.fill());
                } else {
                    body.addView(Ui.space(c, 18));
                    body.addView(skeleton(c, home.width() - 2 * Ui.margin(home.width()), Ui.dp(14), 5));
                    body.addView(Ui.space(c, 10));
                    body.addView(skeleton(c, Ui.dp(220), Ui.dp(14), 5));
                }
                return;
            }
            about(a);
            whatsNew(a);
            canDo(a);
            dataUse(a);
            information(a);
            more(a);
            actions(a);
            TextView foot = Ui.foot(c, "Every app on Krate is checked before it's listed. Report anything that looks wrong and Krate will look at it.");
            foot.setLineSpacing(0, 1.3f);
            foot.setPadding(Ui.dp(4), Ui.dp(14), Ui.dp(4), 0);
            body.addView(foot, Ui.fill());
        }

        void header(final JSONObject a) {
            LinearLayout head = Ui.row(c);
            head.setGravity(Gravity.TOP);
            head.setPadding(0, Ui.dp(4), 0, 0);
            int side = home.width() / Ui.density < 370 ? 96 : 118;
            FrameLayout ic = Page.icon(c, hash(a), side);
            head.addView(ic);
            Ui.pop(ic, 0.9f, 500, 0);
            LinearLayout words = Ui.column(c);
            words.setPadding(Ui.dp(16), Ui.dp(2), 0, 0);
            TextView n = Ui.lines(Ui.title2(c, a.optString("name", "App")), 3);
            n.setAccessibilityHeading(true);
            words.addView(n);
            final JSONObject maker = a.optJSONObject("maker");
            String makerName = maker == null ? a.optString("author", "") : maker.optString("name", a.optString("author", ""));
            if (!makerName.isEmpty()) {
                boolean page = maker != null && !maker.optString("id").isEmpty();
                // A link only when the maker has a page to go to.
                TextView m = Ui.oneLine(Ui.text(c, makerName, 15, 500, page ? Ui.accent() : Ui.ink2()));
                m.setPadding(0, Ui.dp(4), 0, Ui.dp(2));
                if (page) {
                    m.setOnClickListener(v -> home.push(new MakerPage(maker)));
                    m.setBackground(Ui.rowPress());
                    // Drawn one line tall, touched at 48 dp: the column
                    // hands the space around it to the link.
                    words.addOnLayoutChangeListener((w, l, t, r, b, ol, ot, or, ob) -> {
                        android.graphics.Rect hit = new android.graphics.Rect(m.getLeft(), m.getTop(), m.getRight(), m.getBottom());
                        int more = Math.max(0, (Ui.dp(48) - hit.height()) / 2);
                        hit.inset(0, -more);
                        w.setTouchDelegate(new android.view.TouchDelegate(hit, m));
                    });
                }
                words.addView(m);
            }
            words.addView(Ui.oneLine(Ui.foot(c, categoryWords(a))));
            LinearLayout buttons = Ui.row(c);
            buttons.setPadding(0, Ui.dp(8), 0, 0);
            if (aboveAge(a)) {
                TextView rated = Ui.text(c, "Rated " + age(a), 15, 600, Ui.ink2());
                rated.setGravity(Gravity.CENTER);
                rated.setPadding(Ui.dp(18), 0, Ui.dp(18), 0);
                rated.setMinHeight(Ui.dp(40));
                rated.setBackground(Ui.round(Ui.btnIdle(), 20));
                buttons.addView(rated);
            } else {
                TextView open = Ui.darkPill(c, "Open", v -> home.openCard(a));
                open.setMinHeight(0);
                Ui.tall(open, 40);
                open.setPadding(Ui.dp(28), 0, Ui.dp(28), 0);
                open.setContentDescription("Open " + a.optString("name"));
                buttons.addView(open);
                openButton = open;
            }
            View share = Ui.iconButton(c, new Ui.Glyph(Ui.SHARE, 22, Ui.accent()), "Share link",
                    v -> shareLink(c, a.optString("name"), a.optString("url")));
            buttons.addView(share);
            ((LinearLayout.LayoutParams) share.getLayoutParams()).leftMargin = Ui.dp(6);
            words.addView(buttons);
            head.addView(words, Ui.weight());
            body.addView(head, Ui.fill());
        }

        /** Age, category, size, maker and version, side by side. */
        void strip(JSONObject a) {
            Snap s = new Snap(c, 0, Ui.margin(home.width()));
            String ageWord = age(a).isEmpty() ? "4+" : age(a);
            stat(s, "Age", ageWord, null, "Years old");
            stat(s, "Category", null, categoryGlyph(a.optString("category")), categoryWords(a));
            String sizeWords = a.optString("size_words", "");
            if (!sizeWords.isEmpty() && a.optLong("size") > 0) {
                String[] parts = sizeWords.split(" ", 2);
                stat(s, "Size", parts[0], null, parts.length > 1 ? parts[1] : "");
            }
            JSONObject maker = a.optJSONObject("maker");
            String makerName = maker == null ? a.optString("author", "") : maker.optString("name", "");
            if (!makerName.isEmpty()) {
                stat(s, "Maker", null, null, makerName);
            }
            String v = a.optString("version", "");
            if (!v.isEmpty()) {
                stat(s, "Version", v, null, "Version " + a.optInt("version_n", 1));
            }
            View top = Ui.hairline(c);
            ((LinearLayout.LayoutParams) top.getLayoutParams()).topMargin = Ui.dp(20);
            body.addView(top);
            bleed(this, s);
            body.addView(Ui.hairline(c));
        }

        private void stat(Snap s, String top, String big, String glyph, String foot) {
            LinearLayout col = Ui.column(c);
            col.setGravity(Gravity.CENTER_HORIZONTAL);
            col.setPadding(Ui.dp(6), Ui.dp(12), Ui.dp(6), Ui.dp(12));
            // Every line of a column is centred in it, as the iPhone's
            // strip() does: a vertical LinearLayout stretches a child to its
            // width, so each text centres itself (the foot read left-aligned).
            TextView head = Ui.oneLine(Ui.text(c, top.toUpperCase(), 11, 600, Ui.ink3()));
            head.setGravity(Gravity.CENTER_HORIZONTAL);
            col.addView(head, Ui.fill());
            if (big != null) {
                TextView b = Ui.oneLine(Ui.text(c, big, 19, 700, Ui.ink2()));
                b.setGravity(Gravity.CENTER_HORIZONTAL);
                b.setPadding(0, Ui.dp(6), 0, Ui.dp(4));
                col.addView(b, Ui.fill());
            } else if (glyph != null) {
                ImageView g = new ImageView(c);
                g.setImageDrawable(new Ui.Glyph(glyph, 22, Ui.ink2()).stroke(2f));
                LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(Ui.dp(22), Ui.dp(22));
                lp.topMargin = Ui.dp(6);
                lp.bottomMargin = Ui.dp(4);
                col.addView(g, lp);
            } else {
                JSONObject maker = app().optJSONObject("maker");
                FrameLayout av = Page.avatar(c, foot, maker == null ? "" : maker.optString("avatar_url"), 24);
                LinearLayout.LayoutParams lp = (LinearLayout.LayoutParams) av.getLayoutParams();
                lp.topMargin = Ui.dp(5);
                lp.bottomMargin = Ui.dp(3);
                col.addView(av);
            }
            TextView f = Ui.oneLine(Ui.text(c, foot, 12.5f, 400, Ui.ink2()));
            f.setGravity(Gravity.CENTER_HORIZONTAL);
            col.addView(f, Ui.fill());
            col.setContentDescription(top + ": " + (big == null ? "" : big + " ") + foot);
            if (s.row.getChildCount() > 0) {
                View rule = new View(c);
                rule.setBackgroundColor(Ui.line());
                LinearLayout.LayoutParams rp = new LinearLayout.LayoutParams(Math.max(1, Ui.dp(0.6f)), Ui.dp(40));
                rp.gravity = Gravity.CENTER_VERTICAL;
                s.row.addView(rule, rp);
            }
            // A column widens with the phone's font size, so its words still
            // read in full; the strip scrolls sideways for the rest.
            int wide = Ui.dp(96 * Math.min(Math.max(1f, Ui.fontScale), 1.7f));
            s.row.addView(col, new LinearLayout.LayoutParams(wide, ViewGroup.LayoutParams.WRAP_CONTENT));
        }

        void gallery(final JSONObject a) {
            final JSONArray shots = a.optJSONArray("shots");
            final ArrayList<JSONObject> phone = new ArrayList<>();
            final ArrayList<JSONObject> desk = new ArrayList<>();
            for (int i = 0; shots != null && i < shots.length(); i++) {
                JSONObject s = shots.optJSONObject(i);
                if (s == null || s.optString("url").isEmpty()) {
                    continue;
                }
                (isPhone(s) ? phone : desk).add(s);
            }
            int wDp = Math.round(home.width() / Ui.density);
            if (!phone.isEmpty()) {
                int h = Ui.dp(Math.min(540, Math.max(400, Math.round(wDp * 1.15f))));
                body.addView(Ui.space(c, 18));
                Snap g = new Snap(c, Ui.dp(12), Ui.margin(home.width()));
                for (int i = 0; i < phone.size(); i++) {
                    JSONObject s = phone.get(i);
                    int w = Math.round(h * ratio(s));
                    ImageView pic = Page.roundPic(c, 22);
                    pic.setForeground(Ui.outlined(0, 22, Ui.lineStrong()));
                    final int at = i;
                    pic.setOnClickListener(v -> viewer(home, phone, at));
                    pic.setContentDescription("Picture " + (i + 1) + " of " + phone.size());
                    g.add(pic, w, h);
                    Net.into(pic, s.optString("url"), Math.max(w, h));
                }
                bleed(this, g);
            }
            if (!desk.isEmpty()) {
                if (!phone.isEmpty()) {
                    heading("On a computer", null, null, null);
                } else {
                    body.addView(Ui.space(c, 18));
                }
                int w = Math.min(home.width() - 2 * Ui.margin(home.width()) - (desk.size() > 1 ? Ui.dp(28) : 0), Ui.dp(560));
                Snap g = new Snap(c, Ui.dp(12), Ui.margin(home.width()));
                for (int i = 0; i < desk.size(); i++) {
                    JSONObject s = desk.get(i);
                    int h = Math.round(w / ratio(s));
                    ImageView pic = Page.roundPic(c, 12);
                    pic.setForeground(Ui.outlined(0, 12, Ui.lineStrong()));
                    final int at = i;
                    pic.setOnClickListener(v -> viewer(home, desk, at));
                    pic.setContentDescription("Picture " + (i + 1) + " of " + desk.size() + ", on a computer");
                    g.add(pic, w, h);
                    Net.into(pic, s.optString("url"), Math.max(w, h));
                }
                bleed(this, g);
            }
            if (phone.isEmpty() && desk.isEmpty()) {
                // No pictures yet: its icon, blurred behind itself, not a hole.
                FrameLayout cover = new FrameLayout(c);
                cover.setBackground(Ui.round(Ui.surface2(), 20));
                cover.setClipToOutline(true);
                Backdrop.behind(cover, a);
                FrameLayout ic = Page.icon(c, hash(a), 88);
                ic.setElevation(Ui.dp(8));
                cover.addView(ic, new FrameLayout.LayoutParams(Ui.dp(88), Ui.dp(88), Gravity.CENTER));
                cover.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
                LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, Ui.dp(200));
                lp.topMargin = Ui.dp(18);
                body.addView(cover, lp);
            }
            JSONObject screen = a.optJSONObject("screen");
            if (screen != null && !screen.optBoolean("fits", true)) {
                note("Made for bigger screens. It opens on this phone too, and some parts may be small.");
            }
            if (aboveAge(a)) {
                note("This app is rated " + age(a) + ". This phone opens apps up to " + ageLimit()
                        + "+. Change it in Account, Content and safety.");
            }
        }

        private void note(String words) {
            TextView t = Ui.sub(c, words);
            t.setLineSpacing(0, 1.3f);
            t.setBackground(Ui.round(Ui.surface2(), Ui.RADIUS));
            t.setPadding(Ui.dp(14), Ui.dp(12), Ui.dp(14), Ui.dp(12));
            LinearLayout.LayoutParams lp = Ui.fill();
            lp.topMargin = Ui.dp(14);
            body.addView(t, lp);
        }

        void about(JSONObject a) {
            String summary = a.optString("summary", "");
            String description = a.optString("description", "");
            if (summary.isEmpty() && description.isEmpty()) {
                return;
            }
            heading("About", null, null, null);
            if (!summary.isEmpty()) {
                TextView s = Ui.body(c, summary);
                s.setLineSpacing(0, 1.3f);
                body.addView(s);
            }
            if (!description.isEmpty() && !description.equals(summary)) {
                final TextView d = Ui.sub(c, description);
                d.setLineSpacing(0, 1.4f);
                d.setPadding(0, Ui.dp(8), 0, 0);
                if (!longAbout) {
                    Ui.lines(d, 4);
                }
                body.addView(d);
                if (!longAbout && description.length() > 180) {
                    TextView more = Ui.link(c, "more", v -> {
                        longAbout = true;
                        d.setMaxLines(Integer.MAX_VALUE);
                        d.setEllipsize(null);
                        v.setVisibility(View.GONE);
                    });
                    more.setPadding(0, 0, 0, 0);
                    body.addView(more);
                }
            }
        }

        void whatsNew(JSONObject a) {
            heading("What's new", null, null, null);
            LinearLayout r = Ui.row(c);
            r.addView(Ui.text(c, "Version " + Math.max(1, a.optInt("version_n", 1)), 15, 500, Ui.ink()), Ui.weight());
            long at = a.optLong("updated", a.optLong("published", 0));
            if (at > 0) {
                r.addView(Ui.foot(c, ago(at < 100000000000L ? at * 1000 : at)));
            }
            body.addView(r, Ui.fill());
            String notes = a.optString("notes", "");
            // No notes: only the first version can say what it is.
            if (notes.isEmpty() && a.optInt("version_n", 1) > 1) {
                return;
            }
            TextView t = Ui.sub(c, notes.isEmpty() ? "The first version on Krate." : notes);
            t.setLineSpacing(0, 1.35f);
            t.setPadding(0, Ui.dp(6), 0, 0);
            body.addView(t);
        }

        void canDo(JSONObject a) {
            heading("What it can do", null, null, null);
            LinearLayout g = group();
            JSONArray list = a.optJSONArray("can_do");
            if (list == null || list.length() == 0) {
                row(g, Ui.SHIELD_OK, Ui.green(), "Nothing beyond its own screen. It asks for nothing on this phone.",
                        null, null, false, null);
            } else {
                for (int i = 0; i < list.length(); i++) {
                    String w = list.optString(i);
                    row(g, HomePages.useGlyph(w), Ui.accent(), w, null, null, false, null);
                }
            }
            groupFoot("Before it opens, Krate shows what it wants to use, and you decide. It asks every time.");
        }

        void dataUse(JSONObject a) {
            heading("Data it uses", null, null, null);
            LinearLayout g = group();
            JSONArray list = a.optJSONArray("data");
            if (list == null || list.length() == 0) {
                row(g, Ui.SHIELD, Ui.ink2(), "Keeps nothing about you.", null, null, false, null);
            } else {
                for (int i = 0; i < list.length(); i++) {
                    row(g, Ui.LOCK, Ui.ink2(), list.optString(i), null, null, false, null);
                }
            }
        }

        void information(JSONObject a) {
            heading("Information", null, null, null);
            LinearLayout g = group();
            JSONObject maker = a.optJSONObject("maker");
            String makerName = maker == null ? a.optString("author", "") : maker.optString("name", "");
            fact(g, "Maker", makerName.isEmpty() ? "Krate" : makerName);
            if (a.optLong("size") > 0) {
                fact(g, "Size", a.optString("size_words"));
            }
            fact(g, "Category", categoryWords(a));
            String ag = age(a).isEmpty() ? "4+" : age(a);
            fact(g, "Age rating", ag + ", " + AccountPages.ageWords(ag).toLowerCase());
            long since = a.optLong("published", 0);
            if (since > 0) {
                fact(g, "On Krate since", new java.text.SimpleDateFormat("d MMMM yyyy", java.util.Locale.getDefault())
                        .format(new java.util.Date(since < 100000000000L ? since * 1000 : since)));
            }
            fact(g, "Runs on", "Android, iPhone, Mac, Windows, Linux and the web");
        }

        private void fact(LinearLayout g, String k, String v) {
            if (g.getChildCount() > 0) {
                View line = Ui.hairline(c);
                ((LinearLayout.LayoutParams) line.getLayoutParams()).leftMargin = Ui.dp(16);
                g.addView(line);
            }
            LinearLayout r = Ui.row(c);
            r.setPadding(Ui.dp(16), Ui.dp(13), Ui.dp(16), Ui.dp(13));
            r.addView(Ui.text(c, k, 15, 400, Ui.ink2()));
            TextView val = Ui.text(c, v, 15, 400, Ui.ink());
            val.setGravity(Gravity.END);
            val.setPadding(Ui.dp(16), 0, 0, 0);
            r.addView(val, Ui.weight());
            r.setContentDescription(k + ": " + v);
            r.setFocusable(true);
            g.addView(r, Ui.fill());
        }

        void more(JSONObject a) {
            ArrayList<JSONObject> mine = visible(page.optJSONArray("more_from_maker"));
            final JSONObject maker = a.optJSONObject("maker");
            if (!mine.isEmpty()) {
                boolean has = maker != null && !maker.optString("id").isEmpty();
                heading("More from " + (maker == null ? "this maker" : maker.optString("name")), null,
                        has ? "See all" : null, v -> home.push(new MakerPage(maker)));
                bleed(this, tiles(this, mine));
            }
            ArrayList<JSONObject> alike = visible(page.optJSONArray("you_might_also_like"));
            if (!alike.isEmpty()) {
                heading("You might also like", null, null, null);
                bleed(this, tiles(this, alike));
            }
        }

        void actions(final JSONObject a) {
            body.addView(Ui.space(c, 28));
            LinearLayout g = group();
            final JSONObject links = page.optJSONObject("links");
            row(g, Ui.FLAG, Ui.danger(), "Report this app", null, null, true, v -> report(home, a, links));
            final JSONObject maker = a.optJSONObject("maker");
            final String makerName = maker == null ? a.optString("author", "") : maker.optString("name", "");
            if (!makerName.isEmpty()) {
                row(g, Ui.BLOCK, Ui.danger(), "Block " + makerName, null, null, false, v -> block(home, maker, makerName));
            }
            row(g, Ui.SHARE, Ui.accent(), "Share link", null, null, false,
                    v -> shareLink(c, a.optString("name"), a.optString("url")));
            final String privacy = links == null ? "https://krate.tech/privacy/" : links.optString("privacy", "https://krate.tech/privacy/");
            final String terms = links == null ? "https://krate.tech/terms/" : links.optString("terms", "https://krate.tech/terms/");
            row(g, Ui.SHIELD, Ui.ink2(), "Privacy Policy", null, null, true, v -> open(c, privacy));
            row(g, Ui.DOC, Ui.ink2(), "Terms of Use", null, null, true, v -> open(c, terms));
        }
    }

    /** Block a maker: their apps leave the store here, and do not open. */
    static void block(final Home home, final JSONObject maker, final String name) {
        home.alert("Block " + name + "?",
                "Their apps are hidden from Discover and their links won't open on this phone. You can unblock them in Account, Content and safety.",
                "Cancel", "Block", true, () -> {
                    JSONArray b = blocked();
                    try {
                        JSONObject o = new JSONObject();
                        o.put("id", maker == null ? "" : maker.optString("id", ""));
                        o.put("name", name);
                        b.put(o);
                    } catch (Exception e) {
                        return;
                    }
                    Net.prefs.edit().putString("blocked", b.toString()).apply();
                    home.toast(name + " is blocked");
                    for (ArrayList<Page> stack : home.stacks) {
                        for (Page p : stack) {
                            p.refill();
                        }
                    }
                    while (home.top() instanceof AppPage || home.top() instanceof MakerPage) {
                        if (!home.pop()) {
                            break;
                        }
                    }
                });
    }

    // ---- reporting --------------------------------------------------------

    static final String[][] REASONS = {
        {"scam", "It's a scam or it misleads"}, {"harmful", "It's harmful or offensive"},
        {"copyright", "It copies someone else's work"}, {"other", "Something else"},
    };

    static void report(final Home home, final JSONObject a, JSONObject links) {
        final Context c = home.activity;
        final LinearLayout col = Ui.column(c);
        col.setPadding(Ui.dp(20), Ui.dp(8), Ui.dp(20), Ui.dp(8));
        TextView t = Ui.title3(c, "Report " + a.optString("name", "this app"));
        col.addView(t);
        TextView w = Ui.sub(c, "Krate looks at every report. Nothing you send names you.");
        w.setPadding(0, Ui.dp(6), 0, Ui.dp(14));
        col.addView(w);
        final String[] chosen = {null};
        final ArrayList<TextView> ticks = new ArrayList<>();
        LinearLayout g = Ui.card(c);
        final TextView[] send = new TextView[1];
        for (final String[] r : REASONS) {
            LinearLayout row = Ui.row(c);
            row.setPadding(Ui.dp(16), 0, Ui.dp(14), 0);
            row.setMinimumHeight(Ui.dp(52));
            row.addView(Ui.body(c, r[1]), Ui.weight());
            final TextView tick = new TextView(c);
            tick.setCompoundDrawablesRelativeWithIntrinsicBounds(new Ui.Glyph(Ui.CHECK, 20, Ui.accent()).stroke(2.2f), null, null, null);
            tick.setVisibility(View.INVISIBLE);
            row.addView(tick);
            ticks.add(tick);
            row.setBackground(Ui.rowPress());
            row.setOnClickListener(v -> {
                chosen[0] = r[0];
                for (TextView x : ticks) {
                    x.setVisibility(x == tick ? View.VISIBLE : View.INVISIBLE);
                }
                Ui.pop(tick, 0.6f, 400, 0);
                Ui.enable(send[0], true);
            });
            if (g.getChildCount() > 0) {
                g.addView(Ui.hairline(c));
            }
            g.addView(row, Ui.fill());
        }
        col.addView(g, Ui.fill());
        final EditText note = new EditText(c);
        note.setHint("Anything Krate should know (optional)");
        note.setHintTextColor(Ui.ink3());
        note.setTextColor(Ui.ink());
        note.setTextSize(15);
        note.setMinLines(2);
        note.setGravity(Gravity.TOP);
        note.setPadding(Ui.dp(14), Ui.dp(12), Ui.dp(14), Ui.dp(12));
        note.setBackground(Ui.outlined(Ui.surface2(), Ui.RADIUS, Ui.lineStrong()));
        LinearLayout.LayoutParams np = Ui.fill();
        np.topMargin = Ui.dp(14);
        col.addView(note, np);
        final String hash = hash(a);
        final Home.Layer[] layer = new Home.Layer[1];
        send[0] = Ui.darkPill(c, "Send report", v -> {
            if (chosen[0] == null) {
                return;
            }
            JSONObject body = new JSONObject();
            try {
                body.put("why", chosen[0]);
                body.put("note", note.getText().toString().trim());
            } catch (Exception e) {
                return;
            }
            Ui.enable(send[0], false);
            send[0].setText("Sending\u2026");
            Net.json("POST", "/report/app/" + hash, body, false, (code, o) -> {
                if (code >= 200 && code < 300) {
                    keepReport(a, chosen[0]);
                    done(home, col, "Thanks for telling us", "Krate will look at " + a.optString("name", "it") + ".", layer[0]);
                } else {
                    Ui.enable(send[0], true);
                    send[0].setText("Send report");
                    home.toast(code == 0 ? "Krate can't reach the internet" : "That didn't send. Try again.");
                }
            });
        });
        Ui.enable(send[0], false);
        LinearLayout.LayoutParams sp = Ui.fill();
        sp.topMargin = Ui.dp(16);
        col.addView(send[0], sp);
        layer[0] = home.sheet(col);
    }

    private static void keepReport(JSONObject a, String why) {
        try {
            JSONArray sent = new JSONArray(Net.prefs.getString("reports", "[]"));
            JSONObject o = new JSONObject();
            o.put("name", a.optString("name"));
            o.put("hash", hash(a));
            o.put("why", why);
            o.put("at", System.currentTimeMillis());
            sent.put(o);
            Net.prefs.edit().putString("reports", sent.toString()).apply();
        } catch (Exception e) {
            // Not kept: the report itself went.
        }
    }

    /** Studio's done mark in a sheet, then the sheet closes by itself. */
    static void done(final Home home, LinearLayout col, String title, String words, final Home.Layer layer) {
        Context c = home.activity;
        col.removeAllViews();
        col.setGravity(Gravity.CENTER_HORIZONTAL);
        col.setPadding(Ui.dp(20), Ui.dp(28), Ui.dp(20), Ui.dp(28));
        View mark = doneMark(c, 64);
        col.addView(mark);
        TextView t = Ui.title3(c, title);
        t.setGravity(Gravity.CENTER);
        t.setPadding(0, Ui.dp(16), 0, Ui.dp(4));
        col.addView(t);
        TextView w = Ui.sub(c, words);
        w.setGravity(Gravity.CENTER);
        col.addView(w);
        Ui.rise(t, 6, 500, 300);
        Ui.rise(w, 6, 500, 360);
        Haptics.play(home.activity, Haptics.LIGHT, 1f);
        Home.main().postDelayed(() -> home.leave(layer), 1500);
    }

    /** A green disc whose tick draws itself (Studio's doneMark). */
    static View doneMark(Context c, final int sideDp) {
        final float[] drawn = {0f};
        final View v = new View(c) {
            final android.graphics.Paint fill = new android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG);
            final android.graphics.Paint pen = new android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG);
            final android.graphics.Path tick = new android.graphics.Path();
            final android.graphics.PathMeasure measure = new android.graphics.PathMeasure();
            final android.graphics.Path part = new android.graphics.Path();

            @Override
            protected void onDraw(android.graphics.Canvas canvas) {
                float s = getWidth();
                fill.setColor(Ui.green());
                canvas.drawCircle(s / 2, s / 2, s / 2, fill);
                pen.setColor(0xffffffff);
                pen.setStyle(android.graphics.Paint.Style.STROKE);
                pen.setStrokeWidth(s * 0.085f);
                pen.setStrokeCap(android.graphics.Paint.Cap.ROUND);
                pen.setStrokeJoin(android.graphics.Paint.Join.ROUND);
                tick.reset();
                tick.moveTo(s * 0.29f, s * 0.52f);
                tick.lineTo(s * 0.44f, s * 0.66f);
                tick.lineTo(s * 0.72f, s * 0.37f);
                measure.setPath(tick, false);
                part.reset();
                measure.getSegment(0, measure.getLength() * drawn[0], part, true);
                canvas.drawPath(part, pen);
            }
        };
        v.setLayoutParams(new LinearLayout.LayoutParams(Ui.dp(sideDp), Ui.dp(sideDp)));
        Ui.pop(v, 0.6f, 600, 0);
        if (Ui.still(c)) {
            drawn[0] = 1f;
        } else {
            android.animation.ValueAnimator a = android.animation.ValueAnimator.ofFloat(0f, 1f);
            a.setDuration(400);
            a.setStartDelay(220);
            a.setInterpolator(Ui.ease());
            a.addUpdateListener(an -> {
                drawn[0] = (float) an.getAnimatedValue();
                v.invalidate();
            });
            a.start();
        }
        return v;
    }

    // ---- a maker's page ------------------------------------------------------

    static final class MakerPage extends Page {
        final JSONObject maker;
        JSONObject page;
        boolean failed;

        MakerPage(JSONObject m) {
            maker = m;
            title = m.optString("name", "Maker");
        }

        @Override
        void fill() {
            if (page == null && !failed) {
                Net.store("/phone/maker/" + Net.enc(maker.optString("id")), (code, o) -> {
                    if (code == 200) {
                        page = o;
                    } else {
                        failed = true;
                    }
                    refill();
                });
            }
            JSONObject m = page != null && page.optJSONObject("maker") != null ? page.optJSONObject("maker") : maker;
            LinearLayout head = Ui.column(c);
            head.setGravity(Gravity.CENTER_HORIZONTAL);
            head.setPadding(0, Ui.dp(8), 0, Ui.dp(8));
            FrameLayout av = Page.avatar(c, m.optString("name"), m.optString("avatar_url"), 96);
            head.addView(av);
            Ui.pop(av, 0.9f, 500, 0);
            LinearLayout nameRow = Ui.row(c);
            nameRow.setGravity(Gravity.CENTER);
            TextView n = Ui.title2(c, m.optString("name", "Maker"));
            n.setAccessibilityHeading(true);
            nameRow.addView(n);
            if (m.optBoolean("verified")) {
                ImageView seal = new ImageView(c);
                seal.setImageDrawable(new Ui.Glyph(Ui.SHIELD_OK, 22, Ui.accent()).stroke(2f));
                seal.setContentDescription("Verified");
                LinearLayout.LayoutParams sp = new LinearLayout.LayoutParams(Ui.dp(22), Ui.dp(22));
                sp.leftMargin = Ui.dp(6);
                nameRow.addView(seal, sp);
            }
            LinearLayout.LayoutParams np = Ui.wrap();
            np.topMargin = Ui.dp(14);
            head.addView(nameRow, np);
            if (page != null) {
                int total = page.optInt("total", 0);
                TextView t = Ui.sub(c, Page.plural(total, "app", "apps") + " on Krate");
                t.setPadding(0, Ui.dp(4), 0, 0);
                head.addView(t);
            }
            body.addView(head, Ui.fill());
            if (page == null) {
                if (failed) {
                    body.addView(emptyState(c, Ui.PERSON, "This page didn't load", "Check Wi-Fi or mobile data, then try again.",
                            Ui.outlinePill(c, "Try again", v -> {
                                failed = false;
                                refill();
                            })), Ui.fill());
                }
                return;
            }
            heading("Apps", null, null, null);
            ArrayList<JSONObject> apps = visible(page.optJSONArray("apps"));
            for (int i = 0; i < apps.size(); i++) {
                View r = appRow(this, apps.get(i), i < apps.size() - 1);
                body.addView(r, Ui.fill());
                Ui.rise(r, 8, 500, Math.min(i, 8) * 40L);
            }
        }
    }

    // ---- the full-screen viewer ------------------------------------------

    /** The pictures full screen: one a page, dots, close, a drag down to leave. */
    static void viewer(final Home home, ArrayList<JSONObject> shots, int start) {
        final Context c = home.activity;
        final FrameLayout wrap = new FrameLayout(c) {
            float downY;
            float downX;
            boolean dragging;
            android.view.VelocityTracker speed;

            @Override
            public boolean onInterceptTouchEvent(MotionEvent e) {
                switch (e.getActionMasked()) {
                    case MotionEvent.ACTION_DOWN:
                        downY = e.getRawY();
                        downX = e.getRawX();
                        dragging = false;
                        break;
                    case MotionEvent.ACTION_MOVE:
                        float dy = e.getRawY() - downY;
                        float dx = Math.abs(e.getRawX() - downX);
                        if (dy > Ui.dp(12) && dy > dx * 1.4f) {
                            dragging = true;
                            speed = android.view.VelocityTracker.obtain();
                            return true;
                        }
                        break;
                    default:
                        break;
                }
                return false;
            }

            @Override
            @android.annotation.SuppressLint("ClickableViewAccessibility")
            public boolean onTouchEvent(MotionEvent e) {
                if (!dragging) {
                    return true;
                }
                if (speed != null) {
                    speed.addMovement(e);
                }
                View pager = getChildAt(1);
                float dy = Math.max(0, e.getRawY() - downY);
                switch (e.getActionMasked()) {
                    case MotionEvent.ACTION_MOVE:
                        pager.setTranslationY(dy);
                        getChildAt(0).setAlpha(1f - Math.min(0.6f, dy / (float) getHeight()));
                        break;
                    case MotionEvent.ACTION_UP:
                    case MotionEvent.ACTION_CANCEL:
                        float v = 0;
                        if (speed != null) {
                            speed.computeCurrentVelocity(1000);
                            v = speed.getYVelocity();
                            speed.recycle();
                            speed = null;
                        }
                        dragging = false;
                        if (dy > Ui.dp(120) || v > Ui.dp(900)) {
                            ((Runnable) getTag()).run();
                        } else {
                            pager.animate().translationY(0).setDuration(280).setInterpolator(Ui.spring()).start();
                            getChildAt(0).animate().alpha(1f).setDuration(200).start();
                        }
                        break;
                    default:
                        break;
                }
                return true;
            }
        };
        View black = new View(c);
        black.setBackgroundColor(0xf5000000);
        wrap.addView(black, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        int w = home.width();
        int h = home.height() - home.insetTop - home.insetBottom - Ui.dp(120);
        final Snap pager = new Snap(c, 0, 0).pages();
        for (int i = 0; i < shots.size(); i++) {
            JSONObject s = shots.get(i);
            FrameLayout page = new FrameLayout(c);
            float r = ratio(s);
            int ph = Math.min(h, Math.round((w - Ui.dp(32)) / r));
            int pw = Math.round(ph * r);
            ImageView pic = Page.roundPic(c, isPhone(s) ? 28 : 12);
            pic.setBackgroundColor(0xff1f1f23);
            page.addView(pic, new FrameLayout.LayoutParams(pw, ph, Gravity.CENTER));
            Net.into(pic, s.optString("url"), Math.max(pw, ph));
            pic.setContentDescription("Picture " + (i + 1) + " of " + shots.size());
            pager.add(page, w, ViewGroup.LayoutParams.MATCH_PARENT);
        }
        wrap.addView(pager, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        final LinearLayout dots = Ui.row(c);
        dots.setGravity(Gravity.CENTER);
        for (int i = 0; i < shots.size() && shots.size() > 1; i++) {
            View d = new View(c);
            d.setBackground(Ui.round(0xffffffff, 3));
            dots.addView(d, new LinearLayout.LayoutParams(Ui.dp(6), Ui.dp(6)));
            ((LinearLayout.LayoutParams) d.getLayoutParams()).leftMargin = i > 0 ? Ui.dp(6) : 0;
        }
        FrameLayout.LayoutParams dp = new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, Ui.dp(24), Gravity.BOTTOM);
        dp.bottomMargin = home.insetBottom + Ui.dp(28);
        wrap.addView(dots, dp);
        final Snap.Moved mark = i -> {
            for (int k = 0; k < dots.getChildCount(); k++) {
                View d = dots.getChildAt(k);
                d.setAlpha(k == i ? 1f : 0.35f);
                LinearLayout.LayoutParams lp = (LinearLayout.LayoutParams) d.getLayoutParams();
                lp.width = Ui.dp(k == i ? 18 : 6);
                d.setLayoutParams(lp);
            }
        };
        pager.onMove = mark;
        mark.at(start);
        ImageView x = Ui.iconButton(c, new Ui.Glyph(Ui.CLOSE, 24, 0xffffffff), "Close", null);
        x.setBackground(Ui.round(0x33ffffff, 24));
        FrameLayout.LayoutParams xp = new FrameLayout.LayoutParams(Ui.dp(48), Ui.dp(48), Gravity.TOP | Gravity.END);
        xp.topMargin = home.insetTop + Ui.dp(8);
        xp.rightMargin = Ui.dp(12);
        wrap.addView(x, xp);
        final Home.Layer layer = home.add(wrap);
        final Runnable leave = () -> {
            if (Ui.still(c)) {
                home.remove(layer);
            } else {
                wrap.animate().alpha(0f).setDuration(220).withEndAction(() -> home.remove(layer)).start();
            }
        };
        wrap.setTag(leave);
        layer.onBack = leave;
        x.setOnClickListener(v -> leave.run());
        pager.post(() -> pager.go(start, false));
        if (!Ui.still(c)) {
            wrap.setAlpha(0f);
            wrap.animate().alpha(1f).setDuration(240).start();
            pager.setScaleX(0.94f);
            pager.setScaleY(0.94f);
            pager.animate().scaleX(1f).scaleY(1f).setDuration(360).setInterpolator(Ui.ease()).start();
        }
    }
}
