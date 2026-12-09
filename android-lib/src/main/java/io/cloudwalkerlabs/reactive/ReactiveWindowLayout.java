package io.cloudwalkerlabs.reactive;

import android.app.Activity;
import android.content.Context;
import android.widget.FrameLayout;
import androidx.core.graphics.Insets;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;

/** Hosts a window or page and reports the system insets at its viewport. */
public final class ReactiveWindowLayout extends FrameLayout {
    private long handle;
    private boolean edgeToEdge;
    private boolean windowHost;
    private boolean connected;
    private WindowInsetsCompat windowInsets;
    private final int[] location = new int[2];
    private final int[] rootLocation = new int[2];
    private final android.view.ViewTreeObserver.OnGlobalLayoutListener layoutListener =
            this::updatePageInsets;

    public ReactiveWindowLayout(Context context) {
        super(context);
    }

    public void connect(long handle, boolean edgeToEdge) {
        WindowCompat.setDecorFitsSystemWindows(((Activity) getContext()).getWindow(), false);
        windowHost = true;
        connectPage(handle, edgeToEdge);
    }

    public void connectPage(long handle, boolean edgeToEdge) {
        this.handle = handle;
        this.edgeToEdge = edgeToEdge;
        connected = true;
        ViewCompat.setOnApplyWindowInsetsListener(this, (view, insets) -> {
            windowInsets = insets;
            if (windowHost) {
                applyInsets(insets);
            } else {
                updatePageInsets();
            }
            return insets;
        });
    }

    private void updatePageInsets() {
        if (windowInsets == null || !isShown() || getWidth() == 0 || getHeight() == 0) {
            return;
        }
        // Insets are delivered in window coordinates. Clip them to this
        // viewport, which can be offset by a parent or by the tab bar.
        android.view.View root = getRootView();
        root.getLocationInWindow(rootLocation);
        getLocationInWindow(location);
        int left = location[0] - rootLocation[0];
        int top = location[1] - rootLocation[1];
        applyInsets(windowInsets.inset(Math.max(0, left), Math.max(0, top),
                Math.max(0, root.getWidth() - left - getWidth()),
                Math.max(0, root.getHeight() - top - getHeight())));
    }

    private void applyInsets(WindowInsetsCompat insets) {
        Insets safe = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() | WindowInsetsCompat.Type.displayCutout());
        Insets ime = insets.getInsets(WindowInsetsCompat.Type.ime());
        if (!edgeToEdge && (getPaddingLeft() != safe.left || getPaddingTop() != safe.top
                || getPaddingRight() != safe.right || getPaddingBottom() != safe.bottom)) {
            setPadding(safe.left, safe.top, safe.right, safe.bottom);
        }
        if (handle != 0) {
            nativeInsets(handle, safe.left, safe.top, safe.right, safe.bottom,
                    ime.left, ime.top, ime.right, ime.bottom);
        }
    }

    @Override
    protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        if (connected && !windowHost) {
            getViewTreeObserver().addOnGlobalLayoutListener(layoutListener);
        }
        ViewCompat.requestApplyInsets(this);
    }

    @Override
    protected void onDetachedFromWindow() {
        getViewTreeObserver().removeOnGlobalLayoutListener(layoutListener);
        windowInsets = null;
        super.onDetachedFromWindow();
    }

    public void disconnect() {
        handle = 0;
        connected = false;
        getViewTreeObserver().removeOnGlobalLayoutListener(layoutListener);
        ViewCompat.setOnApplyWindowInsetsListener(this, null);
    }

    private static native void nativeInsets(long handle, int safeLeft, int safeTop,
            int safeRight, int safeBottom, int imeLeft, int imeTop, int imeRight, int imeBottom);
}
