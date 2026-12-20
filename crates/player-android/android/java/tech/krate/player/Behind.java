package tech.krate.player;

import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.util.Log;
import android.view.View;
import java.io.File;
import java.io.FileOutputStream;

/**
 * The screen the person came from, small and blurred, for Krate's
 * permission sheet to sit over (F-314). An app opened from the home used to
 * reach the sheet with nothing behind it, so the sheet washed a colour
 * picked from the app's name. Now the home leaves `wall/behind.rgba` as the
 * Rust side does after a Restart (adapter-android behind.rs): an 8-byte
 * header of width and height, little-endian, then RGBA, a third of its
 * size in points, three box passes of radius 4.
 */
final class Behind {
    private Behind() {}

    /** Keep a picture of `root` as it is now, written off the UI thread. */
    static void keep(View root, File dataRoot) {
        int w0 = root.getWidth();
        int h0 = root.getHeight();
        if (w0 <= 0 || h0 <= 0 || dataRoot == null) {
            return;
        }
        float factor = Math.max(1f, root.getResources().getDisplayMetrics().density) * 3f;
        final int w = Math.max(1, Math.round(w0 / factor));
        final int h = Math.max(1, Math.round(h0 / factor));
        final Bitmap small;
        try {
            small = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
            Canvas cv = new Canvas(small);
            cv.drawColor(Ui.bg());
            cv.scale(w / (float) w0, h / (float) h0);
            root.draw(cv);
        } catch (RuntimeException e) {
            Log.i(KrateActivity.TAG, "behind: " + e);
            return;
        }
        final File out = new File(new File(dataRoot, "wall"), "behind.rgba");
        Backdrop.WORK.execute(() -> {
            int[] px = new int[w * h];
            small.getPixels(px, 0, w, 0, 0, w, h);
            small.recycle();
            for (int pass = 0; pass < 3; pass++) {
                px = Backdrop.boxRows(px, w, h, 4);
                px = Backdrop.boxCols(px, w, h, 4);
            }
            byte[] bytes = new byte[8 + w * h * 4];
            le(bytes, 0, w);
            le(bytes, 4, h);
            for (int i = 0; i < px.length; i++) {
                int p = px[i];
                int at = 8 + i * 4;
                bytes[at] = (byte) (p >> 16);
                bytes[at + 1] = (byte) (p >> 8);
                bytes[at + 2] = (byte) p;
                bytes[at + 3] = (byte) 0xff;
            }
            File dir = out.getParentFile();
            File part = new File(dir, "behind.part");
            try {
                if (dir != null) {
                    dir.mkdirs();
                }
                FileOutputStream f = new FileOutputStream(part);
                try {
                    f.write(bytes);
                } finally {
                    f.close();
                }
                if (!part.renameTo(out)) {
                    part.delete();
                }
            } catch (Exception e) {
                Log.i(KrateActivity.TAG, "behind: " + e);
            }
        });
    }

    private static void le(byte[] b, int at, int v) {
        b[at] = (byte) v;
        b[at + 1] = (byte) (v >> 8);
        b[at + 2] = (byte) (v >> 16);
        b[at + 3] = (byte) (v >> 24);
    }
}
