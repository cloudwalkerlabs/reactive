package io.cloudwalkerlabs.reactive;

import android.content.Context;
import android.view.View;
import android.view.ViewGroup;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.RadioButton;
import android.widget.RadioGroup;

/** Keeps page views attached and exposes the active page through native radio tabs. */
public final class ReactiveTabView extends LinearLayout {
    private final FrameLayout pages;
    private final RadioGroup tabs;

    public ReactiveTabView(Context context) {
        super(context);
        setOrientation(VERTICAL);
        pages = new FrameLayout(context);
        addView(pages, new LayoutParams(LayoutParams.MATCH_PARENT, 0, 1));
        tabs = new RadioGroup(context);
        tabs.setOrientation(HORIZONTAL);
        ReactiveWindowLayout tabBar = new ReactiveWindowLayout(context);
        tabBar.connectPage(0, false);
        tabBar.addView(tabs, new FrameLayout.LayoutParams(
                LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT));
        addView(tabBar, new LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT));
    }

    public void addTab(String title, View page, NativeCallback callback) {
        page.setVisibility(GONE);
        pages.addView(page, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        RadioButton tab = new RadioButton(getContext());
        tab.setId(View.generateViewId());
        tab.setText(title);
        tab.setOnClickListener(callback);
        tabs.addView(tab, new RadioGroup.LayoutParams(0, LayoutParams.WRAP_CONTENT, 1));
    }

    public void selectTab(int selected) {
        tabs.check(tabs.getChildAt(selected).getId());
        for (int index = 0; index < pages.getChildCount(); index++) {
            pages.getChildAt(index).setVisibility(index == selected ? VISIBLE : GONE);
        }
    }
}
