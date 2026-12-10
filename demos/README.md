# Reactive Documentation Demos

This directory is a **standalone Cargo workspace** (not a member of the root repository workspace) containing five progressive demo apps that accompany the [Reactive User Manual](../docs/manual/README.md), plus a read-only JMAP mail browser.

For now, `[workspace.dependencies]` in `demos/Cargo.toml` points to `../reactive` via a local `path` dependency. Once `reactive` is published to crates.io, switching the demos over is a one-line change in `demos/Cargo.toml`.

## The Progression

| # | Crate | Manual Area | What It Demonstrates |
|---|---|---|---|
| 1 | [`counter-demo`](./counter-demo/src/lib.rs) | Parts 1–2: Quick Start & Core Reactivity | `reactive::app!`, `StoredSignal`, computed closures vs. `create_memo`, `Show`, `Flex`, `SurfaceStyle` |
| 2 | [`form-demo`](./form-demo/src/lib.rs) | Parts 2–3: Forms, Focus, Context & Styling | `TextInput`, `SecureInput`, `FocusHandle`, `Picker`, `Toggle`, `ScrollView`, `Alert`, `ContextKey`, `COLOR_SCHEME`, `Accessibility` |
| 3 | [`async-search-demo`](./async-search-demo/src/lib.rs) | Part 2: Async, Streams & Control Flow | `create_resource` + `ResourceState`, `create_stream`, Tokio + live Hacker News Algolia Search API, `Match` + `extract!`, `on_cleanup` |
| 4 | [`endless-feed-demo`](./endless-feed-demo/src/lib.rs) | Parts 2–5: Lists, Pagination & State Survival | `LazyList` sections (`item`, `items_keyed`, `item_when`), `ListState::visible_range()` infinite scroll, live paginated HN Algolia API, `NavigationStack`, `ContextMenu`, `app!(state = ..., view = ...)` |
| 5 | [`notes-demo`](./notes-demo/src/lib.rs) | Part 5: Generic Components & Testing | Platform-generic `fn<P: Platform>` components, `ContextKey` store, `APP_LIFECYCLE`/`LOCALE`/`LAYOUT_DIRECTION`, headless `MockPlatform` + `TestHarness` tests |

## Running & Testing

Run from inside the `demos/` directory:

```bash
cd demos

# Desktop (AppKit on macOS, GTK on Linux, WinUI on Windows)
cargo run -p counter-demo
cargo run -p form-demo
cargo run -p async-search-demo
cargo run -p endless-feed-demo
cargo run -p notes-demo

# Headless component tests (no display server or simulator required)
cargo test -p notes-demo

# Mobile / packaged targets via cargo-reactive
cargo reactive run --target ios -p endless-feed-demo
cargo reactive run --target android -p endless-feed-demo
```

## JMAP Mail

[JMAP Mail](jmap-client/src/lib.rs) connects one account using an HTTPS JMAP
Session URL and a bearer token. **Connect** validates the account, saves the
settings in a local SQLite database, and opens the inbox or first readable
folder. The app reconnects on launch. Browse messages by folder, scroll to
fetch more, or choose **Refresh** to reload from the newest messages.

Use a dedicated test account. The demo stores the token as text in its private
app-data directory. **Disconnect and forget** removes the saved connection.
Open a message to load its headers and body. The reader renders plain text and
extracts readable text from HTML messages without loading remote resources.
It shows when a message was removed, its body is unavailable or truncated, or
the request can be retried. Browsing never changes read status.

**Open sample mailbox** exercises the same shell with offline messages, including
sample bodies. Its Inbox starts with 12 messages, Archive has six, and Drafts is
empty. The sample mailbox leaves any saved connection settings alone.

Run from inside the `demos/` directory.

```bash
cargo run -p jmap-client                   # macOS, Linux, or Windows
cargo reactive run --target ios -p jmap-client
cargo reactive run --target android -p jmap-client
cargo test -p jmap-client
```

See the [gap log](jmap-client/gaps.md) for backend behavior and native coverage.
