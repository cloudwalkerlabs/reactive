# Read-only JMAP client implementation plan

Build a native mail reader in `demos/jmap-client`. Add it to the [standalone demo workspace](../demos/README.md) and follow the other demos’ shared library entry point, desktop launcher, and `cargo reactive` packaging. The app is a test bed for building a production-shaped application with Reactive. Success means running the core mail flow and leaving a prioritized, evidence-backed roadmap of the framework and tooling gaps it exposes.

The demo supports one window and one JMAP account. It saves the connection settings locally, fetches folders and messages online, and opens messages without changing their read state. OAuth, search, threading, attachment downloads, offline mail, push, and server-side edits are outside this pass. Start native validation on AppKit and Android, then exercise UIKit, GTK, and WinUI.

## Screens and adaptive navigation

| Screen or pane | Behavior |
| --- | --- |
| Setup | Enter an HTTPS JMAP Session URL and a masked bearer token with `TextInput` and `SecureInput`. **Connect** validates the account, loads folders, and saves the verified settings. Show progress and actionable validation, network, and storage errors. Keep the form scrollable with the keyboard open. |
| Folder list | Show readable JMAP mailboxes with the current folder selected. Choosing a folder closes the narrow drawer. Changing folders also clears the message selection and cancels requests for the previous folder. |
| Email list | Show the selected folder’s messages newest first with sender, subject, received date, and preview. Use a keyed `LazyList` with pressable rows. Keep rows visible during refresh and append. Provide empty, loading, and retry states. |
| Reading pane | Show subject, sender, recipients, date, and a scrollable text body fetched on demand. Include a selection prompt in wide mode and distinct loading, retry, removed-message, and unavailable-body states. |
| Account action | **Disconnect and forget** deletes the saved connection and returns to setup. Surface deletion errors so the user knows whether the connection was forgotten. |

**Wide.** Place the folder list, email list, and reading pane side by side in a row `Flex`. Keep both lists usable while the reader loads.

**Narrow.** Use a full-content `NavigationStack` with the email list at the root and the message pushed over it. A **Folders** button on the list opens a leading-edge drawer over the list. Dismiss it via folder selection, the scrim, an explicit close action, or platform Back/Escape where available. Back closes the drawer before navigating the stack. Back from the reader returns to the same folder and scroll position. Move focus into the drawer on open and restore it when the drawer closes without a folder change. Verify that the underlying screen is unavailable to pointer, keyboard, and assistive-technology interaction while the drawer is open.

Choose the layout from the live, safe-area-adjusted width offered to the mail shell. Use **960 logical pixels** as an initial threshold for three panes and tune it with long folder names and large text. Keep the default native safe-area behavior and use content insets for remaining keyboard overlap. Test phone rotation, split-screen, and resizing a desktop window.

Keep the active folder, selected message ID, loaded page state, and email-list scroll state above the layout branch. Reuse the same pane components in both layouts. On entry to narrow mode with a selected message, present the reader above the list. On widening, close the drawer and carry the current folder, message, and list position into the wide panes. Synchronize native Back with selection only while the narrow host is active, so remounting does not act like a pop. Keep a single mounted binding per `ListState`, and use the first visible message ID to restore a meaningful position when it survives a refresh. The [endless feed demo](../demos/endless-feed-demo/src/lib.rs) shows stack hosting, bounded list layout, and pagination.

## Typed settings with async SQLx

Keep an app-local `config` module with a versioned SQLite migration for a singleton `connection_config` row. Use explicit `session_url` and `api_token` text columns and a constrained primary key. Back it with a typed Rust `ConnectionConfig` and async `load`, `save`, and `clear` methods. Use bound parameters, a typed SQLx row mapping, and an atomic upsert for replacement.

