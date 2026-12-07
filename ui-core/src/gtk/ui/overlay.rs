use crate::widgets::{
    Alert, AlertActionRole, AlertPlatform, ContextMenu, ContextMenuPlatform, HostedView,
    NativeView, Sheet, SheetPlatform, bind_sheet, row_content,
};
use gtk4::{gdk, gio, prelude::*};
use reactive_core::{SetupContext, Signal};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn active_window() -> Option<gtk4::Window> {
    gio::Application::default()
        .and_then(|app| app.downcast::<gtk4::Application>().ok())
        .and_then(|app| {
            app.active_window()
                .or_else(|| app.windows().into_iter().next())
        })
}

impl AlertPlatform for super::platform::Gtk {
    fn mount_alert(ctx: &mut SetupContext, alert: Alert<Self>) {
        let open = alert.open.clone();
        let actions = Rc::new(alert.resolved_actions());
        let title = alert.title;
        let message = alert.message;
        let active: Rc<RefCell<Option<gio::Cancellable>>> = Rc::new(RefCell::new(None));

        ctx.on_cleanup({
            let active = active.clone();
            move || {
                if let Some(cancellable) = active.borrow_mut().take() {
                    cancellable.cancel();
                }
            }
        });

        ctx.create_effect(move |_, _| {
            let should_open = open.read();
            let is_open = active.borrow().is_some();
            if should_open && !is_open {
                let labels: Vec<&str> = actions.iter().map(|a| a.title.as_str()).collect();
                let dialog = gtk4::AlertDialog::builder()
                    .modal(true)
                    .message(title.read())
                    .detail(message.read())
                    .buttons(labels)
                    .build();
                if let Some(cancel) = actions
                    .iter()
                    .position(|a| a.role == AlertActionRole::Cancel)
                {
                    dialog.set_cancel_button(cancel as i32);
                }
                if let Some(default) = actions
                    .iter()
                    .position(|a| a.role == AlertActionRole::Default)
                {
                    dialog.set_default_button(default as i32);
                }
                let cancellable = gio::Cancellable::new();
                *active.borrow_mut() = Some(cancellable.clone());
                let open_cb = open.clone();
                let actions_cb = actions.clone();
                let active_cb = active.clone();
                let parent = active_window();
                dialog.choose(parent.as_ref(), Some(&cancellable), move |result| {
                    let was_active = active_cb.borrow_mut().take().is_some();
                    if !was_active {
                        return;
                    }
                    open_cb.update_if_changes(false);
                    if let Ok(index) = result
                        && let Ok(index) = usize::try_from(index)
                        && let Some(action) = actions_cb.get(index)
                    {
                        (action.on_press)();
                    }
                });
            } else if !should_open && is_open {
                if let Some(cancellable) = active.borrow_mut().take() {
                    cancellable.cancel();
                }
            }
        });
    }
}

struct GtkSheetHandle {
    window: gtk4::Window,
    dismissed: Rc<Cell<bool>>,
}

impl SheetPlatform for super::platform::Gtk {
    fn mount_sheet(ctx: &mut SetupContext, sheet: Sheet<Self>) {
        bind_sheet(
            ctx,
            sheet,
            move |view, on_native_dismiss| {
                let window = gtk4::Window::builder()
                    .modal(true)
                    .default_width(360)
                    .default_height(280)
                    .build();
                if let Some(parent) = active_window() {
                    window.set_transient_for(Some(&parent));
                }
                window.set_child(Some(&view));
                let dismissed = Rc::new(Cell::new(false));
                let dismissed_cb = dismissed.clone();
                window.connect_close_request(move |_| {
                    if !dismissed_cb.replace(true) {
                        on_native_dismiss();
                    }
                    glib::Propagation::Proceed
                });
                window.present();
                GtkSheetHandle { window, dismissed }
            },
            |handle| {
                handle.dismissed.set(true);
                handle.window.close();
            },
        );
    }
}

impl ContextMenuPlatform for super::platform::Gtk {
    fn mount_context_menu(ctx: &mut SetupContext, menu: ContextMenu<Self>) {
        let modifier = menu.view_modifier();
        let items = menu.items;
        let child = menu.child;
        NativeView::from_parts(
            move |ctx| {
                let host = HostedView::new(
                    &ctx.scope(),
                    ctx.component_id(),
                    &super::VIEW_REGISTRY_KEY,
                    |ctx| {
                        ctx.boxed_child(row_content::<super::flex::Flex>(child));
                    },
                );
                let view = host
                    .view()
                    .expect("context menu Flex must register a root view");
                let menu_model = gio::Menu::new();
                let group = gio::SimpleActionGroup::new();
                for (index, item) in items.into_iter().enumerate() {
                    let action_name = format!("item{index}");
                    let action = gio::SimpleAction::new(&action_name, None);
                    let on_press = item.on_press;
                    action.connect_activate(move |_, _| on_press());
                    group.add_action(&action);
                    menu_model.append(Some(&item.title), Some(&format!("ctx.{action_name}")));
                }
                view.insert_action_group("ctx", Some(&group));
                let popover = gtk4::PopoverMenu::from_model(Some(&menu_model));
                popover.set_parent(&view);
                popover.set_has_arrow(false);

                let click = gtk4::GestureClick::new();
                click.set_button(3);
                let popover_cb = popover.clone();
                click.connect_pressed(move |_, _, x, y| {
                    popover_cb
                        .set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
                    popover_cb.popup();
                });
                view.add_controller(click);

                ctx.on_cleanup(move || {
                    popover.unparent();
                    drop(host);
                });
                view
            },
            |view| view,
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
