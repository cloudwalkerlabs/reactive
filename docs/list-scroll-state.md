# List Scroll State

Status: implemented across Android, UIKit, AppKit and GTK. See the [roadmap](./roadmap.md).

## Goal

Let app code read where a `List` or `LazyList` is scrolled and ask it to scroll, as Compose's `LazyListState` does: the first visible item, the visible range, whether a scroll is in progress, whether the list can scroll further, and scrolling to an item, animated or not.

## API

An app-owned `ListState` is handed to the list, following the `TextEditor` pattern: the app owns the model, and the backend reports into it and carries out its requests.

```rust
let state = ListState::new(ctx);

LazyList::new(|list| { /* sections */ }).state(state.clone())
// or List::new(...).state(state.clone())

// Reported by the backend, all signals
state.first_visible()       // usize: index of the first visible item
state.scroll_offset()       // f32: how far that item is scrolled past the list's start
state.visible_range()       // Range<usize>
state.is_scrolling()        // bool
state.can_scroll_back()     // bool
state.can_scroll_forward()  // bool

// Requests
state.scroll_to(index, ScrollAlign::Start, animated);
```

`ScrollAlign` is `Start`, `Center` or `End`.

## Decisions

### Everything the backend reports is a signal, the offset included

Even values that change on every scroll frame are signals, so that an app that needs one can have it. The cost must fall only on apps that read them.

### No cost for a signal nobody reads

Writing a `StoredSignal` today always costs something, read or not. `mark_dirty` (`core/src/reactive_scope/trackers.rs`) adds the signal to the dirty set and wakes the scheduler. The next `tick` (`core/src/reactive_scope/tick.rs`) then walks the whole component tree, intersecting every effect's dependencies with the dirty set. Nothing records which signals have readers. A backend that wrote the offset on every frame would therefore schedule a tick and walk the tree on every frame, even with no reader.

So, in order:

1. **In the scroll-state work: notify only after the first read.** The scroll callback keeps the current offset in a plain cell and saves the last nonempty position for restoration. The signal's first read sets a flag. Subsequent offset changes wake the runtime only after this flag is set, and a late reader sees the current offset immediately. The coarse signals (`first_visible`, `visible_range`, `is_scrolling`, `can_scroll_*`) notify only when their values change.
2. **Later, separately: readers per signal in `core`.** The tick already recomputes each effect's dependency set. Diffing old against new would give a reader count per signal, and `mark_dirty` could then skip the wake for a signal with no readers. Every signal would benefit. This changes the runtime's hot path and has to account for memos, `FunctionTracker`s and resources, so it gets its own change and tests. Once it lands, the `wanted` flag can go without changing the API.

### The offset is within the first visible item

`scroll_offset` is measured from the start of the first visible item, in layout units: dp on Android, points on Apple, logical pixels on GTK. An absolute content offset would only be an estimate on every platform, since items never laid out have estimated sizes. Index plus offset is exact, and it is also what restoring a position needs.

### Requests wait for a list that can take them

`scroll_to` stores a request and wakes the backend even when the request matches the last one. The latest pending request wins. The backend takes it once it has a layout and items. An index beyond the end is clamped to the last item. If the list has no items or no layout yet (just set up, or data still loading), the request is kept until the next layout. UIKit ignores `scrollToItemAtIndexPath:` before it has items, so this is required.

### The state belongs to the app and outlives the view

The state keeps the last position as an index and the offset into that item. When a list is bound to it again, the list restores that position. This covers a `Show` hiding and showing a list or a tab switch. Restoring through Android activity recreation also requires an app-owned scope that outlives the activity, tracked in Phase 3 of the roadmap. A state is bound to one list at a time; binding a second logs a warning.

### Every backend implements it

Only the native view knows where it is scrolled, so there is no shared fallback. `state` is a required `List` method, implemented on all four backends together.

| | Report | Scroll to an item |
|---|---|---|
| Android | `RecyclerView.OnScrollListener` (new, in `android-lib`), `LinearLayoutManager.findFirstVisibleItemPosition` and the first child's offset | `scrollToPositionWithOffset`, or `smoothScrollToPosition` to animate |
| UIKit | `scrollViewDidScroll:`. The list's data source is already the scroll view's delegate | `scrollToItemAtIndexPath:atScrollPosition:animated:` |
| AppKit | `NSViewBoundsDidChangeNotification` from the clip view, plus `indexPathsForVisibleItems` | `scrollToItemsAtIndexPaths:scrollPosition:` for jumps and animated clip view offsets for smooth scrolls. Both align to the measured item frame. |
| GTK | Adjustment changes and the bound rows' native allocations. Scrolling ends after a brief pause in adjustment movement. | `ListView::scroll_to` (GTK 4.12), followed by adjustment-based alignment. Animated jumps use the adjustment and resolve distant items by index. |

## Open questions

- **Scrolling a `LazyList` to an item rather than an index.** `ListState` indices are those of the flattened list, headers and footers included. A second step could have the builder return a handle per section, so that `state.scroll_to_item(&to_do, |task| task.id == 42, …)` finds the index itself, with no backend code.
- **Left out for now:** pixel-level `scroll_by` and fling control. The native view is still reachable for those.
