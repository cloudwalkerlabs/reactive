# JMAP Mail gap log

This log covers the fixture shell, online browsing, and reader milestones of the
[read-only JMAP client plan](../../docs/jmap-client-plan.md).

| Affected flow | Observation and workaround | Follow-up and verification |
| --- | --- | --- |
| Adaptive mail shell on AppKit and Android | Content insets are reactive, while the shared Window API exposes an initial size. An app-local native child measures the safe-area-adjusted Flex width in layout and queues a reactive tick. At 960 logical pixels the shell switches to three panes. The folder, loaded rows, selection, and one `ListState` are shared across layouts. | Expose live content bounds from native hosts. Resize across the threshold with a message open and the list scrolled, and verify that the selection survives and the first visible message is retained across reattachment. |
| Adaptive mail shell on UIKit, GTK, and WinUI | These backends use the compact shell at every width. A desktop-sized GTK or WinUI window therefore still shows one pane at a time. | Connect the same layout logic to a shared viewport signal, starting with iPad and desktop resize. Repeat with larger system text. |
| Narrow folder picker | The shared `Stack` offers placement and drawing order. A drawer also needs focus containment, background accessibility isolation, and native Back handling. The demo uses a labeled native `Sheet` with a Close button. Android's wrap-content sheet initially dimmed the inbox and presented no controls when its body relied on flex growth. The demo gives it a bounded scroll viewport. | Add a shared modal drawer host or a native sheet sizing contract. Verify focus movement and restoration, background input isolation, and Back, Escape, scrim, and explicit dismissal wherever supported. |
| AppKit message rows | The native button used by `Pressable` drew its default title over custom content. The backend now clears the stock title. Each message row still supplies a reactive accessibility label. | Exercise a recycled row using keyboard and VoiceOver after the item changes. Confirm that the new label and native activation are both available. |
| AppKit online window resize | The original viewport probe wrote its width signal during native layout. AppKit could recycle a row and synchronously tick the reactive scope, which replaced the active collection before AppKit finished laying it out. The probe now coalesces measurements and publishes on the main run loop after layout. | Verified 1180 × 720 → 850 × 720 → 1180 × 720 and 1180 × 720 → 850 × 700 → 1180 × 720 with an online inbox and a message open. The selected body survived both round trips without another detail request. |
| AppKit inbox scroll restoration | In a scrolled online inbox, the first visible row shifted after resizing to compact and back, even when the fixture served one page throughout the check. The same message stayed open. | Check scroll restoration against settled native row geometry on both sides of a responsive remount. Verify that the first visible message ID and its within-row offset survive the round trip. |
| AppKit setup and reader sizing | AppKit sized the scroll document to its intrinsic width while the viewport already filled the window. The document now follows the viewport frame. The wide reader uses the remaining Flex width and wraps its body without an explicit width signal. | Verified a 1180 × 720 setup and a 680 × 260 setup with a vertical scrollbar. The document matched the available width at both sizes. |
| AppKit resize responsiveness | The three-pane screen applied a reactive reader width on every resize step. AppKit also re-applied identical frames and sent layout diagnostics through Unified Logging before filtering. The reader now follows native Flex sizing, and layout changes publish a reactive value only at the breakpoint. | In a 73-step programmatic resize with a sample message open, median synchronous resize and layout time dropped from 105 ms to 33 ms in debug. The updated release build measured 13 ms. |
| Setup, credential storage, and reconnect | SQLx stores the connection in a singleton SQLite row in the platform app-data directory. Android uses its no-backup directory. The form masks the token, and the account is saved only after the server accepts it. A localhost TLS fixture verified reconnect, rejected credentials, and forgetting. | Verify backup behavior on iOS and desktop. Compare OS-backed secret storage and test against a dedicated provider account before using production credentials. |
| iOS packaging with native dependencies | Xcode supplied the iOS SDK to Cargo, which also builds SQLite's C dependency for the macOS host through the migration macro. The host compile failed with a missing standard header. The CLI now supplies the macOS SDK to the Cargo invocation so that host builds can resolve headers and the target tooling can select the iOS SDK. | Keep a packaged simulator build with a host-side C dependency in validation for changes to the iOS helper. |
| Windows build output | Cargo warns that the desktop executable and the library produce the same PDB name. The debug build completed and launched on WinUI. | Check debugger symbol loading on MSVC and investigate naming for packages that emit desktop binaries and mobile libraries together. |

## Fixture shell coverage

