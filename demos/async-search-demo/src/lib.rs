//! Live async search against the public Hacker News Algolia API
//! (`https://hn.algolia.com/api/v1/search`) demonstrating `create_resource`,
//! `ResourceState::Loading(Option<T>)` stale-while-revalidate, `create_stream`,
//! `Match` + `extract!`, Tokio integration, and `on_cleanup`.

use futures::stream;
use reactive::core::extract;
use reactive::prelude::*;
use serde::Deserialize;
use std::rc::Rc;
use std::time::Duration;

reactive::app!(app);

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct SearchHit {
    #[serde(rename = "objectID")]
    id: String,
    title: Option<String>,
    author: Option<String>,
    points: Option<u32>,
    num_comments: Option<u32>,
    url: Option<String>,
}

#[derive(Deserialize)]
struct SearchResponse {
    hits: Vec<SearchHit>,
    #[serde(rename = "nbHits")]
    total_hits: usize,
}

#[derive(Clone, Debug, PartialEq)]
enum SearchOutcome {
    EmptyQuery,
    Results {
        query: String,
        total_hits: usize,
        hits: Rc<[SearchHit]>,
    },
    Error(String),
}

async fn search_hn(query: String) -> SearchOutcome {
    let trimmed = query.trim().to_string();
    if trimmed.is_empty() {
        return SearchOutcome::EmptyQuery;
    }

    // Small debounce delay: if the user keeps typing, `create_resource` cancels
    // this in-flight future before the network request is even sent.
    tokio::time::sleep(Duration::from_millis(300)).await;

    let client = reqwest::Client::new();
    let response = client
        .get("https://hn.algolia.com/api/v1/search")
        .query(&[
            ("query", trimmed.as_str()),
            ("tags", "story"),
            ("hitsPerPage", "20"),
        ])
        .send()
        .await;

    match response {
        Ok(resp) => match resp.error_for_status() {
            Ok(ok) => match ok.json::<SearchResponse>().await {
                Ok(data) => SearchOutcome::Results {
                    query: trimmed,
                    total_hits: data.total_hits,
                    hits: data.hits.into(),
                },
                Err(err) => SearchOutcome::Error(format!("Failed to parse response: {err}")),
            },
            Err(err) => SearchOutcome::Error(format!("HTTP error: {err}")),
        },
        Err(err) => SearchOutcome::Error(format!("Network error: {err}")),
    }
}

fn app(ctx: &mut SetupContext) {
    ctx.child(
        Window::new(
            "Async Search Demo — Hacker News",
            search_screen,
            620.0,
            560.0,
        )
        .edge_to_edge(true),
    );
}

