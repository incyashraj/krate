package tech.krate.player;

import android.graphics.Bitmap;
import android.graphics.Color;
import android.os.Handler;
import android.os.Looper;
import android.util.LruCache;
import android.view.View;
import android.view.ViewGroup;
import android.widget.FrameLayout;
import android.widget.ImageView;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import org.json.JSONObject;

/**
 * The backdrop behind an app's big card: never a fixed colour. The app's
 * own picture, filling the card and heavily blurred, under a wash of its
 * average colour (darker in dark mode, lighter in light). An app with no
 * picture uses its icon the same way; with neither, the theme's neutral
 * surface. Worked out once per picture, off the UI thread, and kept.
 */
final class Backdrop {
    private Backdrop() {}

    /** The blurred picture and the wash laid over it. */
    static final class Made {
        final Bitmap blur;
        final int wash;

        Made(Bitmap blur, int wash) {
            this.blur = blur;
            this.wash = wash;
        }
    }

    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static final ExecutorService WORK = Executors.newSingleThreadExecutor();
    private static final LruCache<String, Made> MADE = new LruCache<>(48);
    /** The long edge the blur is worked at; the card scales it up smoothly. */
    private static final int SMALL = 40;

    /**
     * Put the backdrop for `a` behind everything in `card`. The card shows
     * the neutral surface until the backdrop is ready, then fades it in.
     */
    static void behind(final FrameLayout card, JSONObject a) {
        if (card.getBackground() == null) {
            card.setBackgroundColor(Ui.surface2());
        }
        final ImageView pic = new ImageView(card.getContext());
        pic.setScaleType(ImageView.ScaleType.CENTER_CROP);
        final View wash = new View(card.getContext());
        pic.setVisibility(View.INVISIBLE);
        wash.setVisibility(View.INVISIBLE);
        FrameLayout.LayoutParams fill = new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT);
        card.addView(pic, 0, fill);
        card.addView(wash, 1, new FrameLayout.LayoutParams(fill));
        final String url = source(a);
        if (url == null) {
            return;
        }
        final boolean dark = Ui.dark;
        final String key = url + (dark ? "#dark" : "#light");
        card.setTag(R_KEY, key);
        Made hit = MADE.get(key);
        if (hit != null) {
            show(pic, wash, hit, false);
            return;
        }
        Net.pic(url, 160, b -> WORK.execute(() -> {
            final Made m = make(b, dark);
            if (m == null) {
                return;
            }
            MADE.put(key, m);
            MAIN.post(() -> {
                if (key.equals(card.getTag(R_KEY))) {
                    show(pic, wash, m, !Ui.still(card.getContext()));
                }
            });
        }));
    }

    /** A tag id of our own: no R.java, so a fixed id well out of aapt's range. */
    private static final int R_KEY = 0x7f0b1001;

    /** The first phone picture, else any picture, else the icon, else none. */
    static String source(JSONObject a) {
        JSONObject shot = StorePages.firstShot(a, true);
        if (shot == null) {
            shot = StorePages.firstShot(a, false);
        }
        if (shot != null) {
            return shot.optString("url");
        }
        String hash = StorePages.hash(a);
        return hash.isEmpty() ? null : Net.hub() + "/icon/" + hash;
    }

    private static void show(ImageView pic, View wash, Made m, boolean fade) {
        pic.setImageBitmap(m.blur);
        wash.setBackgroundColor(m.wash);
        pic.setVisibility(View.VISIBLE);
        wash.setVisibility(View.VISIBLE);
        if (fade) {
            pic.setAlpha(0f);
            wash.setAlpha(0f);
            pic.animate().alpha(1f).setDuration(320).start();
            wash.animate().alpha(1f).setDuration(320).start();
        }
    }

    /** Off the UI thread: a small, heavily blurred copy and its wash. */
    static Made make(Bitmap b, boolean dark) {
        if (b == null || b.getWidth() < 1 || b.getHeight() < 1) {
            return null;
        }
        float s = SMALL / (float) Math.max(b.getWidth(), b.getHeight());
        int w = Math.max(4, Math.round(b.getWidth() * s));
        int h = Math.max(4, Math.round(b.getHeight() * s));
        Bitmap small = Bitmap.createScaledBitmap(b, w, h, true);
        int[] px = new int[w * h];
        small.getPixels(px, 0, w, 0, 0, w, h);
        if (small != b) {
            small.recycle();
        }
        long r = 0;
        long g = 0;
        long bl = 0;
        long n = 0;
        for (int p : px) {
            int alpha = p >>> 24;
            if (alpha < 32) {
                continue;
            }
            r += (p >> 16) & 0xff;
            g += (p >> 8) & 0xff;
            bl += p & 0xff;
            n++;
        }
        int avg = n == 0 ? Ui.surface2() : Color.rgb((int) (r / n), (int) (g / n), (int) (bl / n));
        // Three box passes each way come close to a Gaussian: no edges left.
        int radius = Math.max(2, Math.max(w, h) / 8);
        for (int pass = 0; pass < 3; pass++) {
            px = boxRows(px, w, h, radius);
            px = boxCols(px, w, h, radius);
        }
        Bitmap blur = Bitmap.createBitmap(px, w, h, Bitmap.Config.ARGB_8888);
        blur.prepareToDraw();
        return new Made(blur, wash(avg, dark));
    }

    /** The wash: the average colour, pulled toward black or white. */
    static int wash(int avg, boolean dark) {
        float[] hsv = new float[3];
        Color.colorToHSV(avg, hsv);
        if (dark) {
            hsv[2] = Math.min(hsv[2], 0.32f);
            hsv[1] = Math.min(hsv[1], 0.7f);
            return (Color.HSVToColor(hsv) & 0x00ffffff) | (0xb8 << 24);
        }
        hsv[1] = Math.min(hsv[1] * 0.6f, 0.32f);
        hsv[2] = Math.max(hsv[2], 0.97f);
        return (Color.HSVToColor(hsv) & 0x00ffffff) | (0xc4 << 24);
    }

    private static int[] boxRows(int[] src, int w, int h, int rad) {
        int[] out = new int[src.length];
        for (int y = 0; y < h; y++) {
            for (int x = 0; x < w; x++) {
                out[y * w + x] = mean(src, y * w, 1, w, x, rad);
            }
        }
        return out;
    }

    private static int[] boxCols(int[] src, int w, int h, int rad) {
        int[] out = new int[src.length];
        for (int x = 0; x < w; x++) {
            for (int y = 0; y < h; y++) {
                out[y * w + x] = mean(src, x, w, h, y, rad);
            }
        }
        return out;
    }

    /** The mean of a line's pixels within `rad` of `at`, edges held. */
    private static int mean(int[] src, int base, int step, int len, int at, int rad) {
        int a = 0;
        int r = 0;
        int g = 0;
        int b = 0;
        int n = 0;
        for (int i = at - rad; i <= at + rad; i++) {
            int k = Math.max(0, Math.min(len - 1, i));
            int p = src[base + k * step];
            a += p >>> 24;
            r += (p >> 16) & 0xff;
            g += (p >> 8) & 0xff;
            b += p & 0xff;
            n++;
        }
        return ((a / n) << 24) | ((r / n) << 16) | ((g / n) << 8) | (b / n);
    }
}
