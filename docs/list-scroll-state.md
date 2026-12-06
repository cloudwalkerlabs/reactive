# List Scroll State

Status: decided, not built. This records the design agreed before implementation; see the [roadmap](./roadmap.md).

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

1. **In the scroll-state work: write only once read.** `scroll_offset()` returns a signal wrapper whose `read()` sets a `wanted` flag on the state before reading the stored signal. The backend's scroll callback writes the offset only while `wanted` is set. Until something reads the offset, scrolling costs a flag check per frame. The flag never clears: once a reader goes away, the list pays today's cost again, which is harmless.
   The coarse signals (`first_visible`, `visible_range`, `is_scrolling`, `can_scroll_*`) are written with `update_if_changes`. They change rarely, so they don't need the flag.
2. **Later, separately: readers per signal in `core`.** The tick already recomputes each effect's dependency set. Diffing old against new would give a reader count per signal, and `mark_dirty` could then skip the wake for a signal with no readers. Every signal would benefit. This changes the runtime's hot path and has to account for memos, `FunctionTracker`s and resources, so it gets its own change and tests. Once it lands, the `wanted` flag can go without changing the API.

### The offset is within the first visible item

`scroll_offset` is measured from the start of the first visible item, in layout units: dp on Android, points on Apple, logical pixels on GTK. An absolute content offset would only be an estimate on every platform, since items never laid out have estimated sizes. Index plus offset is exact, and it is also what restoring a position needs.

### Requests wait for a list that can take them

`scroll_to` stores a request in a signal, with a sequence number so asking for the same scroll twice still runs twice. The backend's effect carries it out and clears it. If the list has no items or no layout yet (just set up, or data still loading), the request is kept until the next layout. UIKit ignores `scrollToItemAtIndexPath:` before it has items, so this is required.

### The state belongs to the app and outlives the view

The state keeps the last position. When a list is bound to it again, the list restores that position. This covers a `Show` hiding and showing a list, a tab switch, and Android activity recreation (see the roadmap). A state is bound to one list at a time; binding a second logs a warning.

### Every backend implements it

Only the native view knows where it is scrolled, so there is no shared fallback. `state` is a required `List` method, implemented on all four backends together.

| | Report | Scroll to an item |
|---|---|---|
| Android | `RecyclerView.OnScrollListener` (new, in `android-lib`), `LinearLayoutManager.findFirstVisibleItemPosition` and the first child's offset | `scrollToPositionWithOffset`, or `smoothScrollToPosition` to animate |
| UIKit | `scrollViewDidScroll:`. The list's data source is already the scroll view's delegate | `scrollToItemAtIndexPath:atScrollPosition:animated:` |
| AppKit | `NSViewBoundsDidChangeNotification` from the clip view, plus `indexPathsForVisibleItems` | `scrollToItemsAtIndexPaths:scrollPosition:`, through the animator to animate |
| GTK | The adjustment's `value-changed`. The first visible index comes from the bound rows' positions and allocations, because GTK has no public API for it | `ListView::scroll_to`, which needs GTK 4.12 |

## Open questions

- **GTK minimum version.** `ListView::scroll_to` needs GTK 4.12, and `ui-core` enables only `v4_8` today. The alternative is setting the adjustment to an estimated offset, which is approximate when items have different sizes. Leaning towards requiring 4.12 unless older distributions matter.
- **Scrolling a `LazyList` to an item rather than an index.** `ListState` indices are those of the flattened list, headers and footers included. A second step could have the builder return a handle per section, so that `state.scroll_to_item(&to_do, |task| task.id == 42, …)` finds the index itself, with no backend code.
- **Left out for now:** pixel-level `scroll_by` and fling control. The native view is still reachable for those.
