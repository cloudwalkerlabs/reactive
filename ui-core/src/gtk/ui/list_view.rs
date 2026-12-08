//! `List` on GTK: a `gtk4::ListView` in a `ScrolledWindow`. Each `ListItem`
//! owns a [`ListRow`]; GTK recycles list items, and a rebind hands the row its
//! new item through the row's signal.

use super::VIEW_REGISTRY_KEY;
use super::flex::Flex;
use crate::widgets::list_state::{ListScroll, ScrollRequest, VisibleRows};
use crate::widgets::{
    self, ListComparator, ListData, ListItems, ListOrientation, ListRow, ListState, Modifier,
    NativeView, RowFactory, WithModifier, diff, row_content, row_factory,
};
use glib::object::Cast;
use gtk4::prelude::*;
use gtk4::{
    ListView as GtkListView, NoSelection, Orientation as GtkOrientation, PolicyType,
    ScrolledWindow, Widget, gio,
};
use reactive_core::{
    Component, ComponentId, ReactiveScope, ReadStoredSignal, SetupContext, Signal,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

const ROW_KEY: &str = "reactive-list-row";
const LIST_ITEM_KEY: &str = "reactive-list-item";

type SetupFn = Box<dyn FnOnce(ListOrientation, Modifier, Option<ListState>, &mut SetupContext)>;

pub struct ListView {
    orientation: ListOrientation,
    modifier: Modifier,
    state: Option<ListState>,
    setup_fn: SetupFn,
}

impl Component for ListView {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        (self.setup_fn)(self.orientation, self.modifier, self.state, ctx)
    }
}

impl WithModifier for ListView {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

impl widgets::List for ListView {
    fn new_with_comparator<L, I, C, Comp>(
        list_data: impl Signal<Value = L> + 'static,
        component_factory: impl FnMut(ReadStoredSignal<I>) -> C + 'static,
        list_comparator: Comp,
    ) -> Self
    where
        L: ListData<I> + 'static,
        C: Component + 'static,
        I: Clone + 'static,
        Comp: ListComparator<I> + 'static,
    {
        let factory = row_factory(component_factory);
        Self {
            orientation: ListOrientation::Vertical,
            modifier: Modifier::default(),
            state: None,
            setup_fn: Box::new(move |orientation, modifier, state, ctx| {
                setup_list(
                    ctx,
                    orientation,
                    modifier,
                    state,
                    list_data,
                    factory,
                    Rc::new(list_comparator),
                );
            }),
        }
    }

    fn state(mut self, state: ListState) -> Self {
        self.state = Some(state);
        self
    }

