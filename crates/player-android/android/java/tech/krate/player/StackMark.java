package tech.krate.player;

import android.animation.ValueAnimator;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.view.View;

/**
 * Krate's mark: three isometric layers, as Studio draws its crate
 * (.iso.stack) and the iPhone's StackMark. stackIn() drops the layers into
 * place one after another -- the opening an app plays while it starts --
 * and breathe() parts them gently for as long as something still loads.
 */
final class StackMark extends View {
    private static final int TOP = 0xff5b9dff;
    private static final int LEFT = 0xff1f74f0;
    private static final int RIGHT = 0xff0f59d4;

    private final Paint fill = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint edge = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Path face = new Path();
    /** Each layer's drop (0 in place, 1 high and unseen) and lift. */
    private final float[] drop = {0, 0, 0};
    private final float[] lift = {0, 0, 0};
    private ValueAnimator stacking;
    private ValueAnimator breathing;

    StackMark(Context c, int sideDp) {
        super(c);
        int side = Ui.dp(sideDp);
        setMinimumWidth(side);
        setMinimumHeight(side);
        edge.setStyle(Paint.Style.STROKE);
        edge.setColor(0xf2ffffff);
        edge.setStrokeJoin(Paint.Join.ROUND);
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
    }

    @Override
    protected void onMeasure(int w, int h) {
        int side = getSuggestedMinimumWidth();
        setMeasuredDimension(resolveSize(side, w), resolveSize(side, h));
    }

    @Override
    protected void onDraw(Canvas canvas) {
        float s = Math.min(getWidth(), getHeight());
        float u = s / 100f;
        canvas.save();
        canvas.translate((getWidth() - s) / 2f, (getHeight() - s) / 2f);
        edge.setStrokeWidth(1.4f * u);
        // Bottom first: k = 2, 1, 0.
        for (int k = 2; k >= 0; k--) {
            float alpha = 1f - Math.min(1f, drop[k] * 3f);
            if (alpha <= 0f) {
                continue;
            }
            float y = 6 + k * 15 - drop[k] * 34 + lift[k];
            int a = Math.round(alpha * 255);
            draw(canvas, u, y, new float[] {50, 0, 92, 21, 50, 42, 8, 21}, TOP, a);
            draw(canvas, u, y, new float[] {8, 21, 50, 42, 50, 54, 8, 33}, LEFT, a);
            draw(canvas, u, y, new float[] {50, 42, 92, 21, 92, 33, 50, 54}, RIGHT, a);
        }
        canvas.restore();
    }

    private void draw(Canvas canvas, float u, float y, float[] p, int colour, int alpha) {
        face.reset();
        face.moveTo(p[0] * u, (p[1] + y) * u);
        for (int i = 2; i < p.length; i += 2) {
            face.lineTo(p[i] * u, (p[i + 1] + y) * u);
        }
        face.close();
        fill.setColor(colour);
        fill.setAlpha(alpha);
        edge.setAlpha(Math.round(alpha * 0.95f));
        canvas.drawPath(face, fill);
        canvas.drawPath(face, edge);
    }

    /**
     * .iso.stack .ly -> .on: from 34 above and unseen, each layer drops into
     * place on cubic-bezier(.3, 1.45, .55, 1) over 0.62 s; 120 ms in, then
     * 190 ms between layers.
     */
    void stackIn() {
        stop();
        if (stacking != null) {
            stacking.cancel();
        }
        if (Ui.still(getContext())) {
            drop[0] = drop[1] = drop[2] = 0;
            invalidate();
            return;
        }
        final android.view.animation.PathInterpolator curve =
                new android.view.animation.PathInterpolator(0.3f, 1.45f, 0.55f, 1f);
        final long total = 120 + 2 * 190 + 620;
        // The bottom layer lands first.
        drop[0] = drop[1] = drop[2] = 1;
        invalidate();
        stacking = ValueAnimator.ofFloat(0, total);
        stacking.setDuration(total);
        stacking.setInterpolator(null);
        stacking.addUpdateListener(a -> {
            float t = (float) a.getAnimatedValue();
            for (int order = 0; order < 3; order++) {
                int k = 2 - order;
                float local = (t - 120 - order * 190) / 620f;
                if (local <= 0) {
                    drop[k] = 1;
                } else if (local >= 1) {
                    drop[k] = 0;
                } else {
                    drop[k] = 1 - curve.getInterpolation(local);
                }
            }
            invalidate();
        });
        stacking.start();
    }

    /** krPart: 1.5 s, again and again, the top lifting 6 and the bottom settling 6. */
    void breathe() {
        if (breathing != null || Ui.still(getContext())) {
            return;
        }
        final android.view.animation.PathInterpolator ease = Ui.ease();
        breathing = ValueAnimator.ofFloat(0, 1500);
        breathing.setDuration(1500);
        breathing.setRepeatCount(ValueAnimator.INFINITE);
        breathing.setInterpolator(null);
        breathing.addUpdateListener(a -> {
            float t = (float) a.getAnimatedValue();
            for (int k = 0; k < 3; k++) {
                float local = ((t - k * 70) % 1500 + 1500) % 1500 / 1500f;
                float shape = local < 0.42f ? ease.getInterpolation(local / 0.42f)
                        : 1 - ease.getInterpolation((local - 0.42f) / 0.58f);
                lift[k] = (1 - k) * -6 * shape;
            }
            invalidate();
        });
        breathing.setStartDelay(1120);
        breathing.start();
    }

    void stop() {
        if (breathing != null) {
            breathing.cancel();
            breathing = null;
        }
        lift[0] = lift[1] = lift[2] = 0;
        invalidate();
    }

    @Override
    protected void onDetachedFromWindow() {
        super.onDetachedFromWindow();
        stop();
        if (stacking != null) {
            stacking.cancel();
        }
    }
}
