package tech.krate.player;

import android.annotation.SuppressLint;
import android.content.Context;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.widget.HorizontalScrollView;
import android.widget.LinearLayout;

/**
 * A row that scrolls sideways and comes to rest on an edge: the store's
 * shelves (a column of three apps at a time), the picks (one card a page,
 * the next peeking), an app's pictures and the full-screen viewer. A flick
 * moves one stop on; a slow drag rests on the nearest.
 */
@SuppressLint("ViewConstructor")
final class Snap extends HorizontalScrollView {
    final LinearLayout row;
    private boolean flung;
    private boolean paging;
    interface Moved {
        void at(int index);
    }

    Moved onMove;
    private int lastIndex = -1;

    Snap(Context c, int gapPx, int sidePx) {
        super(c);
        setHorizontalScrollBarEnabled(false);
        setOverScrollMode(OVER_SCROLL_IF_CONTENT_SCROLLS);
        setClipToPadding(false);
        setFillViewport(false);
        row = new LinearLayout(c);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setPadding(sidePx, 0, sidePx, 0);
        row.setClipToPadding(false);
        row.setClipChildren(false);
        this.gap = gapPx;
        addView(row, new ViewGroup.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT));
    }

    private final int gap;

    /** Whole pages: the viewer, where one picture fills the screen. */
    Snap pages() {
        paging = true;
        // Each page as tall as the screen, its picture in the middle.
        setFillViewport(true);
        row.getLayoutParams().height = ViewGroup.LayoutParams.MATCH_PARENT;
        return this;
    }

    void add(View v, int width, int height) {
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(width, height);
        if (row.getChildCount() > 0) {
            p.leftMargin = gap;
        }
        row.addView(v, p);
    }

    private int stop(int i) {
        View v = row.getChildAt(i);
        return v == null ? 0 : v.getLeft() - row.getPaddingLeft();
    }

    int nearest() {
        int x = getScrollX();
        int best = 0;
        int dist = Integer.MAX_VALUE;
        for (int i = 0; i < row.getChildCount(); i++) {
            int d = Math.abs(stop(i) - x);
            if (d < dist) {
                dist = d;
                best = i;
            }
        }
        return best;
    }

    void go(int i, boolean smooth) {
        i = Math.max(0, Math.min(row.getChildCount() - 1, i));
        int x = Math.min(stop(i), Math.max(0, row.getWidth() - getWidth()));
        if (smooth) {
            smoothScrollTo(x, 0);
        } else {
            scrollTo(x, 0);
        }
    }

    @Override
    public void fling(int velocityX) {
        flung = true;
        int now = nearest();
        int x = getScrollX();
        int at = stop(now);
        int next;
        if (velocityX > 0) {
            next = at > x + 2 ? now : now + 1;
        } else {
            next = at < x - 2 ? now : now - 1;
        }
        if (!paging) {
            // A strong flick on a shelf may pass more than one stop.
            int extra = Math.abs(velocityX) / 6000;
            next += velocityX > 0 ? extra : -extra;
        }
        go(next, true);
    }

    @Override
    @SuppressLint("ClickableViewAccessibility")
    public boolean onTouchEvent(MotionEvent e) {
        int action = e.getActionMasked();
        if (action == MotionEvent.ACTION_DOWN) {
            flung = false;
        }
        boolean handled = super.onTouchEvent(e);
        if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) {
            post(() -> {
                if (!flung) {
                    go(nearest(), true);
                }
            });
        }
        return handled;
    }

    @Override
    protected void onScrollChanged(int l, int t, int ol, int ot) {
        super.onScrollChanged(l, t, ol, ot);
        if (onMove != null) {
            int i = nearest();
            if (i != lastIndex) {
                lastIndex = i;
                onMove.at(i);
            }
        }
    }

    /** Keep a sideways drag from scrolling the page under it. */
    @Override
    public boolean onInterceptTouchEvent(MotionEvent e) {
        boolean took = super.onInterceptTouchEvent(e);
        if (took && getParent() != null) {
            getParent().requestDisallowInterceptTouchEvent(true);
        }
        return took;
    }
}