- **AppKit, macOS.** Built the demo and captured setup and the three-pane reader. The wide screenshot starts with a fixture message selected in a temporary capture build.
- **Android emulator.** Built and installed through `cargo reactive`. Opened the Inbox and a message, returned with hardware Back, opened and dismissed the folder picker, switched to Drafts and Archive, and disconnected. Appended an Inbox page while scrolled and verified the same visible rows after opening a message and returning with Back. Rotated between compact and wide at a test density and verified that the open message remained selected in both directions.
- **UIKit, iPhone simulator.** Built and installed through `cargo reactive`. Opened the Inbox and a message, returned with the native edge swipe, opened the picker, and selected the empty Drafts folder.
- **GTK, Linux.** Built on Linux and captured setup and the compact reader under Xvfb. The reader screenshot uses a temporary capture build with a fixture message selected.
- **WinUI, Windows 11.** Built on Windows and used UI Automation to open the Inbox in an interactive desktop session. Captured setup and Inbox with the native renderer.

The headless tests cover page lengths and stable IDs, selection and page retention through refresh, folder changes, and reset. Full screen-reader traversal, focus restoration, and native list scroll restoration across a width change remain unverified.

## Online browsing coverage

- **AppKit, macOS.** Captured setup and a wide inbox populated via HTTPS by a localhost JMAP fixture. The temporary build trusted the fixture CA and started from an isolated SQLite profile. The fixture exercised connect, save, rejection of a replacement token, reopening, a three-page inbox, an empty folder, and disconnect. The server supplied an 18-ID query limit, a seven-ID get limit, out-of-order get responses, and a missing ID at a page boundary.
- **Android emulator.** Packaged and installed the app with internet permission and bundled SQLite. Captured setup and sample mail. Verified native Back, folder selection, the empty Drafts state, and returning to setup.
- **UIKit, iPhone simulator.** Packaged and installed with the updated iOS build helper. Captured setup and sample mail. Verified edge-swipe Back and the empty Drafts state.
- **GTK, Linux.** Built and launched on Linux. Captured setup and sample mail in Xvfb using GTK’s Cairo renderer after Vulkan produced blank frames.
- **WinUI, Windows 11.** Built and launched on Windows. Captured setup and sample mail in the interactive desktop session using WinUI’s renderer.

The localhost fixture used synthetic messages and credentials. A hosted JMAP
provider and a real test account remain to be verified.

## Reader coverage

| Backend | Exercised in this milestone |
| --- | --- |
| AppKit, macOS | Reconnected to a synthetic HTTPS JMAP server using a temporary build with a fixture CA and isolated settings. Opened an HTML-only message, verified that its tracking image received no request, and exercised truncation, retry, unavailable and removed messages, and disconnect. Verified selection and body retention through both window resize round trips. |
| Android emulator | Opened the sample Inbox and reader, checked the body through UI automation, and used hardware Back. Dismissed the folder picker with Back, switched to Drafts and Archive, and returned to setup. |
| UIKit, iPhone simulator | Opened the sample Inbox and reader, returned with the native edge swipe, and selected empty Drafts from the folder picker. |
| GTK, Linux | Opened the sample Inbox and reader under Xvfb using an isolated D-Bus session and the Cairo renderer. |
| WinUI, Windows 11 | Launched in an interactive desktop session, opened the sample Inbox and reader through UI Automation, and verified the body text. |

Headless tests cover ordered multipart and HTML-only bodies, missing parts,
truncation, removed messages, and stale replies after selection, refresh, folder
change, and disconnect. The detail request lives above the native layout so
remounting the reader leaves its selected message and loaded detail available.
A hosted provider, full screen-reader traversal, large system text, and multi-page
reader scrolling still need validation. AppKit inbox scroll restoration needs
the follow-up above.

## Prioritized follow-ups

1. **Expose live content bounds.** The shared viewport signal unblocks wide
   layout on UIKit, GTK, and WinUI and removes app-local probes on AppKit and
   Android. Verify initial size and rotation or resize with a message open and a
   scrolled inbox. [Roadmap](../../docs/roadmap.md#jmap-app-follow-ups)
2. **Make the folder picker accessible across modal hosts.** Verify Sheet
   sizing, focus restoration, background isolation, and native dismissal before
   introducing a leading drawer. The bounded Sheet remains usable while that
   work is pending. [Roadmap](../../docs/roadmap.md#jmap-app-follow-ups)
3. **Verify reader layout and accessibility.** Exercise long subjects and
   bodies at large text sizes, recycle a row while navigating by keyboard and
   screen reader, and verify how reader status changes are announced.
   [Roadmap](../../docs/roadmap.md#jmap-app-follow-ups)
4. **Keep packaging smoke checks.** Retain the iOS fixture with bundled SQLite
   to detect host SDK selection regressions, and check whether the WinUI
   duplicate PDB warning impairs debugger symbols. [Roadmap](../../docs/roadmap.md#phase-5-distribution)

The demo owns its JMAP provider validation and token migration policy. Before
using production credentials, verify platform backup behavior and migrate
tokens to OS-backed secret storage. HTML conversion keeps text and basic
paragraph breaks. CSS layout, embedded media, and attachment handling remain
outside the reader.
