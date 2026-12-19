package io.cloudwalkerlabs.kale.packaging.fixture;

import android.content.Context;
import android.util.Log;
import android.widget.Button;

public final class ProbeView extends Button {
    private int clicks;

    public ProbeView(Context context) {
        super(context);
        updateTitle();
        setOnClickListener(view -> {
            clicks++;
            updateTitle();
        });
    }

    private void updateTitle() {
        int value = nativeValue(clicks);
        String title = getContext().getString(R.string.kale_packaging_probe_count, value);
        setText(title);
        Log.i("KalePackagingProbe", title);
    }

    private static native int nativeValue(int clicks);
}
