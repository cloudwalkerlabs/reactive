package io.cloudwalkerlabs.reactive;

import android.app.Activity;
import android.app.AlertDialog;
import android.app.Dialog;
import android.os.Build;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.accessibility.AccessibilityNodeInfo;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.PopupMenu;
import android.widget.ScrollView;
import android.widget.TextView;
import java.util.Locale;

/** Native Android dialog, bottom-sheet, and context-menu helpers for ui-core. */
public final class ReactiveDialogs {
    private ReactiveDialogs() {}

    public static AlertDialog showAlert(
            Activity activity,
            String title,
            String message,
            String[] labels,
            int[] roles,
            NativeCallback[] callbacks,
            NativeCallback onDismiss) {
        AlertDialog.Builder builder = new AlertDialog.Builder(activity)
                .setTitle(title);

        if (labels.length <= 3) {
            builder.setMessage(message);
            boolean positiveUsed = false;
            boolean negativeUsed = false;
            boolean neutralUsed = false;
            for (int i = 0; i < labels.length; i++) {
                final int index = i;
                int role = roles[i];
                if (role == 1 && !negativeUsed) {
                    negativeUsed = true;
                    builder.setNegativeButton(labels[i], (d, which) -> callbacks[index].invoke());
                } else if (!positiveUsed) {
                    positiveUsed = true;
                    builder.setPositiveButton(labels[i], (d, which) -> callbacks[index].invoke());
                } else if (!negativeUsed) {
                    negativeUsed = true;
                    builder.setNegativeButton(labels[i], (d, which) -> callbacks[index].invoke());
                } else if (!neutralUsed) {
                    neutralUsed = true;
                    builder.setNeutralButton(labels[i], (d, which) -> callbacks[index].invoke());
                }
            }
            AlertDialog dialog = builder.create();
            dialog.setOnDismissListener(d -> onDismiss.invoke());
            dialog.show();
            return dialog;
        }

        // Android's AlertDialog hides setItems when setMessage is also set.
        // Render both message and action buttons in a scrollable content view.
        float density = activity.getResources().getDisplayMetrics().density;
        int padH = Math.round(24 * density);
        int padV = Math.round(12 * density);
        int gap = Math.round(8 * density);
        LinearLayout container = new LinearLayout(activity);
        container.setOrientation(LinearLayout.VERTICAL);
        container.setPadding(padH, padV, padH, padV);
        if (message != null && !message.isEmpty()) {
            TextView msgView = new TextView(activity);
            msgView.setText(message);
            LinearLayout.LayoutParams msgLp = new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT);
            msgLp.bottomMargin = gap;
            container.addView(msgView, msgLp);
        }
        ScrollView scroll = new ScrollView(activity);
        scroll.addView(container);
        builder.setView(scroll);
        AlertDialog dialog = builder.create();
        for (int i = 0; i < labels.length; i++) {
            final int index = i;
            Button button = new Button(activity);
            button.setText(labels[i]);
            button.setOnClickListener(v -> {
                callbacks[index].invoke();
                dialog.dismiss();
            });
            LinearLayout.LayoutParams btnLp = new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT);
            btnLp.topMargin = gap;
            container.addView(button, btnLp);
        }
        dialog.setOnDismissListener(d -> onDismiss.invoke());
        dialog.show();
        return dialog;
    }

    public static Dialog showSheet(Activity activity, View content, NativeCallback onDismiss) {
        Dialog dialog = new Dialog(activity);
        dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
        dialog.setContentView(content);
        dialog.setCancelable(true);
        dialog.setCanceledOnTouchOutside(true);
        Window window = dialog.getWindow();
        if (window != null) {
            window.setGravity(Gravity.BOTTOM);
            window.setLayout(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT);
        }
        dialog.setOnDismissListener(d -> onDismiss.invoke());
        dialog.show();
        return dialog;
    }

    public static void attachContextMenu(
            View view,
            String[] labels,
            NativeCallback[] callbacks) {
        view.setLongClickable(true);
        view.setOnLongClickListener(v -> {
            PopupMenu popup = new PopupMenu(v.getContext(), v);
            for (int i = 0; i < labels.length; i++) {
                popup.getMenu().add(0, i, i, labels[i]);
            }
            popup.setOnMenuItemClickListener(item -> {
                int id = item.getItemId();
                if (id >= 0 && id < callbacks.length) {
                    callbacks[id].invoke();
                }
                return true;
            });
            popup.show();
            return true;
        });
    }

    public static void applyAccessibility(
            View view,
            String label,
            String hint,
            int role,
            boolean hidden) {
        view.setContentDescription(label);
        view.setImportantForAccessibility(hidden
                ? View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
                : View.IMPORTANT_FOR_ACCESSIBILITY_AUTO);
        if (hint == null && role < 0) {
            view.setAccessibilityDelegate(null);
            return;
        }
        view.setAccessibilityDelegate(new View.AccessibilityDelegate() {
            @Override
            public void onInitializeAccessibilityNodeInfo(View host, AccessibilityNodeInfo info) {
                super.onInitializeAccessibilityNodeInfo(host, info);
                if (hint != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    info.setHintText(hint);
                }
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                    info.setHeading(role == 1);
                }
                if (role == 0) {
                    info.setClassName("android.widget.Button");
                } else if (role == 2) {
                    info.setClassName("android.widget.ImageView");
                } else if (role == 4) {
                    info.setClassName("android.widget.TextView");
                } else if (role == 5) {
                    info.setClassName("android.widget.EditText");
                }
            }
        });
    }

    public static String currentLocale() {
        return Locale.getDefault().toLanguageTag();
    }

    public static boolean isRtl(Activity activity) {
        return activity.getResources().getConfiguration().getLayoutDirection()
                == View.LAYOUT_DIRECTION_RTL;
    }
}