    fn orientation(mut self, orientation: ListOrientation) -> Self {
        self.orientation = orientation;
        self
    }
}

fn setup_list<I, L, Comp>(
    ctx: &mut SetupContext,
    orientation: ListOrientation,
    modifier: Modifier,
    state: Option<ListState>,
    list_data: impl Signal<Value = L> + 'static,
    factory: RowFactory<I>,
    comparator: Rc<Comp>,
) where
    I: Clone + 'static,
    L: ListData<I> + 'static,
    Comp: ListComparator<I> + 'static,
{
    let store = gio::ListStore::new::<glib::BoxedAnyObject>();
    let item_factory = gtk4::SignalListItemFactory::new();
    let state = state.and_then(|state| state.bind(ctx));
    let bound_rows: Option<BoundRows> = state
        .as_ref()
        .map(|_| Rc::new(RefCell::new(HashMap::new())));

    item_factory.connect_bind({
        let scope = ctx.scope().downgrade();
        let list_id = ctx.component_id();
        let comparator = comparator.clone();
        let bound_rows = bound_rows.clone();

        move |_, list_item| {
            let Some(scope) = scope.upgrade() else {
                return;
            };
            let list_item = as_list_item(list_item);
            let object = item_object(list_item);
            let item = object.borrow::<I>().clone();
            // Lets a content change reach the row without a rebind.
            unsafe { object.set_data(LIST_ITEM_KEY, list_item.downgrade()) };

            // SAFETY: ROW_KEY only ever holds a `ListRow<Widget, I>` for this
            // factory, which serves a single list.
            match unsafe { list_item.data::<ListRow<Widget, I>>(ROW_KEY) } {
                Some(row) => {
                    unsafe { row.as_ref() }.set_item(&item, comparator.as_ref());
                }
                None => {
                    let row = new_row(&scope, list_id, item, &factory);
                    list_item.set_child(row.view().as_ref());
                    unsafe { list_item.set_data(ROW_KEY, row) };
                }
            }
            if let Some(rows) = &bound_rows {
                rows.borrow_mut()
                    .insert(list_item.as_ptr(), list_item.downgrade());
            }
        }
    });

    item_factory.connect_unbind({
        let bound_rows = bound_rows.clone();
        move |_, list_item| {
            let list_item = as_list_item(list_item);
            if let Some(rows) = &bound_rows {
                rows.borrow_mut().remove(&list_item.as_ptr());
            }
            let object = item_object(list_item);
            drop(unsafe { object.steal_data::<glib::WeakRef<gtk4::ListItem>>(LIST_ITEM_KEY) });
        }
    });

    item_factory.connect_teardown(|_, list_item| {
        let list_item = as_list_item(list_item);
        list_item.set_child(None::<&Widget>);
        // Dropping the row disposes its component.
        drop(unsafe { list_item.steal_data::<ListRow<Widget, I>>(ROW_KEY) });
    });

    ctx.create_effect({
        let store = store.clone();
        move |_, previous: Option<Entries<I>>| {
            let next = ListItems::new(list_data.read());
            sync_store(
                &store,
                previous.unwrap_or_default(),
                next,
                comparator.as_ref(),
            )
        }
    });

    let list_view = GtkListView::builder()
        .model(&NoSelection::new(Some(store.clone())))
        .factory(&item_factory)
        .orientation(match orientation {
            ListOrientation::Vertical => GtkOrientation::Vertical,
            ListOrientation::Horizontal => GtkOrientation::Horizontal,
        })
        .build();

    let scroll = ScrolledWindow::new();
    let horizontal = orientation == ListOrientation::Horizontal;
    if horizontal {
        scroll.set_policy(PolicyType::Automatic, PolicyType::Never);
    } else {
        scroll.set_policy(PolicyType::Never, PolicyType::Automatic);
    }
    scroll.set_child(Some(&list_view));
    if let (Some(state), Some(rows)) = (state, bound_rows) {
        attach_scroll(ctx, &scroll, &list_view, &store, state, rows, horizontal);
    }
    NativeView::from_parts(
        move |_| scroll,
        |scroll| scroll.upcast(),
        |_, _| {},
        orientation.viewport_modifier(modifier),
        &VIEW_REGISTRY_KEY,
    )
    .setup_in_component(ctx);
}

/// Sets up a row, wrapping its component in a column Flex so the row always
/// has exactly one widget that stretches across the list.
type BoundRows = Rc<RefCell<HashMap<*mut gtk4::ffi::GtkListItem, glib::WeakRef<gtk4::ListItem>>>>;

struct GtkListScroll {
    state: Rc<ListScroll>,
    view: glib::WeakRef<GtkListView>,
    adjustment: gtk4::Adjustment,
    rows: BoundRows,
    horizontal: bool,
    scheduled: Cell<bool>,
    frame_scheduled: Cell<bool>,
    last_motion: Cell<Option<Instant>>,
    idle_timer: Cell<bool>,
    align_after_layout: Cell<Option<ScrollRequest>>,
    animation: Cell<Option<ScrollAnimation>>,
}

#[derive(Clone, Copy)]
struct ScrollAnimation {
    from: f64,
    to: f64,
    start: Instant,
    // A distant item may not be allocated yet. Finish using GTK's native
    // index scroll and measure the row before applying the exact alignment.
    resolve: Option<ScrollRequest>,
}

const ANIMATION_TIME: Duration = Duration::from_millis(240);
const SCROLL_IDLE: Duration = Duration::from_millis(120);

fn attach_scroll(
    ctx: &SetupContext,
    scroll: &ScrolledWindow,
    view: &GtkListView,
    store: &gio::ListStore,
    state: Rc<ListScroll>,
    rows: BoundRows,
    horizontal: bool,
) {
    let controller = Rc::new(GtkListScroll {
        state,
        view: view.downgrade(),
        adjustment: if horizontal {
            scroll.hadjustment()
        } else {
            scroll.vadjustment()
        },
        rows,
        horizontal,
        scheduled: Cell::new(false),
        frame_scheduled: Cell::new(false),
        last_motion: Cell::new(None),
        idle_timer: Cell::new(false),
        align_after_layout: Cell::new(None),
        animation: Cell::new(None),
    });
    controller.adjustment.connect_value_changed({
        let controller = Rc::downgrade(&controller);
        move |_| {
            if let Some(controller) = controller.upgrade() {
                controller.last_motion.set(Some(Instant::now()));
                controller.schedule_idle_report();
                controller.schedule();
            }
        }
    });
    controller.adjustment.connect_changed({
        let controller = Rc::downgrade(&controller);
        move |_| {
            if let Some(controller) = controller.upgrade() {
                controller.schedule();
            }
        }
    });
    view.connect_map({
        let controller = Rc::downgrade(&controller);
        move |_| {
            if let Some(controller) = controller.upgrade() {
                controller.schedule_after_layout();
            }
        }
    });
    store.connect_items_changed({
        let controller = Rc::downgrade(&controller);
        move |_, _, _, _| {
            if let Some(controller) = controller.upgrade() {
                controller.schedule_after_layout();
            }
        }
    });
    // A layout pass can also change the adjustment, including after one of
    // our own writes. Interrupt on input events instead of adjustment changes.
    let wheel = gtk4::EventControllerScroll::new(gtk4::EventControllerScrollFlags::BOTH_AXES);
    wheel.set_propagation_phase(gtk4::PropagationPhase::Capture);
    wheel.connect_scroll({
        let controller = Rc::downgrade(&controller);
        move |_, _, _| {
            if let Some(controller) = controller.upgrade() {
                controller.interrupt();
            }
            glib::Propagation::Proceed
        }
    });
    scroll.add_controller(wheel);
    cancel_scroll_on_input(scroll, &controller, |event| {
        use gtk4::gdk::{EventType, Key, KeyEvent};
        match event.event_type() {
            EventType::TouchUpdate => true,
            EventType::KeyPress => event.downcast_ref::<KeyEvent>().is_some_and(|event| {
                matches!(
                    event.keyval(),
                    Key::Up
                        | Key::Down
                        | Key::Left
                        | Key::Right
                        | Key::Page_Up
                        | Key::Page_Down
                        | Key::Home
                        | Key::End
                        | Key::KP_Up
                        | Key::KP_Down
                        | Key::KP_Left
                        | Key::KP_Right
                        | Key::KP_Page_Up
                        | Key::KP_Page_Down
                        | Key::KP_Home
                        | Key::KP_End
                )
            }),
            _ => false,
        }
    });
    let scrollbar = if horizontal {
        scroll.hscrollbar()
    } else {
        scroll.vscrollbar()
    };
    cancel_scroll_on_input(&scrollbar, &controller, |event| {
        use gtk4::gdk::EventType;
        matches!(
            event.event_type(),
            EventType::ButtonPress | EventType::TouchBegin
        )
    });
    ctx.create_effect(move |_, _: Option<()>| {
        controller.state.watch();
        controller.schedule();
    });
}

fn cancel_scroll_on_input(
    widget: &impl IsA<Widget>,
    controller: &Rc<GtkListScroll>,
    interrupts_scroll: impl Fn(&gtk4::gdk::Event) -> bool + 'static,
) {
    let input = gtk4::EventControllerLegacy::new();
    input.set_propagation_phase(gtk4::PropagationPhase::Capture);
    let controller = Rc::downgrade(controller);
    input.connect_event(move |_, event| {
        if let Some(controller) = controller.upgrade()
            && interrupts_scroll(event)
        {
            controller.interrupt();
        }
        glib::Propagation::Proceed
    });
    widget.add_controller(input);
}

impl GtkListScroll {
    fn interrupt(self: &Rc<Self>) {
        let animation = self.animation.take();
        let alignment = self.align_after_layout.take();
        if animation.is_some() || alignment.is_some() {
            self.schedule();
        }
    }