fn search_screen(ctx: &mut SetupContext) {
    let query_editor = TextEditor::new(ctx, "rust");
    let reload_tick = ctx.create_signal(0_u64);

    // Live elapsed-seconds stream demonstrating `create_stream` with Tokio.
    let uptime_secs: ReadStoredSignal<u64> = ctx.create_stream(0_u64, (), |_| {
        stream::unfold(0_u64, |tick| async move {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let next = tick + 1;
            Some((next, next))
        })
    });

    // Mirror the editor's text into a signal with `update_if_changes` so caret
    // movement or selection changes (which still bump the editor revision) do
    // not restart the resource for an unchanged query.
    let query_text = ctx.create_signal(query_editor.text());
    {
        let query_editor = query_editor.clone();
        let query_text = query_text.clone();
        ctx.create_effect(move |_, _| {
            query_text.update_if_changes(query_editor.text());
        });
    }

    // Combine query text + manual retry tick as the resource input.
    let search_input = {
        let query_text = query_text.clone();
        let reload_tick = reload_tick.clone();
        move || (query_text.read(), reload_tick.read())
    };

    let resource: ReadStoredSignal<ResourceState<SearchOutcome>> =
        ctx.create_resource(search_input, |(query, _tick)| search_hn(query));

    ctx.on_cleanup(|| {
        // Demonstrates component cleanup when the window closes.
    });

    let insets = ctx.use_context(&WINDOW_INSETS);
    let root_padding = {
        let insets = insets.clone();
        move || {
            let safe = insets
                .as_ref()
                .map(|s| s.read().safe_area)
                .unwrap_or_default();
            EdgeInsets {
                top: safe.top + 16,
                right: safe.right + 16,
                bottom: safe.bottom + 16,
                left: safe.left + 16,
            }
        }
    };

    ctx.child(
        Flex::new(
            FlexProps {
                direction: FlexDirection::Column,
                align_items: AlignItems::Stretch,
                gap: FlexUnit::Absolute(12),
                ..Default::default()
            }
            .into_signal(),
        )
        .modifier(Modifier::new().paddings(root_padding))
        .with_child({
            let uptime_secs = uptime_secs.clone();
            move |_| {
                Flex::new(
                    FlexProps {
                        direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::SpaceBetween,
                        ..Default::default()
                    }
                    .into_signal(),
                )
                .with_child(|_| {
                    Label::new("Hacker News Live Search")
                        .font_size(20.0)
                        .font_weight(FontWeight::Bold.into_signal())
                })
                .with_child(move |_| {
                    Label::new(move || format!("Session: {}s", uptime_secs.read()))
                        .font_size(12.0)
                        .color(Color::SecondaryLabel.into_signal())
                })
            }
        })
        .with_child({
            let query_editor = query_editor.clone();
            let reload_tick = reload_tick.clone();
            move |_| {
                let retry_tick = reload_tick.clone();
                let submit_tick = reload_tick.clone();
                Flex::new(
                    FlexProps {
                        direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        gap: FlexUnit::Absolute(8),
                        ..Default::default()
                    }
                    .into_signal(),
                )
                .with_child(move |scope| {
                    TextInput::new(query_editor)
                        .placeholder("Search stories (e.g. rust, webassembly, sqlite)…")
                        .single_line(true)
                        .return_key(ReturnKey::Search, move || {
                            submit_tick.update(submit_tick.read() + 1);
                        })
                        .modifier(Modifier::new().with(scope.flex_grow(), 1.0_f32))
                })
                .with_child(move |_| {
                    Button::new("Refresh", move || {
                        retry_tick.update(retry_tick.read() + 1);
                    })
                })
            }
        })
        .with_child({
            let resource = resource.clone();
            let reload_tick = reload_tick.clone();
            move |scope| {
                Flex::new(
                    FlexProps {
                        direction: FlexDirection::Column,
                        align_items: AlignItems::Stretch,
                        ..Default::default()
                    }
                    .into_signal(),
                )
                .modifier(Modifier::new().with(scope.flex_grow(), 1.0_f32))
                .with_child(move |inner_scope| {
                    let grow_key = inner_scope.flex_grow();
                    Match::new(resource, || ())
                        .case(
                            extract!(ResourceState::Loading(prev) => prev),
                            move |prev: ReadStoredSignal<Option<SearchOutcome>>| {
                                Flex::new(
                                    FlexProps {
                                        direction: FlexDirection::Column,
                                        align_items: AlignItems::Stretch,
                                        gap: FlexUnit::Absolute(8),
                                        ..Default::default()
                                    }
                                    .into_signal(),
                                )
                                .modifier(Modifier::new().with(grow_key, 1.0_f32))
                                .with_child(|_| {
                                    Flex::new(
                                        FlexProps {
                                            direction: FlexDirection::Row,
                                            align_items: AlignItems::Center,
                                            gap: FlexUnit::Absolute(8),
                                            ..Default::default()
                                        }
                                        .into_signal(),
                                    )
                                    .with_child(|_| {
                                        ProgressIndicator::new_spinner()
                                    })
                                    .with_child(|_| {
                                        Label::new("Searching Hacker News…")
                                            .color(Color::SecondaryLabel.into_signal())
                                    })
                                })
                                .with_child(move |s| {
                                    // Stale-while-revalidate: keep showing previous results while loading.
                                    let prev_hits = move || match prev.read() {
                                        Some(SearchOutcome::Results { hits, .. }) => hits,
                                        _ => Rc::from([]),
                                    };
                                    results_list(prev_hits)
                                        .modifier(Modifier::new().with(s.flex_grow(), 1.0_f32))
                                })
                            },
                        )
                        .case(
                            extract!(ResourceState::Ready(outcome) => outcome),
                            move |outcome: ReadStoredSignal<SearchOutcome>| {
                                let retry_tick = reload_tick.clone();
                                Match::new(outcome, || ())
                                    .case(
                                        extract!(SearchOutcome::EmptyQuery => ()),
                                        |_| {
                                            Label::new("Type a search term to query Hacker News.")
                                                .color(Color::SecondaryLabel.into_signal())
                                        },
                                    )
                                    .case(
                                        extract!(SearchOutcome::Error(msg) => msg),
                                        move |msg: ReadStoredSignal<String>| {
                                            let retry_tick = retry_tick.clone();
                                            Flex::new(
                                                FlexProps {
                                                    direction: FlexDirection::Column,
                                                    gap: FlexUnit::Absolute(10),
                                                    ..Default::default()
                                                }
                                                .into_signal(),
                                            )
                                            .with_child(move |_| {
                                                Label::new(msg)
                                                    .color(Color::Destructive.into_signal())
                                            })
                                            .with_child(move |_| {
                                                Button::new("Try Again", move || {
                                                    retry_tick.update(retry_tick.read() + 1);
                                                })
                                                .role(ButtonRole::Primary)
                                            })
                                        },
                                    )
                                    .case(
                                        extract!(SearchOutcome::Results { query, total_hits, hits } => (query, total_hits, hits)),
                                        |data: ReadStoredSignal<(String, usize, Rc<[SearchHit]>)>| {
                                            let header_data = data.clone();
                                            let list_data = data;
                                            Flex::new(
                                                FlexProps {
                                                    direction: FlexDirection::Column,
                                                    align_items: AlignItems::Stretch,
                                                    gap: FlexUnit::Absolute(8),
                                                    ..Default::default()
                                                }
                                                .into_signal(),
                                            )
                                            .with_child(move |_| {
                                                Label::new(move || {
                                                    let (q, total, hits) = header_data.read();
                                                    format!(
                                                        "Showing {} of {} stories for \"{q}\"",
                                                        hits.len(),
                                                        total
                                                    )
                                                })
                                                .font_size(12.0)
                                                .color(Color::SecondaryLabel.into_signal())
                                            })
                                            .with_child(move |s| {
                                                results_list(move || list_data.read().2)
                                                    .modifier(Modifier::new().with(s.flex_grow(), 1.0_f32))
                                            })
                                        },
                                    )
                            },
                        )
                })
            }
        }),
    );
}

