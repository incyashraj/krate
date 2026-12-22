package tech.krate.player;

import android.animation.Animator;
import android.animation.AnimatorListenerAdapter;
import android.animation.ValueAnimator;
import android.annotation.SuppressLint;
import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.ColorFilter;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.PixelFormat;
import android.graphics.RectF;
import android.graphics.Typeface;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.os.Build;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.animation.PathInterpolator;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;

/**
 * Krate's look on Android: the iPhone Player's colours, shapes and type
 * (crates/player-ios-web/main.swift, Theme and its UIColor pairs, which are
 * Studio's tokens in studio/ui/redesign.css), Studio's motion curves, and the
 * small builders every screen of the Player's home is made from.
 *
 * Android's own feel stays: the system back gesture, a bottom navigation bar,
 * ripples on a press, the system font.
 */
final class Ui {
    private Ui() {}

    /** Light or dark, as the screens are drawn now (General: System, Light, Dark). */
    static boolean dark;
    static float density = 3f;
    static float fontScale = 1f;

    static void setUp(Context context, boolean isDark) {
        dark = isDark;
        density = context.getResources().getDisplayMetrics().density;
        fontScale = context.getResources().getConfiguration().fontScale;
    }

    static int dp(float v) {
        return Math.round(v * density);
    }

    static int pair(int light, int darkColour) {
        return dark ? darkColour : light;
    }

    // Studio's tokens, light and dark (the iPhone's kAccent, kBtn and the rest).
    static int accent() { return pair(0xff3d6df0, 0xff6f94ff); }
    static int accentSoft() { return pair(0xffeaf0fe, 0x296f94ff); }
    static int bg() { return pair(0xfff4f4f7, 0xff0b0b0d); }
    static int panel() { return pair(0xffffffff, 0xff18181b); }
    static int surface() { return pair(0xffffffff, 0xff18181b); }
    /** iOS's search-field fill: grey at 12% (24% in dark), over any page. */
    static int fieldFill() {
        return withAlpha(0xff767680, dark ? 0.24f : 0.12f);
    }

    static int surface2() { return pair(0xfff5f5f7, 0xff1f1f23); }
    static int raised() { return pair(0xffececf0, 0xff2a2a2f); }
    static int line() { return pair(0xffe3e3e8, 0xff26262b); }
    static int lineStrong() { return pair(0xffe2e2e6, 0xff2c2c31); }
    static int ink() { return pair(0xff1c1c1e, 0xfff4f4f5); }
    static int ink2() { return pair(0xff52525b, 0xffa1a1aa); }
    static int ink3() { return pair(0xff71717a, 0xff8a8a93); }
    static int danger() { return pair(0xffd93036, 0xffff6b70); }
    static int orange() { return pair(0xffe8873f, 0xfff39c5b); }
    static int green() { return pair(0xff1f9d55, 0xff4ade80); }
    static int violet() { return pair(0xff7c5ce8, 0xffa38dff); }
    static int btn() { return pair(0xff0d0d0d, 0xfff4f4f5); }
    static int btnInk() { return pair(0xffffffff, 0xff0b0b0d); }
    static int btnIdle() { return pair(0xffececf0, 0xff2a2a2f); }
    static int btnIdleInk() { return pair(0xffa1a1aa, 0xff6e6e77); }
    static int scrim() { return 0x7a0a0a10; }
    /** The bottom bar: opaque, so nothing scrolling under it shows through its words. */
    static int navBar() { return pair(0xfffafafc, 0xff121215); }

    // Shapes (redesign.css --radius, --radius-card, the 50 point pill).
    static final float RADIUS = 12;
    static final float CARD = 16;
    static final float BUTTON = 50;

    /** The palette an app with no picture wears, by its name (the iPhone's paletteColor). */
    static final int[] PALETTE = {0xff3d6df0, 0xff7c5cff, 0xff0e9f9a, 0xffe8873f, 0xffd94f70,
        0xff1f9d55, 0xff0f8ccf, 0xffc2560c};

    static int paletteColour(String name) {
        int h = 7;
        for (int i = 0; i < name.length(); i++) {
            h = (h * 31 + name.charAt(i)) & 0xffff;
        }
        return PALETTE[h % PALETTE.length];
    }

    static int withAlpha(int colour, float alpha) {
        return (Math.round(alpha * 255) << 24) | (colour & 0xffffff);
    }

