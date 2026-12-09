//! Async-loading endless `LazyList` backed by the public Hacker News Algolia API
//! (`https://hn.algolia.com/api/v1/search_by_date`).
//!
//! Demonstrates:
//! - `LazyList` sections (`item`, `items_keyed`, conditional `item_when` footers)
//! - `ListState::visible_range()` triggering automatic infinite-scroll pagination
//! - `create_resource` + Tokio for async page fetching, error handling, and retry
//! - `NavigationStack` detail drill-down and `ContextMenu` bookmarking
//! - `app!(state = ..., view = ...)` so feed state and scroll position survive
//!   Android activity recreation and iOS scene reconnection
//! - `WINDOW_INSETS` safe-area padding for edge-to-edge content outside iOS

use reactive::core::ContextKey;
use reactive::prelude::*;
use serde::Deserialize;
use std::collections::HashSet;
use std::rc::Rc;

reactive::app!(state = setup_state, view = setup_view);

const PAGE_SIZE: usize = 20;
const PREFETCH_THRESHOLD: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Category {
    FrontPage,
    Latest,
    ShowHn,
    AskHn,
}

impl Category {
    const ALL: [Self; 4] = [Self::FrontPage, Self::Latest, Self::ShowHn, Self::AskHn];

    fn label(self) -> &'static str {
        match self {
            Self::FrontPage => "Front Page",
            Self::Latest => "Latest",
            Self::ShowHn => "Show HN",
            Self::AskHn => "Ask HN",
        }
    }

    fn api_tag(self) -> &'static str {
        match self {
            Self::FrontPage => "front_page",
            Self::Latest => "story",
            Self::ShowHn => "show_hn",
            Self::AskHn => "ask_hn",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Story {
    #[serde(rename = "objectID")]
    id: String,
    title: Option<String>,
    author: Option<String>,
    points: Option<u32>,
    num_comments: Option<u32>,
    url: Option<String>,
    created_at: Option<String>,
}

#[derive(Deserialize)]
struct PageResponse {
    hits: Vec<Story>,
    page: usize,
    #[serde(rename = "nbPages")]
    nb_pages: usize,
}

#[derive(Clone, Debug, PartialEq)]
struct PageRequest {
    category: Category,
    page: usize,
    generation: u64,
    retry_tick: u64,
}

#[derive(Clone, Debug, PartialEq)]
struct PageResult {
    request: PageRequest,
    outcome: Result<(Vec<Story>, bool), String>,
}

#[derive(Clone)]
enum Route {
    Feed,
    Detail(Story),
}

#[derive(Clone)]
struct FeedState {
    category: StoredSignal<Category>,
    stories: StoredSignal<Rc<[Story]>>,
    bookmarks: StoredSignal<HashSet<String>>,
    request: StoredSignal<PageRequest>,
    loading: StoredSignal<bool>,
    has_more: StoredSignal<bool>,
    error: StoredSignal<Option<String>>,
    last_applied: StoredSignal<Option<PageRequest>>,
    list_state: ListState,
    nav: NavStack<Route>,
}

static FEED_STATE: ContextKey<FeedState> = ContextKey::new();

async fn fetch_page(request: PageRequest) -> PageResult {
    let endpoint = match request.category {
        Category::FrontPage => "https://hn.algolia.com/api/v1/search",
        _ => "https://hn.algolia.com/api/v1/search_by_date",
    };

    let page_str = request.page.to_string();
    let hits_str = PAGE_SIZE.to_string();
    static CLIENT: std::sync::LazyLock<reqwest::Client> =
        std::sync::LazyLock::new(reqwest::Client::new);
    let outcome = match CLIENT
        .get(endpoint)
        .query(&[
            ("tags", request.category.api_tag()),
            ("page", page_str.as_str()),
            ("hitsPerPage", hits_str.as_str()),
        ])
        .send()
        .await
    {
        Ok(resp) => match resp.error_for_status() {
            Ok(ok) => match ok.json::<PageResponse>().await {
                Ok(data) => {
                    let has_more = data.page + 1 < data.nb_pages && !data.hits.is_empty();
                    Ok((data.hits, has_more))
                }
                Err(err) => Err(format!("JSON decode error: {err}")),
            },
            Err(err) => Err(format!("HTTP error: {err}")),
        },
        Err(err) => Err(format!("Network error: {err}")),
    };

    PageResult { request, outcome }
}

/// Runs once per app process; state provided here survives host recreation.
fn setup_state(ctx: &mut SetupContext) {
    let initial_request = PageRequest {
        category: Category::FrontPage,
        page: 0,
        generation: 0,
        retry_tick: 0,
    };

    let state = FeedState {
        category: ctx.create_signal(Category::FrontPage),
        stories: ctx.create_signal(Rc::from([])),
        bookmarks: ctx.create_signal(HashSet::new()),
        request: ctx.create_signal(initial_request),
        loading: ctx.create_signal(true),
        has_more: ctx.create_signal(true),
        error: ctx.create_signal(None),
        last_applied: ctx.create_signal(None),
        list_state: ListState::new(ctx),
        nav: NavStack::new(ctx, Route::Feed),
    };

    // Async page fetcher driven by `state.request`.
    let page_resource = ctx.create_resource(state.request.clone(), |request| async move {
        reactive::run_in_background(fetch_page(request.clone()))
            .await
            .unwrap_or_else(|err| PageResult {
                request,
                outcome: Err(format!("Page task failed: {err}")),
            })
    });

    // Apply completed pages into `stories` and update loading / error / has_more.
    {
        let state = state.clone();
        ctx.create_effect(move |_, _| match page_resource.read() {
            ResourceState::Loading(_) => {
                state.loading.update_if_changes(true);
                state.error.update_if_changes(None);
            }
            ResourceState::Ready(result) => {
                // Ignore stale results if the user switched category or refreshed.
                let current_req = state.request.read();
                if result.request.generation != current_req.generation {
                    return;
                }
                if state.last_applied.read().as_ref() == Some(&result.request) {
                    return;
                }
                state.last_applied.update(Some(result.request.clone()));
                state.loading.update_if_changes(false);

                match result.outcome {
                    Ok((new_hits, more)) => {
                        state.error.update_if_changes(None);
                        state.has_more.update_if_changes(more);

                        let existing = state.stories.read();
                        let mut merged: Vec<Story> = if result.request.page == 0 {
                            Vec::with_capacity(new_hits.len())
                        } else {
                            existing.to_vec()
                        };
                        let mut seen: HashSet<String> =
                            merged.iter().map(|s| s.id.clone()).collect();
                        for hit in new_hits {
                            if seen.insert(hit.id.clone()) {
                                merged.push(hit);
                            }
                        }
                        state.stories.update(Rc::from(merged));
                    }
                    Err(msg) => {
                        state.error.update(Some(msg));
                    }
                }
            }
        });
    }

    // Infinite scroll trigger: watch `ListState::visible_range()` and request
    // the next page whenever the user scrolls within `PREFETCH_THRESHOLD` rows
    // of the end of the loaded items.
    {
        let state = state.clone();
        let visible_range = state.list_state.visible_range();
        ctx.create_effect(move |_, _| {
            let range = visible_range.read();
            let count = state.stories.read().len();
            let loading = state.loading.read();
            let has_more = state.has_more.read();
            let has_error = state.error.read().is_some();

            if count > 0
                && !loading
                && has_more
                && !has_error
                && range.end + PREFETCH_THRESHOLD >= count
            {
                let mut next = state.request.read();
                next.page += 1;
                next.retry_tick = 0;
                state.loading.update_if_changes(true);
                state.request.update(next);
            }
        });
    }

    ctx.provide_context(&FEED_STATE, state);
}

fn setup_view(ctx: &mut SetupContext) {
    let state = ctx
        .use_context(&FEED_STATE)
        .expect("FEED_STATE provided in setup_state")
        .read();

    ctx.child(
        Window::new(
            "Endless Feed Demo — Hacker News",
            move |ctx: &mut SetupContext| {
                let nav = state.nav.clone();
                let state_for_routes = state.clone();

                ctx.child(
                    NavigationStack::new(nav, move |route| match &*route {
                        Route::Feed => {
                            let state = state_for_routes.clone();
                            Box::new(move |ctx: &mut SetupContext| feed_screen(ctx, state))
                        }
                        Route::Detail(story) => {
                            let state = state_for_routes.clone();
                            let story = story.clone();
                            Box::new(move |ctx: &mut SetupContext| detail_screen(ctx, state, story))
                        }
                    })
                    .title(|route| match route {
                        Route::Feed => "Hacker News Feed".into(),
                        Route::Detail(_) => "Story Details".into(),
                    }),
                );
            },
            640.0,
            680.0,
        )
        .edge_to_edge(true),
    );
}

fn reset_feed(state: &FeedState, category: Category) {
    let prev = state.request.read();
    state.category.update_if_changes(category);
    state.stories.update(Rc::from([]));
    state.has_more.update(true);
    state.error.update(None);
    state.loading.update(true);
    state.list_state.scroll_to(0, ScrollAlign::Start, false);
    state.request.update(PageRequest {
        category,
        page: 0,
        generation: prev.generation + 1,
        retry_tick: 0,
    });
}

fn feed_screen(ctx: &mut SetupContext, state: FeedState) {
    let insets = ctx.use_context(&WINDOW_INSETS);
    let root_padding = {
        let insets = insets.clone();
        move || {
            // UIKit's navigation controller already places the screen inside
            // the safe area and below the navigation bar.
            if cfg!(target_os = "ios") {
                return EdgeInsets::all(12);
            }
            let safe = insets
                .as_ref()
                .map(|s| s.read().safe_area)
                .unwrap_or_default();
            EdgeInsets {
                top: safe.top + 12,
                right: safe.right + 12,
                bottom: safe.bottom + 12,
                left: safe.left + 12,
            }
        }
    };

    ctx.child(
        Flex::new(
            FlexProps {
                direction: FlexDirection::Column,
                align_items: AlignItems::Stretch,
                gap: FlexUnit::Absolute(10),
                ..Default::default()
            }
            .into_signal(),
        )
        .modifier(Modifier::new().paddings(root_padding))
        .with_child({
            let state = state.clone();
            move |_| category_bar(state)
        })
        .with_child(move |scope| {
            endless_list(state).modifier(
                Modifier::new()
                    .with(scope.flex_grow(), 1.0_f32)
                    .with(scope.flex_shrink(), 1.0_f32)
                    .with(scope.flex_basis(), FlexUnit::Absolute(0).into_signal()),
            )
        }),
    );
}

fn category_bar(state: FeedState) -> Flex {
    let mut row = Flex::new(
        FlexProps {
            direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            gap: FlexUnit::Absolute(8),
            wrap: FlexWrap::Wrap,
            ..Default::default()
        }
        .into_signal(),
    );

    for cat in Category::ALL {
        let state = state.clone();
        row = row.with_child(move |_| {
            let label_cat = state.category.clone();
            let enabled_cat = state.category.clone();
            Button::new(
                move || {
                    if label_cat.read() == cat {
                        format!("• {}", cat.label())
                    } else {
                        cat.label().to_string()
                    }
                },
                move || reset_feed(&state, cat),
            )
            .enabled(move || enabled_cat.read() != cat)
        });
    }

    row = row.with_child(move |_| {
        Button::new("Refresh", move || {
            let current = state.category.read();
            reset_feed(&state, current);
        })
    });

    row
}

fn endless_list(state: FeedState) -> LazyList {
    let list_state = state.list_state.clone();
    LazyList::new(move |list| {
        // Section 1: Summary header
        {
            let state = state.clone();
            list.item(move || {
                let category = state.category.clone();
                let stories = state.stories.clone();
                let bookmarks = state.bookmarks.clone();
                Flex::new(
                    FlexProps {
                        direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::SpaceBetween,
                        ..Default::default()
                    }
                    .into_signal(),
                )
                .modifier(Modifier::new().paddings(EdgeInsets::symmetric(6, 4)))
                .with_child(move |_| {
                    Label::new(move || {
                        format!(
                            "{}  ·  {} loaded",
                            category.read().label(),
                            stories.read().len()
                        )
                    })
                    .font_size(13.0)
                    .font_weight(FontWeight::Semibold.into_signal())
                    .color(Color::SecondaryLabel.into_signal())
                })
                .with_child(move |_| {
                    Label::new(move || format!("{} bookmarked", bookmarks.read().len()))
                        .font_size(12.0)
                        .color(Color::Accent.into_signal())
                })
            });
        }

        // Section 2: Keyed story rows
        {
            let stories = state.stories.clone();
            let bookmarks = state.bookmarks.clone();
            let nav = state.nav.clone();
            list.items_keyed(
                stories,
                |story: &Story| story.id.clone(),
                move |item: ReadStoredSignal<Story>| {
                    story_row(item, bookmarks.clone(), nav.clone())
                },
            );
        }

        // Section 3: Conditional loading footer
        {
            let loading = state.loading.clone();
            let request = state.request.clone();
            list.item_when(
                move || loading.read(),
                move || {
                    let request = request.clone();
                    Flex::new(
                        FlexProps {
                            direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::Center,
                            gap: FlexUnit::Absolute(10),
                            ..Default::default()
                        }
                        .into_signal(),
                    )
                    .modifier(Modifier::new().paddings(EdgeInsets::all(16)))
                    .with_child(|_| ProgressIndicator::new_spinner())
                    .with_child(move |_| {
                        Label::new(move || format!("Loading page {}…", request.read().page + 1))
                            .color(Color::SecondaryLabel.into_signal())
                    })
                },
            );
        }

        // Section 4: Conditional error + retry footer
        {
            let error = state.error.clone();
            let retry_state = state.clone();
            list.item_when(
                move || error.read().is_some(),
                move || {
                    let error = retry_state.error.clone();
                    let retry_state = retry_state.clone();
                    Flex::new(
                        FlexProps {
                            direction: FlexDirection::Column,
                            align_items: AlignItems::Center,
                            gap: FlexUnit::Absolute(8),
                            ..Default::default()
                        }
                        .into_signal(),
                    )
                    .modifier(Modifier::new().paddings(EdgeInsets::all(16)))
                    .with_child(move |_| {
                        Label::new(move || {
                            error
                                .read()
                                .unwrap_or_else(|| "Failed to load page.".to_string())
                        })
                        .color(Color::Destructive.into_signal())
                        .font_size(13.0)
                    })
                    .with_child(move |_| {
                        Button::new("Retry Page", move || {
                            let mut next = retry_state.request.read();
                            next.retry_tick += 1;
                            retry_state.error.update(None);
                            retry_state.loading.update(true);
                            retry_state.request.update(next);
                        })
                        .role(ButtonRole::Primary)
                    })
                },
            );
        }

        // Section 5: Conditional end-of-feed footer
        {
            let has_more = state.has_more.clone();
            let loading = state.loading.clone();
            let stories = state.stories.clone();
            list.item_when(
                move || !has_more.read() && !loading.read() && !stories.read().is_empty(),
                || {
                    Flex::new(
                        FlexProps {
                            direction: FlexDirection::Row,
                            justify_content: JustifyContent::Center,
                            ..Default::default()
                        }
                        .into_signal(),
                    )
                    .modifier(Modifier::new().paddings(EdgeInsets::all(16)))
                    .with_child(|_| {
                        Label::new("You've reached the end of the feed.")
                            .font_size(12.0)
                            .color(Color::SecondaryLabel.into_signal())
                    })
                },
            );
        }
    })
    .state(list_state)
}

fn story_row(
    item: ReadStoredSignal<Story>,
    bookmarks: StoredSignal<HashSet<String>>,
    nav: NavStack<Route>,
) -> ContextMenu {
    let menu_item = item.clone();
    let menu_bookmarks = bookmarks.clone();
    let open_item = item.clone();
    let open_nav = nav.clone();

    let card = Pressable::new(
        move |_| {
            let title_item = item.clone();
            let meta_item = item.clone();
            let badge_item = item;
            let badge_bookmarks = bookmarks;

            Flex::new(
                FlexProps {
                    direction: FlexDirection::Column,
                    gap: FlexUnit::Absolute(4),
                    ..Default::default()
                }
                .into_signal(),
            )
            .modifier(Modifier::new().paddings(EdgeInsets::all(12)))
            .surface_style(
                SurfaceStyle {
                    background: Some(Color::SecondaryBackground),
                    corner_radius: 10.0,
                    border: Some((1.0, Color::Separator)),
                    opacity: 1.0,
                }
                .into_signal(),
            )
            .with_child(move |_| {
                Label::new(move || {
                    let story = title_item.read();
                    let prefix = if badge_bookmarks.read().contains(&story.id) {
                        "★ "
                    } else {
                        ""
                    };
                    format!(
                        "{prefix}{}",
                        story.title.as_deref().unwrap_or("(Untitled story)")
                    )
                })
                .font_weight(FontWeight::Semibold.into_signal())
                .max_lines(Some(2).into_signal())
            })
            .with_child(move |_| {
                Label::new(move || {
                    let s = meta_item.read();
                    format!(
                        "{} pts · {} comments · by {}",
                        s.points.unwrap_or(0),
                        s.num_comments.unwrap_or(0),
                        s.author.as_deref().unwrap_or("unknown"),
                    )
                })
                .font_size(12.0)
                .color(Color::SecondaryLabel.into_signal())
            })
            .with_child(move |_| {
                Label::new(move || badge_item.read().url.unwrap_or_default())
                    .font_size(11.0)
                    .color(Color::Accent.into_signal())
                    .max_lines(Some(1).into_signal())
            })
        },
        move || {
            open_nav.push(Route::Detail(open_item.read()));
        },
    );

    ContextMenu::new(card).item("Toggle Bookmark", move || {
        let id = menu_item.read().id;
        let mut set = menu_bookmarks.read();
        if !set.remove(&id) {
            set.insert(id);
        }
        menu_bookmarks.update(set);
    })
}

fn detail_screen(ctx: &mut SetupContext, state: FeedState, story: Story) {
    let story_id = story.id.clone();
    let title = story
        .title
        .clone()
        .unwrap_or_else(|| "(Untitled story)".to_string());
    let meta = format!(
        "{} points · {} comments · by {}",
        story.points.unwrap_or(0),
        story.num_comments.unwrap_or(0),
        story.author.as_deref().unwrap_or("unknown"),
    );
    let url = story
        .url
        .clone()
        .unwrap_or_else(|| "No external URL (text post)".to_string());
    let created_at = story.created_at.clone().unwrap_or_default();

    ctx.child(
        Flex::new(
            FlexProps {
                direction: FlexDirection::Column,
                gap: FlexUnit::Absolute(14),
                ..Default::default()
            }
            .into_signal(),
        )
        .modifier(Modifier::new().paddings(EdgeInsets::all(20)))
        .with_child(move |_| {
            Label::new(title)
                .font_size(22.0)
                .font_weight(FontWeight::Bold.into_signal())
        })
        .with_child(move |_| Label::new(meta).color(Color::SecondaryLabel.into_signal()))
        .with_child(move |_| {
            Label::new(url)
                .color(Color::Accent.into_signal())
                .font_size(13.0)
        })
        .with_child(move |_| {
            Label::new(format!("Posted: {created_at}"))
                .font_size(12.0)
                .color(Color::SecondaryLabel.into_signal())
        })
        .with_child(|_| Divider::new(DividerOrientation::Horizontal))
        .with_child({
            let bookmarks = state.bookmarks.clone();
            let nav = state.nav.clone();
            move |_| {
                let label_bm = bookmarks.clone();
                let label_id = story_id.clone();
                Flex::new(
                    FlexProps {
                        direction: FlexDirection::Row,
                        gap: FlexUnit::Absolute(10),
                        ..Default::default()
                    }
                    .into_signal(),
                )
                .with_child(move |_| {
                    Button::new(
                        move || {
                            if label_bm.read().contains(&label_id) {
                                "Remove Bookmark".to_string()
                            } else {
                                "Bookmark Story".to_string()
                            }
                        },
                        move || {
                            let mut set = bookmarks.read();
                            if !set.remove(&story_id) {
                                set.insert(story_id.clone());
                            }
                            bookmarks.update(set);
                        },
                    )
                    .role(ButtonRole::Primary)
                })
                .with_child(move |_| {
                    Button::new("Back to Feed", move || {
                        nav.pop();
                    })
                })
            }
        }),
    );
}