fn results_list(hits: impl Signal<Value = Rc<[SearchHit]>> + 'static) -> LazyList {
    LazyList::new(move |list| {
        list.items_keyed(
            hits,
            |hit: &SearchHit| hit.id.clone(),
            |item: ReadStoredSignal<SearchHit>| {
                let title_item = item.clone();
                let meta_item = item.clone();
                let url_item = item;
                Flex::new(
                    FlexProps {
                        direction: FlexDirection::Column,
                        gap: FlexUnit::Absolute(4),
                        ..Default::default()
                    }
                    .into_signal(),
                )
                .modifier(Modifier::new().paddings(EdgeInsets::all(10)))
                .surface_style(
                    SurfaceStyle {
                        background: Some(Color::SecondaryBackground),
                        corner_radius: 8.0,
                        border: Some((1.0, Color::Separator)),
                        opacity: 1.0,
                    }
                    .into_signal(),
                )
                .with_child(move |_| {
                    Label::new(move || {
                        title_item
                            .read()
                            .title
                            .unwrap_or_else(|| "(Untitled story)".to_string())
                    })
                    .font_weight(FontWeight::Semibold.into_signal())
                    .max_lines(Some(2).into_signal())
                })
                .with_child(move |_| {
                    Label::new(move || {
                        let hit = meta_item.read();
                        let author = hit.author.as_deref().unwrap_or("unknown");
                        let points = hit.points.unwrap_or(0);
                        let comments = hit.num_comments.unwrap_or(0);
                        format!("{points} pts · {comments} comments · by {author}")
                    })
                    .font_size(12.0)
                    .color(Color::SecondaryLabel.into_signal())
                })
                .with_child(move |_| {
                    Label::new(move || url_item.read().url.unwrap_or_default())
                        .font_size(11.0)
                        .color(Color::Accent.into_signal())
                        .max_lines(Some(1).into_signal())
                })
            },
        );
    })
}