    fn schedule(self: &Rc<Self>) {
        if !self.scheduled.replace(true) {
            let controller = Rc::downgrade(self);
            glib::idle_add_local_once(move || {
                if let Some(controller) = controller.upgrade() {
                    controller.scheduled.set(false);
                    controller.update();
                }
            });
        }
    }

    fn schedule_after_layout(self: &Rc<Self>) {
        if let Some(view) = self
            .view
            .upgrade()
            .filter(|_| !self.frame_scheduled.replace(true))
        {
            let controller = Rc::downgrade(self);
            view.add_tick_callback(move |_, _| {
                if let Some(controller) = controller.upgrade() {
                    controller.frame_scheduled.set(false);
                    controller.schedule();
                }
                glib::ControlFlow::Break
            });
            view.queue_allocate();
        }
    }

    fn schedule_idle_report(self: &Rc<Self>) {
        if self.idle_timer.replace(true) {
            return;
        }
        let controller = Rc::downgrade(self);
        glib::timeout_add_local(SCROLL_IDLE, move || {
            let Some(controller) = controller.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if controller
                .last_motion
                .get()
                .is_some_and(|time| time.elapsed() < SCROLL_IDLE)
            {
                return glib::ControlFlow::Continue;
            }
            controller.idle_timer.set(false);
            controller.schedule();
            glib::ControlFlow::Break
        });
    }

