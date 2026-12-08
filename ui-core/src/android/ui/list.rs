//! `List` on Android: a `RecyclerView` with a linear layout, driven by
//! `io.cloudwalkerlabs.reactive.ReactiveListAdapter`.
//!
//! Each view holder owns a [`ListRow`], kept here under a key the holder
//! stores. A holder's first bind sets the row up; a later bind (a recycle, or a
//! content change) hands the row its new item and ticks at once, so the row
//! is up to date before the RecyclerView measures it. The adapter reports the
//! holders the RecyclerView drops, and their rows are disposed.
//!
//! List changes reach the adapter as `notifyItem*` calls computed from the
//! shared diff, so the RecyclerView animates them and keeps the rows of items
//! that stay.

use super::flex::Flex;
use super::{RecyclerView, TICK_WAKER, VIEW_REGISTRY_KEY};
use crate::android::JavaObject;
use crate::android::app::{register, tick_now};
use crate::android::java::{check, env};
use crate::widgets::list_state::ListScroll;
use crate::widgets::{
    self, ListComparator, ListData, ListItems, ListOrientation, ListRow, ListState, ListUpdate,
    Modifier, NativeView, RowFactory, WithModifier, diff, row_content, row_factory,
    sequential_updates,
};
use jni::JNIEnv;
use jni::objects::{JClass, JObject, JValue};
use jni::sys::{jboolean, jfloat, jint, jlong};
use reactive_core::{
    Component, ComponentId, ReadStoredSignal, SetupContext, Signal, WeakReactiveScope,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::rc::Rc;
use std::task::Waker;

const CLASS: &str = "io/cloudwalkerlabs/reactive/ReactiveListAdapter";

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
                    list_comparator,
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

/// What the Java adapter calls into, with the item type erased.
trait AdapterHost {
    /// Binds the item at `position` to the holder showing `row` (zero for a new
    /// holder, whose `frame` is still empty); returns the row now shown.
    fn bind(&self, row: jlong, frame: &JObject, position: usize) -> jlong;

    /// The holder showing `row` was dropped.
    fn release(&self, row: jlong);

    fn scrolled(&self, count: usize, metrics: ScrollMetrics);
}

struct ScrollMetrics {
    first: jint,
    last: jint,
    offset: f32,
    scrolling: bool,
    back: bool,
    forward: bool,
}

struct Adapter<I: 'static, Comp> {
    scope: WeakReactiveScope,
    list_id: ComponentId,
    adapter: JavaObject,
    recycler: RecyclerView,
    waker: Waker,
    factory: RowFactory<I>,
    comparator: Comp,
    /// The items the adapter shows, written by the list's effect and read by
    /// binds, which the RecyclerView makes outside of any effect.
    items: RefCell<ListItems<I>>,
    rows: RefCell<HashMap<jlong, ListRow<JavaObject, I>>>,
    next_row: Cell<jlong>,
    scroll: Option<Rc<ListScroll>>,
}