    // Studio's curves.
    /** --ease: cubic-bezier(.22, 1, .36, 1). */
    static PathInterpolator ease() { return new PathInterpolator(0.22f, 1f, 0.36f, 1f); }
    /** --spring: cubic-bezier(.34, 1.56, .64, 1), the overshoot. */
    static PathInterpolator spring() { return new PathInterpolator(0.34f, 1.56f, 0.64f, 1f); }
    /** The first run's rise: cubic-bezier(.2, .9, .3, 1). */
    static PathInterpolator rise() { return new PathInterpolator(0.2f, 0.9f, 0.3f, 1f); }
    /** --io: cubic-bezier(.65, 0, .35, 1). */
    static PathInterpolator io() { return new PathInterpolator(0.65f, 0f, 0.35f, 1f); }

    /** Animations off when the person turned them off (Remove animations). */
    static boolean still(Context context) {
        float scale = android.provider.Settings.Global.getFloat(context.getContentResolver(),
                android.provider.Settings.Global.ANIMATOR_DURATION_SCALE, 1f);
        return scale == 0f;
    }

    // ---- type -----------------------------------------------------------

    static Typeface face(int weight) {
        if (Build.VERSION.SDK_INT >= 28) {
            return Typeface.create(Typeface.SANS_SERIF, weight, false);
        }
        if (weight >= 600) {
            return Typeface.create("sans-serif", Typeface.BOLD);
        }
        return Typeface.create(weight >= 500 ? "sans-serif-medium" : "sans-serif", Typeface.NORMAL);
    }

    static TextView text(Context c, String words, float sp, int weight, int colour) {
        TextView t = new TextView(c);
        t.setText(words);
        t.setTextSize(TypedValue.COMPLEX_UNIT_SP, sp);
        t.setTypeface(face(weight));
        t.setTextColor(colour);
        t.setIncludeFontPadding(false);
        t.setLineSpacing(0, 1.18f);
        return t;
    }

    /**
     * Words drawn as part of a picture (the welcome's little phone) or set in
     * a fixed frame (the tab bar's labels): they grow with the phone's font
     * size up to `most` times, never past what the frame holds.
     */
    static void capScale(View v, float most) {
        if (v instanceof TextView) {
            TextView t = (TextView) v;
            float sp = t.getTextSize() / (density * Math.max(1f, fontScale));
            t.setTextSize(TypedValue.COMPLEX_UNIT_DIP, sp * Math.min(Math.max(1f, fontScale), most));
        } else if (v instanceof android.view.ViewGroup) {
            android.view.ViewGroup g = (android.view.ViewGroup) v;
            for (int i = 0; i < g.getChildCount(); i++) {
                capScale(g.getChildAt(i), most);
            }
        }
    }

    static TextView oneLine(TextView t) {
        t.setMaxLines(1);
        t.setEllipsize(TextUtils.TruncateAt.END);
        return t;
    }

    static TextView lines(TextView t, int n) {
        t.setMaxLines(n);
        t.setEllipsize(TextUtils.TruncateAt.END);
        return t;
    }

    static TextView large(Context c, String words) { return text(c, words, 30, 700, ink()); }
    static TextView title2(Context c, String words) { return text(c, words, 22, 700, ink()); }
    static TextView title3(Context c, String words) { return text(c, words, 19, 600, ink()); }
    static TextView headline(Context c, String words) { return text(c, words, 16.5f, 600, ink()); }
    static TextView body(Context c, String words) { return text(c, words, 16, 400, ink()); }
    static TextView sub(Context c, String words) { return text(c, words, 14.5f, 400, ink2()); }
    static TextView foot(Context c, String words) { return text(c, words, 13, 400, ink3()); }

