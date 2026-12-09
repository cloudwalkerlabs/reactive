use std::rc::Rc;

use super::*;

pub fn setup(ctx: &mut SetupContext, connected: StoredSignal<bool>) {
    let endpoint = TextEditor::new(ctx, "");
    let token = TextEditor::new(ctx, "");
    let error = ctx.create_signal(String::new());
    let insets = ctx.use_context(&CONTENT_INSETS);
    ctx.child(ScrollView::new(ScrollDirection::Vertical, move |_| {
        column(14)
            .modifier(Modifier::new().paddings(move || {
                let overlap = insets.as_ref().map(|value| value.read()).unwrap_or_default();
                EdgeInsets {
                    bottom: 24 + overlap.ime.bottom.max(overlap.safe_area.bottom),
                    ..EdgeInsets::all(24)
                }
            }))
            .with_child(|_| title("JMAP Mail", 30.0))
            .with_child(|_| muted("This preview uses sample mail. It does not contact a server or save credentials."))
            .with_child(|_| Divider::new(DividerOrientation::Horizontal))
            .with_child(|_| title("Connect an account", 19.0))
            .with_child(|_| Label::new("JMAP Session URL"))
            .with_child({
                let endpoint = endpoint.clone();
                move |_| TextInput::new(endpoint)
                    .single_line(true)
                    .placeholder("https://mail.example.test/.well-known/jmap")
                    .modifier(Modifier::new().accessibility(Accessibility::new().label("JMAP Session URL")))
            })
            .with_child(|_| Label::new("Bearer token"))
            .with_child({
                let token = token.clone();
                move |_| SecureInput::new(token)
                    .placeholder("Enter a sample token")
                    .modifier(Modifier::new().accessibility(Accessibility::new().label("Bearer token")))
            })
            .with_child({
                let error = error.clone();
                move |_| Show::new({
                    let error = error.clone();
                    move || !error.read().is_empty()
                }, move || Box::new(Label::new(error.clone())), || Box::new(()))
            })
            .with_child({
                let connected = connected.clone();
                let token = token.clone();
                move |_| Button::new("Connect to sample account", move || {
                    let url = endpoint.text();
                    let host = url.trim()
                        .strip_prefix("https://")
                        .and_then(|address| address.split('/').next());
                    if host.is_none_or(|host| host.is_empty() || host.contains([' ', '@', '?', '#'])) {
                        error.update("Enter an HTTPS Session URL.");
                    } else if token.text().trim().is_empty() {
                        error.update("Enter a sample bearer token.");
                    } else {
                        token.set_text("");
                        connected.update_if_changes(true);
                    }
                })
            })
            .with_child(move |_| Button::new("Open sample mailbox", move || {
                token.set_text("");
                connected.update_if_changes(true);
            }).role(ButtonRole::Primary))
    }));
}

pub fn folders(
    mail: Mail,
    choose: impl Fn(Folder) + 'static,
    connected: StoredSignal<bool>,
    modifier: Modifier,
) -> Flex {
    column(8)
        .modifier(modifier.paddings(EdgeInsets::all(12)))
        .with_child({
            let folder = mail.folder.clone();
            move |layout| {
                ScrollView::new(ScrollDirection::Vertical, move |_| {
                    folder_choices("Mailboxes", folder, choose)
                })
                .modifier(fill(&layout))
            }
        })
        .with_child(move |_| disconnect(mail, connected))
}

pub fn folder_picker(mail: Mail, open: StoredSignal<bool>, connected: StoredSignal<bool>) -> Flex {
    column(8)
        // Android measures the native sheet at wrap content. Give the
        // scrolling content a definite viewport before native measurement.
        .modifier(
            Modifier::new()
                .height(340_usize)
                .paddings(EdgeInsets::all(14)),
        )
        .with_child({
            let close = open.clone();
            move |layout| {
                ScrollView::new(ScrollDirection::Vertical, move |_| {
                    folder_choices("Folder picker", mail.folder.clone(), {
                        let mail = mail.clone();
                        move |folder| {
                            mail.choose_folder(folder);
                            close.update_if_changes(false);
                        }
                    })
                    .with_child(move |_| disconnect(mail, connected))
                })
                .modifier(fill(&layout))
            }
        })
        .with_child(move |_| Button::new("Close", move || open.update_if_changes(false)))
}

