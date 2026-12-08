# Demo responsiveness handoff

| Issue | Status |
| --- | --- |
| Async search results fail to scroll | Shared Flex now sizes growing list viewports independently of content length. Horizontal and vertical layout regression passes. Search emulator check pending. |
| Typing in async search pauses the UI, especially on Android | Separate worker for cancellable HTTP and JSON work. Results stay mounted while typing. Both demos compile on Linux. |
| Android demos appear to use Holo styling | Baseline merged manifest uses platform Material with a dark action bar. Material 3 DayNight host validation pending. |
| Endless feed fails to scroll on Android | Verified on Android. Baseline page was 5895 px tall in a 2400 px window and swipes left the first story unchanged. Fixed page is 2400 px tall. The same swipe moved from the first to the fifth story. |
| Returning from endless feed details pauses the Windows UI | Windows UI Automation baseline back-to-feed times were 2234, 12, 2719 and 3212 ms. Retained native page host under test. |
