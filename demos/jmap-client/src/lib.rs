use std::rc::Rc;

use reactive::core::ContextKey;
use reactive::prelude::*;

mod fixtures;
mod panes;
mod viewport;

use fixtures::{Folder, MessageId, Summary};

const TITLE: &str = "JMAP Mail";
const WIDE_WIDTH: usize = 960;
const FOLDERS_WIDTH: usize = 208;
const MESSAGES_WIDTH: usize = 330;
const DIVIDER_WIDTH: usize = 1;

#[derive(Clone)]
struct Mail {
    folder: StoredSignal<Folder>,
    rows: StoredSignal<Rc<[Summary]>>,
    has_more: StoredSignal<bool>,
    selected: StoredSignal<Option<MessageId>>,
    scroll: ListState,
}

impl Mail {
    fn new(ctx: &SetupContext) -> Self {
        let (rows, has_more) = fixtures::page(Folder::Inbox, 0);
        Self {
            folder: ctx.create_signal(Folder::Inbox),
            rows: ctx.create_signal(rows),
            has_more: ctx.create_signal(has_more),
            selected: ctx.create_signal(None),
            scroll: ListState::new(ctx),
        }
    }

    fn choose_folder(&self, folder: Folder) {
        if self.folder.read() != folder {
            self.folder.update(folder);
            self.selected.update_if_changes(None);
            let (rows, has_more) = fixtures::page(folder, 0);
            self.rows.update(rows);
            self.has_more.update_if_changes(has_more);
            self.scroll.scroll_to(0, ScrollAlign::Start, false);
        }
    }

    fn load_more(&self) {
        if self.has_more.read() {
            let rows = self.rows.read();
            let (page, has_more) = fixtures::page(self.folder.read(), rows.len());
            self.rows
                .update(rows.iter().chain(page.iter()).cloned().collect::<Rc<[_]>>());
            self.has_more.update_if_changes(has_more);
        }
    }

    fn refresh(&self) {
        let current = self.rows.read();
        let visible = self.scroll.visible_range().read();
        let anchor = current
            .get(visible.start)
            .filter(|_| !visible.is_empty())
            .map(|row| row.id);
        let folder = self.folder.read();
        let (first, mut has_more) = fixtures::page(folder, 0);
        let mut rows = first.to_vec();
        while has_more && rows.len() < current.len() {
            let (page, more) = fixtures::page(folder, rows.len());
            rows.extend_from_slice(&page);
            has_more = more;
        }
        let index = anchor.and_then(|id| rows.iter().position(|row| row.id == id));
        self.rows.update(Rc::from(rows));
        self.has_more.update_if_changes(has_more);
        if let Some(index) = index.filter(|&index| index != visible.start) {
            self.scroll.scroll_to(index, ScrollAlign::Start, false);
        }
    }

    fn forget(&self) {
        self.choose_folder(Folder::Inbox);
        self.selected.update_if_changes(None);
        let (rows, has_more) = fixtures::page(Folder::Inbox, 0);
        self.rows.update(rows);
        self.has_more.update_if_changes(has_more);
        self.scroll.scroll_to(0, ScrollAlign::Start, false);
    }
}

#[derive(Clone)]
struct App {
    connected: StoredSignal<bool>,
    mail: Mail,
}

static APP: ContextKey<App> = ContextKey::new();

fn setup_state(ctx: &mut SetupContext) {
    ctx.provide_context(
        &APP,
        App {
            connected: ctx.create_signal(false),
            mail: Mail::new(ctx),
        },
    );
}

fn setup_view(ctx: &mut SetupContext) {
    let app = ctx.use_context(&APP).expect("app state").read();
    ctx.child(Window::new(
        TITLE,
        ThemeProvider::new(Theme::default().into_signal(), move |_| {
            Show::new(
                {
                    let connected = app.connected.clone();
                    move || connected.read()
                },
                {
                    let app = app.clone();
                    move || {
                        let app = app.clone();
                        Box::new(move |ctx: &mut SetupContext| mailbox(ctx, app))
                    }
                },
                move || {
                    let connected = app.connected.clone();
                    Box::new(move |ctx: &mut SetupContext| panes::setup(ctx, connected))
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
    let mail = app.mail;
    Flex::new(
        FlexProps {
            direction: FlexDirection::Row,
            align_items: AlignItems::Stretch,
            ..Default::default()
        }
        .into_signal(),
    )
    .with_child({
        let mail = mail.clone();
        move |_| {
            panes::folders(
                mail.clone(),
                move |folder| mail.choose_folder(folder),
                app.connected,
                Modifier::new().width(FOLDERS_WIDTH),
            )
        }
    })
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
        move |_| panes::folder_picker(app.mail.clone(), drawer.clone(), app.connected.clone())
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

#[cfg(test)]
mod tests {
    use super::*;
    use reactive::core::ReactiveScope;

    #[test]
    fn refresh_keeps_the_loaded_pages_and_selection_until_the_folder_changes() {
        let scope = ReactiveScope::new();
        let mail = Mail::new(&SetupContext::new_root(&scope));
        mail.load_more();
        let rows = mail.rows.read();
        let selected = rows[16].id;
        mail.selected.update(Some(selected));

        mail.refresh();
        assert_eq!(mail.rows.read(), rows);
        assert_eq!(mail.selected.read(), Some(selected));

        mail.choose_folder(Folder::Drafts);
        assert!(mail.rows.read().is_empty());
        assert!(!mail.has_more.read());
        assert_eq!(mail.selected.read(), None);

        mail.forget();
        assert_eq!(mail.folder.read(), Folder::Inbox);
        assert_eq!(mail.rows.read().len(), 12);
    }
}