    fn row_bounds(&self, view: &GtkListView) -> Vec<(usize, f64, f64)> {
        self.rows
            .borrow()
            .values()
            .filter_map(|weak| {
                let item = weak.upgrade()?;
                // The row's parent is the list item widget, whose allocation
                // includes any GTK padding around the app's row.
                let child = item.child()?;
                if !child.is_mapped() || child.width() == 0 || child.height() == 0 {
                    return None;
                }
                let row = child.parent()?;
                let bounds = row.compute_bounds(view)?;
                let (start, size) = if self.horizontal {
                    (bounds.x(), bounds.width())
                } else {
                    (bounds.y(), bounds.height())
                };
                let index = item.position();
                (index != gtk4::INVALID_LIST_POSITION).then_some((
                    index as usize,
                    start.into(),
                    size.into(),
                ))
            })
            .collect()
    }

    fn scroll_to_index(&self, view: &GtkListView, request: ScrollRequest) {
        self.align_after_layout.set(Some(request));
        view.scroll_to(request.index as u32, gtk4::ListScrollFlags::NONE, None);
    }

    fn update(self: &Rc<Self>) {
        let Some(view) = self
            .view
            .upgrade()
            .filter(|view| view.is_mapped() && self.state.active())
        else {
            return;
        };
        let page = self.adjustment.page_size();
        if page <= 0.0 {
            return;
        }
        let count = view.model().map_or(0, |model| model.n_items() as usize);
        let value = self.adjustment.value();
        let minimum = self.adjustment.lower();
        let maximum = (self.adjustment.upper() - page).max(minimum);
        let rows = self.row_bounds(&view);
        let target = |request: ScrollRequest| {
            rows.iter()
                .find(|(index, _, size)| *index == request.index && *size > 0.0)
                .map(|(_, start, size)| {
                    value + start + f64::from(request.offset)
                        - request.align.leading_space(page, *size)
                })
        };

        if let Some(request) = self.state.take_request(count) {
            self.align_after_layout.set(None);
            self.animation.set(None);
            match (request.animated, target(request)) {
                (false, Some(to)) => self.adjustment.set_value(to),
                (false, None) => {
                    self.scroll_to_index(&view, request);
                    self.schedule_after_layout();
                }
                (true, to) => {
                    let estimated = self.adjustment.upper() * request.index as f64 / count as f64;
                    self.animation.set(Some(ScrollAnimation {
                        from: value,
                        to: to.unwrap_or(estimated).clamp(minimum, maximum),
                        start: Instant::now(),
                        resolve: to.is_none().then_some(request),
                    }));
                    self.schedule_after_layout();
                }
            }
        } else if let Some(animation) = self.animation.get().filter(|_| !self.frame_scheduled.get())
        {
            let progress = animation.start.elapsed().as_secs_f64() / ANIMATION_TIME.as_secs_f64();
            if progress >= 1.0 {
                self.animation.set(None);
                self.adjustment.set_value(animation.to);
                if let Some(mut request) = animation.resolve.filter(|_| count > 0) {
                    request.index = request.index.min(count - 1);
                    self.scroll_to_index(&view, request);
                    self.schedule_after_layout();
                }
            } else {
                let eased = 1.0 - (1.0 - progress).powi(3);
                self.adjustment
                    .set_value(animation.from + (animation.to - animation.from) * eased);
                self.schedule_after_layout();
            }
        } else if !self.frame_scheduled.get() {
            if let Some(mut request) = self.align_after_layout.take().filter(|_| count > 0) {
                request.index = request.index.min(count - 1);
                if let Some(to) = target(request) {
                    self.adjustment.set_value(to);
                }
            }
        }

        // Adjustment or row positions may have changed during the scroll.
        let leading = self.adjustment.value();
        let mut visible = VisibleRows::default();
        for (index, start, size) in self.row_bounds(&view) {
            visible.add(index, start, start + size, 0.0, page);
        }
        let (range, offset) = visible.finish();
        let moving = self
            .last_motion
            .get()
            .is_some_and(|time| time.elapsed() < SCROLL_IDLE);
        self.state.report(
            range,
            offset,
            moving || self.animation.get().is_some(),
            leading > minimum + 0.5,
            leading < maximum - 0.5,
        );
    }
}

fn new_row<I: 'static>(
    scope: &ReactiveScope,
    list_id: ComponentId,
    item: I,
    factory: &RowFactory<I>,
) -> ListRow<Widget, I> {
    ListRow::new(scope, list_id, &VIEW_REGISTRY_KEY, item, |item| {
        row_content::<Flex>(factory.borrow_mut()(item))
    })
}

