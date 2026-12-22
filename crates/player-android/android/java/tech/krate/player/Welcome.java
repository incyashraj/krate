package tech.krate.player;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.RenderEffect;
import android.graphics.Shader;
import android.os.Build;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

/**
 * Krate's one first run on Android: Studio's welcome card (studio/ui,
 * .kr-ob) over Home -- the mark, one line, a small phone playing what Krate
 * does once round with a dot per scene, Skip, and the dark "Take the tour"
 * pill that starts the tour over the real screens (Tour).
 *
 * The four scenes: a link tapped in a chat becomes the app; an app asks
 * before it uses anything; a touch held right under the camera brings
 * Krate's menu down; signing in comes last, and only if you want.
 */
final class Welcome {
    private Welcome() {}

    static void open(final Home home) {
        if (home.hasLayers()) {
            return;
        }
        final Context c = home.activity;
        final FrameLayout wrap = new FrameLayout(c);
        final View scrim = new View(c);
        scrim.setBackgroundColor(0x610b0b10);
        wrap.addView(scrim, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT));
        final ScrollView holder = new ScrollView(c);
        holder.setFillViewport(true);
        holder.setVerticalScrollBarEnabled(false);
        FrameLayout centre = new FrameLayout(c);
        holder.addView(centre, new ScrollView.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT));
        wrap.addView(holder, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT));

        final LinearLayout card = Ui.column(c);
        card.setGravity(Gravity.CENTER_HORIZONTAL);
        card.setBackground(Ui.round(Ui.pair(0xffffffff, 0xff141417), 28));
        card.setElevation(Ui.dp(24));
        card.setClickable(true);
        boolean small = home.width() / Ui.density < 380;
        int pad = Ui.dp(small ? 22 : 30);
        card.setPadding(pad, Ui.dp(small ? 24 : 30), pad, Ui.dp(small ? 18 : 22));
        FrameLayout.LayoutParams cp = new FrameLayout.LayoutParams(
                Math.min(home.width() - Ui.dp(32), Ui.dp(560)), ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.CENTER);
        cp.topMargin = home.insetTop + Ui.dp(16);
        cp.bottomMargin = home.insetBottom + Ui.dp(16);

        StackMark mark = new StackMark(c, 30);
        card.addView(mark, Ui.margins(new LinearLayout.LayoutParams(Ui.dp(30), Ui.dp(30)), 0, 0, 0, Ui.dp(14)));
        TextView h = Ui.text(c, "Mini apps and games.\nMade with Krate.", small ? 26 : 30, 600, Ui.ink());
        h.setGravity(Gravity.CENTER);
        h.setLetterSpacing(-0.03f);
        h.setLineSpacing(0, 1.0f);
        h.setAccessibilityHeading(true);
        // Display type is already large: it grows with the font size only a
        // little, so the buttons stay on the screen.
        Ui.capScale(h, 1.3f);
        card.addView(h);
        TextView s = Ui.text(c, "Each one is checked before it is listed, and runs right here. Take the quick tour, or skip it and start.",
                15, 400, Ui.ink3());
        s.setGravity(Gravity.CENTER);
        s.setLineSpacing(0, 1.4f);
        s.setMaxWidth(Ui.dp(380));
        s.setPadding(0, Ui.dp(10), 0, 0);
        Ui.capScale(s, 1.5f);
        card.addView(s);

        int previewH = Ui.dp(Ui.fontScale > 1.3f ? 172 : home.height() / Ui.density < 700 ? 208 : 236);
        final Preview preview = new Preview(c, home);
        LinearLayout.LayoutParams pp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, previewH);
        pp.topMargin = Ui.dp(22);
        card.addView(preview, pp);

        LinearLayout foot = Ui.row(c);
        foot.setPadding(0, Ui.dp(18), 0, 0);
        final TextView skip = Ui.text(c, "Skip", 15, 500, Ui.ink2());
        skip.setGravity(Gravity.CENTER);
        skip.setPadding(Ui.dp(12), 0, Ui.dp(12), 0);
        skip.setBackground(Ui.pressable(Ui.round(0, 18), 18));
        Ui.tall(skip, 42);
        foot.addView(skip);
        LinearLayout dots = Ui.row(c);
        dots.setGravity(Gravity.CENTER);
        for (int i = 0; i < 4; i++) {
            View d = new View(c);
            d.setBackground(Ui.round(Ui.lineStrong(), 3));
            LinearLayout.LayoutParams dp = new LinearLayout.LayoutParams(Ui.dp(6), Ui.dp(6));
            if (i > 0) {
                dp.leftMargin = Ui.dp(6);
            }
            dots.addView(d, dp);
        }
        dots.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        foot.addView(dots, Ui.weight());
        final TextView go = Ui.darkPill(c, "Take the tour", null);
        go.setMinHeight(0);
        Ui.tall(go, 42);
        go.setTextSize(15);
        go.setPadding(Ui.dp(18), 0, Ui.dp(18), 0);
        foot.addView(go);
        card.addView(foot, Ui.fill());
        TextView fine = Ui.legal(c);
        fine.setTextSize(12);
        fine.setPadding(Ui.dp(8), Ui.dp(14), Ui.dp(8), 0);
        card.addView(fine, Ui.fill());
        preview.dots = dots;

        ImageView x = Ui.iconButton(c, new Ui.Glyph(Ui.CLOSE, 20, Ui.ink2()), "Close", null);
        FrameLayout.LayoutParams xp = new FrameLayout.LayoutParams(Ui.dp(48), Ui.dp(48), Gravity.TOP | Gravity.END);
        final FrameLayout cardBox = new FrameLayout(c);
        cardBox.addView(card, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT));
        xp.topMargin = Ui.dp(6);
        xp.rightMargin = Ui.dp(6);
        cardBox.addView(x, xp);
        x.setElevation(Ui.dp(25));
        centre.addView(cardBox, cp);

        final Home.Layer layer = home.add(wrap);
        blur(home, true);
        final boolean[] closing = {false};
        final java.util.function.Consumer<Boolean> close = tour -> {
            if (closing[0]) {
                return;
            }
            closing[0] = true;
            Net.prefs.edit().putBoolean("welcomed", true).apply();
            preview.stop();
            Runnable after = () -> {
                home.remove(layer);
                blur(home, false);
                if (tour) {
                    Tour.start(home);
                }
            };
            if (Ui.still(c)) {
                after.run();
            } else {
                // krWelCardOut: down 8 and to .98, 0.28 s.
                cardBox.animate().alpha(0f).translationY(Ui.dp(8)).scaleX(0.98f).scaleY(0.98f)
                        .setDuration(280).setInterpolator(Ui.ease()).start();
                scrim.animate().alpha(0f).setDuration(280).withEndAction(after).start();
            }
        };
        layer.onBack = () -> close.accept(false);
        wrap.setTag((Runnable) () -> close.accept(false));
        x.setOnClickListener(v -> close.accept(false));
        skip.setOnClickListener(v -> close.accept(false));
        go.setOnClickListener(v -> close.accept(true));
        scrim.setOnClickListener(v -> close.accept(false));
        centre.setOnClickListener(v -> close.accept(false));

        if (!Ui.still(c)) {
            // krWelBg, then krWelIn: up from 16 and .96 on the spring, 0.6 s.
            scrim.setAlpha(0f);
            scrim.animate().alpha(1f).setDuration(350).setInterpolator(Ui.ease()).start();
            cardBox.setAlpha(0f);
            cardBox.setTranslationY(Ui.dp(16));
            cardBox.setScaleX(0.96f);
            cardBox.setScaleY(0.96f);
            cardBox.animate().alpha(1f).translationY(0).scaleX(1f).scaleY(1f).setDuration(600)
                    .setInterpolator(Ui.spring()).start();
        }
        mark.stackIn();
        preview.play();
        card.setContentDescription("Welcome to Krate");
        Ui.rise(h, 10, 600, 180);
        Ui.rise(s, 10, 600, 260);
    }

    /** Home softens behind the card where the phone can blur (Android 12 up). */
    static void blur(Home home, boolean on) {
        if (Build.VERSION.SDK_INT < 31) {
            return;
        }
        for (int i = 0; i < home.root.getChildCount(); i++) {
            View v = home.root.getChildAt(i);
            if (v == home.over) {
                continue;
            }
            v.setRenderEffect(on ? RenderEffect.createBlurEffect(Ui.dp(6), Ui.dp(6), Shader.TileMode.CLAMP) : null);
        }
    }

    // ---- the little phone ---------------------------------------------------

    /**
     * The preview: a small phone in Krate's colours on the left, and the
     * scene's words beside it. Each scene builds the phone's screen anew
     * and plays once; the dots below the card follow.
     */
    static final class Preview extends FrameLayout {
        final Home home;
        LinearLayout dots;
        final FrameLayout phone;
        final FrameLayout screen;
        final TextView words;
        final TextView sub;
        int run;
        int scene = -1;

        static final String[][] SCENES = {
            {"Tap a link, it opens", "A Krate link someone sends you in a chat opens right here in Krate."},
            {"Apps ask first", "Before an app uses anything, Krate asks. You decide, every time."},
            {"Hold under the camera", "Touch and hold right under the camera, and Krate's menu comes down over any app."},
            {"Sign in later, if you like", "You don't need an account to open apps. Sign in to publish your own."},
        };

        Preview(Context c, Home h) {
            super(c);
            home = h;
            setBackground(Ui.outlined(Ui.surface2(), 20, Ui.pair(0x0f000000, 0x14ffffff)));
            setClipToOutline(true);
            phone = new FrameLayout(c);
            phone.setBackground(Ui.outlined(Ui.pair(0xff1c1c1e, 0xff0b0b0d), 24, Ui.pair(0x33000000, 0x33ffffff)));
            phone.setPadding(Ui.dp(5), Ui.dp(5), Ui.dp(5), 0);
            phone.setElevation(Ui.dp(6));
            screen = new FrameLayout(c);
            screen.setBackground(Ui.round(Ui.bg(), 19));
            screen.setClipToOutline(true);
            phone.addView(screen, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT));
            FrameLayout.LayoutParams pl = new FrameLayout.LayoutParams(Ui.dp(124), Ui.dp(300));
            pl.leftMargin = Ui.dp(20);
            pl.topMargin = Ui.dp(22);
            addView(phone, pl);
            LinearLayout side = Ui.column(c);
            side.setGravity(Gravity.CENTER_VERTICAL);
            words = Ui.text(c, "", 16, 600, Ui.ink());
            words.setLetterSpacing(-0.01f);
            sub = Ui.text(c, "", 13, 400, Ui.ink3());
            sub.setLineSpacing(0, 1.35f);
            sub.setPadding(0, Ui.dp(6), 0, 0);
            side.addView(words);
            side.addView(sub);
            // Beside the little phone there is room for a little growth only.
            Ui.capScale(side, 1.2f);
            FrameLayout.LayoutParams sp = new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT);
            sp.leftMargin = Ui.dp(160);
            sp.rightMargin = Ui.dp(16);
            addView(side, sp);
            setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        }

        void play() {
            final int mine = ++run;
            if (Ui.still(getContext())) {
                show(0, mine);
                return;
            }
            loop(0, mine);
        }

        private void loop(final int i, final int mine) {
            if (mine != run) {
                return;
            }
            if (scene < 0) {
                show(i, mine);
            } else {
                // The scene before fades out first: cut at once, the little
                // phone and its words sat empty while the next one rose in.
                for (View v : new View[] {words, sub}) {
                    v.animate().alpha(0f).setStartDelay(0).setDuration(200).start();
                }
                screen.animate().alpha(0f).setStartDelay(0).setDuration(200).withEndAction(() -> {
                    screen.setAlpha(1f);
                    if (mine == run) {
                        show(i, mine);
                    }
                }).start();
            }
            long[] hold = {3600, 3000, 3800, 3000};
            Home.main().postDelayed(() -> loop((i + 1) % 4, mine), hold[i]);
        }

        void stop() {
            run++;
        }

        private void show(int i, int mine) {
            scene = i;
            for (int k = 0; dots != null && k < dots.getChildCount(); k++) {
                final View d = dots.getChildAt(k);
                final boolean on = k == i;
                d.setBackground(Ui.round(on ? Ui.ink() : Ui.lineStrong(), 3));
                final int from = d.getLayoutParams().width;
                final int to = Ui.dp(on ? 18 : 6);
                if (from != to) {
                    Home.tween(450, a -> {
                        LinearLayout.LayoutParams lp = (LinearLayout.LayoutParams) d.getLayoutParams();
                        lp.width = Math.round(from + (to - from) * Ui.ease().getInterpolation((float) a.getAnimatedValue()));
                        d.setLayoutParams(lp);
                    });
                }
            }
            words.setText(SCENES[i][0]);
            sub.setText(SCENES[i][1]);
            Ui.rise(words, 8, 500, 120);
            Ui.rise(sub, 8, 500, 200);
            screen.removeAllViews();
            switch (i) {
                case 0:
                    chat(mine);
                    break;
                case 1:
                    asks(mine);
                    break;
                case 2:
                    hold(mine);
                    break;
                default:
                    signIn();
                    break;
            }
            // The little phone is a picture: its words keep their size.
            Ui.capScale(screen, 1f);
        }

        private Context ctx() {
            return getContext();
        }

        private View bar(int w, int h, int colour, float r) {
            View v = new View(ctx());
            v.setBackground(Ui.round(colour, r));
            v.setLayoutParams(new LinearLayout.LayoutParams(w, h));
            return v;
        }

        /** The camera at the top of the little phone's screen. */
        private void camera() {
            View cam = new View(ctx());
            android.graphics.drawable.GradientDrawable g = new android.graphics.drawable.GradientDrawable();
            g.setShape(android.graphics.drawable.GradientDrawable.OVAL);
            g.setColor(0xff0b0b0d);
            cam.setBackground(g);
            FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(Ui.dp(8), Ui.dp(8), Gravity.TOP | Gravity.CENTER_HORIZONTAL);
            lp.topMargin = Ui.dp(5);
            screen.addView(cam, lp);
        }

        /** A link in a chat, a tap on it, and the app it opens. */
        private void chat(final int mine) {
            final Context c = ctx();
            camera();
            final LinearLayout thread = Ui.column(c);
            thread.setPadding(Ui.dp(8), Ui.dp(26), Ui.dp(8), 0);
            TextView them = Ui.text(c, "Our trip splitter, open it", 9, 400, Ui.ink());
            them.setBackground(Ui.round(Ui.raised(), 9));
            them.setPadding(Ui.dp(8), Ui.dp(6), Ui.dp(8), Ui.dp(6));
            thread.addView(them, Ui.wrap());
            final LinearLayout link = Ui.row(c);
            link.setBackground(Ui.outlined(Ui.surface(), 10, Ui.lineStrong()));
            link.setPadding(Ui.dp(6), Ui.dp(6), Ui.dp(8), Ui.dp(6));
            ImageView doc = new ImageView(c);
            doc.setImageDrawable(Page.docIcon(c));
            link.addView(doc, new LinearLayout.LayoutParams(Ui.dp(22), Ui.dp(22)));
            LinearLayout lw = Ui.column(c);
            lw.setPadding(Ui.dp(6), 0, 0, 0);
            lw.addView(Ui.text(c, "Trip splitter", 9, 600, Ui.ink()));
            lw.addView(Ui.text(c, "hub.krate.tech", 7.5f, 400, Ui.ink3()));
            link.addView(lw);
            thread.addView(link, Ui.margins(Ui.wrap(), 0, Ui.dp(6), 0, 0));
            screen.addView(thread, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT));
            Ui.rise(them, 6, 400, 100);
            Ui.rise(link, 6, 400, 260);
            final Touch t = new Touch(c);
            screen.addView(t, new FrameLayout.LayoutParams(Ui.dp(26), Ui.dp(26)));
            t.setAlpha(0f);
            link.post(() -> {
                t.setX(link.getLeft() + thread.getLeft() + link.getWidth() / 2f - Ui.dp(13));
                t.setY(thread.getTop() + link.getTop() + link.getHeight() / 2f - Ui.dp(13));
            });
            Home.main().postDelayed(() -> {
                if (mine != run) {
                    return;
                }
                t.tap();
                link.animate().scaleX(0.95f).scaleY(0.95f).setDuration(120).withEndAction(() ->
                        link.animate().scaleX(1f).scaleY(1f).setDuration(200).start()).start();
            }, 1000);
            Home.main().postDelayed(() -> {
                if (mine != run) {
                    return;
                }
                // The app: Krate's mark lands, then the app is there.
                final FrameLayout open = new FrameLayout(c);
                open.setBackgroundColor(Ui.bg());
                StackMark m = new StackMark(c, 34);
                open.addView(m, new FrameLayout.LayoutParams(Ui.dp(34), Ui.dp(34), Gravity.CENTER));
                screen.addView(open, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                        ViewGroup.LayoutParams.MATCH_PARENT));
                open.setAlpha(0f);
                open.animate().alpha(1f).setDuration(200).start();
                m.stackIn();
                Home.main().postDelayed(() -> {
                    if (mine != run) {
                        return;
                    }
                    View app = tripApp(c);
                    open.addView(app, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                            ViewGroup.LayoutParams.MATCH_PARENT));
                    app.setAlpha(0f);
                    app.animate().alpha(1f).setDuration(320).start();
                }, 1050);
            }, 1450);
        }

        /** The app a link opened: a trip's costs, split four ways. */
        private View tripApp(Context c) {
            LinearLayout a = Ui.column(c);
            a.setBackgroundColor(Ui.surface());
            a.setPadding(Ui.dp(10), Ui.dp(24), Ui.dp(10), 0);
            a.addView(Ui.text(c, "Bali trip", 11, 700, Ui.ink()));
            a.addView(Ui.text(c, "4 friends \u00b7 $1,284", 7.5f, 400, Ui.ink3()));
            String[][] rows = {{"Villa", "$720"}, {"Scooters", "$136"}, {"Dinner", "$94"}, {"Boat day", "$334"}};
            int[] colours = {0xfff59e0b, 0xff3b82f6, 0xff10b981, 0xffa855f7};
            for (int i = 0; i < rows.length; i++) {
                LinearLayout r = Ui.row(c);
                r.setPadding(0, Ui.dp(6), 0, 0);
                r.addView(bar(Ui.dp(6), Ui.dp(6), colours[i], 3));
                TextView n = Ui.text(c, rows[i][0], 8, 400, Ui.ink());
                n.setPadding(Ui.dp(5), 0, 0, 0);
                r.addView(n, Ui.weight());
                r.addView(Ui.text(c, rows[i][1], 8, 600, Ui.ink()));
                a.addView(r, Ui.fill());
            }
            TextView back = Ui.text(c, "You get back $86", 8, 600, Ui.green());
            back.setPadding(0, Ui.dp(10), 0, 0);
            a.addView(back);
            return a;
        }

        /** An app's first ask, the way Krate shows it, and Allow. */
        private void asks(final int mine) {
            final Context c = ctx();
            View app = tripApp(c);
            screen.addView(app, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT));
            camera();
            View dim = new View(c);
            dim.setBackgroundColor(0x55000000);
            screen.addView(dim, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT));
            final LinearLayout sheet = Ui.column(c);
            sheet.setBackground(Ui.round(Ui.surface(), 14));
            sheet.setPadding(Ui.dp(9), Ui.dp(10), Ui.dp(9), Ui.dp(9));
            sheet.addView(Ui.text(c, "Trip splitter wants to use", 9, 600, Ui.ink()));
            String[][] uses = {{Ui.GLOBE, "The internet"}, {Ui.DRIVE, "Keeping its data"}};
            for (String[] u : uses) {
                LinearLayout r = Ui.row(c);
                r.setPadding(0, Ui.dp(6), 0, 0);
                ImageView g = new ImageView(c);
                g.setImageDrawable(new Ui.Glyph(u[0], 11, Ui.accent()).stroke(2f));
                r.addView(g, new LinearLayout.LayoutParams(Ui.dp(11), Ui.dp(11)));
                TextView w = Ui.text(c, u[1], 8, 400, Ui.ink2());
                w.setPadding(Ui.dp(5), 0, 0, 0);
                r.addView(w);
                sheet.addView(r);
            }
            final TextView allow = Ui.text(c, "Allow", 8.5f, 600, Ui.btnInk());
            allow.setGravity(Gravity.CENTER);
            allow.setBackground(Ui.round(Ui.btn(), 9));
            allow.setPadding(0, Ui.dp(5), 0, Ui.dp(5));
            sheet.addView(allow, Ui.margins(Ui.fill(), 0, Ui.dp(9), 0, 0));
            TextView not = Ui.text(c, "Not now", 8, 500, Ui.ink2());
            not.setGravity(Gravity.CENTER);
            not.setPadding(0, Ui.dp(4), 0, 0);
            sheet.addView(not, Ui.fill());
            FrameLayout.LayoutParams sp = new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM);
            sp.leftMargin = Ui.dp(5);
            sp.rightMargin = Ui.dp(5);
            sp.bottomMargin = Ui.dp(18);
            screen.addView(sheet, sp);
            dim.setAlpha(0f);
            dim.animate().alpha(1f).setDuration(300).setStartDelay(200).start();
            sheet.setTranslationY(Ui.dp(140));
            sheet.animate().translationY(0).setDuration(520).setStartDelay(200).setInterpolator(Ui.rise()).start();
            final Touch t = new Touch(c);
            screen.addView(t, new FrameLayout.LayoutParams(Ui.dp(26), Ui.dp(26)));
            t.setAlpha(0f);
            Home.main().postDelayed(() -> {
                if (mine != run) {
                    return;
                }
                t.setX(sheet.getLeft() + allow.getLeft() + allow.getWidth() / 2f - Ui.dp(13));
                t.setY(sheet.getTop() + allow.getTop() + allow.getHeight() / 2f - Ui.dp(13));
                t.tap();
                allow.animate().scaleX(0.94f).scaleY(0.94f).setDuration(120).withEndAction(() ->
                        allow.animate().scaleX(1f).scaleY(1f).setDuration(200).start()).start();
            }, 1700);
            Home.main().postDelayed(() -> {
                if (mine != run) {
                    return;
                }
                dim.animate().alpha(0f).setDuration(260).start();
                sheet.animate().translationY(Ui.dp(150)).setDuration(320).setInterpolator(Ui.io()).start();
            }, 2250);
        }

        /** The finger right under the camera, held, and Krate's menu. */
        private void hold(final int mine) {
            final Context c = ctx();
            View app = tripApp(c);
            screen.addView(app, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT));
            camera();
            final Touch t = new Touch(c);
            // Centred on the camera, just under it: the hold zone is the
            // strip under the clock, and the camera sits in its middle.
            FrameLayout.LayoutParams tp = new FrameLayout.LayoutParams(Ui.dp(26), Ui.dp(26), Gravity.TOP | Gravity.CENTER_HORIZONTAL);
            tp.topMargin = Ui.dp(12);
            screen.addView(t, tp);
            t.setAlpha(0f);
            Home.main().postDelayed(() -> {
                if (mine == run) {
                    t.hold(700);
                }
            }, 600);
            Home.main().postDelayed(() -> {
                if (mine != run) {
                    return;
                }
                LinearLayout menu = Ui.row(c);
                menu.setBackground(Ui.outlined(Ui.pair(0xf2fafafc, 0xf228282e), 12, Ui.pair(0x22000000, 0x33ffffff)));
                menu.setElevation(Ui.dp(4));
                menu.setPadding(Ui.dp(3), Ui.dp(6), Ui.dp(3), Ui.dp(6));
                String[] names = {"Close", "Restart", "Share", "Access", "Report"};
                for (int i = 0; i < 5; i++) {
                    LinearLayout cell = Ui.column(c);
                    cell.setGravity(Gravity.CENTER_HORIZONTAL);
                    cell.addView(new MenuIcon(c, i, i == 0 ? 0xffe63c3c : Ui.ink()), new LinearLayout.LayoutParams(Ui.dp(11), Ui.dp(11)));
                    TextView w = Ui.text(c, names[i], 5.5f, 400, Ui.ink());
                    w.setPadding(0, Ui.dp(3), 0, 0);
                    cell.addView(w);
                    menu.addView(cell, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
                }
                FrameLayout.LayoutParams mp = new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                        ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP);
                mp.topMargin = Ui.dp(18);
                mp.leftMargin = Ui.dp(5);
                mp.rightMargin = Ui.dp(5);
                screen.addView(menu, mp);
                menu.setAlpha(0f);
                menu.setTranslationY(-Ui.dp(14));
                menu.animate().alpha(1f).translationY(0).setDuration(240).setInterpolator(Ui.ease()).start();
            }, 1400);
        }

        /** Signing in comes last, and Not now is always there. */
        private void signIn() {
            final Context c = ctx();
            camera();
            LinearLayout col = Ui.column(c);
            col.setGravity(Gravity.CENTER_HORIZONTAL);
            col.setPadding(Ui.dp(10), 0, Ui.dp(10), 0);
            StackMark m = new StackMark(c, 26);
            col.addView(m, new LinearLayout.LayoutParams(Ui.dp(26), Ui.dp(26)));
            TextView t = Ui.text(c, "Sign in to Krate", 10, 600, Ui.ink());
            t.setPadding(0, Ui.dp(8), 0, Ui.dp(8));
            col.addView(t);
            LinearLayout pair = Ui.row(c);
            TextView gh = Ui.text(c, "GitHub", 7.5f, 500, Ui.btnInk());
            gh.setGravity(Gravity.CENTER);
            gh.setBackground(Ui.round(Ui.btn(), 9));
            gh.setPadding(0, Ui.dp(5), 0, Ui.dp(5));
            pair.addView(gh, Ui.weight());
            TextView go = Ui.text(c, "Google", 7.5f, 500, Ui.ink());
            go.setGravity(Gravity.CENTER);
            go.setBackground(Ui.outlined(Ui.surface(), 9, Ui.lineStrong()));
            go.setPadding(0, Ui.dp(5), 0, Ui.dp(5));
            pair.addView(go, Ui.margins(Ui.weight(), Ui.dp(4), 0, 0, 0));
            col.addView(pair, Ui.fill());
            TextView not = Ui.text(c, "Not now", 8, 500, Ui.ink2());
            not.setPadding(0, Ui.dp(9), 0, 0);
            col.addView(not);
            screen.addView(col, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.CENTER_VERTICAL));
            m.stackIn();
            Ui.rise(t, 6, 400, 300);
            Ui.rise(pair, 6, 400, 380);
            Ui.rise(not, 6, 400, 460);
        }
    }

    /** A fingertip: a soft dot that presses (tap) or rings round (hold). */
    static final class Touch extends View {
        private final Paint dot = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint ring = new Paint(Paint.ANTI_ALIAS_FLAG);
        private float progress = -1f;
        private float press = 1f;

        Touch(Context c) {
            super(c);
            ring.setStyle(Paint.Style.STROKE);
            ring.setStrokeCap(Paint.Cap.ROUND);
        }

        void tap() {
            setAlpha(0f);
            setScaleX(1.3f);
            setScaleY(1.3f);
            animate().alpha(1f).scaleX(0.85f).scaleY(0.85f).setDuration(220).withEndAction(() ->
                    animate().alpha(0f).scaleX(1.2f).scaleY(1.2f).setStartDelay(160).setDuration(300).start()).start();
        }

        void hold(long ms) {
            setAlpha(0f);
            animate().alpha(1f).setDuration(160).start();
            Home.tween(ms, a -> {
                progress = (float) a.getAnimatedValue();
                press = 1f - 0.12f * progress;
                invalidate();
            }).addListener(new android.animation.AnimatorListenerAdapter() {
                @Override
                public void onAnimationEnd(android.animation.Animator animation) {
                    animate().alpha(0f).setStartDelay(260).setDuration(260).start();
                }
            });
        }

        @Override
        protected void onDraw(Canvas canvas) {
            float s = Math.min(getWidth(), getHeight());
            float r = s / 2f;
            dot.setColor(Ui.withAlpha(Ui.accent(), 0.35f));
            canvas.drawCircle(r, r, r * 0.72f * press, dot);
            dot.setColor(Ui.withAlpha(0xffffffff, 0.9f));
            canvas.drawCircle(r, r, r * 0.32f * press, dot);
            if (progress >= 0) {
                ring.setStrokeWidth(s * 0.08f);
                ring.setColor(Ui.accent());
                float in = s * 0.06f;
                // Filling from the top both ways at once, so the ring stays
                // centred under the camera the whole time it fills.
                canvas.drawArc(in, in, s - in, s - in, -90 - 180 * progress, 360 * progress, false, ring);
            }
        }
    }
}
