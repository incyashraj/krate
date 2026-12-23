package tech.krate.player;

import android.content.Context;
import android.content.SharedPreferences;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.util.LruCache;
import android.widget.ImageView;

import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.net.URLEncoder;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * The hub, from Krate's home on Android: its phone routes as JSON
 * (cloud/worker/src/phone-store.js -- /phone/store, /phone/search,
 * /phone/app/<id>, /phone/maker/<id>, /phone/apps), the account's own routes
 * with the sign-in kept in Krate's private files, and pictures, fetched once,
 * decoded off the main thread at the size they are drawn and kept for the
 * session (and on disk, so a second start shows them at once).
 */
final class Net {
    private Net() {}

    static final String HUB = "https://hub.krate.tech";
    static String AGENT = "Krate/0.6 (Android)";
    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static final ExecutorService WORK = Executors.newFixedThreadPool(4);
    private static final ExecutorService PICS = Executors.newFixedThreadPool(4);

    static Context app;
    static SharedPreferences prefs;

    static void init(Context context) {
        if (app == null) {
            app = context.getApplicationContext();
            prefs = app.getSharedPreferences("krate-home", Context.MODE_PRIVATE);
            try {
                AGENT = "Krate/" + app.getPackageManager()
                        .getPackageInfo(app.getPackageName(), 0).versionName + " (Android)";
            } catch (Exception e) {
                AGENT = "Krate (Android)";
            }
        }
    }

    /** The hub; Testing options in General can point it at another one. */
    static String hub() {
        String h = prefs == null ? null : prefs.getString("hub", null);
        return h == null || h.isEmpty() ? HUB : h;
    }

    /** The phone's age setting, for every store route. */
    static String age() {
        return prefs == null ? "18+" : prefs.getString("age", "18+");
    }

    static String enc(String s) {
        try {
            return URLEncoder.encode(s, "UTF-8").replace("+", "%20");
        } catch (Exception e) {
            return s;
        }
    }

    interface Done {
        /** `code` 0 means the hub was out of reach; `body` is {} then. */
        void done(int code, JSONObject body);
    }

    /** One JSON answer, off the main thread, told on it. */
    static void json(final String method, final String path, final JSONObject send,
            final boolean signed, final Done done) {
        json(method, path, send, signed, null, 15000, 20000, done);
    }

    /** The same, waiting at most `waitMs` to connect and as long to hear back. */
    static void json(final String method, final String path, final JSONObject send,
            final boolean signed, final int waitMs, final Done done) {
        json(method, path, send, signed, null, waitMs, waitMs, done);
    }

    /**
     * Signed with `bearer` rather than the sign-in kept now: for a sign-in
     * this phone has just replaced, which only its own token can end
     * (K-1560).
     */
    static void jsonAs(final String method, final String path, final String bearer,
            final int waitMs, final Done done) {
        json(method, path, null, false, bearer, waitMs, waitMs, done);
    }

    private static void json(final String method, final String path, final JSONObject send,
            final boolean signed, final int connectMs, final int readMs, final Done done) {
        json(method, path, send, signed, null, connectMs, readMs, done);
    }

    private static void json(final String method, final String path, final JSONObject send,
            final boolean signed, final String bearer, final int connectMs, final int readMs,
            final Done done) {
        WORK.execute(() -> {
            int code = 0;
            JSONObject out = new JSONObject();
            try {
                URL url = new URL(path.startsWith("http") ? path : hub() + path);
                HttpURLConnection c = (HttpURLConnection) url.openConnection();
                c.setConnectTimeout(connectMs);
                c.setReadTimeout(readMs);
                c.setRequestMethod(method);
                c.setRequestProperty("user-agent", AGENT);
                c.setRequestProperty("accept", "application/json");
                String token = bearer != null ? bearer : signed ? Account.token() : null;
                if (token != null) {
                    c.setRequestProperty("authorization", "Bearer " + token);
                }
                if (send != null) {
                    c.setDoOutput(true);
                    c.setRequestProperty("content-type", "application/json");
                    byte[] bytes = send.toString().getBytes("UTF-8");
                    try (OutputStream o = c.getOutputStream()) {
                        o.write(bytes);
                    }
                }
                code = c.getResponseCode();
                InputStream in = code >= 400 ? c.getErrorStream() : c.getInputStream();
                String text = in == null ? "" : new String(read(in, 4 << 20), "UTF-8");
                text = text.trim();
                if (text.startsWith("{")) {
                    out = new JSONObject(text);
                } else if (text.startsWith("[")) {
                    out.put("list", new org.json.JSONArray(text));
                } else if (!text.isEmpty() && text.length() < 400 && !text.startsWith("<")) {
                    // Some doors refuse in plain words: those are the message.
                    out.put("message", text);
                }
                c.disconnect();
            } catch (Exception e) {
                Log.i(KrateActivity.TAG, "hub " + path + ": " + e);
                if (code == 0) {
                    out = new JSONObject();
                }
            }
            final int fc = code;
            final JSONObject fo = out;
            MAIN.post(() -> done.done(fc, fo));
        });
    }

    static void get(String path, Done done) {
        json("GET", path, null, false, done);
    }

    /** A store route, asked with the phone's age setting. */
    static void store(String path, Done done) {
        String sep = path.contains("?") ? "&" : "?";
        get(path + sep + "age=" + enc(age().replace("+", "")), done);
    }

    static byte[] read(InputStream in, int most) throws java.io.IOException {
        ByteArrayOutputStream b = new ByteArrayOutputStream();
        byte[] buf = new byte[16384];
        int n;
        while ((n = in.read(buf)) > 0) {
            b.write(buf, 0, n);
            if (b.size() > most) {
                break;
            }
        }
        in.close();
        return b.toByteArray();
    }

