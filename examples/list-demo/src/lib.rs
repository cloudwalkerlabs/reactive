//! A horizontal strip of tags (a `List`) and a list of tasks (a `LazyList`)
//! in sections: tasks to do, tasks bumped at least once, each under a header
//! shown while it has tasks, and a footer. The buttons insert, remove,
//! reorder and edit tasks, so each list change the backends diff (insert,
//! remove, move, content change) can be seen on screen, and bumping a task
//! moves it to the other section. The task list also reports its visible
//! range and restores its scroll position after being hidden.

use reactive::prelude::*;
use std::rc::Rc;

reactive::app!(app);

#[derive(Clone, Debug)]
struct Task {
    id: u32,
    title: String,
    done: u32,
}

/// Tasks are the same item when their ids match, and unchanged when their
/// title and progress match too.
struct ById;

impl ListComparator<Task> for ById {
    fn is_same_item(&self, a: &Task, b: &Task) -> bool {
        a.id == b.id
    }

    fn are_content_the_same(&self, a: &Task, b: &Task) -> bool {
        a.title == b.title && a.done == b.done
    }
}

const TITLES: [&str; 8] = [
    "Water the plants",
    "Reply to Sam",
    "Book the dentist",
    "Renew the passport",
    "Fix the bike light",
    "Plan the weekend trip with everyone who said they could come along",
    "Return library books",
    "Buy coffee",
];

fn task(id: u32) -> Task {
    Task {
        id,
        title: TITLES[id as usize % TITLES.len()].to_string(),
        done: 0,
    }
}

fn app(ctx: &mut SetupContext) {
    ctx.child(Window::new("List demo", list_demo, 420.0, 640.0));
}

