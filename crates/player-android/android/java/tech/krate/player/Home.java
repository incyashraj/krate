package tech.krate.player;

import android.animation.ValueAnimator;
import android.app.Dialog;
import android.content.res.Configuration;
import android.graphics.Color;
import android.graphics.Rect;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.ArrayList;

/**
 * Krate's home on Android (IC-1014, the iPhone Player's product on
 * Android): Home, Store, Library and Account behind a bottom navigation
 * bar, with the system back gesture walking back through each tab's pages.
 *
 * It is Android views in a window of its own over the player's native
 * surface, because a NativeActivity's own view tree is never drawn. The
 * Rust player owns the library and running apps and talks to it through
 * KrateActivity: show(state) puts it up or refreshes it, the person's
 * choice comes back as the home: lines apps/krate-home always answered
 * (home:open:<n>, home:get:<hash>, home:files, ...), and hide() takes it
 * down when an app opens. The hub, the store and signing in are read here,
 * off the main thread, so nothing waits on the player.
 */
final class Home {
    static final String TAG = KrateActivity.TAG;
    private static final Handler MAIN = new Handler(Looper.getMainLooper());

    static Home live;
    private static String pending = "";
    private static int noticeAnswer = -1;

    final KrateActivity activity;
    JSONObject state = new JSONObject();
    private Shell dialog;
    FrameLayout root;
    private FrameLayout stage;
    private LinearLayout nav;
    /** Under the clock: what scrolls up fades behind it, as on the iPhone. */
    private View shade;
    private final View[] navItems = new View[4];
    private final View[] navPills = new View[4];
    private final ImageView[] navIcons = new ImageView[4];
    private final TextView[] navWords = new TextView[4];
    FrameLayout over;
    int insetTop;
    int insetBottom;
    int insetLeft;
    int insetRight;
    int ime;
    /** Where the camera is, across the top: its middle, in pixels. */
    int cameraX = -1;
    int cameraBottom;
    int tab;
    final ArrayList<ArrayList<Page>> stacks = new ArrayList<>();
    private final ArrayList<Layer> layers = new ArrayList<>();
    private boolean firstShown;
    private Launch launch;
    private boolean lastDark;

    static final String[] TABS = {"Home", "Discover", "Library", "Account"};
    static final String[] TAB_GLYPHS = {Ui.HOME, Ui.DISCOVER, Ui.LIBRARY, Ui.PERSON};

    private Home(KrateActivity a) {
        activity = a;
        Net.init(a);
        for (int i = 0; i < 4; i++) {
            stacks.add(new ArrayList<Page>());
        }
        Account.onChange = () -> MAIN.post(this::accountChanged);
    }

    // ---- the player's side (called on Krate's native thread) -----------

    /** Set the moment the player hides home, before the window has gone. */
    private static volatile boolean hiding;

    static void show(final KrateActivity a, final String json) {
        hiding = false;
        MAIN.post(() -> {
            if (live == null) {
                live = new Home(a);
            }
            live.present(json);
        });
    }

    static synchronized String answer() {
        String out = pending;
        pending = "";
        return out;
    }

    static synchronized void send(String line) {
        Log.i(TAG, "home: " + line);
        pending = line;
    }

    static void hide() {
        hiding = true;
        MAIN.post(() -> {
            if (live != null) {
                live.takeDown();
            }
        });
    }

    static boolean showing() {
        Home h = live;
        return !hiding && h != null && h.dialog != null && h.dialog.isShowing();
    }

    /** A message from the player while home is up: an alert, then OK. */
    static void notice(final String title, final String words) {
        synchronized (Home.class) {
            noticeAnswer = -1;
        }
        MAIN.post(() -> {
            if (live == null || !showing()) {
                synchronized (Home.class) {
                    noticeAnswer = 0;
                }
                return;
            }
            live.dropLaunch();
            live.alert(title, words, null, "OK", false, () -> {
                synchronized (Home.class) {
                    noticeAnswer = 0;
                }
            });
        });
    }

    static synchronized int noticeAnswer() {
        return noticeAnswer;
    }

    /** A link or file came while home showed: home closes for the player to open it. */
    static void opened() {
        MAIN.post(() -> {
            if (live != null && showing()) {
                live.showLaunch("Opening the app", null, null);
                send("home:closed");
            }
        });
    }

    // ---- the window -----------------------------------------------------

    private final class Shell extends Dialog {
        Shell() {
            super(activity, android.R.style.Theme_DeviceDefault_NoActionBar);
        }

        @Override
        @SuppressWarnings("deprecation")
        public void onBackPressed() {
            back();
        }
    }