Open a process-owned `SqlitePool` in the platform’s private app-data directory and run migrations during startup. Await pool initialization and queries in the Tokio worker through `run_in_background` and return typed outcomes to the reactive state. Exercise the actual file-backed store with temporary databases in tests. [SQLx SQLite API](https://docs.rs/sqlx/latest/sqlx/sqlite/)

- **Startup.** Show a loading state while opening the database and reading the row. Launch setup for an empty database. For a saved row, attempt to reconnect. A temporary connection failure offers retry and preserves the row. Rejected credentials lead to setup with the saved URL and an empty token field.
- **Save.** Validate candidate settings online before atomically replacing the row. Open the mail shell after the write succeeds and clear the token editor. If the write fails, show a storage error and allow retry without overwriting the previous settings.
- **Forget.** Cancel mail requests and delete the row. Confirm the return to setup when deletion succeeds, then clear in-memory credentials, messages, and selection. Serialize config changes so a late save cannot recreate a forgotten connection.
- **Credential handling.** The demo stores the token directly in private SQLite and uses dedicated test accounts with limited tokens. Keep token values out of debug output, logs, fixtures, and source control. Record OS-backed secret storage and backup policy as production follow-ups. Loaded mail and folder state stay in memory.

## JMAP requests

Keep protocol types and HTTP in an app-local `jmap` module with a narrow reader interface. Start with the demo workspace's `reqwest` and `serde` dependencies. Use the bearer token with normal TLS certificate validation and bounded request times and response sizes. Accept an explicit Session URL, including a full `/.well-known/jmap` URL when applicable. For this milestone require the advertised API URL and any followed redirects to use the configured HTTPS origin. Surface an endpoint error if a server requires another origin. The token must never be forwarded to an unapproved origin or placed in a URL. [JMAP Core, Session and API requests](https://www.rfc-editor.org/rfc/rfc8620.html#section-2)

1. **Connect.** GET the Session resource, verify Core and Mail support, and resolve `primaryAccounts["urn:ietf:params:jmap:mail"]` to an account advertising the Mail capability. Use the Session's `apiUrl` for method requests. Run `Mailbox/get` for folder IDs, names, roles, parent IDs, sort order, and `myRights`. Show folders with `mayReadItems`. Use the Inbox role for the initial folder when present, otherwise select the first visible readable folder. Show an empty folder state if the account has none. Present a flat list in the first pass and use the server’s sort order with a stable tie-breaker. Surface distinct errors for rejected credentials and unsupported Session/account. [JMAP Core, Session object](https://www.rfc-editor.org/rfc/rfc8620.html#section-2) · [JMAP Mail, mailboxes](https://www.rfc-editor.org/rfc/rfc8621.html#section-2)
2. **Load a page.** Run `Email/query` filtered by `inMailbox` for the selected folder, sorted by `receivedAt` descending. Fetch summary fields by ID with `Email/get` and rebuild the page in query order. Start with up to 30 IDs per page, respect the server's query limit and `maxObjectsInGet`, and track paging from queried IDs, including IDs reported missing during the get. Correlate method replies by call ID and handle method errors within HTTP success responses. Use the last queried ID as the next anchor with `anchorOffset: 1`. Compare `queryState` across pages. On a changed query state or `anchorNotFound`, invalidate the paging cursor and prompt for a refresh to restart at the head. Keep the previously displayed rows visible during recovery. Guard against duplicate IDs and repeated anchors. End when the effective page is exhausted, accounting for any server-reported limit. [JMAP Core, standard methods](https://www.rfc-editor.org/rfc/rfc8620.html#section-5) · [JMAP Mail, Email/query](https://www.rfc-editor.org/rfc/rfc8621.html#section-4.4)
3. **Read a message.** Run a separate `Email/get` for the selected ID, requesting headers used by the UI and the `textBody`, `htmlBody`, and `bodyValues` properties. Enable `fetchTextBodyValues` and `fetchHTMLBodyValues`, set a positive `maxBodyValueBytes`, and join body values by part ID in the order supplied by the server. Prefer plain-text parts. Where the server supplies only HTML for the body, extract visible text locally with a parser and render it as inert text in a native reader. Skip script and style contents, keep links as text, and issue no requests for remote images or other message resources. Show a truncation indicator and handle missing or invalid body data explicitly. Distinguish an ID in `notFound` from a request failure. [JMAP Mail, Email/get](https://www.rfc-editor.org/rfc/rfc8621.html#section-4.2)

## Reactive state and lifecycle

- Use `app!(state = ..., view = ...)` to keep the pool, connection state, and mail state across Android activity recreation and iOS scene reconnection. Keep native navigation, drawer state, and viewport measurement local to the mounted view.
- Drive connection, page, and detail requests with explicit signal inputs. Use `create_resource` with `run_in_background` for HTTP, decoding, and body conversion. The [async search demo](../demos/async-search-demo/src/lib.rs) shows the worker pattern. Tag page results with connection, folder, and paging generation. Tag detail results with connection, folder, and selection request. Cancel superseded work and ignore stale results after switching folders, refreshing, reconnecting, or forgetting the connection.
- Publish pages only when the current request completes. Use `ListState::visible_range()` for prefetch, admit one page request at a time, and suppress automatic retry loops. Refresh starts a new paging generation and replaces rows on success. Preserve the message selection within the same folder across refreshes.
- Use the framework theme, native focus behavior, and accessibility metadata. Check keyboard navigation, large text, screen-reader traversal, row selection, and status announcements on real backends. Record unmet behavior as a gap.

## Gap log and roadmap

Start `demos/jmap-client/gaps.md` with the first implementation PR. Update it as each milestone uncovers a gap. Give each entry an affected flow and backend, a reproduction or observation, user impact, the workaround or placeholder and its limits, the proposed framework or tooling follow-up, and a verification criterion. Link related issues and validation evidence. Mark candidates as confirmed only after inspection or reproduction. Label fixture-only paths and placeholders in the demo so they are visible during validation.

These are the initial areas to investigate.

| Area | Starting point for the demo | Evidence to collect |
| --- | --- | --- |
| Responsive layout | Reactive exposes content insets and initial window size. Prototype an app-local observer for live content width at the native host, in logical units. Publish changed measurements outside active layout. Use a fixed compact placeholder on an unsupported backend while documenting the limitation. | Initial measurement, resize, disposal, and layout behavior on each backend. |
| Drawer and navigation | Prototype a leading overlay with `Stack` and existing controls. Where the prototype cannot provide accessible modality or reliable Back, use a folder picker in the existing `Sheet` as a labeled fallback. Follow the [architecture principles](architecture-principles.md) for any shared host proposal. | Focus containment and restoration, background input blocking, scrim dismissal, and Back/Escape behavior on each backend. |
| App storage and packaging | Resolve private app-data locations in a small app-local adapter and open SQLite through the demo’s normal build and run paths. | Directory and backup behavior, app recreation, migration failures, and SQLx/SQLite build or linking friction on the packaged targets. |
| Credential protection | Keep the typed SQLite store for this demo. | Identify where production apps would need platform secret storage, backup controls, and a migration path for existing config. |
| List and reading ergonomics | Use existing list, focus, and text widgets. | Verify scroll restoration, keyboard and screen-reader navigation, selection semantics, and long-message rendering. Record concrete failures and reproducible steps. |

Keep workarounds local to the demo where possible. If a gap blocks the next milestone and has no usable fallback, document it and propose the smallest shared change separately. The demo can close with open gaps.

At closeout, turn the confirmed gaps into a prioritized backlog with dependencies, affected platforms, and acceptance checks. Put reusable framework and tooling work into the appropriate phases of the [Reactive roadmap](roadmap.md) and link each item back to its evidence in the gap log. Prioritize blockers first, then cross-platform parity and ergonomics. Keep demo-specific follow-ups in the demo log.

## Delivery sequence

1. **Fixture-driven shell.** Register the demo crate and document how to run it. Build setup and the three panes against a fake reader. Wire viewport observation, the narrow drawer, Back, and list restoration on AppKit and Android. Start the gap log and record any fallbacks.
2. **Persistent setup and online browsing.** Add the typed SQLx store, startup and reconnect flows, and the live JMAP handshake, folder selection, pagination, and refresh. Declare Android `INTERNET` through `package.metadata.reactive.android`. Verify relaunch with a dedicated test account.
3. **Reading and closeout.** Add message retrieval and inert text rendering. Exercise UIKit, GTK, and WinUI alongside AppKit and Android. Document actual coverage and workarounds, then publish the prioritized roadmap follow-ups.

## Acceptance checks

- SQLx tests use temporary database files to verify migration, empty startup, round-trip, replacement, persistence after reopening, and deletion. State tests cover storage errors, invalid saved credentials, and a pending save racing with forget.
- Protocol fixtures cover missing capabilities, empty folders, rejected credentials, cross-origin redirects and API URLs, per-method errors, page ordering, server limits, missing IDs, stale anchors, and HTML-only, truncated, or missing bodies. Assert that requests use only the planned read methods and never fetch message-supplied URLs.
- State and `MockPlatform` tests cover switching folders during an append or detail request, refresh overlapping append, rapid selection changes, retry, and disconnect. Resize alone should reuse the current folder and message data. Stale results must never render under a different folder or selection.
- Native smoke tests connect, switch folders, browse a multi-page list, read a message, and relaunch into the saved account. Exercise the drawer and Back, resize across the breakpoint with a message open, verify list position, and reach the setup action with the keyboard visible. Check large text, keyboard focus, and a screen reader. Live verification uses a dedicated account outside routine CI.
- The closeout links each confirmed gap to a roadmap item or records why it remains demo-specific. It lists which flows each backend actually exercised and where a placeholder or workaround is still in use.