fn folder_choices(
    heading: &'static str,
    active: StoredSignal<Folder>,
    choose: impl Fn(Folder) + 'static,
) -> Flex {
    let choose = Rc::new(choose);
    let mut items = column(8).with_child(move |_| title(heading, 18.0));
    for folder in Folder::ALL {
        let choose = choose.clone();
        let active = active.clone();
        items = items.with_child(move |_| {
            Button::new(
                move || {
                    if active.read() == folder {
                        format!("{} (selected)", folder.name())
                    } else {
                        folder.name().into()
                    }
                },
                move || choose(folder),
            )
        });
    }
    items
}

fn disconnect(mail: Mail, connected: StoredSignal<bool>) -> Button {
    Button::new("Disconnect and forget", move || {
        mail.forget();
        connected.update_if_changes(false);
    })
    .role(ButtonRole::Destructive)
}

pub fn messages(
    mail: Mail,
    drawer: Option<StoredSignal<bool>>,
    open: impl Fn(MessageId) + 'static,
) -> Flex {
    let open = Rc::new(open);
    let toolbar = Flex::new(
        FlexProps {
            direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            gap: FlexUnit::Absolute(8),
            ..Default::default()
        }
        .into_signal(),
    );
    let toolbar = if let Some(drawer) = drawer {
        toolbar.with_child(move |_| {
            Button::new("Folders", move || {
                drawer.update_if_changes(true);
            })
        })
    } else {
        toolbar
    };
    let toolbar = toolbar.with_child({
        let mail = mail.clone();
        move |_| Button::new("Refresh", move || mail.refresh())
    });

    column(9)
        .with_child({
            let folder = mail.folder.clone();
            move |_| {
                column(4)
                    .modifier(Modifier::new().paddings(EdgeInsets {
                        top: 14,
                        left: 14,
                        right: 14,
                        bottom: 0,
                    }))
                    .with_child(move |_| title(move || folder.read().name().to_owned(), 26.0))
                    .with_child(|_| muted("Sample mailbox"))
            }
        })
        .with_child(|_| toolbar.modifier(Modifier::new().paddings(EdgeInsets::symmetric(0, 12))))
        .with_child(|_| Divider::new(DividerOrientation::Horizontal))
        .with_child(move |layout| {
            let scroll = mail.scroll.clone();
            LazyList::new(move |list| {
                list.items_keyed(mail.rows.clone(), |row: &Summary| row.id, {
                    let selected = mail.selected.clone();
                    move |item| message_row(item, selected.clone(), open.clone())
                });
                list.item_when(mail.rows.clone().map_value(|rows| rows.is_empty()), || {
                    muted("This folder is empty.")
                        .modifier(Modifier::new().paddings(EdgeInsets::all(18)))
                });
                list.item_when(mail.has_more.clone(), move || {
                    let mail = mail.clone();
                    Button::new("Load more messages", move || mail.load_more())
                        .modifier(Modifier::new().paddings(EdgeInsets::all(12)))
                });
            })
            .state(scroll)
            .modifier(fill(&layout))
        })
}