    private void present(String json) {
        try {
            state = new JSONObject(json);
        } catch (Exception e) {
            Log.e(TAG, "home: a state that does not read: " + e);
        }
        boolean isDark = darkNow();
        Ui.setUp(activity, isDark);
        if (dialog == null) {
            build();
        } else if (isDark != lastDark) {
            restyle();
        } else {
            for (ArrayList<Page> stack : stacks) {
                for (Page p : stack) {
                    if (p.usesLibrary()) {
                        p.refill();
                    }
                }
            }
        }
        lastDark = isDark;
        String start = state.optString("tab", "");
        if ("sync".equals(start) || "recover".equals(start)) {
            // Sync's page (SyncPage.java), on the Account tab: shown with
            // what the player just wrote, kept where the person is on it.
            select(3);
            ArrayList<Page> account = stacks.get(3);
            int at = -1;
            for (int i = 0; i < account.size(); i++) {
                if (account.get(i) instanceof SyncPage) {
                    at = i;
                }
            }
            if (at < 0) {
                push(new SyncPage());
            } else {
                account.get(at).refill();
                if ("sync".equals(start) && top() instanceof SyncPage.Recover) {
                    pop();
                }
            }
            if ("recover".equals(start) && !(top() instanceof SyncPage.Recover)) {
                push(new SyncPage.Recover());
            }
        } else if (!start.isEmpty()) {
            int i = java.util.Arrays.asList("home", "store", "library", "account").indexOf(start);
            if (i >= 0) {
                select(i);
            }
        }
        dropLaunch();
        if (!dialog.isShowing()) {
            dialog.show();
            barsFor();
            if (firstShown && !Ui.still(activity)) {
                root.setAlpha(0f);
                root.animate().alpha(1f).setDuration(260).setInterpolator(Ui.ease()).start();
            }
        }
        if (!firstShown) {
            firstShown = true;
            // The first load: Krate fades in, then the welcome on a first run.
            Ui.fadeIn(stage, 0);
            Ui.fadeIn(nav, 60);
            if (!Net.prefs.getBoolean("welcomed", false)) {
                MAIN.postDelayed(() -> Welcome.open(this), 450);
            }
        }
    }

    private boolean darkNow() {
        String look = Net.prefs.getString("look", "system");
        if ("dark".equals(look)) {
            return true;
        }
        if ("light".equals(look)) {
            return false;
        }
        int mode = activity.getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK;
        return mode == Configuration.UI_MODE_NIGHT_YES;
    }

    /** The phone turned dark or light, or General changed the look. */
    void restyle() {
        boolean isDark = darkNow();
        Ui.setUp(activity, isDark);
        lastDark = isDark;
        if (dialog == null) {
            return;
        }
        root.setBackgroundColor(Ui.bg());
        stage.removeAllViews();
        for (int t = 0; t < 4; t++) {
            for (Page p : stacks.get(t)) {
                View v = p.make(this);
                v.setVisibility(View.GONE);
                stage.addView(v);
            }
        }
        styleNav();
        select(tab);
        barsFor();
    }

    /** Back in Krate: a link may have been copied meanwhile. */
    static void resumed() {
        MAIN.post(() -> {
            if (live != null && showing() && !live.hasLayers()) {
                live.top().shown();
            }
        });
    }

    static void configurationChanged() {
        MAIN.post(() -> {
            if (live != null && live.dialog != null && live.darkNow() != Ui.dark) {
                live.restyle();
            }
        });
    }