fn as_list_item(object: &glib::Object) -> &gtk4::ListItem {
    object
        .downcast_ref::<gtk4::ListItem>()
        .expect("SignalListItemFactory hands out gtk4::ListItem")
}

fn item_object(list_item: &gtk4::ListItem) -> glib::BoxedAnyObject {
    list_item
        .item()
        .and_then(|item| item.downcast::<glib::BoxedAnyObject>().ok())
        .expect("GTK list rows are backed by BoxedAnyObject")
}

/// The items the store holds, and the store object for each. An item keeps its
/// object while it stays in the list, moved or not: GTK keeps the row of an
/// object it sees again, so rows survive moves and content changes.
struct Entries<I> {
    items: ListItems<I>,
    objects: Vec<glib::BoxedAnyObject>,
}

impl<I: 'static> Default for Entries<I> {
    fn default() -> Self {
        Self {
            items: ListItems::default(),
            objects: Vec::new(),
        }
    }
}

/// Brings the store from `previous` to `next`, reusing the objects of items
/// that stayed, and splices only the range that differs.
fn sync_store<I, Comp>(
    store: &gio::ListStore,
    previous: Entries<I>,
    next: ListItems<I>,
    comparator: &Comp,
) -> Entries<I>
where
    I: Clone + 'static,
    Comp: ListComparator<I>,
{
    let sources = diff(&previous.items, &next, comparator)
        .old_index_for_new(previous.items.len(), next.len());
    let objects: Vec<_> = next
        .iter()
        .zip(sources)
        .map(|(item, source)| match source {
            Some(old) => {
                let object = previous.objects[old].clone();
                if !comparator.are_content_the_same(&previous.items[old], item) {
                    *object.borrow_mut::<I>() = item.clone();
                    notify_bound_row(&object, item, comparator);
                }
                object
            }
            None => glib::BoxedAnyObject::new(item.clone()),
        })
        .collect();

    let same = |a: &glib::BoxedAnyObject, b: &glib::BoxedAnyObject| a == b;
    let prefix = previous
        .objects
        .iter()
        .zip(&objects)
        .take_while(|(a, b)| same(a, b))
        .count();
    let max_suffix = previous.objects.len().min(objects.len()) - prefix;
    let suffix = previous
        .objects
        .iter()
        .rev()
        .zip(objects.iter().rev())
        .take(max_suffix)
        .take_while(|(a, b)| same(a, b))
        .count();

    let removed = previous.objects.len() - prefix - suffix;
    let added = &objects[prefix..objects.len() - suffix];
    if removed > 0 || !added.is_empty() {
        store.splice(prefix as u32, removed as u32, added);
    }

    Entries {
        items: next,
        objects,
    }
}

/// GTK does not rebind a row whose object stays: hand the bound row its new
/// item directly.
fn notify_bound_row<I, Comp>(object: &glib::BoxedAnyObject, item: &I, comparator: &Comp)
where
    I: Clone + 'static,
    Comp: ListComparator<I>,
{
    let Some(list_item) = (unsafe { object.data::<glib::WeakRef<gtk4::ListItem>>(LIST_ITEM_KEY) })
        .and_then(|weak| unsafe { weak.as_ref() }.upgrade())
    else {
        return;
    };
    if let Some(row) = unsafe { list_item.data::<ListRow<Widget, I>>(ROW_KEY) } {
        unsafe { row.as_ref() }.set_item(item, comparator);
    }
}
