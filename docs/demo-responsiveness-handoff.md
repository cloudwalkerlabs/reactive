# Demo responsiveness summary

Branch `fix/demo-responsiveness` started at `c03a00b`. All five reported issues have been fixed and verified on native Android and Windows 11 builds.

| Report | Change | Verification |
| --- | --- | --- |
| Async search results fail to scroll | Shared Flex measurement gives growing native lists a viewport independent of their content length. Search keeps one results list mounted. | Verified on Android with 20 live results for “rust”. Swiping scrolled smoothly through the list, and the 20th result remained reachable above the open IME keyboard. The Refresh button stayed visible down to a 320 dp viewport width. Shared horizontal and vertical layout regressions pass. |
| Typing in async search pauses the UI | The framework provides cancellable Tokio worker execution. Both demos use it for HTTP and JSON decoding. Search updates row data only when a query completes. | Matched x86_64 debug comparison on the same Android emulator replacing “rust” with “sqlite” with the keyboard open: typing wall time dropped from 3.29 s to 1.36 s; typing UI-thread frame time (`SyncQueued - Vsync`) dropped from 1,347.5 ms max (p90 29.5 ms) to 48.7 ms max (p50 8.1 ms, p90 16.9 ms); result-arrival UI-thread max dropped from 2,426.5 ms to 146.7 ms. Hardware-rendered Android runs confirmed input handling is ~0 ms and remaining debug-build typing spikes (14–68 ms) are unoptimized layout traversals. |
| Android demos look like Holo | The standalone host supplies Material 3 DayNight without an action bar, with transparent system bars and theme-aware light/dark status and navigation bar icon contrast. | Verified visually on Android 13 and Android 16 in both light and dark themes. System-bar icons are legible in both themes and transparent bars avoid the Material 3 default colored status bar on Android < 15. |
| Endless feed fails to scroll on Android | The shared viewport fix also bounds a list inside a nested navigation page. | Verified on Android: the page measured 2400 px inside a 2400 px window (down from 5895 px), swiping scrolled through stories normally, and scrolling past the first 20 stories on Latest loaded the next page (`20 loaded` → `40 loaded`). |
| Windows pauses on Back from story details | The WinUI navigation grid keeps covered pages attached and collapses them while details are visible. | Verified on Windows 11: four end-to-end UI Automation Back-to-feed measurements dropped from 2,234 / 12 / 2,719 / 3,212 ms to 60 / 66 / 32 / 30 ms. `cargo test -p ui-core --features winui --lib` passed (105 passed, 0 failed). |

## Follow-up notes (out of scope for this branch)

- In `endless-feed-demo` on Android, tapping a category button whose label changes width occasionally left that button's text blank until the next layout pass; worth tracking separately in the Android `Button`/`Flex` layout path.
- In debug builds on Android, typing in `async-search-demo` triggers full Flex + `RecyclerView` layout traversals on each keystroke; caching or skipping unchanged child re-measures during typing could reduce debug layout cost further.
