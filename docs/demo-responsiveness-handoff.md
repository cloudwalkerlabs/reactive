# Demo responsiveness handoff

Branch `fix/demo-responsiveness` started at `c03a00b`. Work paused after native interaction checks on the Android emulator and on `fanchao-win11`.

| Report | Change | Verification at handoff |
| --- | --- | --- |
| Async search results fail to scroll | Shared Flex measurement gives growing native lists a viewport independent of their content length. Search keeps one results list mounted. | Verified on Android with 20 live results for “rust”. A swipe moved the first visible card from “Why Discord is switching from Go to Rust” to “Sandspiel”. The shared horizontal and vertical layout regression passes. |
| Typing in async search pauses the UI | The framework provides cancellable Tokio worker execution. Both demos use it for HTTP and JSON decoding. Search updates row data only when a query completes. | Replacing “rust” with “sqlite” returned the correct results. Input latency remains open. One intermediate debug build on the software-rendered emulator reported 23 janky frames out of 25 across typing and result replacement. The matched baseline and final-build measurement is pending. |
| Android demos look like Holo | The baseline used platform Material with a dark action bar. The standalone host now supplies Material 3 DayNight without the action bar. | Both demos launched with the Material 3 theme. The final system-bar icon contrast adjustment built successfully and still needs a visual check in light and dark mode. |
| Endless feed fails to scroll on Android | The shared viewport fix also bounds a list inside a nested navigation page. | Verified. The baseline page measured 5895 px inside a 2400 px window. Swiping left the first story unchanged. The corrected page measured 2400 px and the same swipe advanced to the fifth story. Crossing a pagination boundary remains untested. |
| Windows pauses on Back from story details | The WinUI navigation grid keeps covered pages attached and collapses them while details are visible. | Verified on Windows 11. Four UI Automation measurements from invoking Back to finding the feed control were 2234, 12, 2719 and 3212 ms before the fixes, and 60, 66, 32 and 30 ms on the branch. These are end-to-end navigation measurements. |

## Where to resume

1. Compare Android typing on the same emulator using the same query replacement, keyboard state and ABI. The baseline x86_64 debug APK is under `/tmp/reactive-demo-baseline-c03a/demos/async-search-demo/android/build/outputs/apk/debug/`. The final APK is under `demos/async-search-demo/gen/android/build/outputs/apk/debug/`. Capture UI-thread frame timings separately for typing and arrival of results. The earlier combined capture is in `/tmp/reactive-search-fixed-frames.txt`.
2. On the final APK, verify that Refresh stays visible on a narrow screen, the last result is reachable with the keyboard open, and system-bar icons are legible in both themes. The keyboard-inset, field-shrink and row-data refinements were compiled after the Android interaction check.
3. On Android, scroll past the first 20 feed stories and check that a subsequent page appears. The supplementary WinUI unit-test run was stopped during compilation at wind-down. Run `cargo test -p ui-core --features winui --lib` in the isolated Windows checkout at `~/reactive-demo-test` to finish that check.

The root Rust workspace tests passed on Linux, both demos compiled, and the final Android search APK assembled successfully. The emulator was stopped and the temporary Windows UI Automation scheduled task was removed.