    // ---- pictures -------------------------------------------------------

    private static final LruCache<String, Bitmap> CACHE =
            new LruCache<String, Bitmap>((int) Math.min(64L << 20, Runtime.getRuntime().maxMemory() / 6)) {
                @Override
                protected int sizeOf(String key, Bitmap value) {
                    return value.getByteCount();
                }
            };
    private static final HashSet<String> MISSING = new HashSet<>();
    private static final HashMap<String, List<Pic>> ASKED = new HashMap<>();

    interface Pic {
        void got(Bitmap b);
    }

    static Bitmap cached(String url, int side) {
        return CACHE.get(url + "@" + side);
    }

    /** The picture at `url`, at most `side` pixels on its long edge. */
    static void pic(final String url, final int side, final Pic then) {
        if (url == null || url.isEmpty()) {
            return;
        }
        final String key = url + "@" + side;
        Bitmap hit = CACHE.get(key);
        if (hit != null) {
            then.got(hit);
            return;
        }
        synchronized (ASKED) {
            if (MISSING.contains(url)) {
                return;
            }
            List<Pic> waiting = ASKED.get(key);
            if (waiting != null) {
                waiting.add(then);
                return;
            }
            waiting = new ArrayList<>();
            waiting.add(then);
            ASKED.put(key, waiting);
        }
        PICS.execute(() -> {
            Bitmap b = null;
            try {
                byte[] bytes = fromDisk(url);
                if (bytes == null) {
                    HttpURLConnection c = (HttpURLConnection) new URL(url).openConnection();
                    c.setConnectTimeout(15000);
                    c.setReadTimeout(20000);
                    c.setRequestProperty("user-agent", AGENT);
                    if (c.getResponseCode() == 200) {
                        bytes = read(c.getInputStream(), 12 << 20);
                        toDisk(url, bytes);
                    } else {
                        synchronized (ASKED) {
                            MISSING.add(url);
                        }
                    }
                    c.disconnect();
                }
                if (bytes != null) {
                    BitmapFactory.Options o = new BitmapFactory.Options();
                    o.inJustDecodeBounds = true;
                    BitmapFactory.decodeByteArray(bytes, 0, bytes.length, o);
                    int sample = 1;
                    while (Math.max(o.outWidth, o.outHeight) / (sample * 2) >= side) {
                        sample *= 2;
                    }
                    o = new BitmapFactory.Options();
                    o.inSampleSize = sample;
                    b = BitmapFactory.decodeByteArray(bytes, 0, bytes.length, o);
                    if (b != null && Math.max(b.getWidth(), b.getHeight()) > side * 1.3f) {
                        float s = side / (float) Math.max(b.getWidth(), b.getHeight());
                        Bitmap scaled = Bitmap.createScaledBitmap(b,
                                Math.max(1, Math.round(b.getWidth() * s)),
                                Math.max(1, Math.round(b.getHeight() * s)), true);
                        if (scaled != b) {
                            b.recycle();
                        }
                        b = scaled;
                    }
                    if (b != null) {
                        b.prepareToDraw();
                    }
                }
            } catch (Exception e) {
                Log.i(KrateActivity.TAG, "picture " + url + ": " + e);
            }
            final Bitmap got = b;
            final List<Pic> told;
            synchronized (ASKED) {
                told = ASKED.remove(key);
            }
            if (got != null) {
                CACHE.put(key, got);
            }
            MAIN.post(() -> {
                if (got == null || told == null) {
                    return;
                }
                for (Pic p : told) {
                    p.got(got);
                }
            });
        });
    }

    /** Show the picture in `v` unless `v` has been given another one since. */
    static void into(final ImageView v, final String url, int side) {
        v.setTag(url);
        Bitmap hit = cached(url, side);
        if (hit != null) {
            v.setImageBitmap(hit);
            return;
        }
        pic(url, side, b -> {
            if (url.equals(v.getTag())) {
                v.setImageBitmap(b);
                if (!Ui.still(v.getContext())) {
                    v.setAlpha(0f);
                    v.animate().alpha(1f).setDuration(220).start();
                }
            }
        });
    }

    private static File diskFor(String url) {
        if (app == null) {
            return null;
        }
        try {
            MessageDigest md = MessageDigest.getInstance("SHA-1");
            byte[] h = md.digest(url.getBytes("UTF-8"));
            StringBuilder s = new StringBuilder();
            for (byte x : h) {
                s.append(String.format("%02x", x));
            }
            File dir = new File(app.getCacheDir(), "home-pics");
            dir.mkdirs();
            return new File(dir, s.toString());
        } catch (Exception e) {
            return null;
        }
    }

    private static byte[] fromDisk(String url) {
        File f = diskFor(url);
        if (f == null || !f.exists()) {
            return null;
        }
        // A day old is old enough: an app's pictures change with its updates.
        if (System.currentTimeMillis() - f.lastModified() > 24L * 3600 * 1000) {
            return null;
        }
        try (FileInputStream in = new FileInputStream(f)) {
            return read(in, 12 << 20);
        } catch (Exception e) {
            return null;
        }
    }

    private static void toDisk(String url, byte[] bytes) {
        File f = diskFor(url);
        if (f == null || bytes == null) {
            return;
        }
        File part = new File(f.getPath() + ".part");
        try (FileOutputStream out = new FileOutputStream(part)) {
            out.write(bytes);
        } catch (Exception e) {
            return;
        }
        part.renameTo(f);
    }
}