impl<I: Clone + 'static, Comp: ListComparator<I>> AdapterHost for Adapter<I, Comp> {
    fn bind(&self, row: jlong, frame: &JObject, position: usize) -> jlong {
        let (Some(scope), Some(item)) = (
            self.scope.upgrade(),
            self.items.borrow().get(position).cloned(),
        ) else {
            return row;
        };

        let recycled = self
            .rows
            .borrow()
            .get(&row)
            .map(|existing| existing.set_item(&item, &self.comparator))
            .is_some();
        if recycled {
            tick_now(&scope, &self.waker);
            return row;
        }

        let new_row = ListRow::new(&scope, self.list_id, &VIEW_REGISTRY_KEY, item, |item| {
            row_content::<Flex>(self.factory.borrow_mut()(item))
        });
        if let Some(view) = new_row.view() {
            self.adapter.call_void(
                "attachRow",
                "(Landroid/view/View;Landroid/view/View;)V",
                &[JValue::Object(frame), JValue::Object(view.as_obj())],
            );
        }
        let key = self.next_row.get();
        self.next_row.set(key + 1);
        self.rows.borrow_mut().insert(key, new_row);
        key
    }

    fn release(&self, row: jlong) {
        // Dispose outside the borrow: cleanups may reach back into the list.
        let removed = self.rows.borrow_mut().remove(&row);
        drop(removed);
    }

    fn scrolled(&self, count: usize, metrics: ScrollMetrics) {
        let Some(scroll) = &self.scroll else { return };
        if let Some(request) = scroll.take_request(count) {
            let align = match request.align {
                widgets::ScrollAlign::Start => 0,
                widgets::ScrollAlign::Center => 1,
                widgets::ScrollAlign::End => 2,
            };
            self.adapter.call_void(
                "scrollTo",
                "(IIZF)V",
                &[
                    JValue::Int(request.index as i32),
                    JValue::Int(align),
                    JValue::Bool(request.animated.into()),
                    JValue::Float(request.offset),
                ],
            );
            return;
        }
        let range = if metrics.first < 0 || metrics.last < metrics.first {
            0..0
        } else {
            metrics.first as usize..metrics.last as usize + 1
        };
        scroll.report(
            range,
            metrics.offset,
            metrics.scrolling,
            metrics.back,
            metrics.forward,
        );
    }
}

impl<I: Clone + 'static, Comp: ListComparator<I>> Adapter<I, Comp> {
    /// Moves the adapter to `next` and tells the RecyclerView what changed.
    /// Returns `false`, changing nothing, while the RecyclerView computes a
    /// layout: it rejects adapter changes then, and a bind ticks the scope
    /// in the middle of one.
    fn update(&self, next: ListItems<I>) -> bool {
        if self
            .recycler
            .call("isComputingLayout", "()Z", &[])
            .z()
            .expect("boolean return")
        {
            return false;
        }

        let updates = {
            let mut items = self.items.borrow_mut();
            let previous = std::mem::replace(&mut *items, next);
            let sources = diff(&previous, &*items, &self.comparator)
                .old_index_for_new(previous.len(), items.len());
            sequential_updates(&sources, previous.len(), |old, new| {
                !self
                    .comparator
                    .are_content_the_same(&previous[old], &items[new])
            })
        };

        let count = self.items.borrow().len();
        set_int_field(&self.adapter, "itemCount", count as i32);

        let call = |method: &str, a: usize, b: usize| {
            self.adapter.call_void(
                method,
                "(II)V",
                &[JValue::Int(a as i32), JValue::Int(b as i32)],
            )
        };
        for update in updates {
            match update {
                ListUpdate::Remove { index, count } => call("notifyItemRangeRemoved", index, count),
                ListUpdate::Insert { index, count } => {
                    call("notifyItemRangeInserted", index, count)
                }
                ListUpdate::Move { from, to } => call("notifyItemMoved", from, to),
                ListUpdate::Change { index, count } => call("notifyContentChanged", index, count),
            }
        }
        true
    }
}

fn set_int_field(object: &JavaObject, name: &str, value: i32) {
    let mut env = env();
    let result = env.set_field(object.as_obj(), name, "I", JValue::Int(value));
    check(&env, result, name);
}