fn list_demo(ctx: &mut SetupContext) {
    // `Rc<[Task]>` makes reading the list cheap: the List reads it on every
    // change and keeps the value to diff the next one against.
    let tasks = ctx.create_signal((1..=24).map(task).collect::<Rc<[Task]>>());
    let next_id = ctx.create_signal(25u32);
    let scroll = ListState::new(ctx);
    let shown = ctx.create_signal(true);
    let section = |bumped: bool| {
        let tasks = tasks.clone();
        ctx.create_memo(move || {
            tasks
                .read()
                .iter()
                .filter(|task| (task.done > 0) == bumped)
                .cloned()
                .collect::<Rc<[Task]>>()
        })
    };
    let (to_do, bumped) = (section(false), section(true));

    let column = FlexProps {
        direction: FlexDirection::Column,
        align_items: AlignItems::Stretch,
        gap: FlexUnit::Absolute(8),
        ..Default::default()
    };
    let toolbar = FlexProps {
        direction: FlexDirection::Row,
        wrap: FlexWrap::Wrap,
        gap: FlexUnit::Absolute(8),
        ..Default::default()
    };

    let edit = move |tasks: &StoredSignal<Rc<[Task]>>, f: &dyn Fn(&mut Vec<Task>)| {
        let mut list = tasks.read().to_vec();
        f(&mut list);
        tasks.update(Rc::<[Task]>::from(list));
    };

    ctx.child(
        Flex::new(column.into_signal())
            .modifier(Modifier::new().paddings(EdgeInsets::all(12)))
            .with_child(|_| Label::new("Tags").font_size(13.0))
            .with_child(|_| {
                let tags = [
                    "inbox", "home", "errands", "work", "someday", "travel", "health",
                ]
                .map(String::from)
                .to_vec();
                List::new(tags.into_signal(), |tag: ReadStoredSignal<String>| {
                    Flex::new(FlexProps::default().into_signal())
                        .modifier(Modifier::new().paddings(EdgeInsets::all(8)))
                        .with_child(move |_| Label::new(move || format!("#{}", tag.read())))
                })
                .orientation(ListOrientation::Horizontal)
                .modifier(Modifier::new().height(56usize))
            })
            .with_child({
                let tasks = tasks.clone();
                move |_| Label::new(move || format!("{} tasks", tasks.read().len())).font_size(13.0)
            })
            .with_child({
                let tasks = tasks.clone();
                move |_| {
                    let add = {
                        let tasks = tasks.clone();
                        move || {
                            let id = next_id.read();
                            next_id.update(id + 1);
                            edit(&tasks, &|list| list.insert(0, task(id)));
                        }
                    };
                    let remove = {
                        let tasks = tasks.clone();
                        move || {
                            edit(&tasks, &|list| {
                                if !list.is_empty() {
                                    list.remove(list.len().min(2));
                                }
                            })
                        }
                    };
                    let reverse = {
                        let tasks = tasks.clone();
                        move || edit(&tasks, &|list| list.reverse())
                    };
                    let bump = {
                        let tasks = tasks.clone();
                        move || {
                            edit(&tasks, &|list| {
                                for task in list.iter_mut().step_by(3) {
                                    task.done += 1;
                                }
                            })
                        }
                    };
                    Flex::new(toolbar.into_signal())
                        .with_child(move |_| Button::new("Add", add))
                        .with_child(move |_| Button::new("Remove 3rd", remove))
                        .with_child(move |_| Button::new("Reverse", reverse))
                        .with_child(move |_| Button::new("Bump every 3rd", bump))
                }
            })
            .with_child({
                let scroll = scroll.clone();
                let shown = shown.clone();
                move |_| {
                    Flex::new(toolbar.into_signal())
                        .with_child({
                            let scroll = scroll.clone();
                            move |_| {
                                Button::new("Top", move || {
                                    scroll.scroll_to(0, ScrollAlign::Start, false)
                                })
                            }
                        })
                        .with_child(move |_| {
                            Button::new("End", move || {
                                scroll.scroll_to(usize::MAX, ScrollAlign::End, true)
                            })
                        })
                        .with_child(move |_| {
                            Button::new(
                                shown.clone().map_value(|shown| {
                                    (if shown { "Hide list" } else { "Show list" }).into()
                                }),
                                move || shown.update(!shown.read()),
                            )
                        })
                }
            })
            .with_child({
                let range = scroll.visible_range();
                let offset = scroll.scroll_offset();
                let shown = shown.clone();
                move |_| {
                    Label::new(move || {
                        let range = range.read();
                        if !shown.read() || range.is_empty() {
                            String::new()
                        } else {
                            format!(
                                "Rows {}–{} · offset {:.0}",
                                range.start + 1,
                                range.end,
                                offset.read()
                            )
                        }
                    })
                    .font_size(13.0)
                }
            })
            .with_child(move |flex| {
                let modifier = Modifier::new()
                    .with(flex.flex_grow(), 1.0_f32)
                    .with(flex.flex_shrink(), 1.0_f32)
                    .with(flex.flex_basis(), FlexUnit::Absolute(0).into_signal());
                Show::new(
                    move || shown.read(),
                    move || {
                        let to_do = to_do.clone();
                        let bumped = bumped.clone();
                        Box::new(
                            LazyList::new(move |list| {
                                let has_any = |tasks: &ReadStoredSignal<Rc<[Task]>>| {
                                    let tasks = tasks.clone();
                                    move || !tasks.read().is_empty()
                                };
                                list.item_when(has_any(&to_do), || header("To do"))
                                    .items_with_comparator(to_do, ById, task_row)
                                    .item_when(has_any(&bumped), || header("Bumped"))
                                    .items_with_comparator(bumped, ById, task_row)
                                    .item(|| header("That's everything"));
                            })
                            .state(scroll.clone())
                            .modifier(modifier.clone()),
                        )
                    },
                    || Box::new(()),
                )
            }),
    );
}

fn header(title: &'static str) -> impl Component {
    Flex::new(FlexProps::default().into_signal())
        .modifier(Modifier::new().paddings(EdgeInsets::all(10)))
        .with_child(move |_| Label::new(title).font_size(13.0))
}

fn task_row(task: ReadStoredSignal<Task>) -> impl Component {
    let row = FlexProps {
        direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        gap: FlexUnit::Absolute(12),
        ..Default::default()
    };
    let title = task.clone();
    Flex::new(row.into_signal())
        .modifier(Modifier::new().paddings(EdgeInsets::all(10)))
        .with_child(move |_| Label::new(move || format!("#{}", task.read().id)).font_size(12.0))
        .with_child(move |flex| {
            Label::new(move || {
                let task = title.read();
                match task.done {
                    0 => task.title,
                    n => format!("{} (bumped ×{n})", task.title),
                }
            })
            .font_size(16.0)
            .alignment(TextAlignment::Leading.into_signal())
            .modifier(
                Modifier::new()
                    .with(flex.flex_grow(), 1.0_f32)
                    .with(flex.flex_shrink(), 1.0_f32),
            )
        })
}
