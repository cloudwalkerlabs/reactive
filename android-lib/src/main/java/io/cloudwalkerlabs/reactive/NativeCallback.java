package io.cloudwalkerlabs.reactive;

import android.view.View;
import android.widget.CompoundButton;
import android.widget.SeekBar;

/**
 * Forwards listener events to a Rust closure: clicks, and changes the user
 * makes to a SeekBar (the closure reads the new progress from the view).
 */
public final class NativeCallback implements View.OnClickListener, SeekBar.OnSeekBarChangeListener,
        CompoundButton.OnCheckedChangeListener {
    private long handle;

    private NativeCallback(long handle) {
        this.handle = handle;
    }

    @Override
    public void onClick(View view) {
        invoke();
    }

    @Override
    public void onCheckedChanged(CompoundButton button, boolean checked) {
        invoke();
    }

    @Override
    public void onProgressChanged(SeekBar seekBar, int progress, boolean fromUser) {
        if (fromUser) {
            invoke();
        }
    }

    @Override
    public void onStartTrackingTouch(SeekBar seekBar) {}

    @Override
    public void onStopTrackingTouch(SeekBar seekBar) {}

    void invoke() {
        if (handle != 0) {
            nativeInvoke(handle);
        }
    }

    /** Frees the Rust closure; later events are ignored. */
    public void release() {
        long h = handle;
        handle = 0;
        if (h != 0) {
            nativeRelease(h);
        }
    }

    private static native void nativeInvoke(long handle);

    private static native void nativeRelease(long handle);
}
