package tech.krate.player;

import android.content.Context;
import android.graphics.Outline;
import android.graphics.drawable.GradientDrawable;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.ViewOutlineProvider;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

/**
 * One screen of Krate's home: a tab's front page or a page pushed over it
 * (an app's page, a maker, a setting). A page builds its view once and
 * fills it again when what it shows changes (fill), so a refresh keeps
 * where the person had scrolled to.
 *
 * Front pages wear a large title; pushed pages a bar with the back arrow,
 * whose title fades in once the page's own heading has scrolled away.
 */
abstract class Page {
    Home home;
    Context c;
    View view;
    /** The scrolling column a page fills. */
    LinearLayout body;
    ScrollView scroll;
    TextView barTitle;
    LinearLayout barEnd;
    View barLine;
    boolean front;
    String title = "";

    /** Build the page's content into `body` (again, for a refresh). */
    abstract void fill();

    /** Whether the page shows the library, so a new state refills it. */
    boolean usesLibrary() {
        return false;
    }

    /** Whether the page shows the account, so signing in refills it. */
    boolean usesAccount() {
        return false;
    }

    /** Back on this page: true when the page handled it itself. */
    boolean back() {
        return false;
    }

    void shown() {}

    /** The page's frame: a scroll view and, on a pushed page, its bar. */
    View make(Home h) {
        home = h;
        c = h.activity;
        FrameLayout frame = new FrameLayout(c);
        frame.setBackgroundColor(Ui.bg());
        scroll = new ScrollView(c);
        scroll.setFillViewport(true);
        scroll.setVerticalScrollBarEnabled(false);
        scroll.setOverScrollMode(View.OVER_SCROLL_IF_CONTENT_SCROLLS);
        scroll.setClipToPadding(false);
        body = Ui.column(c);
        scroll.addView(body, new ScrollView.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT));
        frame.addView(scroll, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT));
        if (!front) {
            LinearLayout bar = Ui.row(c);
            bar.setBackgroundColor(Ui.bg());
            bar.setPadding(Ui.dp(4), 0, Ui.dp(4), 0);
            bar.addView(Ui.iconButton(c, new Ui.Glyph(Ui.BACK, 24, Ui.ink()), "Back",
                    v -> home.pop()));
            barTitle = Ui.oneLine(Ui.headline(c, title));
            barTitle.setAlpha(0f);
            bar.addView(barTitle, Ui.weight());
            barEnd = Ui.row(c);
            bar.addView(barEnd, Ui.wrap());
            frame.addView(bar, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                    Ui.dp(56), Gravity.TOP));
            barLine = new View(c);
            barLine.setBackgroundColor(Ui.line());
            barLine.setAlpha(0f);
            frame.addView(barLine, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                    Math.max(1, Ui.dp(0.6f)), Gravity.TOP));
            scroll.setOnScrollChangeListener((v, x, y, ox, oy) -> {
                float t = Math.max(0f, Math.min(1f, (y - Ui.dp(28)) / (float) Ui.dp(32)));
                barTitle.setAlpha(t);
                barLine.setAlpha(Math.min(1f, y / (float) Ui.dp(12)));
            });
            frame.setTag(bar);
        }
        view = frame;
        place();
        fill();
        return frame;
    }

    /** Keep the page clear of the status bar, the bar and the tab bar. */
    void place() {
        if (view == null) {
            return;
        }
        int side = Ui.margin(home.width());
        int top = home.insetTop + (front ? Ui.dp(8) : Ui.dp(56));
        scroll.setPadding(home.insetLeft, top, home.insetRight, home.navHeight() + Ui.dp(28));
        body.setPadding(side, 0, side, 0);
        Object bar = view.getTag();
        if (bar instanceof View) {
            FrameLayout.LayoutParams p = (FrameLayout.LayoutParams) ((View) bar).getLayoutParams();
            p.height = Ui.dp(56) + home.insetTop;
            ((View) bar).setPadding(Ui.dp(4) + home.insetLeft, home.insetTop, Ui.dp(4) + home.insetRight, 0);
            ((View) bar).setLayoutParams(p);
            FrameLayout.LayoutParams l = (FrameLayout.LayoutParams) barLine.getLayoutParams();
            l.topMargin = Ui.dp(56) + home.insetTop;
            barLine.setLayoutParams(l);
        }
    }

    void refill() {
        if (body == null) {
            return;
        }
        body.removeAllViews();
        fill();
    }

    // ---- pieces every page uses ----------------------------------------

    /** A front page's large title, with icon buttons at its end. */
    LinearLayout largeTitle(String words, View... end) {
        LinearLayout row = Ui.row(c);
        TextView t = Ui.large(c, words);
        t.setAccessibilityHeading(true);
        row.addView(t, Ui.weight());
        for (View v : end) {
            row.addView(v);
        }
        row.setPadding(0, Ui.dp(6), 0, Ui.dp(10));
        body.addView(row, Ui.fill());
        return row;
    }

    /** A section's heading, with an optional link at its end ("See all"). */
    void heading(String words, String sub, String linkWords, View.OnClickListener link) {
        LinearLayout row = Ui.row(c);
        LinearLayout col = Ui.column(c);
        TextView t = Ui.title3(c, words);
        t.setAccessibilityHeading(true);
        col.addView(t);
        if (sub != null && !sub.isEmpty()) {
            TextView s = Ui.lines(Ui.sub(c, sub), 2);
            s.setPadding(0, Ui.dp(3), 0, 0);
            col.addView(s);
        }
        row.addView(col, Ui.weight());
        if (linkWords != null) {
            row.addView(Ui.link(c, linkWords, link));
        }
        row.setPadding(0, Ui.dp(22), 0, Ui.dp(10));
        body.addView(row, Ui.fill());
    }

    /** A grouped list's small heading. */
    void groupHeading(String words) {
        TextView t = Ui.text(c, words, 13.5f, 600, Ui.ink3());
        t.setPadding(Ui.dp(4), Ui.dp(22), Ui.dp(4), Ui.dp(8));
        t.setAccessibilityHeading(true);
        body.addView(t, Ui.fill());
    }

    /** A grouped list's note under it. */
    void groupFoot(String words) {
        TextView t = Ui.foot(c, words);
        t.setLineSpacing(0, 1.3f);
        t.setPadding(Ui.dp(4), Ui.dp(8), Ui.dp(4), 0);
        body.addView(t, Ui.fill());
    }

    /** A card the rows of a group sit in. */
    LinearLayout group() {
        LinearLayout g = Ui.card(c);
        body.addView(g, Ui.fill());
        return g;
    }

    /** A soft tile with a glyph, the way Settings marks its rows. */
    static View tile(Context c, String glyph, int tint) {
        FrameLayout f = new FrameLayout(c);
        f.setBackground(Ui.round(Ui.withAlpha(tint, Ui.dark ? 0.2f : 0.12f), 9));
        ImageView g = new ImageView(c);
        g.setImageDrawable(new Ui.Glyph(glyph, 18, tint).stroke(2f));
        f.addView(g, new FrameLayout.LayoutParams(Ui.dp(18), Ui.dp(18), Gravity.CENTER));
        f.setLayoutParams(new LinearLayout.LayoutParams(Ui.dp(32), Ui.dp(32)));
        return f;
    }

    /** One of a few choices: the chosen one carries the check at its end. */
    LinearLayout choice(LinearLayout group, boolean on, String words, String detail, View.OnClickListener tap) {
        LinearLayout r = row(group, null, Ui.accent(), words, detail, null, false, tap);
        ImageView check = new ImageView(c);
        check.setImageDrawable(new Ui.Glyph(Ui.CHECK, 22, Ui.accent()).stroke(2.2f));
        check.setVisibility(on ? View.VISIBLE : View.INVISIBLE);
        r.addView(check, new LinearLayout.LayoutParams(Ui.dp(22), Ui.dp(22)));
        r.setSelected(on);
        return r;
    }

    /** One row of a group: tile, title, detail under it, value or chevron. */
    LinearLayout row(LinearLayout group, String glyph, int tint, String words, String detail,
            String value, boolean chevron, View.OnClickListener tap) {
        if (group.getChildCount() > 0) {
            View line = new View(c);
            line.setBackgroundColor(Ui.line());
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, Math.max(1, Ui.dp(0.6f)));
            lp.leftMargin = glyph == null ? Ui.dp(16) : Ui.dp(60);
            group.addView(line, lp);
        }
        LinearLayout r = Ui.row(c);
        r.setMinimumHeight(Ui.dp(56));
        r.setPadding(Ui.dp(14), Ui.dp(10), Ui.dp(12), Ui.dp(10));
        if (glyph != null) {
            View t = tile(c, glyph, tint);
            r.addView(t);
            ((LinearLayout.LayoutParams) t.getLayoutParams()).rightMargin = Ui.dp(14);
        }
        LinearLayout col = Ui.column(c);
        TextView t = Ui.body(c, words);
        if (tint == Ui.danger() && glyph == null) {
            t.setTextColor(Ui.danger());
        }
        col.addView(t);
        if (detail != null && !detail.isEmpty()) {
            TextView d = Ui.sub(c, detail);
            d.setTextSize(13.5f);
            d.setPadding(0, Ui.dp(3), 0, 0);
            col.addView(d);
        }
        r.addView(col, Ui.weight());
        if (value != null) {
            TextView v = Ui.oneLine(Ui.text(c, value, 15, 400, Ui.ink3()));
            v.setPadding(Ui.dp(10), 0, Ui.dp(4), 0);
            v.setMaxWidth(Ui.dp(170));
            r.addView(v);
        }
        if (chevron) {
            ImageView ch = new ImageView(c);
            ch.setImageDrawable(new Ui.Glyph(Ui.CHEVRON, 18, Ui.ink3()));
            r.addView(ch, new LinearLayout.LayoutParams(Ui.dp(18), Ui.dp(18)));
        }
        if (tap != null) {
            r.setBackground(Ui.rowPress());
            r.setOnClickListener(tap);
        } else {
            r.setFocusable(true);
        }
        group.addView(r, Ui.fill());
        return r;
    }

    /** A row of plain words in a group, with no tile ("Version 0.1.8"). */
    TextView note(LinearLayout group, String words) {
        TextView t = Ui.sub(c, words);
        t.setLineSpacing(0, 1.3f);
        t.setPadding(Ui.dp(16), Ui.dp(14), Ui.dp(16), Ui.dp(14));
        if (group.getChildCount() > 0) {
            group.addView(Ui.hairline(c));
        }
        group.addView(t, Ui.fill());
        return t;
    }

    // ---- icons ----------------------------------------------------------

    /**
     * An app's icon, as the iPhone draws it: Krate's document until the
     * hub's picture for its bytes arrives (/icon/<hash>), rounded as Krate
     * rounds icons.
     */
    static FrameLayout icon(Context c, String hash, int sideDp) {
        final float radius = sideDp * 0.225f;
        FrameLayout f = new FrameLayout(c);
        f.setBackground(Ui.round(Ui.surface2(), radius));
        final ImageView pic = new ImageView(c);
        pic.setScaleType(ImageView.ScaleType.FIT_CENTER);
        pic.setImageDrawable(docIcon(c));
        f.addView(pic, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT));
        if (hash != null && !hash.isEmpty()) {
            final String url = Net.hub() + "/icon/" + hash;
            pic.setTag(url);
            android.graphics.Bitmap hit = Net.cached(url, Ui.dp(sideDp));
            if (hit != null) {
                pic.setScaleType(ImageView.ScaleType.CENTER_CROP);
                pic.setImageBitmap(hit);
            } else {
                Net.pic(url, Ui.dp(sideDp), b -> {
                    if (url.equals(pic.getTag())) {
                        pic.setScaleType(ImageView.ScaleType.CENTER_CROP);
                        pic.setImageBitmap(b);
                    }
                });
            }
        }
        f.setOutlineProvider(new ViewOutlineProvider() {
            @Override
            public void getOutline(View view, Outline outline) {
                outline.setRoundRect(0, 0, view.getWidth(), view.getHeight(), Ui.dp(radius));
            }
        });
        f.setClipToOutline(true);
        f.setForeground(Ui.outlined(0x00000000, radius, Ui.dark ? 0x1fffffff : 0x14000000));
        f.setLayoutParams(new LinearLayout.LayoutParams(Ui.dp(sideDp), Ui.dp(sideDp)));
        f.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        return f;
    }

    /** Krate's document picture (res/drawable-nodpi/krate_document.png). */
    static android.graphics.drawable.Drawable docIcon(Context c) {
        int id = c.getResources().getIdentifier("krate_document", "drawable", c.getPackageName());
        return id == 0 ? null : c.getResources().getDrawable(id, null).getConstantState().newDrawable();
    }

    /** A drawable the package carries, by its file name. */
    static android.graphics.drawable.Drawable res(Context c, String name) {
        int id = c.getResources().getIdentifier(name, "drawable", c.getPackageName());
        return id == 0 ? null : c.getResources().getDrawable(id, null).mutate();
    }

    static String monogram(String name) {
        if (name == null) {
            return "K";
        }
        String t = name.trim();
        return t.isEmpty() ? "K" : t.substring(0, t.offsetByCodePoints(0, 1)).toUpperCase();
    }

    /** A person's round picture, or their initials. */
    static FrameLayout avatar(Context c, String name, String url, int sideDp) {
        FrameLayout f = new FrameLayout(c);
        GradientDrawable g = new GradientDrawable();
        g.setShape(GradientDrawable.OVAL);
        g.setColor(Ui.paletteColour(name == null ? "" : name));
        f.setBackground(g);
        String initials = initials(name);
        TextView t = Ui.text(c, initials, sideDp * 0.38f / Ui.fontScale, 600, 0xffffffff);
        t.setGravity(Gravity.CENTER);
        f.addView(t, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT));
        if (url != null && !url.isEmpty()) {
            ImageView pic = new ImageView(c);
            pic.setScaleType(ImageView.ScaleType.CENTER_CROP);
            f.addView(pic, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT));
            Net.into(pic, url, Ui.dp(sideDp));
        }
        f.setOutlineProvider(new ViewOutlineProvider() {
            @Override
            public void getOutline(View view, Outline outline) {
                outline.setOval(0, 0, view.getWidth(), view.getHeight());
            }
        });
        f.setClipToOutline(true);
        f.setLayoutParams(new LinearLayout.LayoutParams(Ui.dp(sideDp), Ui.dp(sideDp)));
        return f;
    }

    static String initials(String name) {
        if (name == null || name.trim().isEmpty()) {
            return "K";
        }
        String[] parts = name.trim().split("\\s+");
        String out = monogram(parts[0]);
        if (parts.length > 1) {
            out += monogram(parts[parts.length - 1]);
        }
        return out;
    }

    /** A picture with rounded corners, filled into its box. */
    static ImageView roundPic(Context c, final float radiusDp) {
        ImageView v = new ImageView(c);
        v.setScaleType(ImageView.ScaleType.CENTER_CROP);
        v.setBackgroundColor(Ui.surface2());
        v.setOutlineProvider(new ViewOutlineProvider() {
            @Override
            public void getOutline(View view, Outline outline) {
                outline.setRoundRect(0, 0, view.getWidth(), view.getHeight(), Ui.dp(radiusDp));
            }
        });
        v.setClipToOutline(true);
        return v;
    }

    static String plural(int n, String one, String many) {
        return n + " " + (n == 1 ? one : many);
    }

    static boolean empty(String s) {
        return s == null || TextUtils.isEmpty(s.trim());
    }

    /** "3 minutes ago", "Yesterday", "12 Dec". */
    static String ago(long ms) {
        if (ms <= 0) {
            return "";
        }
        long s = (System.currentTimeMillis() - ms) / 1000;
        if (s < 60) {
            return "Just now";
        }
        if (s < 3600) {
            return plural((int) (s / 60), "minute", "minutes") + " ago";
        }
        if (s < 86400) {
            return plural((int) (s / 3600), "hour", "hours") + " ago";
        }
        if (s < 2 * 86400) {
            return "Yesterday";
        }
        if (s < 7 * 86400) {
            return (s / 86400) + " days ago";
        }
        return new java.text.SimpleDateFormat("d MMM yyyy", java.util.Locale.getDefault())
                .format(new java.util.Date(ms));
    }

    static String size(long bytes) {
        if (bytes < 1024) {
            return bytes + " bytes";
        }
        if (bytes < 1024 * 1024) {
            return Math.round(bytes / 1024.0) + " KB";
        }
        double mb = bytes / (1024.0 * 1024.0);
        return (mb < 10 ? String.format(java.util.Locale.US, "%.1f", mb) : String.valueOf(Math.round(mb))) + " MB";
    }
}