    /**
     * "By continuing you agree to Krate's Terms of Use and Privacy Policy.",
     * each name a link that opens in the phone's browser: the welcome and
     * the sign-in sheet say it before anyone meets what others made.
     */
    static TextView legal(final Context c) {
        String words = "By continuing you agree to Krate's Terms of Use and Privacy Policy.";
        android.text.SpannableString s = new android.text.SpannableString(words);
        String[][] links = {{"Terms of Use", "https://krate.tech/terms/"}, {"Privacy Policy", "https://krate.tech/privacy/"}};
        for (final String[] l : links) {
            int at = words.indexOf(l[0]);
            s.setSpan(new android.text.style.ClickableSpan() {
                @Override
                public void onClick(View v) {
                    StorePages.open(c, l[1]);
                }

                @Override
                public void updateDrawState(android.text.TextPaint p) {
                    p.setColor(ink2());
                    p.setUnderlineText(true);
                }
            }, at, at + l[0].length(), android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        }
        TextView t = foot(c, "");
        t.setText(s);
        t.setMovementMethod(android.text.method.LinkMovementMethod.getInstance());
        t.setHighlightColor(0);
        t.setGravity(Gravity.CENTER);
        t.setLineSpacing(0, 1.25f);
        return t;
    }

    // ---- shapes ---------------------------------------------------------

    static GradientDrawable round(int fill, float radius) {
        GradientDrawable g = new GradientDrawable();
        g.setColor(fill);
        g.setCornerRadius(dp(radius));
        return g;
    }

    static GradientDrawable outlined(int fill, float radius, int stroke) {
        GradientDrawable g = round(fill, radius);
        g.setStroke(Math.max(1, dp(1)), stroke);
        return g;
    }

    /** A press shows Android's ripple, clipped to the shape it sits on. */
    static Drawable pressable(Drawable shape, float radius) {
        int ripple = dark ? 0x33ffffff : 0x1f000000;
        return new RippleDrawable(ColorStateList.valueOf(ripple), shape, round(Color.WHITE, radius));
    }

    /** A plain row's press: the ripple over nothing. */
    static Drawable rowPress() {
        int ripple = dark ? 0x26ffffff : 0x14000000;
        return new RippleDrawable(ColorStateList.valueOf(ripple), null,
                new android.graphics.drawable.ColorDrawable(Color.WHITE));
    }

    /**
     * Studio's press on a pill or a card: it gives a little under the finger
     * (button.kr-dark:active, scale .97) and springs back on release.
     */
    @SuppressLint("ClickableViewAccessibility")
    static void squish(final View v, final float to) {
        v.setOnTouchListener((view, e) -> {
            switch (e.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    view.animate().scaleX(to).scaleY(to).setDuration(150)
                            .setInterpolator(ease()).start();
                    break;
                case MotionEvent.ACTION_UP:
                case MotionEvent.ACTION_CANCEL:
                    view.animate().scaleX(1f).scaleY(1f).setDuration(320)
                            .setInterpolator(spring()).start();
                    break;
                default:
                    break;
            }
            return false;
        });
    }

    // ---- buttons --------------------------------------------------------

    /** Studio's primary: the dark pill, 50 tall, 17 medium. */
    static TextView darkPill(Context c, String words, View.OnClickListener tap) {
        TextView b = text(c, words, 16.5f, 500, btnInk());
        b.setGravity(Gravity.CENTER);
        b.setMinHeight(dp(BUTTON));
        b.setPadding(dp(20), 0, dp(20), 0);
        b.setBackground(pressable(round(btn(), BUTTON / 2), BUTTON / 2));
        b.setOnClickListener(tap);
        oneLine(b);
        squish(b, 0.97f);
        return b;
    }

    /** Studio's secondary: the surface inside its strong hairline. */
    static TextView outlinePill(Context c, String words, View.OnClickListener tap) {
        TextView b = text(c, words, 16.5f, 500, ink());
        b.setGravity(Gravity.CENTER);
        b.setMinHeight(dp(BUTTON));
        b.setPadding(dp(18), 0, dp(18), 0);
        b.setBackground(pressable(outlined(surface(), BUTTON / 2, lineStrong()), BUTTON / 2));
        b.setOnClickListener(tap);
        oneLine(b);
        squish(b, 0.97f);
        return b;
    }

    /**
     * A control drawn `drawnDp` tall that a finger still finds at 48 dp, as
     * Material asks: the view is 48 tall and its background is inset to the
     * drawn size, so the pill looks the same and the touch around it works.
     */
    static <V extends View> V tall(V v, float drawnDp) {
        int inset = Math.max(0, dp((48 - drawnDp) / 2f));
        Drawable bg = v.getBackground();
        if (bg != null && inset > 0) {
            // An InsetDrawable hands its insets to the view as padding, which
            // would replace the button's own: keep the button's.
            int l = v.getPaddingLeft();
            int t = v.getPaddingTop();
            int r = v.getPaddingRight();
            int b = v.getPaddingBottom();
            v.setBackground(new android.graphics.drawable.InsetDrawable(bg, 0, inset, 0, inset));
            v.setPadding(l, t, r, b);
        }
        v.setMinimumHeight(dp(48));
        if (v instanceof TextView) {
            ((TextView) v).setMinHeight(dp(48));
        }
        return v;
    }

    /** Idle grey until it can go on, then the dark pill. */
    static void enable(TextView pill, boolean on) {
        pill.setEnabled(on);
        pill.setTextColor(on ? btnInk() : btnIdleInk());
        pill.setBackground(pressable(round(on ? btn() : btnIdle(), BUTTON / 2), BUTTON / 2));
    }

    /**
     * The Open button on a tile: a small pill in the soft fill, touched at
     * 48 dp. Never "Get": nothing on Krate is bought.
     */
    static TextView openPill(Context c, String name, View.OnClickListener tap) {
        TextView b = text(c, "Open", 14.5f, 700, accent());
        b.setGravity(Gravity.CENTER);
        b.setPadding(dp(18), 0, dp(18), 0);
        b.setMinWidth(dp(72));
        b.setBackground(pressable(round(btnIdle(), 16), 16));
        b.setContentDescription("Open " + name);
        b.setOnClickListener(tap);
        tall(b, 32);
        squish(b, 0.94f);
        return b;
    }

    /** A plain accent word ("See all", "more"). */
    static TextView link(Context c, String words, View.OnClickListener tap) {
        TextView b = text(c, words, 15.5f, 500, accent());
        b.setGravity(Gravity.CENTER_VERTICAL);
        b.setMinHeight(dp(48));
        b.setPadding(dp(8), 0, dp(4), 0);
        b.setBackground(rowPress());
        b.setOnClickListener(tap);
        return b;
    }

    /** A round icon button (back, share, close), 48 dp to touch. */
    static ImageView iconButton(Context c, Glyph g, String said, View.OnClickListener tap) {
        ImageView v = new ImageView(c);
        v.setImageDrawable(g);
        v.setScaleType(ImageView.ScaleType.CENTER);
        v.setContentDescription(said);
        v.setOnClickListener(tap);
        int ripple = dark ? 0x33ffffff : 0x1f000000;
        v.setBackground(new RippleDrawable(ColorStateList.valueOf(ripple), null, null));
        v.setLayoutParams(new LinearLayout.LayoutParams(dp(48), dp(48)));
        return v;
    }

    // ---- layout ---------------------------------------------------------

    static LinearLayout column(Context c) {
        LinearLayout l = new LinearLayout(c);
        l.setOrientation(LinearLayout.VERTICAL);
        return l;
    }

    static LinearLayout row(Context c) {
        LinearLayout l = new LinearLayout(c);
        l.setOrientation(LinearLayout.HORIZONTAL);
        l.setGravity(Gravity.CENTER_VERTICAL);
        return l;
    }

    static LinearLayout.LayoutParams wrap() {
        return new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT);
    }

