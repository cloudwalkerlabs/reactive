package com.reactive;

import android.content.Context;
import android.view.View;
import android.view.ViewGroup;
import android.widget.FrameLayout;
import androidx.annotation.NonNull;
import androidx.recyclerview.widget.LinearLayoutManager;
import androidx.recyclerview.widget.RecyclerView;

/**
 * A {@link RecyclerView} adapter whose rows are Rust components. Each view holder
 * is a {@link FrameLayout} that hosts the native view of one row; Rust creates the
 * row on the holder's first bind and hands it a new item on every later bind.
 *
 * <p>The adapter tells Rust when the RecyclerView drops a holder, so the row's
 * component can be disposed: when the recycled view pool is full, when a holder
 * fails to recycle, and when the pool is cleared.
 */
public final class ReactiveListAdapter extends RecyclerView.Adapter<ReactiveListAdapter.Holder> {
    /** Owned by Rust; zero once the list is disposed. */
    long nativeHandle;

    /** Set by Rust before it notifies the adapter of a change. */
    int itemCount;

    private final boolean horizontal;

    public ReactiveListAdapter(boolean horizontal) {
        this.horizontal = horizontal;
    }

    /** Creates a RecyclerView with a linear layout showing this adapter. */
    public RecyclerView createView(Context context) {
        RecyclerView view = new RecyclerView(context);
        view.setLayoutManager(new LinearLayoutManager(
                context,
                horizontal ? RecyclerView.HORIZONTAL : RecyclerView.VERTICAL,
                false));
        view.setRecycledViewPool(new Pool(this));
        view.setAdapter(this);
        return view;
    }

    @Override
    public int getItemCount() {
        return nativeHandle == 0 ? 0 : itemCount;
    }

    @NonNull
    @Override
    public Holder onCreateViewHolder(@NonNull ViewGroup parent, int viewType) {
        FrameLayout frame = new FrameLayout(parent.getContext());
        frame.setLayoutParams(new RecyclerView.LayoutParams(crossSize(), mainSize()));
        return new Holder(frame);
    }

    @Override
    public void onBindViewHolder(@NonNull Holder holder, int position) {
        if (nativeHandle != 0) {
            holder.row = nativeBind(nativeHandle, holder.row, holder.itemView, position);
        }
    }

    @Override
    public boolean onFailedToRecycleView(@NonNull Holder holder) {
        release(holder);
        return false;
    }

    /**
     * Called by Rust when items stayed but their content changed. The payload
     * makes the RecyclerView rebind the same holders rather than swap in new
     * ones, so each row only takes its new item.
     */
    void notifyContentChanged(int index, int count) {
        notifyItemRangeChanged(index, count, CONTENT_CHANGED);
    }

    private static final Object CONTENT_CHANGED = new Object();

    /** Called by Rust to put a new row's view in its holder. */
    void attachRow(View frame, View row) {
        ((FrameLayout) frame).addView(row, new FrameLayout.LayoutParams(crossSize(), mainSize()));
    }

    /** Width of a row: it fills a vertical list across. */
    private int crossSize() {
        return horizontal ? ViewGroup.LayoutParams.WRAP_CONTENT : ViewGroup.LayoutParams.MATCH_PARENT;
    }

    /** Height of a row: it fills a horizontal list across. */
    private int mainSize() {
        return horizontal ? ViewGroup.LayoutParams.MATCH_PARENT : ViewGroup.LayoutParams.WRAP_CONTENT;
    }

    private void release(RecyclerView.ViewHolder viewHolder) {
        Holder holder = (Holder) viewHolder;
        long row = holder.row;
        holder.row = 0;
        ((FrameLayout) holder.itemView).removeAllViews();
        if (row != 0 && nativeHandle != 0) {
            nativeRelease(nativeHandle, row);
        }
    }

    public static final class Holder extends RecyclerView.ViewHolder {
        /** The Rust row this holder shows; zero until its first bind. */
        long row;

        Holder(@NonNull View itemView) {
            super(itemView);
        }
    }

    /** Releases the rows of holders the pool lets go. */
    private static final class Pool extends RecyclerView.RecycledViewPool {
        private final ReactiveListAdapter adapter;

        Pool(ReactiveListAdapter adapter) {
            this.adapter = adapter;
        }

        @Override
        public void putRecycledView(RecyclerView.ViewHolder scrap) {
            int viewType = scrap.getItemViewType();
            int before = getRecycledViewCount(viewType);
            super.putRecycledView(scrap);
            if (getRecycledViewCount(viewType) == before) {
                // The pool was full and dropped the holder.
                adapter.release(scrap);
            }
        }

        @Override
        public void clear() {
            for (RecyclerView.ViewHolder holder; (holder = getRecycledView(0)) != null; ) {
                adapter.release(holder);
            }
            super.clear();
        }
    }

    /** Binds the item at {@code position}, creating the row if {@code row} is zero; returns the row. */
    private static native long nativeBind(long handle, long row, View frame, int position);

    private static native void nativeRelease(long handle, long row);
}
