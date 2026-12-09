# JMAP Mail gap log

This log covers milestone 1 of the [read-only JMAP client plan](../../docs/jmap-client-plan.md).
Setup, mailbox data, paging, message bodies, and disconnect all use in-memory fixtures.
Persistent setup and online browsing are milestone 2.

| Affected flow | Observation and workaround | Follow-up and verification |
| --- | --- | --- |
| Adaptive mail shell on AppKit and Android | Content insets are reactive, while the shared Window API exposes an initial size. An app-local native child measures the safe-area-adjusted Flex width in layout and queues a reactive tick. At 960 logical pixels the shell switches to three panes. The folder, loaded rows, selection, and one `ListState` are shared across layouts. | Expose live content bounds from native hosts. Resize across the threshold with a message open and the list scrolled, and verify that the selection survives and the first visible message is retained across reattachment. |
| Adaptive mail shell on UIKit, GTK, and WinUI | These backends use the compact shell at every width. A desktop-sized GTK or WinUI window therefore still shows one pane at a time. | Connect the same layout logic to a shared viewport signal, starting with iPad and desktop resize. Repeat with larger system text. |
| Narrow folder picker | The shared `Stack` offers placement and drawing order. A drawer also needs focus containment, background accessibility isolation, and native Back handling. The demo uses a labeled native `Sheet` with a Close button. Android's wrap-content sheet initially dimmed the inbox and presented no controls when its body relied on flex growth. The demo gives it a bounded scroll viewport. | Add a shared modal drawer host or a native sheet sizing contract. Verify focus movement and restoration, background input isolation, and Back, Escape, scrim, and explicit dismissal wherever supported. |
| AppKit message rows | The native button used by `Pressable` drew its default title over custom content. The backend now clears the stock title. Each message row still supplies a reactive accessibility label. | Exercise a recycled row using keyboard and VoiceOver after the item changes. Confirm that the new label and native activation are both available. |
| AppKit wide reader | Long lines extended beyond the right edge of the vertical scroll view on the first wide capture. The demo sets the body label width from the measured reader viewport and verified word wrapping in the second capture. | Verify that vertical scroll content measures text at the viewport width without an explicit app-level width on the body. Include resize and large text. |
| Setup, credential storage, and reconnect | The form validates sample fields locally. The token is masked and cleared when entering the fixture mailbox, and disconnect resets the fixture state. SQLite, backup behavior, and real credential protection have no evidence yet. | Add the private app-data adapter and SQLx store in milestone 2. Test storage failure, relaunch, and forgetting with a dedicated account. Compare platform secret storage before using production credentials. |
| Windows build output | Cargo warns that the desktop executable and the library produce the same PDB name. The debug build completed and launched on WinUI. | Check debugger symbol loading on MSVC and investigate naming for packages that emit desktop binaries and mobile libraries together. |

## Native coverage

- **AppKit, macOS.** Built the demo and captured setup and the three-pane reader. The wide screenshot starts with a fixture message selected in a temporary capture build.
- **Android emulator.** Built and installed through `cargo reactive`. Opened the Inbox and a message, returned with hardware Back, opened and dismissed the folder picker, switched to Drafts and Archive, and disconnected. Appended an Inbox page while scrolled and verified the same visible rows after opening a message and returning with Back. Rotated between compact and wide at a test density and verified that the open message remained selected in both directions.
- **UIKit, iPhone simulator.** Built and installed through `cargo reactive`. Opened the Inbox and a message, returned with the native edge swipe, opened the picker, and selected the empty Drafts folder.
- **GTK, Linux.** Built on Linux and captured setup and the compact reader under Xvfb. The reader screenshot uses a temporary capture build with a fixture message selected.
- **WinUI, Windows 11.** Built on Windows and used UI Automation to open the Inbox in an interactive desktop session. Captured setup and Inbox with the native renderer.

The headless tests cover page lengths and stable IDs, selection and page retention through refresh, folder changes, and reset. Full screen-reader traversal, focus restoration, and native list scroll restoration across a width change remain unverified. Live accounts and persistence are outside this milestone.
