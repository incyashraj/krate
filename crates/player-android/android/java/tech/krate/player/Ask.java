package tech.krate.player;

import android.content.res.Configuration;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.graphics.Typeface;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.widget.FrameLayout;
import android.widget.HorizontalScrollView;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.File;
import java.io.FileInputStream;

/**
 * Krate's own screens outside the home, drawn as Android views in a window
 * over the native surface, in the home's look (Ui): the permission sheet an
 * app opens behind, a notice when nothing else is up (a link that did not
 * open, an app that stopped), and what a command-line program printed.
 *
 * These were canvas screens of apps/krate-wall drawn on the surface, in a
 * look of their own; the iPhone has the web Player's permission sheet.
 * This one says the same thing in the same order (IC-1015): the app's icon
 * and "<name>" wants to:, one row a permission in the validator's plain
 * words with the app's reason under it, Allow and open, then Cancel, and
 * the line under the card.
 *
 * The player asks from its own thread and polls answer(): "" while the
 * person decides, then "open:<cap>,<cap>..." or "cancel" for the sheet, and
 * "ok" for a notice or the output.
 */
final class Ask {
    private Ask() {}

    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static String answer = "ok";
    private static Shell shown;

    static synchronized String answer() {
        return answer;
    }

    private static synchronized void answered(String said) {
        answer = said;
    }

    private static synchronized void waiting() {
        answer = "";
    }

    // ---- the window -----------------------------------------------------

    /** A full-screen window of its own, over the surface and the home. */
    private static final class Shell extends android.app.Dialog {
        final FrameLayout root;
        Runnable onBack;
        Runnable onInsets;
        int top;
        int bottom;
        int left;
        int right;

        Shell(KrateActivity a) {
            super(a, android.R.style.Theme_DeviceDefault_NoActionBar);
            requestWindowFeature(Window.FEATURE_NO_TITLE);
            setCancelable(false);
            root = new FrameLayout(a);
            root.setBackgroundColor(Ui.bg());
            setContentView(root);
            Window w = getWindow();
            if (w != null) {
                w.setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT);
                w.setBackgroundDrawable(new android.graphics.drawable.ColorDrawable(Ui.bg()));
                w.addFlags(WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS);
                w.setStatusBarColor(Color.TRANSPARENT);
                w.setNavigationBarColor(Color.TRANSPARENT);
                w.setWindowAnimations(0);
                if (Build.VERSION.SDK_INT >= 28) {
                    WindowManager.LayoutParams lp = w.getAttributes();
                    lp.layoutInDisplayCutoutMode =
                            WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
                    w.setAttributes(lp);
                }
                if (Build.VERSION.SDK_INT >= 29) {
                    w.setNavigationBarContrastEnforced(false);
                }
                bars(w);
            }
            root.setOnApplyWindowInsetsListener(this::insets);
        }

        @SuppressWarnings("deprecation")
        private void bars(Window w) {
            if (Build.VERSION.SDK_INT >= 30) {
                w.setDecorFitsSystemWindows(false);
                android.view.WindowInsetsController c = w.getInsetsController();
                if (c != null) {
                    int light = android.view.WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                            | android.view.WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
                    c.setSystemBarsAppearance(Ui.dark ? 0 : light, light);
                }
            } else {
                int flags = View.SYSTEM_UI_FLAG_LAYOUT_STABLE | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                        | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION;
                if (!Ui.dark) {
                    flags |= View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
                }
                w.getDecorView().setSystemUiVisibility(flags);
            }
        }

        @SuppressWarnings("deprecation")
        private WindowInsets insets(View v, WindowInsets in) {
            if (Build.VERSION.SDK_INT >= 30) {
                android.graphics.Insets b = in.getInsets(WindowInsets.Type.systemBars()
                        | WindowInsets.Type.displayCutout());
                top = b.top;
                bottom = b.bottom;
                left = b.left;
                right = b.right;
            } else {
                top = in.getSystemWindowInsetTop();
                bottom = in.getSystemWindowInsetBottom();
                left = in.getSystemWindowInsetLeft();
                right = in.getSystemWindowInsetRight();
            }
            if (onInsets != null) {
                onInsets.run();
            }
            return in;
        }

