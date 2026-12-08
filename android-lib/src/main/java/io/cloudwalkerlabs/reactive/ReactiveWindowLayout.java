package io.cloudwalkerlabs.reactive;

import android.app.Activity;
import android.content.Context;
import android.widget.FrameLayout;
import androidx.core.graphics.Insets;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;

/** Hosts window content and reports the insets delivered to the activity. */
public final class ReactiveWindowLayout extends FrameLayout {
    private long handle;

    public ReactiveWindowLayout(Context context) {
        super(context);
    }

    public void connect(long handle, boolean edgeToEdge) {
        this.handle = handle;
        WindowCompat.setDecorFitsSystemWindows(((Activity) getContext()).getWindow(), false);
        ViewCompat.setOnApplyWindowInsetsListener(this, (view, insets) -> {
            Insets safe = insets.getInsets(
                    WindowInsetsCompat.Type.systemBars() | WindowInsetsCompat.Type.displayCutout());
            Insets ime = insets.getInsets(WindowInsetsCompat.Type.ime());
            if (!edgeToEdge) {
                setPadding(safe.left, safe.top, safe.right, safe.bottom);
            }
            long current = this.handle;
            if (current != 0) {
                nativeInsets(current, safe.left, safe.top, safe.right, safe.bottom,
                        ime.left, ime.top, ime.right, ime.bottom);
            }
            return insets;
        });
    }

    @Override
    protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        ViewCompat.requestApplyInsets(this);
    }

    public void disconnect() {
        handle = 0;
        ViewCompat.setOnApplyWindowInsetsListener(this, null);
    }

    private static native void nativeInsets(long handle, int safeLeft, int safeTop,
            int safeRight, int safeBottom, int imeLeft, int imeTop, int imeRight, int imeBottom);
}
