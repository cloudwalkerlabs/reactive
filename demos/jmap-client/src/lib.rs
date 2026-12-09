use reactive::core::ContextKey;
use reactive::prelude::*;

mod account;
mod config;
mod fixtures;
mod jmap;
mod mail;
mod panes;
mod viewport;

use account::{App, Screen};
use mail::{Folder, Mail, MessageId, Summary};

const TITLE: &str = "JMAP Mail";
const WIDE_WIDTH: usize = 960;
const FOLDERS_WIDTH: usize = 208;
const MESSAGES_WIDTH: usize = 330;
const DIVIDER_WIDTH: usize = 1;

static APP: ContextKey<App> = ContextKey::new();

fn setup_state(ctx: &mut SetupContext) {
    ctx.provide_context(&APP, App::new(ctx));
}

fn setup_view(ctx: &mut SetupContext) {
    let app = ctx.use_context(&APP).expect("app state").read();
    app.start(ctx);
    ctx.child(Window::new(
        TITLE,
        ThemeProvider::new(Theme::default().into_signal(), move |_| {
            Show::new(
                {
                    let screen = app.screen.clone();
                    move || screen.read() == Screen::Mail
                },
                {
                    let app = app.clone();
                    move || {
                        let app = app.clone();
                        Box::new(move |ctx: &mut SetupContext| mailbox(ctx, app))
                    }
                },
                move || {
                    let app = app.clone();
                    Box::new(move |ctx: &mut SetupContext| panes::setup(ctx, app))
                },
            )
        }),
        1180.0,
        720.0,
    ));
}

fn mailbox(ctx: &mut SetupContext, app: App) {
    let width = ctx.create_signal(0_usize);
    ctx.child(
        column(0)
            .surface_style(
                SurfaceStyle {
                    background: Some(Color::Background),
                    ..Default::default()
                }
                .into_signal(),
            )
            .with_child({
                let width = width.clone();
                move |_| viewport::probe(move |measured| width.update_if_changes(measured as usize))
            })
            .with_child(move |layout| {
                let fill = fill(&layout);
                Show::new(
                    {
                        let width = width.clone();
                        move || width.read() >= WIDE_WIDTH
                    },
                    {
                        let app = app.clone();
                        let fill = fill.clone();
                        move || {
                            Box::new(wide_mail(app.clone(), width.clone()).modifier(fill.clone()))
                        }
                    },
                    move || {
                        let app = app.clone();
                        let fill = fill.clone();
                        Box::new(move |ctx: &mut SetupContext| narrow_mail(ctx, app, fill))
                    },
                )
            }),
    );
}

fn wide_mail(app: App, width: StoredSignal<usize>) -> Flex {
    let mail = app.mail.clone();
    Flex::new(
        FlexProps {
            direction: FlexDirection::Row,
            align_items: AlignItems::Stretch,
            ..Default::default()
        }
        .into_signal(),
    )
    .with_child(move |_| panes::folders(app, Modifier::new().width(FOLDERS_WIDTH)))
    .with_child(|_| {
        Divider::new(DividerOrientation::Vertical).modifier(Modifier::new().width(DIVIDER_WIDTH))
    })
    .with_child({
        let mail = mail.clone();
        move |_| {
            panes::messages(mail.clone(), None, move |id| {
                mail.selected.update_if_changes(Some(id));
            })
            .modifier(Modifier::new().width(MESSAGES_WIDTH))
        }
    })
    .with_child(|_| {
        Divider::new(DividerOrientation::Vertical).modifier(Modifier::new().width(DIVIDER_WIDTH))
    })
    .with_child(move |_| {
        let viewport = width.clone();
        panes::reader(mail, None, Some(width))
            .modifier(Modifier::new().width(move || reader_width(viewport.read())))
    })
}

fn reader_width(viewport: usize) -> usize {
    viewport.saturating_sub(FOLDERS_WIDTH + MESSAGES_WIDTH + 2 * DIVIDER_WIDTH)
}

enum Route {
    Messages,
    Reader,
}

fn narrow_mail(ctx: &mut SetupContext, app: App, modifier: Modifier) {
    let nav = NavStack::new(ctx, Route::Messages);
    if app.mail.selected.read().is_some() {
        nav.push(Route::Reader);
    }
    let routes = nav.routes();
    let selected = app.mail.selected.clone();
    ctx.create_effect(move |_, previous: Option<bool>| {
        let detail = routes.read().len() > 1;
        if previous == Some(true) && !detail {
            selected.update_if_changes(None);
        }
        detail
    });

    let drawer = ctx.create_signal(false);
    ctx.child(Sheet::new(drawer.clone(), {
        let drawer = drawer.clone();
        let app = app.clone();
        move |_| panes::folder_picker(app.clone(), drawer.clone())
    }));
    ctx.child(
        NavigationStack::new(nav.clone(), move |route| match *route {
            Route::Messages => {
                let mail = app.mail.clone();
                let nav = nav.clone();
                Box::new(panes::messages(
                    mail.clone(),
                    Some(drawer.clone()),
                    move |id| {
                        if !nav.can_pop().read() {
                            mail.selected.update_if_changes(Some(id));
                            nav.push(Route::Reader);
                        }
                    },
                ))
            }
            Route::Reader => Box::new(panes::reader(app.mail.clone(), Some(nav.clone()), None)),
        })
        .title(|route| match route {
            Route::Messages => TITLE.into(),
            Route::Reader => "Message".into(),
        })
        .modifier(modifier),
    );
}

fn column(gap: usize) -> Flex {
    Flex::new(
        FlexProps {
            direction: FlexDirection::Column,
            align_items: AlignItems::Stretch,
            gap: FlexUnit::Absolute(gap),
            ..Default::default()
        }
        .into_signal(),
    )
}

fn fill(layout: &reactive::widgets::FlexScope) -> Modifier {
    Modifier::new()
        .with(layout.flex_grow(), 1.0_f32)
        .with(layout.flex_shrink(), 1.0_f32)
        .with(layout.flex_basis(), FlexUnit::Absolute(0).into_signal())
}

fn title(text: impl Signal<Value = String> + 'static, size: f64) -> Label {
    Label::new(text)
        .font_size(size)
        .font_weight(FontWeight::Bold.into_signal())
}

fn muted(text: impl Signal<Value = String> + 'static) -> Label {
    Label::new(text).color(Color::SecondaryLabel.into_signal())
}

reactive::app!(state = setup_state, view = setup_view);
