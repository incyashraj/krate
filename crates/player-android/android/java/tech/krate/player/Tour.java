package tech.krate.player;

import android.animation.ValueAnimator;
import android.annotation.SuppressLint;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;

/**
 * Studio's "Take the tour" (studio/ui, .kr-tour) on the real screens: the
 * page darkens round one real control at a time, a soft ring breathes on
 * it, and a bubble beside it says what it is -- "1 of 5", Next, Back, and
 * the cross that ends the tour. Home, the Store with an app's page and its
 * Open, the Library, the Account (signing in is optional), and last a
 * practice: the person touches and holds right under the camera, where
 * Krate's menu lives over every app, and the menu comes down.
 */
final class Tour {
    private final Home home;
    private final Context c;
    private final FrameLayout wrap;
    private final Spot spot;
    private final LinearLayout card;
    private final View arrow;
    private Home.Layer layer;
    private int at = -1;
    private boolean practising;
    private boolean practised;
    private View menuCard;

    static final int STEPS = 5;

    private Tour(Home h) {
        home = h;
        c = h.activity;
        wrap = new FrameLayout(c);
        spot = new Spot(c);
        wrap.addView(spot, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT));
        arrow = new View(c);
        arrow.setBackground(Ui.round(Ui.pair(0xffffffff, 0xff18181c), 2));
        arrow.setRotation(45);
        arrow.setElevation(Ui.dp(12));
        wrap.addView(arrow, new FrameLayout.LayoutParams(Ui.dp(12), Ui.dp(12)));
        card = Ui.column(c);
        card.setBackground(Ui.round(Ui.pair(0xffffffff, 0xff18181c), 20));
        card.setElevation(Ui.dp(12));
        card.setPadding(Ui.dp(18), Ui.dp(14), Ui.dp(14), Ui.dp(14));
        card.setClickable(true);
        wrap.addView(card, new FrameLayout.LayoutParams(Math.min(home.width() - Ui.dp(32), Ui.dp(320)),
                ViewGroup.LayoutParams.WRAP_CONTENT));
    }

    static void start(Home home) {
        while (home.hasLayers()) {
            home.back();
        }
        Net.prefs.edit().putBoolean("welcomed", true).apply();
        Tour t = new Tour(home);
        t.layer = home.add(t.wrap);
        t.layer.onBack = () -> {
            if (t.at > 0) {
                t.go(t.at - 1);
            } else {
                t.end();
            }
        };
        t.wrap.setTag((Runnable) t::end);
        t.spot.setAlpha(0f);
        t.spot.animate().alpha(1f).setDuration(300).start();
        t.go(0);
    }

    // ---- the steps --------------------------------------------------------

    private static final String[][] WORDS = {
        {"This is Home", "Home shows mini apps and games made with Krate, and once you open some, they wait for you here. A Krate link you tap opens here too."},
        {"Find apps in Discover", "Every app has a page with its pictures, what it does and what it can use. Tap Open and it runs right here in Krate."},
        {"Your apps stay here", "Every app you open is kept in Library, one tap away next time. Touch and hold one to share it or remove it."},
        {"Sign in, if you like", "With an account you see the apps you publish, and hear when one is listed. Opening apps never needs one."},
        {"Touch and hold under the camera", "While an app runs, Krate's menu is right here: close the app, restart it, share it or see what it can use. Try it now: hold the dot."},
    };

    private static final String[] DONE = {"That's Krate's menu",
        "It's there over every app you open: close it, restart it, share it, or see what it can use. The back gesture opens it too."};

    private int colour(int i) {
        int[] all = {Ui.accent(), Ui.violet(), Ui.orange(), Ui.accent(), Ui.violet()};
        return all[i];
    }

    private void go(final int i) {
        at = i;
        practising = false;
        dropMenu();
        card.animate().cancel();
        card.setAlpha(0f);
        arrow.setAlpha(0f);
        long settle = prepare(i);
        Home.main().postDelayed(() -> {
            if (at != i || !home.hasLayers()) {
                return;
            }
            if (i == STEPS - 1) {
                practice();
            } else {
                point(target(i), 16);
            }
            bubble(i);
        }, settle);
    }

    /** Put the real screen the step talks about in front; how long it takes. */
    private long prepare(int i) {
        switch (i) {
            case 0:
                toFront(1);
                toFront(0);
                home.select(0);
                return 340;
            case 1: {
                home.select(1);
                toFront(1);
                Page front = home.top();
                if (front instanceof StorePages.Front) {
                    org.json.JSONObject a = ((StorePages.Front) front).firstApp();
                    if (a != null) {
                        home.push(new StorePages.AppPage(a));
                        return 520;
                    }
                }
                return 340;
            }
            case 2:
                toFront(1);
                toFront(2);
                home.select(2);
                return 340;
            case 3:
                toFront(3);
                home.select(3);
                return 340;
            default:
                return 120;
        }
    }

    /** A tab back to its first page, with no animation. */
    private void toFront(int tab) {
        home.reset(tab);
    }

    private View target(int i) {
        Page top = home.top();
        switch (i) {
            case 0: {
                View v = find(top.view, "tour:welcome");
                if (v == null) {
                    v = find(top.view, "tour:recent");
                }
                return v != null ? v : home.navItem(0);
            }
            case 1:
                if (top instanceof StorePages.AppPage && ((StorePages.AppPage) top).openButton != null) {
                    return ((StorePages.AppPage) top).openButton;
                }
                return home.navItem(1);
            case 2: {
                View v = find(top.view, "tour:first");
                return v != null ? v : home.navItem(2);
            }
            default: {
                View v = find(top.view, "tour:signin");
                return v != null ? v : home.navItem(3);
            }
        }
    }

    private static View find(View v, String tag) {
        if (v == null) {
            return null;
        }
        if (tag.equals(v.getTag())) {
            return v;
        }
        if (v instanceof ViewGroup) {
            ViewGroup g = (ViewGroup) v;
            for (int k = 0; k < g.getChildCount(); k++) {
                View f = find(g.getChildAt(k), tag);
                if (f != null) {
                    return f;
                }
            }
        }
        return null;
    }

    private RectF rectOf(View v) {
        int[] at = new int[2];
        int[] base = new int[2];
        v.getLocationInWindow(at);
        home.root.getLocationInWindow(base);
        float x = at[0] - base[0];
        float y = at[1] - base[1];
        return new RectF(x, y, x + v.getWidth() * v.getScaleX(), y + v.getHeight() * v.getScaleY());
    }

    private void point(View target, float radiusDp) {
        RectF r = rectOf(target);
        float pad = Ui.dp(6);
        r.inset(-pad, -pad);
        // Keep the hole on the screen.
        r.left = Math.max(Ui.dp(6), r.left);
        r.right = Math.min(home.width() - Ui.dp(6), r.right);
        r.bottom = Math.min(home.height() - Ui.dp(4), r.bottom);
        spot.move(r, Ui.dp(radiusDp));
    }

    // ---- the bubble -------------------------------------------------------

    private void bubble(final int i) {
        card.removeAllViews();
        final int col = colour(i);
        LinearLayout top = Ui.row(c);
        TextView n = Ui.text(c, (i + 1) + " of " + STEPS, 12, 500, col);
        top.addView(n, Ui.weight());
        ImageView x = Ui.iconButton(c, new Ui.Glyph(Ui.CLOSE, 16, Ui.ink2()), "End the tour", v -> end());
        x.setLayoutParams(new LinearLayout.LayoutParams(Ui.dp(48), Ui.dp(48)));
        // Inside the row, never hanging over its edge: a parent clips the
        // touch of what it does not hold.
        top.addView(x);
        card.addView(top, Ui.fill());
        final String[] said = i == STEPS - 1 && practised ? DONE : WORDS[i];
        TextView h = Ui.text(c, said[0], 17, 600, Ui.ink());
        h.setLetterSpacing(-0.02f);
        h.setAccessibilityHeading(true);
        card.addView(h, Ui.margins(Ui.fill(), 0, Ui.dp(2), Ui.dp(4), 0));
        final TextView p = Ui.text(c, said[1], 13.5f, 400, Ui.ink2());
        p.setLineSpacing(0, 1.45f);
        card.addView(p, Ui.margins(Ui.fill(), 0, Ui.dp(6), Ui.dp(4), 0));
        LinearLayout foot = Ui.row(c);
        foot.setPadding(0, Ui.dp(8), 0, 0);
        LinearLayout dots = Ui.row(c);
        for (int k = 0; k < STEPS; k++) {
            View d = new View(c);
            d.setBackground(Ui.round(k == i ? col : Ui.lineStrong(), 3));
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(Ui.dp(k == i ? 18 : 6), Ui.dp(6));
            if (k > 0) {
                lp.leftMargin = Ui.dp(5);
            }
            dots.addView(d, lp);
        }
        dots.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        foot.addView(dots, Ui.weight());
        boolean done = i == STEPS - 1 && practised;
        if (i > 0 && !done) {
            foot.addView(plain("Back", v -> go(i - 1)));
        }
        final TextView next;
        if (i < STEPS - 1) {
            next = small("Next", v -> go(i + 1));
        } else if (practised) {
            next = small("Done", v -> end());
        } else {
            foot.addView(plain("Skip", v -> end()));
            next = null;
        }
        if (next != null) {
            foot.addView(next, Ui.margins(Ui.wrap(), Ui.dp(6), 0, 0, 0));
        }
        card.addView(foot, Ui.fill());
        card.setContentDescription((i + 1) + " of " + STEPS + ". " + said[0] + ". " + said[1]);
        card.post(this::place);
    }

    private TextView plain(String words, View.OnClickListener tap) {
        TextView t = Ui.text(c, words, 14, 500, Ui.ink2());
        t.setGravity(Gravity.CENTER);
        t.setPadding(Ui.dp(10), 0, Ui.dp(10), 0);
        t.setBackground(Ui.pressable(Ui.round(0, 18), 18));
        t.setOnClickListener(tap);
        return Ui.tall(t, 36);
    }

    private TextView small(String words, View.OnClickListener tap) {
        TextView t = Ui.darkPill(c, words, tap);
        t.setMinHeight(0);
        t.setTextSize(14);
        t.setPadding(Ui.dp(16), 0, Ui.dp(16), 0);
        return Ui.tall(t, 36);
    }

    /** Below the hole when it fits, else above; never off the sides. */
    private void place() {
        RectF hole = spot.target();
        int w = card.getWidth();
        int h = card.getHeight();
        float cx = hole.centerX();
        float x = Math.max(Ui.dp(16), Math.min(home.width() - w - Ui.dp(16), cx - w / 2f));
        boolean below = hole.bottom + Ui.dp(14) + h < home.height() - home.navHeight() + Ui.dp(40)
                || hole.top - Ui.dp(14) - h < home.insetTop;
        float y = below ? hole.bottom + Ui.dp(14) : hole.top - Ui.dp(14) - h;
        y = Math.max(home.insetTop + Ui.dp(8), Math.min(home.height() - h - Ui.dp(8), y));
        card.setX(x);
        card.setY(y);
        float ax = Math.max(x + Ui.dp(18), Math.min(x + w - Ui.dp(30), cx - Ui.dp(6)));
        arrow.setX(ax);
        arrow.setY(below ? y - Ui.dp(6) : y + h - Ui.dp(6));
        if (Ui.still(c)) {
            card.setAlpha(1f);
            arrow.setAlpha(1f);
            return;
        }
        // krTrCard: up from 6 and .97 on the spring, 0.5 s, after 0.12 s.
        card.setTranslationY(card.getTranslationY());
        card.setScaleX(0.97f);
        card.setScaleY(0.97f);
        float endY = card.getY();
        card.setY(endY + (below ? Ui.dp(6) : -Ui.dp(6)));
        card.animate().alpha(1f).y(endY).scaleX(1f).scaleY(1f).setStartDelay(120).setDuration(500)
                .setInterpolator(Ui.spring()).start();
        arrow.animate().alpha(1f).setStartDelay(220).setDuration(300).start();
        card.sendAccessibilityEvent(android.view.accessibility.AccessibilityEvent.TYPE_VIEW_FOCUSED);
    }

    // ---- the practice -----------------------------------------------------

    /** The strip under the clock lights up, with the dot right under the camera. */
    private void practice() {
        practising = !practised;
        float strip = home.insetTop + Ui.dp(20);
        RectF r = new RectF(Ui.dp(6), Ui.dp(2), home.width() - Ui.dp(6), strip + Ui.dp(8));
        spot.move(r, Ui.dp(18));
        // The dot sits in line with the camera, in the band just under the
        // clock: Android gives the clock's own strip to the system, so the
        // band is where a finger really opens Krate's menu (menu.rs).
        float y = home.insetTop + Ui.dp(10);
        spot.dot(home.cameraMiddle(), y, !practised);
        // Where the dot is, in screen pixels: what a test holds, as a finger would.
        android.util.Log.i(KrateActivity.TAG, "tour: practice dot " + Math.round(home.cameraMiddle()) + "," + Math.round(y));
    }

    private void held() {
        practising = false;
        practised = true;
        Haptics.play(home.activity, Haptics.LIGHT, 1f);
        spot.dot(home.cameraMiddle(), 0, false);
        card.setAlpha(0f);
        bubble(STEPS - 1);
        showMenu();
    }

    /** Krate's menu as it drops over a running app (Menu.java), to look at. */
    private void showMenu() {
        dropMenu();
        boolean dark = Ui.dark;
        int ink = dark ? 0xffffffff : 0xff141418;
        LinearLayout row = Ui.row(c);
        String[] words = {"Close", "Restart", "Share", "Access", "Report"};
        for (int i = 0; i < 5; i++) {
            LinearLayout cell = Ui.column(c);
            cell.setGravity(Gravity.CENTER);
            cell.addView(new MenuIcon(c, i, i == 0 ? 0xffe63c3c : ink), new LinearLayout.LayoutParams(Ui.dp(26), Ui.dp(26)));
            TextView w = Ui.text(c, words[i], 12, 400, ink);
            w.setPadding(0, Ui.dp(6), 0, 0);
            cell.addView(w);
            row.addView(cell, new LinearLayout.LayoutParams(0, Ui.dp(80), 1f));
        }
        row.setBackground(Ui.outlined(dark ? 0xf028282e : 0xf0fafafc, 26, dark ? 0x3cffffff : 0x28000000));
        row.setElevation(Ui.dp(16));
        FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(Math.min(home.width() - Ui.dp(32), Ui.dp(380)),
                ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP | Gravity.CENTER_HORIZONTAL);
        lp.topMargin = home.insetTop + Ui.dp(6);
        wrap.addView(row, lp);
        row.setTranslationY(-Ui.dp(24));
        row.setAlpha(0f);
        row.animate().translationY(0).alpha(1f).setDuration(200).start();
        menuCard = row;
        // The bubble moves below the menu.
        row.post(() -> {
            spot.move(new RectF(lp.leftMargin + (home.width() - row.getWidth()) / 2f - Ui.dp(4),
                    lp.topMargin - Ui.dp(4), (home.width() + row.getWidth()) / 2f + Ui.dp(4),
                    lp.topMargin + row.getHeight() + Ui.dp(4)), Ui.dp(28));
            card.post(this::place);
        });
    }

    private void dropMenu() {
        if (menuCard != null) {
            wrap.removeView(menuCard);
            menuCard = null;
        }
    }

    private void end() {
        if (layer == null) {
            return;
        }
        final Home.Layer l = layer;
        layer = null;
        at = -1;
        Runnable gone = () -> {
            home.remove(l);
            toFront(1);
            toFront(2);
            toFront(3);
            home.select(0);
        };
        if (Ui.still(c)) {
            gone.run();
        } else {
            wrap.animate().alpha(0f).setDuration(260).withEndAction(gone).start();
        }
    }

    // ---- the spotlight -------------------------------------------------------

    /**
     * The page darkened round a hole (box-shadow 0 0 0 200vmax at .48 in
     * Studio) with a white ring, and a ring breathing out of it every two
     * seconds. The hole moves between controls over .55 s. Touches stop
     * here, except a hold on the practice strip.
     */
    @SuppressLint("ViewConstructor")
    private final class Spot extends View {
        private final Paint shade = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint ring = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint ping = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint fill = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Path path = new Path();
        private final RectF hole = new RectF();
        private final RectF from = new RectF();
        private final RectF to = new RectF();
        private float radius;
        private float fromRadius;
        private float toRadius;
        private float pingAt;
        private final ValueAnimator breathing;
        private ValueAnimator moving;
        private float dotX = -1;
        private float dotY;
        private boolean dotOn;
        private float holdAt = -1;
        private ValueAnimator holding;
        private float holdX;
        private float holdY;

        Spot(Context c) {
            super(c);
            shade.setColor(0x7a0a0a10);
            ring.setStyle(Paint.Style.STROKE);
            ring.setStrokeWidth(Ui.dp(2));
            ring.setColor(0xb3ffffff);
            ping.setStyle(Paint.Style.STROKE);
            ping.setStrokeWidth(Ui.dp(2));
            path.setFillType(Path.FillType.EVEN_ODD);
            breathing = ValueAnimator.ofFloat(0f, 1f);
            breathing.setDuration(2000);
            breathing.setRepeatCount(ValueAnimator.INFINITE);
            breathing.addUpdateListener(a -> {
                pingAt = (float) a.getAnimatedValue();
                invalidate();
            });
            if (!Ui.still(c)) {
                breathing.start();
            }
            setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
        }

        RectF target() {
            return new RectF(to);
        }

        void move(RectF r, float rad) {
            from.set(hole.isEmpty() ? r : hole);
            fromRadius = hole.isEmpty() ? rad : radius;
            to.set(r);
            toRadius = rad;
            if (moving != null) {
                moving.cancel();
            }
            if (Ui.still(getContext()) || hole.isEmpty()) {
                hole.set(r);
                radius = rad;
                invalidate();
                return;
            }
            final android.view.animation.PathInterpolator ease = Ui.ease();
            moving = ValueAnimator.ofFloat(0f, 1f);
            moving.setDuration(550);
            moving.addUpdateListener(a -> {
                float t = ease.getInterpolation((float) a.getAnimatedValue());
                hole.set(from.left + (to.left - from.left) * t, from.top + (to.top - from.top) * t,
                        from.right + (to.right - from.right) * t, from.bottom + (to.bottom - from.bottom) * t);
                radius = fromRadius + (toRadius - fromRadius) * t;
                invalidate();
            });
            moving.start();
        }

        void dot(float x, float y, boolean on) {
            dotX = x;
            dotY = y;
            dotOn = on;
            invalidate();
        }

        @Override
        protected void onDraw(Canvas canvas) {
            path.reset();
            path.addRect(0, 0, getWidth(), getHeight(), Path.Direction.CW);
            path.addRoundRect(hole, radius, radius, Path.Direction.CW);
            canvas.drawPath(path, shade);
            canvas.drawRoundRect(hole, radius, radius, ring);
            // The ping: from .98 at .9 to 1.04 and gone at 70%.
            float t = Math.min(1f, pingAt / 0.7f);
            if (pingAt < 0.7f) {
                float grow = 0.98f + 0.06f * t;
                float out = Ui.dp(6);
                RectF p = new RectF(hole);
                p.inset(-out, -out);
                float cx = p.centerX();
                float cy = p.centerY();
                float hw = p.width() / 2 * grow;
                float hh = p.height() / 2 * grow;
                ping.setColor(Ui.withAlpha(0xffffffff, 0.9f * (1 - t)));
                canvas.drawRoundRect(cx - hw, cy - hh, cx + hw, cy + hh, radius + out, radius + out, ping);
            }
            if (dotOn && dotX > 0) {
                float r = Ui.dp(11);
                fill.setColor(Ui.withAlpha(Ui.accent(), 0.30f + 0.2f * (1 - t)));
                canvas.drawCircle(dotX, dotY, r * (1.3f + 0.5f * t), fill);
                fill.setColor(0xffffffff);
                canvas.drawCircle(dotX, dotY, r * 0.55f, fill);
            }
            if (holdAt >= 0) {
                float r = Ui.dp(26);
                fill.setColor(Ui.withAlpha(0xffffffff, 0.35f));
                canvas.drawCircle(holdX, holdY, r * (0.8f + 0.2f * holdAt), fill);
                ping.setColor(Ui.accent());
                ping.setStrokeWidth(Ui.dp(3));
                canvas.drawArc(holdX - r, holdY - r, holdX + r, holdY + r, -90 - 180 * holdAt, 360 * holdAt, false, ping);
                ping.setStrokeWidth(Ui.dp(2));
            }
        }

        @Override
        @SuppressLint("ClickableViewAccessibility")
        public boolean onTouchEvent(MotionEvent e) {
            if (!practising) {
                return true;
            }
            float strip = home.insetTop + Ui.dp(20) + Ui.dp(10);
            switch (e.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    if (e.getY() > strip) {
                        return true;
                    }
                    holdX = e.getX();
                    holdY = e.getY();
                    holding = ValueAnimator.ofFloat(0f, 1f);
                    // Krate's menu opens after half a second (menu.rs HOLD_MS).
                    holding.setDuration(500);
                    holding.addUpdateListener(a -> {
                        holdAt = (float) a.getAnimatedValue();
                        invalidate();
                    });
                    holding.addListener(new android.animation.AnimatorListenerAdapter() {
                        boolean cancelled;

                        @Override
                        public void onAnimationCancel(android.animation.Animator animation) {
                            cancelled = true;
                        }

                        @Override
                        public void onAnimationEnd(android.animation.Animator animation) {
                            holdAt = -1;
                            invalidate();
                            if (!cancelled) {
                                held();
                            }
                        }
                    });
                    holding.start();
                    return true;
                case MotionEvent.ACTION_MOVE:
                    if (holding != null && Math.hypot(e.getX() - holdX, e.getY() - holdY) > Ui.dp(24)) {
                        holding.cancel();
                        holding = null;
                    }
                    return true;
                case MotionEvent.ACTION_UP:
                case MotionEvent.ACTION_CANCEL:
                    if (holding != null && holding.isRunning()) {
                        holding.cancel();
                        home.toast("Keep your finger there a moment longer");
                    }
                    holding = null;
                    return true;
                default:
                    return true;
            }
        }

        @Override
        protected void onDetachedFromWindow() {
            super.onDetachedFromWindow();
            breathing.cancel();
        }
    }
}
