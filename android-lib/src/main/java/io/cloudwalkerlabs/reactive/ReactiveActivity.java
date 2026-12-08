package io.cloudwalkerlabs.reactive;

import android.content.pm.ActivityInfo;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.os.Bundle;
import androidx.activity.ComponentActivity;
import androidx.activity.OnBackPressedCallback;

/**
 * Hosts a Rust component tree. The native library is named by the activity's
 * {@code io.cloudwalkerlabs.reactive.lib_name} meta-data, like {@code android.app.NativeActivity}:
 *
 * <pre>{@code
 * <activity android:name="io.cloudwalkerlabs.reactive.ReactiveActivity" android:exported="true">
 *     <meta-data android:name="io.cloudwalkerlabs.reactive.lib_name" android:value="my_app" />
 * </activity>
 * }</pre>
 *
 * The library declares its entry point with {@code ui_core::android_main!}.
 */
public class ReactiveActivity extends ComponentActivity {
    public static final String META_LIB_NAME = "io.cloudwalkerlabs.reactive.lib_name";
    private static final int ACTIVE = 0;
    private static final int INACTIVE = 1;
    private static final int BACKGROUND = 2;

    private long nativeHandle;
    private final OnBackPressedCallback backCallback = new OnBackPressedCallback(false) {
        @Override
        public void handleOnBackPressed() {
            long handle = nativeHandle;
            if (handle != 0 && nativeOnBack(handle)) {
                return;
            }
            setEnabled(false);
            try {
                getOnBackPressedDispatcher().onBackPressed();
            } finally {
                setEnabled(nativeHandle != 0 && handle == nativeHandle);
            }
        }
    };

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getOnBackPressedDispatcher().addCallback(this, backCallback);
        System.loadLibrary(libraryName());
        nativeHandle = nativeCreate();
    }

    @Override
    protected void onStart() {
        super.onStart();
        if (nativeHandle != 0) {
            nativeLifecycle(nativeHandle, INACTIVE);
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (nativeHandle != 0) {
            nativeLifecycle(nativeHandle, ACTIVE);
        }
    }

    @Override
    protected void onPause() {
        if (nativeHandle != 0) {
            nativeLifecycle(nativeHandle, INACTIVE);
        }
        super.onPause();
    }

    @Override
    protected void onStop() {
        if (nativeHandle != 0) {
            nativeLifecycle(nativeHandle, BACKGROUND);
        }
        super.onStop();
    }

    private void enableReactiveBackHandler() {
        backCallback.setEnabled(true);
    }

    @Override
    public void onConfigurationChanged(Configuration configuration) {
        super.onConfigurationChanged(configuration);
        if (nativeHandle != 0) {
            nativeThemeChanged(nativeHandle, configuration.uiMode);
        }
    }

    @Override
    protected void onDestroy() {
        long handle = nativeHandle;
        nativeHandle = 0;
        if (handle != 0) {
            nativeDestroy(handle);
        }
        super.onDestroy();
    }

    private String libraryName() {
        try {
            ActivityInfo info = getPackageManager()
                    .getActivityInfo(getComponentName(), PackageManager.GET_META_DATA);
            String name = info.metaData != null ? info.metaData.getString(META_LIB_NAME) : null;
            if (name == null) {
                throw new IllegalStateException("Missing <meta-data android:name=\"" + META_LIB_NAME + "\">");
            }
            return name;
        } catch (PackageManager.NameNotFoundException e) {
            throw new IllegalStateException(e);
        }
    }

    private native long nativeCreate();

    private native void nativeDestroy(long handle);

    private native void nativeLifecycle(long handle, int state);

    private native boolean nativeOnBack(long handle);

    private native void nativeThemeChanged(long handle, int uiMode);
}
