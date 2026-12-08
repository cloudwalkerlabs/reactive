# Async: Resources & Streams

UI apps constantly load data asynchronously — HTTP requests, database queries, timers, or WebSocket feeds. Reactive integrates Rust `Future`s and `Stream`s directly into the reactive graph through **`create_resource`** and **`create_stream`**.

---

## Concept & Trade-Offs

Both primitives connect an **input signal** to an async producer and expose the result as a normal `ReadStoredSignal`:

```mermaid
flowchart LR
    In["input_signal\n(e.g. user_id)"] --> Res["create_resource\nasync fn(user_id)"]
    Res -->|"input changes"| Cancel["Cancel previous Future\n→ Loading(last_ready)"]
    Res -->|"Future resolves"| Ready["Ready(data)"]
    Ready --> UI["Match / Label / List"]
```

### Pros
- **Automatic race-condition handling.** If `user_id` changes from `1` to `2` while request `1` is still in flight, request `1`'s future is dropped and ignored — stale responses can never overwrite newer state.
- **Stale-while-revalidate built in.** `ResourceState::Loading(Option<T>)` carries the last successfully loaded value while a reload is in progress, so you can show a subtle spinner over existing content instead of flashing a blank screen.
- **Tied to component lifetime.** When the owning component unmounts, the in-flight future or stream is dropped automatically.

### Cons & Gotchas
- **Requires an async runtime for I/O and timers.** Reactive's tick loop polls futures on the main thread using its own `Waker`, so pure futures work out of the box — but if your futures use Tokio timers or networking (`reqwest`, `tokio::time::sleep`), enable the `tokio` feature on the `reactive` crate so Reactive enters a multi-threaded Tokio runtime before `setup` runs:
  ```toml
  reactive = { version = "...", features = ["tokio"] }
  ```
- **Keep heavy CPU work off the main thread.** Futures are polled on the UI thread; offload blocking or CPU-heavy work with `tokio::task::spawn_blocking`.

---

## `create_resource`

`ctx.create_resource(input_signal, async_fn)` returns a `ReadStoredSignal<ResourceState<T>>`, where:

```rust
pub enum ResourceState<T> {
    Loading(Option<T>), // Carries the previous Ready value, if any
    Ready(T),
}
```

### Reactive Input Example

```rust
use reactive::core::extract;
use reactive::prelude::*;

fn user_profile(ctx: &mut SetupContext) {
    let user_id = ctx.create_signal(1_u32);

    let profile: ReadStoredSignal<ResourceState<String>> =
        ctx.create_resource(user_id.clone(), |id| async move {
            fetch_user_name(id).await
        });

    ctx.child(
        Flex::new(
            FlexProps {
                direction: FlexDirection::Column,
                gap: FlexUnit::Absolute(8),
                ..Default::default()
            }
            .into_signal(),
        )
        .with_child(move |_| {
            Button::new("Next User", move || {
                user_id.update(user_id.read() + 1);
            })
        })
        .with_child(move |_| {
            Match::new(profile, || ())
                .case(
                    extract!(ResourceState::Loading(prev) => prev),
                    |prev: ReadStoredSignal<Option<String>>| {
                        Label::new(move || match prev.read() {
                            Some(old) => format!("Loading… (was {old})"),
                            None => "Loading…".to_string(),
                        })
                    },
                )
                .case(
                    extract!(ResourceState::Ready(name) => name),
                    |name: ReadStoredSignal<String>| Label::new(name),
                )
        }),
    );
}
```

### One-Shot Resource (No Reactive Input)

Pass `()` as the input signal to run an async task once when the component mounts:

```rust
let config = ctx.create_resource((), |_| async {
    load_initial_config().await
});
```

### Manual Refetch

To trigger a refetch on demand, pair your resource with a simple `reload_tick: StoredSignal<u64>` input and increment it (`reload_tick.update(reload_tick.read() + 1)`).

---

## `create_stream`

For continuous values over time (ticks, WebSocket messages, progress updates, sensor events), use `ctx.create_stream(initial, input_signal, stream_fn)` with any `futures::Stream<Item = T>`:

```rust
use futures::stream;

fn live_feed(ctx: &mut SetupContext) {
    let channel = ctx.create_signal("general".to_string());

    let latest_message: ReadStoredSignal<String> = ctx.create_stream(
        "Connecting…".to_string(),
        channel.clone(),
        |chan| subscribe_to_channel(chan), // returns impl Stream<Item = String>
    );

    ctx.child(Label::new(latest_message));
}
```

Whenever `channel` changes, the old stream is dropped and a new stream is created for the new channel. Each emitted item updates `latest_message`, waking only the UI subscribed to it.

---

**Next:** [Part 3: Everyday Widgets →](../03-ui/widgets-overview.md)