    static LinearLayout.LayoutParams fill() {
        return new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT);
    }

    static LinearLayout.LayoutParams weight() {
        return new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
    }

    static LinearLayout.LayoutParams sized(int w, int h) {
        return new LinearLayout.LayoutParams(w, h);
    }

    static LinearLayout.LayoutParams margins(LinearLayout.LayoutParams p, int l, int t, int r, int b) {
        p.setMargins(l, t, r, b);
        return p;
    }

    static FrameLayout.LayoutParams frame(int w, int h, int gravity) {
        return new FrameLayout.LayoutParams(w, h, gravity);
    }

    static View space(Context c, int heightDp) {
        View v = new View(c);
        v.setLayoutParams(new LinearLayout.LayoutParams(1, dp(heightDp)));
        return v;
    }

    static View hairline(Context c) {
        View v = new View(c);
        v.setBackgroundColor(line());
        v.setLayoutParams(new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                Math.max(1, dp(0.6f))));
        return v;
    }

    /** The side margin: 16 dp, 20 on the widest phones. */
    static int margin(int widthPx) {
        return widthPx / density >= 428 ? dp(20) : dp(16);
    }

    /** A card: the panel colour, a hairline, rounded corners. */
    static LinearLayout card(Context c) {
        LinearLayout l = column(c);
        l.setBackground(outlined(surface(), CARD, lineStrong()));
        l.setClipToOutline(true);
        return l;
    }

    // ---- motion ---------------------------------------------------------

    /** krRowIn and obUp: rises into place and fades in. */
    static void rise(View v, float fromDp, long ms, long delay) {
        if (still(v.getContext())) {
            return;
        }
        v.setAlpha(0f);
        v.setTranslationY(dp(fromDp));
        v.animate().alpha(1f).translationY(0).setDuration(ms).setStartDelay(delay)
                .setInterpolator(rise()).start();
    }

    /** krLgPop: springs up from a smaller size. */
    static void pop(View v, float from, long ms, long delay) {
        if (still(v.getContext())) {
            return;
        }
        v.setAlpha(0f);
        v.setScaleX(from);
        v.setScaleY(from);
        v.animate().alpha(1f).scaleX(1f).scaleY(1f).setDuration(ms).setStartDelay(delay)
                .setInterpolator(spring()).start();
    }

    /** The first load: fades in over 0.35 s on --ease. */
    static void fadeIn(View v, long delay) {
        if (still(v.getContext())) {
            v.setAlpha(1f);
            return;
        }
        v.setAlpha(0f);
        v.animate().alpha(1f).setDuration(350).setStartDelay(delay).setInterpolator(ease()).start();
    }

    /** krLgShake: a wrong answer, side to side, 0.4 s. */
    static void shake(View v) {
        if (still(v.getContext())) {
            return;
        }
        final float[] at = {0, -4, 3, -2, 0};
        ValueAnimator a = ValueAnimator.ofFloat(0, 1);
        a.setDuration(400);
        a.addUpdateListener(an -> {
            float f = (float) an.getAnimatedValue() * 4;
            int i = Math.min(3, (int) f);
            float x = at[i] + (at[i + 1] - at[i]) * (f - i);
            v.setTranslationX(dp(x));
        });
        a.addListener(new AnimatorListenerAdapter() {
            @Override
            public void onAnimationEnd(Animator animation) {
                v.setTranslationX(0);
            }
        });
        a.start();
    }

    // ---- glyphs ---------------------------------------------------------

    /**
     * A line icon in a 24 unit square, stroked at 1.8 units with round caps,
     * from a small SVG path (M L H V C S Q A Z, absolute and relative) plus
     * circles. Drawn at any size, in any colour.
     */
    static final class Glyph extends Drawable {
        private final Path path = new Path();
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final int side;
        private final boolean filled;

        Glyph(String d, int sizeDp, int colour) {
            this(d, sizeDp, colour, false);
        }

        Glyph(String d, int sizeDp, int colour, boolean filled) {
            side = dp(sizeDp);
            this.filled = filled;
            parse(d, path);
            paint.setColor(colour);
            paint.setStyle(filled ? Paint.Style.FILL : Paint.Style.STROKE);
            paint.setStrokeWidth(1.8f);
            paint.setStrokeCap(Paint.Cap.ROUND);
            paint.setStrokeJoin(Paint.Join.ROUND);
        }

        Glyph colour(int c) {
            paint.setColor(c);
            invalidateSelf();
            return this;
        }

        Glyph stroke(float w) {
            paint.setStrokeWidth(w);
            return this;
        }

        @Override
        public int getIntrinsicWidth() { return side; }

        @Override
        public int getIntrinsicHeight() { return side; }

        @Override
        public void draw(Canvas canvas) {
            android.graphics.Rect b = getBounds();
            float s = Math.min(b.width(), b.height()) / 24f;
            canvas.save();
            canvas.translate(b.left + (b.width() - 24 * s) / 2, b.top + (b.height() - 24 * s) / 2);
            canvas.scale(s, s);
            canvas.drawPath(path, paint);
            canvas.restore();
        }

        @Override
        public void setAlpha(int alpha) { paint.setAlpha(alpha); }

        @Override
        public void setColorFilter(ColorFilter cf) { paint.setColorFilter(cf); }

        @Override
        public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }

    /** The glyphs the home screens use, in Glyph's path words. */
    static final String HOME = "M3.5 10.2 12 3.5l8.5 6.7V19a1.5 1.5 0 0 1-1.5 1.5h-4.5v-6h-5v6H5A1.5 1.5 0 0 1 3.5 19z";
    /** Discover: four rounded squares, as the iPhone's square.grid.2x2 -- never a shopping bag. */
    static final String DISCOVER = "M6 4.5h3a1.5 1.5 0 0 1 1.5 1.5v3A1.5 1.5 0 0 1 9 10.5H6A1.5 1.5 0 0 1 4.5 9V6A1.5 1.5 0 0 1 6 4.5zM15 4.5h3A1.5 1.5 0 0 1 19.5 6v3a1.5 1.5 0 0 1-1.5 1.5h-3A1.5 1.5 0 0 1 13.5 9V6A1.5 1.5 0 0 1 15 4.5zM6 13.5h3a1.5 1.5 0 0 1 1.5 1.5v3A1.5 1.5 0 0 1 9 19.5H6A1.5 1.5 0 0 1 4.5 18v-3A1.5 1.5 0 0 1 6 13.5zM15 13.5h3a1.5 1.5 0 0 1 1.5 1.5v3a1.5 1.5 0 0 1-1.5 1.5h-3a1.5 1.5 0 0 1-1.5-1.5v-3a1.5 1.5 0 0 1 1.5-1.5z";
    static final String LIBRARY = "M12 3.5 3.5 8 12 12.5 20.5 8zM3.5 12 12 16.5 20.5 12M3.5 16 12 20.5 20.5 16";
    static final String PERSON = "O12 8 4M4.5 20.5c.6-4 3.6-6.5 7.5-6.5s6.9 2.5 7.5 6.5";
    static final String SEARCH = "O11 11 6.5M20 20l-4.2-4.2";
    static final String BACK = "M19.5 12H5M11 5.5 4.5 12l6.5 6.5";
    static final String SHARE = "M12 3.5v12M7.5 8 12 3.5 16.5 8M5 13.5V19a1.5 1.5 0 0 0 1.5 1.5h11A1.5 1.5 0 0 0 19 19v-5.5";
    static final String SLIDERS = "M4 7h9M18 7h2M4 17h3M12 17h8O15.5 7 2.5O9.5 17 2.5";
    static final String FOLDER = "M3.5 7A1.5 1.5 0 0 1 5 5.5h4l2 2h8A1.5 1.5 0 0 1 20.5 9v8.5A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5z";
    static final String CLOSE = "M6.5 6.5l11 11M17.5 6.5l-11 11";
    static final String CHEVRON = "M9.5 6l6 6-6 6";
    static final String CHECK = "M5 12.5l4.5 4.5L19 7.5";
    static final String CAMERA = "M4 8.5h3l2-3h6l2 3h3V19H4zO12 13.5 3.5";
    static final String MIC = "M9 6a3 3 0 0 1 6 0v5a3 3 0 0 1-6 0zM5.5 11a6.5 6.5 0 0 0 13 0M12 17.5v3";
    static final String PIN = "M12 21s-6.5-6-6.5-11a6.5 6.5 0 0 1 13 0c0 5-6.5 11-6.5 11zO12 10 2.4";
    static final String GLOBE = "O12 12 8.5M3.5 12h17M12 3.5c2.3 2.4 3.5 5.2 3.5 8.5s-1.2 6.1-3.5 8.5M12 3.5c-2.3 2.4-3.5 5.2-3.5 8.5s1.2 6.1 3.5 8.5";
    static final String BELL = "M6.5 16v-5a5.5 5.5 0 0 1 11 0v5l1.8 2H4.7zM10 20.5h4";
    static final String SHIELD = "M12 3.5l7.5 2.8v5.6c0 4.6-3.2 7.6-7.5 8.6-4.3-1-7.5-4-7.5-8.6V6.3z";
    static final String SHIELD_OK = SHIELD + "M8.8 12.2l2.2 2.2 4.2-4.4";
    static final String LOCK = "M6 11h12v9.5H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3";
    static final String BLOCK = "O12 12 8.5M6 6l12 12";
    static final String FLAG = "M5.5 21V4M5.5 4.5h11l-2 3.8 2 3.7h-11";
    static final String TRASH = "M4.5 7h15M9.5 7V4.5h5V7M6.5 7l.9 12.6a1.5 1.5 0 0 0 1.5 1.4h6.2a1.5 1.5 0 0 0 1.5-1.4L17.5 7";
    static final String ERASER = "M14.5 4.5l5 5-8.5 8.5H6.5l-3-3zM9.5 9.5l5 5M11 20h9";
    static final String INFO = "O12 12 8.5M12 11v5.5M12 7.8v.4";
    static final String LINK = "M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1";
    static final String OUT = "M7 17 17 7M8.5 7H17v8.5";
    static final String DOC = "M6.5 3.5h7.5l4 4v13h-11.5zM13.5 3.5v4.5h4.5";
    static final String DOC_PLUS = DOC + "M12 11v6M9 14h6";
    static final String GRID = "M4.5 4.5h6v6h-6zM13.5 4.5h6v6h-6zM4.5 13.5h6v6h-6zM13.5 13.5h6v6h-6z";
    static final String GAME = "M7 8.5h10a4.5 4.5 0 0 1 4.5 4.5v.5a3 3 0 0 1-5.3 1.9L15 14H9l-1.2 1.4a3 3 0 0 1-5.3-1.9V13A4.5 4.5 0 0 1 7 8.5zM7.5 10.5v3.5M5.75 12.25h3.5";
    static final String LIST = "M10 6.5h10M10 12h10M10 17.5h10M4 6.5l1.2 1.2L7.5 5.5M4 12l1.2 1.2L7.5 11M4 17.5l1.2 1.2 2.3-2.2";
    static final String WRENCH = "M14.5 6a4 4 0 0 0-5 5L4.2 16.3a1.8 1.8 0 0 0 2.5 2.5L12 13.5a4 4 0 0 0 5-5l-2.4 2.4-2.3-.4-.4-2.3z";
    static final String PLAY = "M3.5 6h17v12h-17zM10.2 9.4v5.2l4.4-2.6z";
    static final String BOOK = "M5 5.5A2 2 0 0 1 7 3.5h12v14H7a2 2 0 0 0-2 2zM5 19.5a2 2 0 0 0 2 2h12v-4";
    static final String STACKS = "M8 8h11.5v11.5H8zM4.5 15.5V4.5h11";
    static final String REFRESH = "M19.5 11.5a7.5 7.5 0 1 1-2.2-5.3M19.5 4v4.5H15";
    static final String MAIL = "M3.5 6h17v12h-17zM3.5 7l8.5 6 8.5-6";
    static final String QUESTION = "O12 12 8.5M9.6 9.3a2.5 2.5 0 1 1 3.4 2.3c-.6.3-1 .8-1 1.5v.6M12 16.6v.3";
    static final String SYNC = "M4.5 12a7.5 7.5 0 0 1 13-5.1M19.5 12a7.5 7.5 0 0 1-13 5.1M17.5 3.5v3.6h-3.6M6.5 20.5v-3.6h3.6";
    static final String PHONE = "M7.5 3h9a1.5 1.5 0 0 1 1.5 1.5v15a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 6 19.5v-15A1.5 1.5 0 0 1 7.5 3zM10.5 18h3";
    static final String COMPUTER = "M3.5 5h17v10.5h-17zM9 19h6M12 15.5V19";
    static final String SPEAKER = "M4.5 9.5h3.5L13 5.5v13l-5-4H4.5zM16.5 9a4.2 4.2 0 0 1 0 6";
    static final String PHOTO = "M3.5 5h17v14h-17zM3.5 15.5 8 11l4 4 3-3 5.5 5.5O15.5 9 1.5";
    static final String CLIP = "M8.5 4h7v3h-7zM7 5.5H5.5V20.5h13V5.5H17";
    static final String BLUETOOTH = "M7 7.5l10 9-5 4.5V3l5 4.5-10 9";
    static final String PRINTER = "M7 9V3.5h10V9M5 9h14v7.5H5zM8 14h8v6.5H8z";
    static final String PEOPLE = "O9 8.5 3.2M2.8 19.5c.4-3.3 2.8-5.4 6.2-5.4s5.8 2.1 6.2 5.4M15.5 5.6a3.2 3.2 0 0 1 0 6M17.2 14.4c2.2.6 3.6 2.4 4 5.1";
    static final String MOTION = "O12 12 3M12 3.5v3M12 17.5v3M3.5 12h3M17.5 12h3";
    static final String MOON = "M19.5 14.5A8 8 0 0 1 9.5 4.5a8 8 0 1 0 10 10z";
    static final String CHILD = "O8 6 2.2O16 7.5 1.8M5 20.5v-6.5a3 3 0 0 1 6 0v6.5M13.5 20.5v-5a2.5 2.5 0 0 1 5 0v5";
    static final String DRIVE = "M3.5 13.5 6 5.5h12l2.5 8V18a1.5 1.5 0 0 1-1.5 1.5H5A1.5 1.5 0 0 1 3.5 18zM3.5 13.5h17M16.5 16.5h.5";
    static final String SPARK = "M12 3.5l1.8 5.2 5.2 1.8-5.2 1.8L12 17.5l-1.8-5.2L5 10.5l5.2-1.8z";
    static final String COPY = "M8.5 8.5h11v11h-11zM5.5 15.5h-1v-11h11v1";
    static final String TOUR = "O12 12 8.5M15.5 8.5l-2 5-5 2 2-5z";
    static final String ARROW_RIGHT = "M4.5 12h15M13 5.5l6.5 6.5-6.5 6.5";
    static final String KEY = "O8 15 3.5M10.5 12.5 19 4M16 7l2.5 2.5M14 9l2 2";

    /** Parse an icon's path words into `out` (O cx cy r is a circle). */
    static void parse(String d, Path out) {
        int i = 0;
        int n = d.length();
        char cmd = 'M';
        float x = 0;
        float y = 0;
        float sx = 0;
        float sy = 0;
        float lcx = 0;
        float lcy = 0;
        float[] v = new float[7];
        while (i < n) {
            char ch = d.charAt(i);
            if (Character.isLetter(ch)) {
                cmd = ch;
                i++;
                if (cmd == 'Z' || cmd == 'z') {
                    out.close();
                    x = sx;
                    y = sy;
                    continue;
                }
            }
            int need;
            switch (Character.toUpperCase(cmd)) {
                case 'M': case 'L': case 'T': need = 2; break;
                case 'H': case 'V': need = 1; break;
                case 'C': need = 6; break;
                case 'S': case 'Q': need = 4; break;
                case 'A': need = 7; break;
                case 'O': need = 3; break;
                default: return;
            }
            int got = 0;
            while (got < need) {
                while (i < n && (d.charAt(i) == ' ' || d.charAt(i) == ',')) {
                    i++;
                }
                if (i >= n) {
                    return;
                }
                int start = i;
                if (d.charAt(i) == '-' || d.charAt(i) == '+') {
                    i++;
                }
                boolean dot = false;
                while (i < n) {
                    char c = d.charAt(i);
                    if (Character.isDigit(c)) {
                        i++;
                    } else if (c == '.' && !dot) {
                        dot = true;
                        i++;
                    } else {
                        break;
                    }
                }
                // An arc's two flags may run together ("0 01" or "011").
                if (Character.toUpperCase(cmd) == 'A' && (got == 3 || got == 4) && i - start > 1
                        && d.charAt(start) != '.' && d.charAt(start) != '-') {
                    i = start + 1;
                }
                if (i == start) {
                    // Not a number: draw what came before rather than fail.
                    return;
                }
                v[got++] = Float.parseFloat(d.substring(start, i));
            }
            boolean rel = Character.isLowerCase(cmd);
            float ox = rel ? x : 0;
            float oy = rel ? y : 0;
            switch (Character.toUpperCase(cmd)) {
                case 'M':
                    x = v[0] + ox;
                    y = v[1] + oy;
                    out.moveTo(x, y);
                    sx = x;
                    sy = y;
                    cmd = rel ? 'l' : 'L';
                    lcx = x;
                    lcy = y;
                    break;
                case 'L':
                    x = v[0] + ox;
                    y = v[1] + oy;
                    out.lineTo(x, y);
                    lcx = x;
                    lcy = y;
                    break;
                case 'H':
                    x = v[0] + ox;
                    out.lineTo(x, y);
                    lcx = x;
                    lcy = y;
                    break;
                case 'V':
                    y = v[0] + oy;
                    out.lineTo(x, y);
                    lcx = x;
                    lcy = y;
                    break;
                case 'C':
                    out.cubicTo(v[0] + ox, v[1] + oy, v[2] + ox, v[3] + oy, v[4] + ox, v[5] + oy);
                    lcx = v[2] + ox;
                    lcy = v[3] + oy;
                    x = v[4] + ox;
                    y = v[5] + oy;
                    break;
                case 'S': {
                    float c1x = 2 * x - lcx;
                    float c1y = 2 * y - lcy;
                    out.cubicTo(c1x, c1y, v[0] + ox, v[1] + oy, v[2] + ox, v[3] + oy);
                    lcx = v[0] + ox;
                    lcy = v[1] + oy;
                    x = v[2] + ox;
                    y = v[3] + oy;
                    break;
                }
                case 'Q':
                    out.quadTo(v[0] + ox, v[1] + oy, v[2] + ox, v[3] + oy);
                    lcx = v[0] + ox;
                    lcy = v[1] + oy;
                    x = v[2] + ox;
                    y = v[3] + oy;
                    break;
                case 'A': {
                    float ex = v[5] + ox;
                    float ey = v[6] + oy;
                    arc(out, x, y, v[0], v[1], v[2], v[3] != 0, v[4] != 0, ex, ey);
                    x = ex;
                    y = ey;
                    lcx = x;
                    lcy = y;
                    break;
                }
                case 'O':
                    out.addCircle(v[0], v[1], v[2], Path.Direction.CW);
                    out.moveTo(x, y);
                    break;
                default:
                    break;
            }
        }
    }

    /** An SVG arc (end-point form) as Path.arcTo (centre form). */
    private static void arc(Path p, float x1, float y1, float rx, float ry, float angle,
            boolean large, boolean sweep, float x2, float y2) {
        if (rx == 0 || ry == 0) {
            p.lineTo(x2, y2);
            return;
        }
        double phi = Math.toRadians(angle);
        double cos = Math.cos(phi);
        double sin = Math.sin(phi);
        double dx = (x1 - x2) / 2.0;
        double dy = (y1 - y2) / 2.0;
        double x1p = cos * dx + sin * dy;
        double y1p = -sin * dx + cos * dy;
        double rxs = Math.abs(rx);
        double rys = Math.abs(ry);
        double lambda = (x1p * x1p) / (rxs * rxs) + (y1p * y1p) / (rys * rys);
        if (lambda > 1) {
            rxs *= Math.sqrt(lambda);
            rys *= Math.sqrt(lambda);
        }
        double num = rxs * rxs * rys * rys - rxs * rxs * y1p * y1p - rys * rys * x1p * x1p;
        double den = rxs * rxs * y1p * y1p + rys * rys * x1p * x1p;
        double co = Math.sqrt(Math.max(0, num / den)) * (large == sweep ? -1 : 1);
        double cxp = co * rxs * y1p / rys;
        double cyp = -co * rys * x1p / rxs;
        double cx = cos * cxp - sin * cyp + (x1 + x2) / 2.0;
        double cy = sin * cxp + cos * cyp + (y1 + y2) / 2.0;
        double start = Math.atan2((y1p - cyp) / rys, (x1p - cxp) / rxs);
        double end = Math.atan2((-y1p - cyp) / rys, (-x1p - cxp) / rxs);
        double delta = end - start;
        if (sweep && delta < 0) {
            delta += 2 * Math.PI;
        } else if (!sweep && delta > 0) {
            delta -= 2 * Math.PI;
        }
        RectF oval = new RectF((float) (cx - rxs), (float) (cy - rys), (float) (cx + rxs),
                (float) (cy + rys));
        p.arcTo(oval, (float) Math.toDegrees(start), (float) Math.toDegrees(delta), false);
    }
}