        @Override
        @SuppressWarnings("deprecation")
        public void onBackPressed() {
            if (onBack != null) {
                onBack.run();
            }
        }
    }

    /** Light or dark as the home draws (General: System, Light, Dark). */
    private static void look(KrateActivity a) {
        Net.init(a);
        String look = Net.prefs.getString("look", "system");
        boolean dark;
        if ("dark".equals(look)) {
            dark = true;
        } else if ("light".equals(look)) {
            dark = false;
        } else {
            int mode = a.getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK;
            dark = mode == Configuration.UI_MODE_NIGHT_YES;
        }
        Ui.setUp(a, dark);
    }

    private static Shell open(KrateActivity a) {
        if (shown != null) {
            try {
                shown.dismiss();
            } catch (RuntimeException e) {
                // Already gone with its window.
            }
        }
        look(a);
        shown = new Shell(a);
        return shown;
    }

    private static void close(final Shell s, final String said) {
        answered(said);
        Runnable gone = () -> {
            try {
                s.dismiss();
            } catch (RuntimeException e) {
                // Already gone with its window.
            }
            if (shown == s) {
                shown = null;
            }
        };
        if (Ui.still(s.getContext())) {
            gone.run();
        } else {
            s.root.animate().alpha(0f).setDuration(200).setInterpolator(Ui.ease()).withEndAction(gone).start();
        }
    }

    // ---- the permission sheet -------------------------------------------

    /**
     * The sheet before an app runs. `json`: {name, hash, rows: [{cap, plain,
     * rationale, here}]}, where `here` is false for what this phone cannot
     * give (it is greyed out, and the app opens without it).
     */
    static void consent(final KrateActivity a, final String json) {
        waiting();
        MAIN.post(() -> {
            try {
                showConsent(a, new JSONObject(json));
            } catch (Exception e) {
                Log.e(KrateActivity.TAG, "the permission sheet did not show: " + e);
                answered("cancel");
            }
        });
    }

    private static void showConsent(KrateActivity a, JSONObject o) {
        final Shell s = open(a);
        final String name = o.optString("name", "This app");
        final String hash = o.optString("hash", "");
        final JSONArray rows = o.optJSONArray("rows") == null ? new JSONArray() : o.optJSONArray("rows");

        backdrop(a, s.root, hash);

        final LinearLayout column = Ui.column(a);
        final LinearLayout card = Ui.column(a);
        card.setBackground(Ui.round(Ui.surface(), 28));
        card.setElevation(Ui.dp(16));
        card.setPadding(Ui.dp(20), Ui.dp(22), Ui.dp(20), Ui.dp(16));
        card.setClickable(true);

        LinearLayout head = Ui.row(a);
        head.setGravity(Gravity.CENTER_VERTICAL);
        FrameLayout icon = Page.icon(a, hash, 40);
        head.addView(icon);
        TextView title = Ui.text(a, "\u201c" + name + "\u201d wants to:", 19, 600, Ui.ink());
        title.setLineSpacing(0, 1.12f);
        title.setPadding(Ui.dp(12), 0, 0, 0);
        title.setAccessibilityHeading(true);
        head.addView(title, Ui.weight());
        card.addView(head, Ui.margins(Ui.fill(), 0, 0, 0, Ui.dp(6)));

        final StringBuilder granted = new StringBuilder();
        boolean anyAway = false;
        for (int i = 0; i < rows.length(); i++) {
            JSONObject r = rows.optJSONObject(i);
            if (r == null) {
                continue;
            }
            boolean here = r.optBoolean("here", true);
            if (here) {
                if (granted.length() > 0) {
                    granted.append(',');
                }
                granted.append(r.optString("cap"));
            } else {
                anyAway = true;
            }
            if (card.getChildCount() > 1) {
                card.addView(Ui.hairline(a));
            }
            card.addView(permission(a, r, here), Ui.fill());
        }
        if (anyAway) {
            TextView note = Ui.text(a, "Greyed out: works in Krate on a computer. The app opens here without it.",
                    14, 400, Ui.ink2());
            note.setLineSpacing(0, 1.3f);
            card.addView(note, Ui.margins(Ui.fill(), 0, Ui.dp(10), 0, 0));
        }

        TextView allow = Ui.darkPill(a, "Allow and open", v -> close(s, "open:" + granted));
        card.addView(allow, Ui.margins(Ui.fill(), 0, Ui.dp(16), 0, 0));
        TextView cancel = Ui.outlinePill(a, "Cancel", v -> close(s, "cancel"));
        card.addView(cancel, Ui.margins(Ui.fill(), 0, Ui.dp(10), 0, 0));

        column.addView(card, Ui.fill());
        TextView fine = Ui.text(a, "It gets nothing else, and it stops when you close it.", 13, 400, Ui.ink3());
        fine.setGravity(Gravity.CENTER);
        column.addView(fine, Ui.margins(Ui.fill(), 0, Ui.dp(8), 0, 0));

        // The card scrolls when the rows are more than the screen holds.
        final ScrollView scroll = new ScrollView(a);
        scroll.setFillViewport(true);
        scroll.setVerticalScrollBarEnabled(false);
        scroll.setClipToPadding(false);
        FrameLayout holder = new FrameLayout(a);
        // The card's shadow spreads past the column; clipped there, it drew a
        // grey band with hard edges behind the line under the card.
        column.setClipChildren(false);
        column.setClipToPadding(false);
        holder.setClipChildren(false);
        scroll.setClipChildren(false);
        holder.addView(column, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM));
        scroll.addView(holder, new ScrollView.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT));
        final FrameLayout.LayoutParams sp = new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT, Gravity.CENTER_HORIZONTAL);
        s.root.addView(scroll, sp);
        s.onInsets = () -> {
            int w = s.root.getWidth() > 0 ? s.root.getWidth() : a.getResources().getDisplayMetrics().widthPixels;
            int most = Ui.dp(560);
            sp.width = Math.min(w - s.left - s.right, most);
            scroll.setLayoutParams(sp);
            scroll.setPadding(Ui.dp(10), s.top + Ui.dp(12), Ui.dp(10), s.bottom + Ui.dp(10));
        };
        s.onInsets.run();
        s.root.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, or, ob) -> {
            if (r - l != or - ol) {
                s.onInsets.run();
            }
        });
        s.onBack = () -> close(s, "cancel");
        s.show();
        if (!Ui.still(a)) {
            // kp-rise: up from 40 and faded, 0.38 s on Krate's ease.
            column.setAlpha(0f);
            column.setTranslationY(Ui.dp(40));
            column.animate().alpha(1f).translationY(0).setDuration(380).setInterpolator(Ui.ease()).start();
        }
        allow.post(() -> allow.sendAccessibilityEvent(android.view.accessibility.AccessibilityEvent.TYPE_VIEW_FOCUSED));
        Log.i(KrateActivity.TAG, "consent: asking for " + name + " (" + rows.length() + " rows)");
    }

    /** One permission: a green check, the plain words, the app's reason under them. */
    private static View permission(KrateActivity a, JSONObject r, boolean here) {
        LinearLayout row = Ui.row(a);
        row.setGravity(Gravity.TOP);
        row.setPadding(0, Ui.dp(12), 0, Ui.dp(12));
        FrameLayout dot = new FrameLayout(a);
        dot.setBackground(Ui.round(here ? Ui.green() : Ui.raised(), 11));
        ImageView check = new ImageView(a);
        check.setImageDrawable(new Ui.Glyph(Ui.CHECK, 13, here ? 0xffffffff : Ui.ink3()).stroke(2.6f));
        dot.addView(check, new FrameLayout.LayoutParams(Ui.dp(13), Ui.dp(13), Gravity.CENTER));
        LinearLayout.LayoutParams dp = new LinearLayout.LayoutParams(Ui.dp(22), Ui.dp(22));
        dp.topMargin = Ui.dp(1);
        row.addView(dot, dp);
        LinearLayout words = Ui.column(a);
        words.setPadding(Ui.dp(10), 0, 0, 0);
        String plain = r.optString("plain", r.optString("cap"));
        TextView b = Ui.text(a, plain, 16, 500, here ? Ui.ink() : Ui.ink3());
        words.addView(b, Ui.fill());
        String why = r.optString("rationale", "");
        if (!here) {
            why = (why.isEmpty() ? "" : why + " - ") + "works in Krate on a computer";
        }
        if (!why.isEmpty()) {
            TextView e = Ui.text(a, why, 14, 400, Ui.ink3());
            e.setLineSpacing(0, 1.25f);
            e.setPadding(0, Ui.dp(2), 0, 0);
            words.addView(e, Ui.fill());
        }
        row.addView(words, Ui.weight());
        row.setFocusable(true);
        row.setContentDescription(plain + (why.isEmpty() ? "" : ". " + why));
        return row;
    }

    /**
     * What the sheet sits over, blurred: the app as it was when the person
     * restarted it from Krate's menu (wall/behind.rgba, F-314), else the
     * app's own picture from the Store, washed, as its page's header has it.
     */
    private static void backdrop(KrateActivity a, FrameLayout root, String hash) {
        Bitmap behind = recent(new File(new File(a.getFilesDir(), "wall"), "behind.rgba"));
        if (behind != null) {
            ImageView pic = new ImageView(a);
            pic.setScaleType(ImageView.ScaleType.CENTER_CROP);
            pic.setImageBitmap(behind);
            root.addView(pic, 0, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT));
            View wash = new View(a);
            wash.setBackgroundColor(Ui.dark ? 0x66000000 : 0x47000000);
            root.addView(wash, 1, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT));
            return;
        }
        if (hash.isEmpty()) {
            return;
        }
        FrameLayout back = new FrameLayout(a);
        back.setBackgroundColor(Ui.bg());
        root.addView(back, 0, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT));
        try {
            JSONObject app = new JSONObject();
            app.put("hash", hash);
            Backdrop.behind(back, app);
        } catch (Exception e) {
            // The plain surface, then.
        }
    }

    /** wall/behind.rgba, when written in the last 20 seconds. */
    private static Bitmap recent(File f) {
        if (!f.isFile() || System.currentTimeMillis() - f.lastModified() > 20_000) {
            return null;
        }
        try (FileInputStream in = new FileInputStream(f)) {
            byte[] head = new byte[8];
            if (in.read(head) != 8) {
                return null;
            }
            int w = le(head, 0);
            int h = le(head, 4);
            if (w <= 0 || h <= 0 || w > 4096 || h > 4096) {
                return null;
            }
            byte[] px = new byte[w * h * 4];
            int got = 0;
            while (got < px.length) {
                int n = in.read(px, got, px.length - got);
                if (n < 0) {
                    return null;
                }
                got += n;
            }
            int[] argb = new int[w * h];
            for (int i = 0; i < argb.length; i++) {
                int at = i * 4;
                argb[i] = 0xff000000 | (px[at] & 0xff) << 16 | (px[at + 1] & 0xff) << 8 | (px[at + 2] & 0xff);
            }
            return Bitmap.createBitmap(argb, w, h, Bitmap.Config.ARGB_8888);
        } catch (Exception e) {
            return null;
        }
    }

    private static int le(byte[] b, int at) {
        return (b[at] & 0xff) | (b[at + 1] & 0xff) << 8 | (b[at + 2] & 0xff) << 16 | (b[at + 3] & 0xff) << 24;
    }

    // ---- a notice -------------------------------------------------------

    /** A notice when the home is not up: Krate's card in the middle, then OK. */
    static void notice(final KrateActivity a, final String title, final String words) {
        waiting();
        MAIN.post(() -> {
            final Shell s = open(a);
            LinearLayout card = Ui.column(a);
            card.setBackground(Ui.round(Ui.surface(), 24));
            card.setElevation(Ui.dp(20));
            card.setPadding(Ui.dp(22), Ui.dp(22), Ui.dp(22), Ui.dp(18));
            StackMark mark = new StackMark(a, 44);
            card.addView(mark, Ui.margins(new LinearLayout.LayoutParams(Ui.dp(44), Ui.dp(44)), 0, 0, 0, Ui.dp(14)));
            TextView t = Ui.title3(a, title);
            t.setAccessibilityHeading(true);
            card.addView(t);
            if (words != null && !words.isEmpty()) {
                TextView w = Ui.sub(a, words);
                w.setLineSpacing(0, 1.35f);
                w.setPadding(0, Ui.dp(8), 0, 0);
                card.addView(w);
            }
            TextView ok = Ui.darkPill(a, "OK", v -> close(s, "ok"));
            card.addView(ok, Ui.margins(Ui.fill(), 0, Ui.dp(20), 0, 0));
            int width = a.getResources().getDisplayMetrics().widthPixels;
            s.root.addView(card, new FrameLayout.LayoutParams(Math.min(width - Ui.dp(48), Ui.dp(400)),
                    ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.CENTER));
            s.onBack = () -> close(s, "ok");
            s.show();
            if (!Ui.still(a)) {
                card.setAlpha(0f);
                card.setTranslationY(Ui.dp(10));
                card.animate().alpha(1f).translationY(0).setDuration(400).setInterpolator(Ui.ease()).start();
            }
            Log.i(KrateActivity.TAG, "notice: " + title);
        });
    }

    // ---- what a program printed -----------------------------------------

    /**
     * What a command-line program printed, once it ended: a phone has no
     * terminal. `json`: {name, ended, lines: [...]}.
     */
    static void output(final KrateActivity a, final String json) {
        waiting();
        MAIN.post(() -> {
            JSONObject o;
            try {
                o = new JSONObject(json);
            } catch (Exception e) {
                answered("ok");
                return;
            }
            final Shell s = open(a);
            final LinearLayout col = Ui.column(a);
            TextView name = Ui.title2(a, o.optString("name", "Program"));
            name.setAccessibilityHeading(true);
            col.addView(name, Ui.fill());
            TextView ended = Ui.sub(a, o.optString("ended", ""));
            ended.setPadding(0, Ui.dp(4), 0, Ui.dp(14));
            col.addView(ended, Ui.fill());
            JSONArray lines = o.optJSONArray("lines");
            StringBuilder text = new StringBuilder();
            for (int i = 0; lines != null && i < lines.length(); i++) {
                if (i > 0) {
                    text.append('\n');
                }
                text.append(lines.optString(i));
            }
            TextView out = Ui.text(a, text.length() == 0 ? "It printed nothing." : text.toString(), 13.5f, 400, Ui.ink());
            out.setTypeface(Typeface.MONOSPACE);
            out.setTextIsSelectable(true);
            out.setLineSpacing(0, 1.25f);
            out.setPadding(Ui.dp(14), Ui.dp(12), Ui.dp(14), Ui.dp(12));
            HorizontalScrollView wide = new HorizontalScrollView(a);
            wide.setHorizontalScrollBarEnabled(false);
            wide.addView(out);
            ScrollView tall = new ScrollView(a);
            tall.setBackground(Ui.round(Ui.surface(), 16));
            tall.addView(wide);
            col.addView(tall, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));
            TextView close = Ui.darkPill(a, "Close", v -> close(s, "ok"));
            col.addView(close, Ui.margins(Ui.fill(), 0, Ui.dp(14), 0, 0));
            s.root.addView(col, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT));
            s.onInsets = () -> {
                int side = Ui.margin(s.root.getWidth() > 0 ? s.root.getWidth()
                        : a.getResources().getDisplayMetrics().widthPixels);
                col.setPadding(side + s.left, s.top + Ui.dp(16), side + s.right, s.bottom + Ui.dp(12));
            };
            s.onInsets.run();
            s.onBack = () -> close(s, "ok");
            s.show();
            // The last lines are the ones a terminal leaves in view.
            tall.post(() -> tall.fullScroll(View.FOCUS_DOWN));
        });
    }
}