fn setup_list<I, L, Comp>(
    ctx: &mut SetupContext,
    orientation: ListOrientation,
    modifier: Modifier,
    state: Option<ListState>,
    list_data: impl Signal<Value = L> + 'static,
    factory: RowFactory<I>,
    comparator: Comp,
) where
    I: Clone + 'static,
    L: ListData<I> + 'static,
    Comp: ListComparator<I> + 'static,
{
    let horizontal = orientation == ListOrientation::Horizontal;
    let adapter = JavaObject::construct(CLASS, "(Z)V", &[JValue::Bool(horizontal.into())]);
    let recycler = RecyclerView(
        adapter
            .call_object(
                "createView",
                "(Landroid/content/Context;)Landroidx/recyclerview/widget/RecyclerView;",
                &[JValue::Object(super::activity(ctx).as_obj())],
            )
            .expect("createView returns a RecyclerView"),
    );
    let waker = ctx
        .use_context(&TICK_WAKER)
        .expect("component must be set up under a ReactiveActivity")
        .read();

    let scroll = state.and_then(|state| state.bind(ctx));
    let host = Rc::new(Adapter {
        scope: ctx.scope().downgrade(),
        list_id: ctx.component_id(),
        adapter: adapter.clone(),
        recycler: recycler.clone(),
        waker,
        factory,
        comparator,
        items: RefCell::default(),
        rows: RefCell::new(HashMap::new()),
        next_row: Cell::new(1),
        scroll: scroll.clone(),
    });

    // A thin pointer to the fat `Rc<dyn _>` fits the Java `long` field.
    let handle = Box::into_raw(Box::new(host.clone() as Rc<dyn AdapterHost>));
    adapter.set_long_field("nativeHandle", handle as jlong);
    ctx.on_cleanup({
        let adapter = adapter.clone();
        move || {
            adapter.set_long_field("nativeHandle", 0);
            // Drops the rows, disposing their components.
            drop(unsafe { Box::from_raw(handle) });
        }
    });

    if let Some(scroll) = scroll {
        let mut env = env();
        let result = env.set_field(
            adapter.as_obj(),
            "reportScroll",
            "Z",
            JValue::Bool(true.into()),
        );
        check(&env, result, "reportScroll");
        let adapter = adapter.clone();
        ctx.create_effect(move |_, _: Option<()>| {
            scroll.watch();
            adapter.call_void("scheduleScrollReport", "()V", &[]);
        });
    }

    // Bumped when an update has to wait for the RecyclerView's layout to end,
    // so the effect runs again on the next tick.
    let retry = ctx.create_signal(());
    ctx.create_effect(move |_, _: Option<()>| {
        retry.read();
        if !host.update(ListItems::new(list_data.read())) {
            retry.update(());
        }
    });

    NativeView::from_parts(
        move |_| recycler,
        Into::into,
        |_, _| {},
        orientation.viewport_modifier(modifier),
        &VIEW_REGISTRY_KEY,
    )
    .setup_in_component(ctx);
}

pub(crate) fn register_natives(env: &mut JNIEnv) {
    register(
        env,
        CLASS,
        &[
            (
                "nativeBind",
                "(JJLandroid/view/View;I)J",
                native_bind as *mut c_void,
            ),
            ("nativeScroll", "(JIIIFZZZ)V", native_scroll as *mut c_void),
            ("nativeRelease", "(JJ)V", native_release as *mut c_void),
        ],
    );
}

/// The `handle` must come from [`setup_list`] and not yet be cleaned up; the
/// Java side only calls with a non-zero handle.
unsafe fn host_from_handle<'a>(handle: jlong) -> &'a dyn AdapterHost {
    unsafe { &**(handle as *const Rc<dyn AdapterHost>) }
}

extern "system" fn native_bind(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    row: jlong,
    frame: JObject,
    position: jint,
) -> jlong {
    unsafe { host_from_handle(handle) }.bind(row, &frame, position as usize)
}

extern "system" fn native_release(_env: JNIEnv, _class: JClass, handle: jlong, row: jlong) {
    unsafe { host_from_handle(handle) }.release(row);
}

extern "system" fn native_scroll(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    count: jint,
    first: jint,
    last: jint,
    offset: jfloat,
    scrolling: jboolean,
    back: jboolean,
    forward: jboolean,
) {
    unsafe { host_from_handle(handle) }.scrolled(
        count as usize,
        ScrollMetrics {
            first,
            last,
            offset,
            scrolling: scrolling != 0,
            back: back != 0,
            forward: forward != 0,
        },
    );
}
