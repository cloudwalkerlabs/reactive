# Demo responsiveness handoff

| Issue | Status |
| --- | --- |
| Async search results fail to scroll | Shared list viewport fix passes horizontal and vertical layout regression. Native check pending. |
| Typing in async search pauses the UI, especially on Android | Separate worker for cancellable HTTP and JSON work. Results stay mounted while typing. Both demos compile on Linux. |
| Android demos appear to use Holo styling | Baseline merged manifest uses platform Material with a dark action bar. Material 3 DayNight host validation pending. |
| Endless feed fails to scroll on Android | Reproduced on emulator. First story unchanged after swipe with 20 loaded. Shared fix under native test. |
| Returning from endless feed details pauses the Windows UI | Windows UI Automation baseline back-to-feed times were 2234, 12, 2719 and 3212 ms. Retained native page host under test. |
