# Reactive Documentation Demos

This directory is a **standalone Cargo workspace** (not a member of the root repository workspace) containing five progressive demo apps that accompany the [Reactive User Manual](../docs/manual/README.md), plus a fixture-driven mail reader.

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

[JMAP Mail](jmap-client/src/lib.rs) is the fixture-driven first milestone of the
[read-only JMAP client](../docs/jmap-client-plan.md). Choose **Open sample mailbox**
to browse the inbox, open individual messages, and try the folder picker. The Inbox
starts with 12 messages. Scroll to **Load more messages** to reveal the next page.
Archive has six sample messages and Drafts is empty.

The setup form accepts a sample HTTPS Session URL and masked token as a local UI
check. Use dummy values. All mail and settings are kept in memory, and the demo makes
no network requests.

Run from inside the `demos/` directory.

```bash
cargo run -p jmap-client
cargo reactive run --target ios -p jmap-client
cargo reactive run --target android -p jmap-client
cargo test -p jmap-client
```

See the [gap log](jmap-client/gaps.md) for backend behavior and native coverage.
