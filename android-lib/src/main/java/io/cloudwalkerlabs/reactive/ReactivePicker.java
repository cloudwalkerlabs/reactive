package io.cloudwalkerlabs.reactive;

import android.content.Context;
import android.widget.Button;
import android.widget.PopupMenu;

public final class ReactivePicker extends Button {
    private NativeCallback callback;
    private String[] options = new String[0];
    private int selected = -1;

    public ReactivePicker(Context context) {
        super(context);
        setAllCaps(false);
        setOnClickListener(view -> showChoices());
    }

    public void setCallback(NativeCallback callback) {
        this.callback = callback;
    }

    public void setOptions(String[] options) {
        this.options = options;
    }

    public void setSelectedIndex(int index) {
        selected = index >= 0 && index < options.length ? index : -1;
        setText(selected >= 0 ? options[selected] : "Select");
        setEnabled(options.length != 0);
    }

    public int getSelectedIndex() {
        return selected;
    }

    private void showChoices() {
        PopupMenu menu = new PopupMenu(getContext(), this);
        String[] shownOptions = options;
        for (int i = 0; i < shownOptions.length; i++) {
            menu.getMenu().add(0, i, i, shownOptions[i]).setChecked(i == selected);
        }
        menu.getMenu().setGroupCheckable(0, true, true);
        menu.setOnMenuItemClickListener(item -> {
            if (options == shownOptions && callback != null) {
                setSelectedIndex(item.getItemId());
                callback.invoke();
            }
            return true;
        });
        menu.show();
    }
}
