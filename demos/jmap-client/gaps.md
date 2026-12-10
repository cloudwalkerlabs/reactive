# Reactive gaps for a full email client

The [read-only JMAP demo](../../docs/jmap-client-plan.md) is the starting point.
The next milestones should exercise folder navigation, search, mailbox actions,
composition, attachments, and account and background integration. The app owns
JMAP requests, mail data, sync policy, and send semantics. Reactive's work is to
make those flows straightforward to build with native controls and platform
services. The [roadmap](../../docs/roadmap.md#jmap-app-follow-ups) tracks that work.

## Start with the gaps the reader exposed

### Drawer and native folder navigation

Reactive has no drawer host in its public widget API. Compact mail mounts
`Sheet` with an explicit Close button. The wide layout builds its sidebar from
buttons and adds “(selected)” to the active folder's label. Add a leading-edge
navigation drawer on Android, with a persistent navigation pane where space
allows. Document the corresponding sidebar or split view pattern on Apple and
pane on WinUI. Keep the folder and message selection in shared app state so the
same mailbox model can drive each presentation. [Demo shell](src/lib.rs) ·
[Folder choices](src/panes.rs) · [Android Views guidance](https://developer.android.com/develop/ui/views/layout/canonical-layouts) ·
[Apple sidebar guidance](https://developer.apple.com/design/human-interface-guidelines/sidebars) ·
[WinUI NavigationView](https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/navigationview)

**Acceptance.** The folder picker opens from the toolbar, follows the leading
edge in RTL, exposes the selected folder to assistive technology, and closes on
selection or native dismissal. While modal, it contains focus and isolates the
inbox. Back closes it before popping a message, and dismissal without a choice
returns focus to the trigger.

### Material bottom sheet on Android

Android `Sheet` hosts a plain `android.app.Dialog` anchored to the bottom. The
folder picker uses a fixed 340-logical-pixel height after its flex-growing body
rendered an empty dimmed dialog at wrap content. A reusable Material
`BottomSheetDialog` integration would serve flows such as **Move to folder**
and **Attachment actions**. Provide a supported way to mount Reactive content
in the Material-themed host, configure expansion and dismissal, and deliver
native dismissal back to the reactive open state. UIKit already has a native
sheet presentation path. [Android host](../../android-lib/src/main/java/io/cloudwalkerlabs/reactive/ReactiveDialogs.java) ·
[Picker workaround](src/panes.rs) · [Material BottomSheetDialog](https://developer.android.com/reference/com/google/android/material/bottomsheet/BottomSheetDialog)

**Acceptance.** A long folder list measures against the available viewport and
scrolls or expands naturally with large text and the keyboard open. Back,
scrim tap, drag, and explicit dismissal update the open state once and restore
focus. The app can remove its fixed-height workaround.

### Adaptive list and detail layout

The demo hand-builds fixed-width columns and switches to a navigation stack at
960 logical pixels. Its AppKit and Android viewport probes are local native
code. UIKit, GTK, and WinUI only use the compact branch. The selected message
survived AppKit resize, but the first visible inbox row shifted. Expose live
content bounds and provide an adaptive list/detail recipe or host with a
resizable sidebar on desktop and a stack on compact screens. [Shell](src/lib.rs) ·
[Viewport probes](src/viewport.rs) · [Window API](../../ui-core/src/widgets/window.rs)

**Acceptance.** Resize an iPad or desktop window and rotate or split-screen an
Android device with marker rows and a message open. Preserve the current folder,
message, list anchor and offset, and logical Back destination. Verify the panes
at large system text sizes.

### Native commands, row selection, and reader text

The inbox uses an in-content `Flex` with Folders and Refresh buttons and keys its
`Pressable` rows by message ID. The shared `NavigationStack` exposes titles and
`List` exposes scroll state, while the app owns row activation and selection.
The body is an inert `Label`. Add native toolbar and command placement, keyed
selection semantics, and selectable read-only text or a supported native reader
recipe. Build on the existing `ContextMenu`, `TextInput::read_only`, and
accessibility metadata. [Mail panes](src/panes.rs) ·
[NavigationStack API](../../ui-core/src/widgets/navigation_stack.rs) ·
[List API](../../ui-core/src/widgets/list.rs) · [Label API](../../ui-core/src/widgets/label.rs)

**Acceptance.** Arrow keys and activation work in a recycled desktop list,
assistive technology announces selection and asynchronous status changes, and
users can select and copy readable message text. Exercise the same commands
through platform menus or touch controls as appropriate.

## Extend the demo to test the rest of the client

These are source-audit candidates and next-workflow probes. Each needs a native
prototype before committing to a shared API.

| Mail workflow | Reactive gap to investigate | Milestone check |
| --- | --- | --- |
| Search and thread navigation | Integrate a native search affordance with screen chrome, submit and clear actions, and desktop shortcuts. Add a recipe for grouped thread rows, unread state, and keeping query and selection across Back. The current text input and lazy lists provide basic building blocks. | Search a mailbox, cancel or replace a query, open a thread, then return to the same results and scroll position. |
| Archive, move, flag, and delete | Add keyed multi-selection, contextual bulk actions, and an undo/status presentation. Test native context menus first and document when to use swipe actions, a selection toolbar, or desktop shortcuts. | Select multiple messages with touch and desktop keyboard input, move them through a native modal, then undo an archive without losing the inbox position. |
| Compose, reply, and draft recovery | Prototype recipient entry with suggestions and removable tokens, multiline composition and attachments with the keyboard visible, and a native compose presentation. Use `TextEditor` and test plain text first. Evaluate rich text and formatting commands with real editing requirements. | Create a draft, add recipients using keyboard and touch, edit with an IME, dismiss or recreate the screen, recover the draft, and send or retry a failed send. |
| Read HTML and open attachments | The demo deliberately extracts inert text. Provide a native embedding recipe for an isolated message renderer with blocked remote resources by default and explicit external-link handling. Verify system file picking, preview, open/save, and share across sandboxed platforms. | Read formatted mail without fetching remote content, open a link through the OS, attach a file picked by the OS, and preview or save a received file. |
| Account setup and offline mail | The demo resolves app-data directories per platform and saves a test token in SQLite. Provide guidance or a service adapter for private storage, cache and backup policy, OS secret storage, and browser-based sign-in with a native callback. Use lifecycle and idempotent work recipes for offline drafts and queued operations. | Sign in again after relaunch, recover a draft or queued send after process termination, reconnect safely, and forget the account's credentials and cached data. |
| Background updates and notification open | Document or wrap per-platform scheduling, notification permissions and delivery, and cold-start routing to a message. Drive scheduling probes with a fixture. | Open a new-mail notification into the correct account, folder, and message on both warm and cold launch, with a usable fallback for removed mail. |

## Developer experience and platform guidance

- **Show which controls ship and how they behave.** The roadmap previously
  called `Sheet` a bottom sheet across backends. Publish the actual backend
  mappings, supported behaviors, and runnable recipes for a compact inbox,
  sidebar, native toolbar, and modal actions. Use the mail shell to check how
  each platform expects Back, focus, shortcuts, system text sizing, and RTL to
  work. [Navigation and modals](../../docs/navigation-and-modals.md)
- **Make native integrations easy to adopt and maintain.** The native-view
  guide covers view embedding. Add a runnable example of hosting a Reactive
  form inside a controller- or dialog-owned surface. Document adding a Material
  dependency and theme to the Android build, registering platform callbacks,
  disposing the hosted subtree, and maintaining those changes through native
  project upgrades. Test the recipe from a clean generated project.
  [Native-view guide](../../docs/manual/06-native/native-views.md) ·
  [Native project upgrades](../../docs/native-project-upgrades.md)
- **Make it repeatable to verify native behavior.** Keep the fixture flows
  deterministic and document how to run the same mail smoke scenarios on each
  backend. Pair headless state and navigation assertions with native checks for
  layout, Back and dismissal, keyboard focus, and assistive technology.
  [Testing guide](../../docs/manual/05-app/testing.md)

## Demo implementation and validation notes

| Area | Finding and follow-up |
| --- | --- |
| AppKit message rows | The native button used by `Pressable` drew its default title over custom content. The backend now clears the stock title. Each message row still supplies a reactive accessibility label. Exercise a recycled row using keyboard and VoiceOver after the item changes. Confirm that the new label and native activation are both available. |
| AppKit online window resize | The original viewport probe wrote its width signal during native layout. AppKit could recycle a row and synchronously tick the reactive scope, which replaced the active collection before AppKit finished laying it out. The probe coalesces measurements and publishes after native layout, in the default run-loop mode. During a live drag the current layout stays mounted until mouse tracking ends, so AppKit can finish invalidating the outgoing collection’s items before its data source is detached. Verified 1180 × 720 → 850 × 720 → 1180 × 720 and 1180 × 720 → 850 × 700 → 1180 × 720 with an online inbox and a message open. The selected body survived both round trips without another detail request. Repeated window-edge drags also exercised fresh setup, the sample inbox, the open reader, and setup after closing the sample account. The selected body survived the reader drags. |
| AppKit setup and reader sizing | AppKit sized the scroll document to its intrinsic width while the viewport already filled the window. The document now follows the viewport frame. The wide reader uses the remaining Flex width and wraps its body without an explicit width signal. Verified a 1180 × 720 setup and a 680 × 260 setup with a vertical scrollbar. The document matched the available width at both sizes. |
| AppKit resize responsiveness | The three-pane screen applied a reactive reader width on every resize step. AppKit also re-applied identical frames and sent layout diagnostics through Unified Logging before filtering. The reader now follows native Flex sizing, and layout changes publish a reactive value only at the breakpoint. In a 73-step programmatic resize with a sample message open, median synchronous resize and layout time dropped from 105 ms to 33 ms in debug. The updated release build measured 13 ms. |
| iOS packaging with native dependencies | Xcode supplied the iOS SDK to Cargo, which also builds SQLite's C dependency for the macOS host through the migration macro. The host compile failed with a missing standard header. The CLI now supplies the macOS SDK to the Cargo invocation so that host builds can resolve headers and the target tooling can select the iOS SDK. Keep a packaged simulator build with a host-side C dependency in validation for changes to the iOS helper. |
| Windows build output | Cargo warns that the desktop executable and the library produce the same PDB name. The debug build completed and launched on WinUI. Check debugger symbol loading on MSVC and investigate naming for packages that emit desktop binaries and mobile libraries together. |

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
the adaptive layout follow-up above.