    private void build() {
        dialog = new Shell();
        dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
        dialog.setCancelable(false);
        root = new FrameLayout(activity);
        root.setBackgroundColor(Ui.bg());
        stage = new FrameLayout(activity);
        root.addView(stage, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT));
        shade = new View(activity);
        root.addView(shade, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, Gravity.TOP));
        nav = Ui.row(activity);
        nav.setGravity(Gravity.TOP);
        root.addView(nav, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM));
        for (int i = 0; i < 4; i++) {
            final int which = i;
            LinearLayout item = Ui.column(activity);
            item.setGravity(Gravity.CENTER_HORIZONTAL);
            item.setPadding(0, Ui.dp(10), 0, Ui.dp(10));
            FrameLayout holder = new FrameLayout(activity);
            View pill = new View(activity);
            holder.addView(pill, new FrameLayout.LayoutParams(Ui.dp(60), Ui.dp(32), Gravity.CENTER));
            ImageView icon = new ImageView(activity);
            holder.addView(icon, new FrameLayout.LayoutParams(Ui.dp(24), Ui.dp(24), Gravity.CENTER));
            item.addView(holder, new LinearLayout.LayoutParams(Ui.dp(64), Ui.dp(32)));
            TextView w = Ui.oneLine(Ui.text(activity, TABS[i], 12.5f, 500, Ui.ink3()));
            w.setPadding(0, Ui.dp(5), 0, 0);
            w.setGravity(Gravity.CENTER_HORIZONTAL);
            // Four words share the bar's width: they grow with the font size
            // only as far as they still sit apart.
            Ui.capScale(w, 1.3f);
            item.addView(w, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT));
            item.setContentDescription(TABS[i]);
            item.setOnClickListener(v -> tapTab(which));
            nav.addView(item, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
            navItems[i] = item;
            navPills[i] = pill;
            navIcons[i] = icon;
            navWords[i] = w;
        }
        over = new FrameLayout(activity);
        root.addView(over, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT));
        styleNav();

        root.setOnApplyWindowInsetsListener(this::insets);
        dialog.setContentView(root);
        Window w = dialog.getWindow();
        if (w != null) {
            w.setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT);
            w.setBackgroundDrawable(new android.graphics.drawable.ColorDrawable(Ui.bg()));
            w.addFlags(WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS);
            w.setStatusBarColor(Color.TRANSPARENT);
            w.setNavigationBarColor(Color.TRANSPARENT);
            w.setWindowAnimations(0);
            w.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_NOTHING
                    | WindowManager.LayoutParams.SOFT_INPUT_STATE_HIDDEN);
            if (Build.VERSION.SDK_INT >= 28) {
                WindowManager.LayoutParams lp = w.getAttributes();
                lp.layoutInDisplayCutoutMode =
                        WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
                w.setAttributes(lp);
            }
            if (Build.VERSION.SDK_INT >= 29) {
                w.setNavigationBarContrastEnforced(false);
            }
        }
        stacks.get(0).add(new HomePages.Front());
        stacks.get(1).add(new StorePages.Front());
        stacks.get(2).add(new HomePages.Library());
        stacks.get(3).add(new AccountPages.Front());
        for (int t = 0; t < 4; t++) {
            Page p = stacks.get(t).get(0);
            p.front = true;
            View v = p.make(this);
            v.setVisibility(t == 0 ? View.VISIBLE : View.GONE);
            stage.addView(v);
        }
        tab = 0;
        paintNav(false);
    }

    @SuppressWarnings("deprecation")
    private void barsFor() {
        Window w = dialog == null ? null : dialog.getWindow();
        if (w == null) {
            return;
        }
        w.setBackgroundDrawable(new android.graphics.drawable.ColorDrawable(Ui.bg()));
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
        int t;
        int b;
        int l;
        int r;
        int typing = 0;
        if (Build.VERSION.SDK_INT >= 30) {
            android.graphics.Insets bars = in.getInsets(WindowInsets.Type.systemBars()
                    | WindowInsets.Type.displayCutout());
            t = bars.top;
            b = bars.bottom;
            l = bars.left;
            r = bars.right;
            typing = in.getInsets(WindowInsets.Type.ime()).bottom;
        } else {
            t = in.getSystemWindowInsetTop();
            b = in.getSystemWindowInsetBottom();
            l = in.getSystemWindowInsetLeft();
            r = in.getSystemWindowInsetRight();
            if (b > Ui.dp(100)) {
                typing = b;
                b = in.getStableInsetBottom();
            }
        }
        if (Build.VERSION.SDK_INT >= 28 && in.getDisplayCutout() != null) {
            android.view.DisplayCutout cut = in.getDisplayCutout();
            t = Math.max(t, cut.getSafeInsetTop());
            for (Rect box : cut.getBoundingRects()) {
                if (box.top <= 0 && box.width() < root.getWidth() / 2) {
                    cameraX = box.centerX();
                    cameraBottom = box.bottom;
                }
            }
        }
        boolean moved = t != insetTop || b != insetBottom || l != insetLeft || r != insetRight;
        insetTop = t;
        insetBottom = b;
        insetLeft = l;
        insetRight = r;
        int wasIme = ime;
        ime = typing;
        if (moved) {
            nav.setPadding(l, 0, r, b);
            shade.getLayoutParams().height = t;
            shade.requestLayout();
            for (ArrayList<Page> stack : stacks) {
                for (Page p : stack) {
                    p.place();
                }
            }
        }
        if (moved || wasIme != ime) {
            for (Layer layer : layers) {
                if (layer.onInsets != null) {
                    layer.onInsets.run();
                }
            }
        }
        return in;
    }

    int width() {
        int w = root == null ? 0 : root.getWidth();
        return w > 0 ? w : activity.getResources().getDisplayMetrics().widthPixels;
    }

    int height() {
        int h = root == null ? 0 : root.getHeight();
        return h > 0 ? h : activity.getResources().getDisplayMetrics().heightPixels;
    }

    int navHeight() {
        return Ui.dp(72) + insetBottom;
    }

    /** The camera's middle, across the top: the cutout's, else the screen's. */
    int cameraMiddle() {
        return cameraX > 0 ? cameraX : width() / 2;
    }

    // ---- the bottom bar -------------------------------------------------

    private void styleNav() {
        android.graphics.drawable.GradientDrawable g = new android.graphics.drawable.GradientDrawable();
        g.setColor(Ui.navBar());
        android.graphics.drawable.LayerDrawable top = new android.graphics.drawable.LayerDrawable(
                new android.graphics.drawable.Drawable[] {g, new android.graphics.drawable.ColorDrawable(Ui.line())});
        top.setLayerHeight(1, Math.max(1, Ui.dp(0.6f)));
        top.setLayerGravity(1, Gravity.TOP);
        nav.setBackground(top);
        shade.setBackgroundColor(Ui.withAlpha(Ui.bg(), 0.94f));
        for (int i = 0; i < 4; i++) {
            navItems[i].setBackground(Ui.rowPress());
        }
        paintNav(false);
    }

    View navItem(int i) {
        return navItems[i];
    }

    private void paintNav(boolean animate) {
        for (int i = 0; i < 4; i++) {
            boolean on = i == tab;
            navPills[i].setBackground(Ui.round(Ui.pair(0xffe4e7f4, 0xff2b2d36), 16));
            navIcons[i].setImageDrawable(new Ui.Glyph(TAB_GLYPHS[i], 24, on ? Ui.ink() : Ui.ink3())
                    .stroke(on ? 2.1f : 1.8f));
            navWords[i].setTextColor(on ? Ui.ink() : Ui.ink3());
            navWords[i].setTypeface(Ui.face(on ? 600 : 500));
            navItems[i].setSelected(on);
            if (on) {
                if (animate && !Ui.still(activity)) {
                    navPills[i].setAlpha(0f);
                    navPills[i].setScaleX(0.4f);
                    navPills[i].animate().alpha(1f).scaleX(1f).setDuration(320)
                            .setInterpolator(Ui.ease()).start();
                } else {
                    navPills[i].setAlpha(1f);
                    navPills[i].setScaleX(1f);
                }
            } else {
                navPills[i].animate().cancel();
                navPills[i].setAlpha(0f);
            }
        }
    }

    /** A tab tapped: its pages; tapped again, back to its first page and its top. */
    void tapTab(int i) {
        if (i == tab) {
            ArrayList<Page> stack = stacks.get(i);
            if (stack.size() > 1) {
                while (stack.size() > 2) {
                    Page gone = stack.remove(stack.size() - 1);
                    stage.removeView(gone.view);
                }
                pop();
            } else {
                stack.get(0).scroll.smoothScrollTo(0, 0);
            }
            return;
        }
        select(i);
    }

    void select(int i) {
        if (i == tab && top().view.getVisibility() == View.VISIBLE) {
            paintNav(false);
            return;
        }
        final View out = top().view;
        tab = i;
        final View in = top().view;
        paintNav(true);
        if (out != in) {
            // Material's fade through: out quickly, in with a small grow.
            if (Ui.still(activity)) {
                out.setVisibility(View.GONE);
                in.setVisibility(View.VISIBLE);
            } else {
                out.animate().alpha(0f).setDuration(90).withEndAction(() -> {
                    out.setVisibility(View.GONE);
                    out.setAlpha(1f);
                }).start();
                in.setVisibility(View.VISIBLE);
                in.setAlpha(0f);
                in.setScaleX(0.96f);
                in.setScaleY(0.96f);
                in.animate().alpha(1f).scaleX(1f).scaleY(1f).setStartDelay(90).setDuration(210)
                        .setInterpolator(Ui.ease()).start();
            }
        } else {
            in.setVisibility(View.VISIBLE);
            in.setAlpha(1f);
        }
        top().shown();
    }

    Page top() {
        ArrayList<Page> stack = stacks.get(tab);
        return stack.get(stack.size() - 1);
    }

    // ---- pages ----------------------------------------------------------

    /** Push `p` over the tab's page: Material's shared axis, sideways. */
    void push(Page p) {
        final View out = top().view;
        stacks.get(tab).add(p);
        p.front = false;
        final View in = p.make(this);
        stage.addView(in);
        if (Ui.still(activity)) {
            out.setVisibility(View.GONE);
        } else {
            in.setTranslationX(Ui.dp(64));
            in.setAlpha(0f);
            in.animate().translationX(0).alpha(1f).setDuration(300).setInterpolator(Ui.ease()).start();
            out.animate().translationX(-Ui.dp(64)).alpha(0f).setDuration(240)
                    .setInterpolator(Ui.ease()).withEndAction(() -> {
                        out.setVisibility(View.GONE);
                        out.setTranslationX(0);
                        out.setAlpha(1f);
                    }).start();
        }
        p.shown();
    }

    /** A tab back to its first page at once (the tour, a tab tapped twice). */
    void reset(int t) {
        ArrayList<Page> stack = stacks.get(t);
        while (stack.size() > 1) {
            Page gone = stack.remove(stack.size() - 1);
            gone.view.animate().cancel();
            stage.removeView(gone.view);
        }
        View v = stack.get(0).view;
        v.animate().cancel();
        v.setTranslationX(0);
        v.setAlpha(1f);
        v.setVisibility(t == tab ? View.VISIBLE : View.GONE);
    }

    /** Back a page in this tab; false when it is the tab's first. */
    boolean pop() {
        ArrayList<Page> stack = stacks.get(tab);
        if (stack.size() < 2) {
            return false;
        }
        final Page gone = stack.remove(stack.size() - 1);
        final View below = top().view;
        below.setVisibility(View.VISIBLE);
        if (Ui.still(activity)) {
            stage.removeView(gone.view);
        } else {
            below.setTranslationX(-Ui.dp(64));
            below.setAlpha(0f);
            below.animate().translationX(0).alpha(1f).setDuration(300).setInterpolator(Ui.ease()).start();
            gone.view.animate().translationX(Ui.dp(64)).alpha(0f).setDuration(240)
                    .setInterpolator(Ui.ease()).withEndAction(() -> stage.removeView(gone.view)).start();
        }
        top().shown();
        return true;
    }

    /** Back: what is over the pages first, then the page, then Home, then out. */
    void back() {
        if (!layers.isEmpty()) {
            Layer layer = layers.get(layers.size() - 1);
            if (layer.onBack != null) {
                layer.onBack.run();
            } else {
                close(layer);
            }
            return;
        }
        if (top().back()) {
            return;
        }
        if (pop()) {
            return;
        }
        if (tab != 0) {
            select(0);
            return;
        }
        // Out of Krate, as Android leaves any app: it stays ready behind.
        activity.moveTaskToBack(true);
    }

    void accountChanged() {
        if (dialog == null) {
            return;
        }
        for (ArrayList<Page> stack : stacks) {
            for (Page p : stack) {
                if (p.usesAccount()) {
                    p.refill();
                }
            }
        }
        for (Layer layer : new ArrayList<>(layers)) {
            if (layer.onAccount != null) {
                layer.onAccount.run();
            }
        }
    }

    // ---- the library, from the player -----------------------------------

    JSONArray apps() {
        JSONArray a = state.optJSONArray("apps");
        return a == null ? new JSONArray() : a;
    }

    /** The library's app with these bytes (the hub's id), or null. */
    JSONObject kept(String sha) {
        if (sha == null || sha.isEmpty()) {
            return null;
        }
        JSONArray a = apps();
        for (int i = 0; i < a.length(); i++) {
            JSONObject o = a.optJSONObject(i);
            if (o != null && sha.equals(o.optString("sha"))) {
                return o;
            }
        }
        return null;
    }

    /** The library's app with this name, or null (a newer copy has other bytes). */
    JSONObject keptNamed(String name) {
        JSONArray a = apps();
        for (int i = 0; i < a.length(); i++) {
            JSONObject o = a.optJSONObject(i);
            if (o != null && name != null && name.equalsIgnoreCase(o.optString("name"))) {
                return o;
            }
        }
        return null;
    }

    /** An app's picture: the hub's, by its bytes. */
    String iconFor(JSONObject app) {
        String sha = app.optString("sha", "");
        return sha.isEmpty() ? null : Net.hub() + "/icon/" + sha;
    }

    long openedAt(JSONObject app) {
        return Net.prefs.getLong("opened:" + app.optString("id"), app.optLong("kept", 0));
    }

    /** Open a library app: Krate's stacking mark, then the player runs it. */
    void open(JSONObject app) {
        if (app == null) {
            return;
        }
        Net.prefs.edit().putLong("opened:" + app.optString("id"), System.currentTimeMillis()).apply();
        Behind.keep(root, activity.getFilesDir());
        showLaunch(app.optString("name"), iconFor(app), null);
        send("home:open:" + app.optInt("n"));
    }

    /** Open an app from the store: the library's copy if it has it, else the hub's. */
    void openCard(JSONObject card) {
        String hash = card.optString("hash", card.optString("id", ""));
        JSONObject have = kept(hash);
        if (have != null) {
            open(have);
            return;
        }
        String icon = card.optString("icon", "");
        Behind.keep(root, activity.getFilesDir());
        showLaunch(card.optString("name"), icon.isEmpty() ? null : icon, "Opening it from Discover");
        send("home:get:" + hash);
    }

    // ---- what sits over the pages ---------------------------------------

    /** One thing over the pages: a sheet, an alert, the viewer, the tour. */
    static final class Layer {
        View view;
        Runnable onBack;
        Runnable onInsets;
        Runnable onAccount;
        Runnable onClose;
    }

    Layer add(View v) {
        Layer layer = new Layer();
        layer.view = v;
        layers.add(layer);
        over.addView(v, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT));
        return layer;
    }

    void remove(Layer layer) {
        layers.remove(layer);
        over.removeView(layer.view);
        if (layer.onClose != null) {
            layer.onClose.run();
        }
    }

    /** Close with the layer's own way out, if it has one. */
    void close(Layer layer) {
        if (layer == null || !layers.contains(layer)) {
            return;
        }
        Object leave = layer.view.getTag();
        if (leave instanceof Runnable) {
            ((Runnable) leave).run();
        } else {
            remove(layer);
        }
    }

    boolean hasLayers() {
        return !layers.isEmpty();
    }

    /**
     * A sheet from the bottom, Krate's surface with a grab handle: it rises
     * on Studio's curve, and a tap above it, a drag down or back closes it.
     */
    Layer sheet(final View content) {
        final FrameLayout wrap = new FrameLayout(activity);
        final View scrim = new View(activity);
        scrim.setBackgroundColor(Ui.scrim());
        wrap.addView(scrim, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT));
        final LinearLayout panel = Ui.column(activity);
        android.graphics.drawable.GradientDrawable shape = new android.graphics.drawable.GradientDrawable();
        shape.setColor(Ui.surface());
        float r = Ui.dp(28);
        shape.setCornerRadii(new float[] {r, r, r, r, 0, 0, 0, 0});
        panel.setBackground(shape);
        panel.setElevation(Ui.dp(16));
        panel.setClickable(true);
        View grab = new View(activity);
        grab.setBackground(Ui.round(Ui.lineStrong(), 3));
        LinearLayout.LayoutParams gp = new LinearLayout.LayoutParams(Ui.dp(36), Ui.dp(5));
        gp.gravity = Gravity.CENTER_HORIZONTAL;
        gp.topMargin = Ui.dp(10);
        gp.bottomMargin = Ui.dp(6);
        panel.addView(grab, gp);
        panel.addView(content, Ui.fill());
        final FrameLayout.LayoutParams pp = new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM);
        int most = Ui.dp(640);
        if (width() > most + Ui.dp(32)) {
            pp.width = most;
            pp.gravity = Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL;
        }
        wrap.addView(panel, pp);
        final Layer layer = add(wrap);
        layer.onInsets = () -> {
            panel.setPadding(insetLeft, 0, insetRight, Math.max(insetBottom, ime) + Ui.dp(12));
            pp.topMargin = insetTop + Ui.dp(24);
            panel.setLayoutParams(pp);
        };
        layer.onInsets.run();
        final Runnable leave = () -> {
            if (!layers.contains(layer)) {
                return;
            }
            View focus = wrap.findFocus();
            if (focus != null) {
                android.view.inputmethod.InputMethodManager im =
                        (android.view.inputmethod.InputMethodManager) activity.getSystemService(
                                android.content.Context.INPUT_METHOD_SERVICE);
                im.hideSoftInputFromWindow(focus.getWindowToken(), 0);
            }
            layers.remove(layer);
            if (Ui.still(activity)) {
                over.removeView(wrap);
            } else {
                scrim.animate().alpha(0f).setDuration(220).start();
                panel.animate().translationY(panel.getHeight() + Ui.dp(24)).setDuration(240)
                        .setInterpolator(Ui.io()).withEndAction(() -> over.removeView(wrap)).start();
            }
            if (layer.onClose != null) {
                layer.onClose.run();
            }
        };
        wrap.setTag(leave);
        scrim.setOnClickListener(v -> leave.run());
        // A drag down on the sheet's top closes it.
        grabToClose(panel, leave);
        if (!Ui.still(activity)) {
            scrim.setAlpha(0f);
            scrim.animate().alpha(1f).setDuration(280).start();
            panel.setTranslationY(height());
            panel.post(() -> {
                panel.setTranslationY(panel.getHeight());
                panel.animate().translationY(0).setDuration(420).setInterpolator(Ui.rise()).start();
            });
        }
        return layer;
    }

    @android.annotation.SuppressLint("ClickableViewAccessibility")
    private void grabToClose(final View panel, final Runnable leave) {
        final float[] from = new float[2];
        panel.setOnTouchListener((v, e) -> {
            switch (e.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    from[0] = e.getRawY();
                    from[1] = e.getY() < Ui.dp(44) ? 1 : 0;
                    return from[1] == 1;
                case MotionEvent.ACTION_MOVE:
                    if (from[1] == 1) {
                        panel.setTranslationY(Math.max(0, e.getRawY() - from[0]));
                    }
                    return from[1] == 1;
                case MotionEvent.ACTION_UP:
                case MotionEvent.ACTION_CANCEL:
                    if (from[1] == 1) {
                        if (panel.getTranslationY() > Ui.dp(90)) {
                            leave.run();
                        } else {
                            panel.animate().translationY(0).setDuration(260)
                                    .setInterpolator(Ui.spring()).start();
                        }
                        from[1] = 0;
                        return true;
                    }
                    return false;
                default:
                    return false;
            }
        });
    }

    /** Close the top layer, if it is `layer`. */
    void leave(Layer layer) {
        close(layer);
    }

    /**
     * An alert, Krate's card in the middle: a title, plain words and up to
     * two pills. `then` runs for the main button; Cancel just closes.
     */
    Layer alert(String title, String words, String cancel, String go, boolean danger, final Runnable then) {
        final FrameLayout wrap = new FrameLayout(activity);
        final View scrim = new View(activity);
        scrim.setBackgroundColor(Ui.scrim());
        wrap.addView(scrim, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT));
        final LinearLayout card = Ui.column(activity);
        card.setBackground(Ui.round(Ui.surface(), 24));
        card.setElevation(Ui.dp(20));
        card.setPadding(Ui.dp(22), Ui.dp(22), Ui.dp(22), Ui.dp(18));
        card.setClickable(true);
        TextView t = Ui.title3(activity, title);
        t.setAccessibilityHeading(true);
        card.addView(t);
        if (words != null && !words.isEmpty()) {
            TextView w = Ui.sub(activity, words);
            w.setLineSpacing(0, 1.35f);
            w.setPadding(0, Ui.dp(8), 0, 0);
            card.addView(w);
        }
        LinearLayout buttons = Ui.row(activity);
        buttons.setPadding(0, Ui.dp(20), 0, 0);
        final Layer layer = new Layer();
        final Runnable leave = () -> {
            if (!layers.contains(layer)) {
                return;
            }
            layers.remove(layer);
            if (Ui.still(activity)) {
                over.removeView(wrap);
            } else {
                scrim.animate().alpha(0f).setDuration(180).start();
                card.animate().alpha(0f).scaleX(0.97f).scaleY(0.97f).setDuration(180)
                        .withEndAction(() -> over.removeView(wrap)).start();
            }
            if (layer.onClose != null) {
                layer.onClose.run();
            }
        };
        if (cancel != null) {
            TextView no = Ui.outlinePill(activity, cancel, v -> leave.run());
            buttons.addView(no, Ui.margins(Ui.weight(), 0, 0, Ui.dp(10), 0));
        }
        TextView yes = Ui.darkPill(activity, go, v -> {
            leave.run();
            if (then != null) {
                then.run();
            }
        });
        if (danger) {
            yes.setBackground(Ui.pressable(Ui.round(Ui.danger(), Ui.BUTTON / 2), Ui.BUTTON / 2));
            yes.setTextColor(0xffffffff);
        }
        buttons.addView(yes, Ui.weight());
        card.addView(buttons, Ui.fill());
        FrameLayout.LayoutParams cp = new FrameLayout.LayoutParams(
                Math.min(width() - Ui.dp(48), Ui.dp(400)), ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.CENTER);
        wrap.addView(card, cp);
        layer.view = wrap;
        layers.add(layer);
        over.addView(wrap, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT));
        wrap.setTag(leave);
        layer.onBack = leave;
        // A notice must be read: only the button closes it. A question closes on a tap outside.
        if (cancel != null) {
            scrim.setOnClickListener(v -> leave.run());
        }
        if (!Ui.still(activity)) {
            scrim.setAlpha(0f);
            scrim.animate().alpha(1f).setDuration(220).start();
            // krSheetIn: up from 10 and .98, 0.4 s.
            card.setAlpha(0f);
            card.setTranslationY(Ui.dp(10));
            card.setScaleX(0.98f);
            card.setScaleY(0.98f);
            card.animate().alpha(1f).translationY(0).scaleX(1f).scaleY(1f).setDuration(400)
                    .setInterpolator(Ui.ease()).start();
        }
        yes.post(() -> yes.sendAccessibilityEvent(android.view.accessibility.AccessibilityEvent.TYPE_VIEW_FOCUSED));
        return layer;
    }

    /** A short word over the tab bar that goes by itself. */
    void toast(String words) {
        final TextView t = Ui.text(activity, words, 14.5f, 500, Ui.btnInk());
        t.setBackground(Ui.round(Ui.btn(), 22));
        t.setPadding(Ui.dp(18), Ui.dp(12), Ui.dp(18), Ui.dp(12));
        t.setElevation(Ui.dp(8));
        t.setGravity(Gravity.CENTER);
        FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL);
        lp.bottomMargin = navHeight() + Ui.dp(14);
        root.addView(t, lp);
        t.announceForAccessibility(words);
        if (!Ui.still(activity)) {
            t.setAlpha(0f);
            t.setTranslationY(Ui.dp(14));
            t.animate().alpha(1f).translationY(0).setDuration(320).setInterpolator(Ui.rise()).start();
        }
        MAIN.postDelayed(() -> t.animate().alpha(0f).translationY(Ui.dp(8)).setDuration(220)
                .withEndAction(() -> root.removeView(t)).start(), 2200);
    }

    // ---- opening an app -------------------------------------------------

    /** Krate's opening over home while the player gets the app ready. */
    private final class Launch {
        final FrameLayout view;
        final StackMark mark;
        final long since = System.currentTimeMillis();

        Launch(String name, String icon, String line) {
            view = new FrameLayout(activity);
            view.setBackgroundColor(Ui.bg());
            view.setClickable(true);
            LinearLayout col = Ui.column(activity);
            col.setGravity(Gravity.CENTER_HORIZONTAL);
            mark = new StackMark(activity, 76);
            col.addView(mark, new LinearLayout.LayoutParams(Ui.dp(76), Ui.dp(76)));
            TextView n = Ui.title3(activity, name == null || name.isEmpty() ? "Opening" : name);
            n.setGravity(Gravity.CENTER);
            n.setPadding(0, Ui.dp(22), 0, 0);
            col.addView(n);
            TextView s = Ui.sub(activity, line == null ? "Opening" : line);
            s.setGravity(Gravity.CENTER);
            s.setPadding(0, Ui.dp(6), 0, 0);
            col.addView(s);
            col.setPadding(Ui.dp(32), 0, Ui.dp(32), 0);
            view.addView(col, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.CENTER));
            root.addView(view, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT));
            if (!Ui.still(activity)) {
                view.setAlpha(0f);
                view.animate().alpha(1f).setDuration(200).setInterpolator(Ui.ease()).start();
                Ui.rise(n, 8, 500, 260);
                Ui.rise(s, 8, 500, 340);
            }
            mark.stackIn();
            mark.breathe();
            view.setContentDescription("Opening " + name);
        }
    }

    void showLaunch(String name, String icon, String line) {
        dropLaunch();
        launch = new Launch(name, icon, line);
    }

    /** Home is back: no opening over it. */
    void dropLaunch() {
        if (launch != null) {
            final View v = launch.view;
            launch = null;
            v.animate().alpha(0f).setDuration(200).withEndAction(() -> root.removeView(v)).start();
        }
    }

    /** The app opens: home goes once the mark has landed. */
    private void takeDown() {
        if (dialog == null || !dialog.isShowing()) {
            return;
        }
        long wait = 0;
        if (launch != null) {
            wait = Math.max(0, 1050 - (System.currentTimeMillis() - launch.since));
        }
        MAIN.postDelayed(() -> {
            if (dialog == null || !dialog.isShowing() || !hiding) {
                return;
            }
            Runnable gone = () -> {
                if (!hiding) {
                    root.setAlpha(1f);
                    return;
                }
                synchronized (Home.class) {
                    if (noticeAnswer == -1) {
                        noticeAnswer = 0;
                    }
                }
                dialog.hide();
                root.setAlpha(1f);
                if (launch != null) {
                    root.removeView(launch.view);
                    launch = null;
                }
            };
            if (Ui.still(activity)) {
                gone.run();
            } else {
                root.animate().alpha(0f).setDuration(220).setInterpolator(Ui.ease()).withEndAction(gone).start();
            }
        }, wait);
    }

    /** Animate a number from 0 to 1 over `ms`, calling `each`. */
    static ValueAnimator tween(long ms, ValueAnimator.AnimatorUpdateListener each) {
        ValueAnimator a = ValueAnimator.ofFloat(0f, 1f);
        a.setDuration(ms);
        a.addUpdateListener(each);
        a.start();
        return a;
    }

    static Handler main() {
        return MAIN;
    }
}