fn message_row(
    item: ReadStoredSignal<Summary>,
    selected: StoredSignal<Option<MessageId>>,
    open: Rc<impl Fn(MessageId) + 'static>,
) -> Pressable {
    Pressable::new(
        {
            let item = item.clone();
            move |_| {
                let style_item = item.clone();
                column(4)
                    .modifier(Modifier::new().paddings(EdgeInsets::symmetric(9, 12)))
                    .surface_style(move || SurfaceStyle {
                        background: Some(if selected.read() == Some(style_item.read().id) {
                            Color::SecondaryBackground
                        } else {
                            Color::Background
                        }),
                        ..Default::default()
                    })
                    .with_child({
                        let item = item.clone();
                        move |_| {
                            muted(move || {
                                let row = item.read();
                                format!("{}  ·  {}", row.sender, row.date)
                            })
                            .font_size(12.0)
                            .max_lines(Some(1).into_signal())
                        }
                    })
                    .with_child({
                        let item = item.clone();
                        move |_| {
                            title(move || item.read().subject.to_owned(), 15.0)
                                .max_lines(Some(1).into_signal())
                        }
                    })
                    .with_child(move |_| {
                        muted(move || item.read().preview.to_owned())
                            .font_size(13.0)
                            .max_lines(Some(1).into_signal())
                    })
            }
        },
        {
            let item = item.clone();
            move || open(item.read().id)
        },
    )
    .modifier(Modifier::new().accessibility(move || {
        let row = item.read();
        Accessibility::new().label(format!("{}, {}, {}", row.subject, row.sender, row.date))
    }))
}

pub fn reader(
    mail: Mail,
    nav: Option<NavStack<Route>>,
    viewport: Option<StoredSignal<usize>>,
) -> Flex {
    let mut pane = column(0);
    if let Some(nav) = nav.filter(|_| !cfg!(target_os = "ios")) {
        pane = pane.with_child(move |_| {
            Button::new("Back to messages", move || {
                nav.pop();
            })
            .modifier(Modifier::new().paddings(EdgeInsets::all(10)))
        });
    }
    pane.with_child(move |layout| {
        ScrollView::new(ScrollDirection::Vertical, move |ctx| {
            let selection = ctx.create_memo({
                let mail = mail.clone();
                move || {
                    let id = mail.selected.read()?;
                    mail.rows.read().iter().find(|row| row.id == id).cloned()
                }
            });
            Show::new(
                {
                    let selection = selection.clone();
                    move || selection.read().is_some()
                },
                move || Box::new(detail(selection.clone(), viewport.clone())),
                || {
                    Box::new(
                        column(8)
                            .modifier(Modifier::new().paddings(EdgeInsets::all(24)))
                            .with_child(|_| title("Reading pane", 21.0))
                            .with_child(|_| muted("Select a message to read it here.")),
                    )
                },
            )
        })
        .modifier(fill(&layout))
    })
}

fn detail(
    selection: ReadStoredSignal<Option<Summary>>,
    viewport: Option<StoredSignal<usize>>,
) -> Flex {
    const PADDING: usize = 24;
    let modifier = Modifier::new().paddings(EdgeInsets::all(PADDING));
    let modifier = if let Some(viewport) = viewport.clone() {
        modifier.width(move || reader_width(viewport.read()))
    } else {
        modifier
    };
    column(13)
        .modifier(modifier)
        .with_child({
            let selection = selection.clone();
            move |_| {
                title(
                    move || {
                        selection
                            .read()
                            .map(|row| row.subject.to_owned())
                            .unwrap_or_default()
                    },
                    25.0,
                )
            }
        })
        .with_child({
            let selection = selection.clone();
            move |_| {
                muted(move || {
                    selection
                        .read()
                        .map(|row| {
                            format!("From {}  ·  {}\nTo Sample Reader", row.sender, row.date)
                        })
                        .unwrap_or_default()
                })
            }
        })
        .with_child(|_| Divider::new(DividerOrientation::Horizontal))
        .with_child(move |_| {
            let body = Label::new(move || {
                selection
                    .read()
                    .map(|row| {
                        match fixtures::body(row.id) {
                            fixtures::Body::Text(text) => text,
                            fixtures::Body::Unavailable => {
                                "The body of this sample message is unavailable."
                            }
                            fixtures::Body::Removed => {
                                "This sample message was removed from the server."
                            }
                        }
                        .to_owned()
                    })
                    .unwrap_or_default()
            });
            let body = body.max_lines(None.into_signal());
            if let Some(viewport) = viewport {
                body.modifier(
                    Modifier::new()
                        .width(move || reader_width(viewport.read()).saturating_sub(2 * PADDING)),
                )
            } else {
                body
            }
        })
}
