use crate::widgets::{
    Alert, AlertAction, AlertActionRole, AlertPlatform, ContextMenu, ContextMenuPlatform,
    HostedView, NativeView, Sheet, SheetPlatform, bind_sheet, row_content,
};
use naui_winui3::Microsoft::UI::Xaml::Controls::{
    Button as XamlButton, ContentDialog, ContentDialogResult, MenuFlyout, MenuFlyoutItem,
    Orientation, StackPanel, TextBlock,
};
use naui_winui3::Microsoft::UI::Xaml::{
    HorizontalAlignment, RoutedEventHandler, TextWrapping, XamlRoot,
};
use reactive_core::{SetupContext, Signal, StoredSignal};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use windows::Foundation::PropertyValue;
use windows_core::Interface;
use windows_future::AsyncOperationCompletedHandler;

struct AlertDispatch {
    open: StoredSignal<bool>,
    active: Rc<RefCell<Option<(usize, ContentDialog)>>>,
    primary: Option<AlertAction>,
    secondary: Option<AlertAction>,
    cancel: Option<AlertAction>,
    chosen_overflow: Rc<RefCell<Option<AlertAction>>>,
    overflow_ids: Vec<usize>,
}

/// Completes a presentation only if `id` is still the active presentation.
/// Returns `true` when `id` matched and cleared `active`, or `false` when
/// another presentation has already replaced it (or it was already closed).
fn take_if_active<D>(active: &RefCell<Option<(usize, D)>>, id: usize) -> Option<D> {
    let mut slot = active.borrow_mut();
    if slot.as_ref().is_some_and(|(current, _)| *current == id) {
        slot.take().map(|(_, dialog)| dialog)
    } else {
        None
    }
}

/// Rolls back a failed presentation. When `started` is `true` (e.g. `ShowAsync`
/// succeeded but attaching the completion handler failed), `hide` is called on
/// the presented dialog before dropping its handle.
fn rollback_presentation<D>(
    active: &RefCell<Option<(usize, D)>>,
    id: usize,
    started: bool,
    hide: impl FnOnce(&D),
) {
    if let Some(dialog) = take_if_active(active, id)
        && started
    {
        hide(&dialog);
    }
}

thread_local! {
    static ALERTS: RefCell<HashMap<usize, AlertDispatch>> = RefCell::new(HashMap::new());
    static NEXT_ALERT: Cell<usize> = const { Cell::new(0) };
    static OVERFLOW_ACTIONS: RefCell<HashMap<usize, Rc<dyn Fn()>>> = RefCell::new(HashMap::new());
    static NEXT_OVERFLOW_ACTION: Cell<usize> = const { Cell::new(0) };
    static SHEETS: RefCell<HashMap<usize, (Rc<Cell<bool>>, Rc<dyn Fn()>)>> = RefCell::new(HashMap::new());
    static NEXT_SHEET: Cell<usize> = const { Cell::new(0) };
    static MENU_ACTIONS: RefCell<HashMap<usize, Rc<dyn Fn()>>> = RefCell::new(HashMap::new());
    static NEXT_MENU_ACTION: Cell<usize> = const { Cell::new(0) };
}

fn clear_overflow_actions(ids: &[usize]) {
    if ids.is_empty() {
        return;
    }
    OVERFLOW_ACTIONS.with(|actions| {
        let mut actions = actions.borrow_mut();
        for id in ids {
            actions.remove(id);
        }
    });
}

fn xaml_root(ctx: &SetupContext) -> Option<XamlRoot> {
    ctx.use_context(&super::window::ROOT_ELEMENT)
        .and_then(|element| element.read().XamlRoot().ok())
}

impl AlertPlatform for super::WinUI {
    fn mount_alert(ctx: &mut SetupContext, alert: Alert<Self>) {
        let root_signal = ctx.use_context(&super::window::ROOT_ELEMENT);
        let open = alert.open.clone();
        let actions = Rc::new(alert.resolved_actions());
        let title = alert.title;
        let message = alert.message;
        let active: Rc<RefCell<Option<(usize, ContentDialog)>>> = Rc::new(RefCell::new(None));

        ctx.on_cleanup({
            let active = active.clone();
            move || {
                if let Some((id, dialog)) = active.borrow_mut().take() {
                    if let Some(dispatch) = ALERTS.with(|alerts| alerts.borrow_mut().remove(&id)) {
                        clear_overflow_actions(&dispatch.overflow_ids);
                    }
                    super::ignore_error(dialog.Hide());
                }
            }
        });

        ctx.create_effect(move |_, _| {
            let should_open = open.read();
            let is_open = active.borrow().is_some();
            if should_open && !is_open {
                let Some(xaml_root) = root_signal
                    .as_ref()
                    .and_then(|el| el.read().XamlRoot().ok())
                else {
                    open.update_if_changes(false);
                    return;
                };
                let dialog = ContentDialog::new().expect("failed to create ContentDialog");
                super::ignore_error(dialog.SetXamlRoot(&xaml_root));
                if let Ok(title_obj) = PropertyValue::CreateString(&super::hstring(title.read())) {
                    super::ignore_error(dialog.SetTitle(&title_obj));
                }

                let mut primary: Option<AlertAction> = None;
                let mut secondary: Option<AlertAction> = None;
                let mut cancel: Option<AlertAction> = None;
                let mut overflow: Vec<AlertAction> = Vec::new();
                for action in actions.iter() {
                    if action.role == AlertActionRole::Cancel && cancel.is_none() {
                        super::ignore_error(
                            dialog.SetCloseButtonText(&super::hstring(&action.title)),
                        );
                        cancel = Some(action.clone());
                    } else if primary.is_none() {
                        super::ignore_error(
                            dialog.SetPrimaryButtonText(&super::hstring(&action.title)),
                        );
                        primary = Some(action.clone());
                    } else if secondary.is_none() {
                        super::ignore_error(
                            dialog.SetSecondaryButtonText(&super::hstring(&action.title)),
                        );
                        secondary = Some(action.clone());
                    } else {
                        // Never place a non-cancel action into CloseButtonText,
                        // because Escape also yields ContentDialogResult::None.
                        overflow.push(action.clone());
                    }
                }

                let chosen_overflow: Rc<RefCell<Option<AlertAction>>> = Rc::new(RefCell::new(None));
                let mut overflow_ids = Vec::new();
                let msg = message.read();
                if overflow.is_empty() {
                    if let Ok(msg_obj) = PropertyValue::CreateString(&super::hstring(&msg)) {
                        super::ignore_error(dialog.SetContent(&msg_obj));
                    }
                } else {
                    let panel = StackPanel::new().expect("failed to create alert StackPanel");
                    super::ignore_error(panel.SetOrientation(Orientation::Vertical));
                    super::ignore_error(panel.SetSpacing(8.0));
                    if let Ok(children) = panel.Children() {
                        if !msg.is_empty() {
                            let text = TextBlock::new().expect("failed to create alert TextBlock");
                            super::ignore_error(text.SetText(&super::hstring(&msg)));
                            super::ignore_error(text.SetTextWrapping(TextWrapping::Wrap));
                            super::ignore_error(children.Append(&super::to_element(&text)));
                        }
                        for action in overflow {
                            let button = XamlButton::new().expect("failed to create alert Button");
                            if let Ok(label) =
                                PropertyValue::CreateString(&super::hstring(&action.title))
                            {
                                super::ignore_error(button.SetContent(&label));
                            }
                            super::ignore_error(
                                button.SetHorizontalAlignment(HorizontalAlignment::Stretch),
                            );
                            let action_cb = action.clone();
                            let chosen_cb = chosen_overflow.clone();
                            let dialog_cb = dialog.clone();
                            let id = NEXT_OVERFLOW_ACTION.with(|next| next.replace(next.get() + 1));
                            OVERFLOW_ACTIONS.with(|map| {
                                map.borrow_mut().insert(
                                    id,
                                    Rc::new(move || {
                                        *chosen_cb.borrow_mut() = Some(action_cb.clone());
                                        super::ignore_error(dialog_cb.Hide());
                                    }),
                                );
                            });
                            overflow_ids.push(id);
                            let _ = button.Click(&RoutedEventHandler::new(move |_, _| {
                                if let Some(cb) =
                                    OVERFLOW_ACTIONS.with(|map| map.borrow().get(&id).cloned())
                                {
                                    cb();
                                }
                                Ok(())
                            }));
                            super::ignore_error(children.Append(&super::to_element(&button)));
                        }
                    }
                    super::ignore_error(dialog.SetContent(&panel));
                }

                let id = NEXT_ALERT.with(|next| next.replace(next.get() + 1));
                ALERTS.with(|alerts| {
                    alerts.borrow_mut().insert(
                        id,
                        AlertDispatch {
                            open: open.clone(),
                            active: active.clone(),
                            primary,
                            secondary,
                            cancel,
                            chosen_overflow,
                            overflow_ids: overflow_ids.clone(),
                        },
                    );
                });

                *active.borrow_mut() = Some((id, dialog.clone()));
                match dialog.ShowAsync() {
                    Ok(op) => {
                        if let Err(err) =
                            op.SetCompleted(&AsyncOperationCompletedHandler::new(move |op, _| {
                                if let Some(dispatch) =
                                    ALERTS.with(|alerts| alerts.borrow_mut().remove(&id))
                                {
                                    clear_overflow_actions(&dispatch.overflow_ids);
                                    if take_if_active(&dispatch.active, id).is_none() {
                                        return Ok(());
                                    }
                                    dispatch.open.update_if_changes(false);
                                    if let Some(action) =
                                        dispatch.chosen_overflow.borrow_mut().take()
                                    {
                                        (action.on_press)();
                                    } else if let Some(op) = op.as_ref()
                                        && let Ok(result) = op.GetResults()
                                    {
                                        let chosen = match result {
                                            ContentDialogResult::Primary => dispatch.primary,
                                            ContentDialogResult::Secondary => dispatch.secondary,
                                            _ => dispatch.cancel,
                                        };
                                        if let Some(action) = chosen {
                                            (action.on_press)();
                                        }
                                    }
                                }
                                Ok(())
                            }))
                        {
                            tracing::warn!(
                                ?err,
                                "WinUI ContentDialog SetCompleted failed; hiding dialog"
                            );
                            ALERTS.with(|alerts| alerts.borrow_mut().remove(&id));
                            clear_overflow_actions(&overflow_ids);
                            rollback_presentation(&active, id, true, |d| {
                                super::ignore_error(d.Hide());
                            });
                            open.update_if_changes(false);
                        }
                    }
                    Err(err) => {
                        tracing::warn!(?err, "WinUI ContentDialog ShowAsync failed");
                        ALERTS.with(|alerts| alerts.borrow_mut().remove(&id));
                        clear_overflow_actions(&overflow_ids);
                        rollback_presentation(&active, id, false, |_| {});
                        open.update_if_changes(false);
                    }
                }
            } else if !should_open && is_open {
                if let Some((id, dialog)) = active.borrow_mut().take() {
                    if let Some(dispatch) = ALERTS.with(|alerts| alerts.borrow_mut().remove(&id)) {
                        clear_overflow_actions(&dispatch.overflow_ids);
                    }
                    super::ignore_error(dialog.Hide());
                }
            }
        });
    }
}

struct WinUISheetHandle {
    dialog: ContentDialog,
    dismissed: Rc<Cell<bool>>,
    id: usize,
}

impl SheetPlatform for super::WinUI {
    fn mount_sheet(ctx: &mut SetupContext, sheet: Sheet<Self>) {
        let root = xaml_root(ctx);
        let root_signal = ctx.use_context(&super::window::ROOT_ELEMENT);
        bind_sheet(
            ctx,
            sheet,
            move |view, on_native_dismiss| {
                let dialog = ContentDialog::new().expect("failed to create sheet ContentDialog");
                let xaml_root = root.clone().or_else(|| {
                    root_signal
                        .as_ref()
                        .and_then(|el| el.read().XamlRoot().ok())
                });
                if let Some(xaml_root) = xaml_root {
                    super::ignore_error(dialog.SetXamlRoot(&xaml_root));
                }
                super::ignore_error(dialog.SetContent(&view));
                super::ignore_error(dialog.SetCloseButtonText(&super::hstring("Close")));
                let dismissed = Rc::new(Cell::new(false));
                let id = NEXT_SHEET.with(|next| next.replace(next.get() + 1));
                SHEETS.with(|sheets| {
                    sheets
                        .borrow_mut()
                        .insert(id, (dismissed.clone(), on_native_dismiss.clone()));
                });
                match dialog.ShowAsync() {
                    Ok(op) => {
                        if let Err(err) =
                            op.SetCompleted(&AsyncOperationCompletedHandler::new(move |_, _| {
                                if let Some((dismissed, on_dismiss)) =
                                    SHEETS.with(|sheets| sheets.borrow_mut().remove(&id))
                                    && !dismissed.replace(true)
                                {
                                    on_dismiss();
                                }
                                Ok(())
                            }))
                        {
                            tracing::warn!(?err, "WinUI sheet SetCompleted failed; hiding dialog");
                            SHEETS.with(|sheets| sheets.borrow_mut().remove(&id));
                            super::ignore_error(dialog.Hide());
                            if !dismissed.replace(true) {
                                on_native_dismiss();
                            }
                        }
                    }
                    Err(err) => {
                        tracing::warn!(?err, "WinUI sheet ShowAsync failed");
                        SHEETS.with(|sheets| sheets.borrow_mut().remove(&id));
                        if !dismissed.replace(true) {
                            on_native_dismiss();
                        }
                    }
                }
                WinUISheetHandle {
                    dialog,
                    dismissed,
                    id,
                }
            },
            |handle| {
                handle.dismissed.set(true);
                SHEETS.with(|sheets| sheets.borrow_mut().remove(&handle.id));
                super::ignore_error(handle.dialog.Hide());
            },
        );
    }
}

impl ContextMenuPlatform for super::WinUI {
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
                let flyout = MenuFlyout::new().expect("failed to create MenuFlyout");
                let mut registered_ids = Vec::new();
                if let Ok(flyout_items) = flyout.Items() {
                    for item in items {
                        let menu_item =
                            MenuFlyoutItem::new().expect("failed to create MenuFlyoutItem");
                        super::ignore_error(menu_item.SetText(&super::hstring(&item.title)));
                        let id = NEXT_MENU_ACTION.with(|next| next.replace(next.get() + 1));
                        MENU_ACTIONS
                            .with(|actions| actions.borrow_mut().insert(id, item.on_press));
                        registered_ids.push(id);
                        let _ = menu_item.Click(&RoutedEventHandler::new(move |_, _| {
                            if let Some(cb) =
                                MENU_ACTIONS.with(|actions| actions.borrow().get(&id).cloned())
                            {
                                cb();
                            }
                            Ok(())
                        }));
                        if let Ok(base) = menu_item
                            .cast::<naui_winui3::Microsoft::UI::Xaml::Controls::MenuFlyoutItemBase>()
                        {
                            super::ignore_error(flyout_items.Append(&base));
                        }
                    }
                }
                super::ignore_error(view.SetContextFlyout(&flyout));
                ctx.on_cleanup({
                    let view = view.clone();
                    move || {
                        super::ignore_error(view.SetContextFlyout(None));
                        MENU_ACTIONS.with(|actions| {
                            let mut actions = actions.borrow_mut();
                            for id in registered_ids {
                                actions.remove(&id);
                            }
                        });
                        drop(host);
                    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rollback_hides_dialog_only_when_presentation_started() {
        let active: RefCell<Option<(usize, &'static str)>> = RefCell::new(Some((1, "A")));
        let mut hidden = Vec::new();
        rollback_presentation(&active, 1, false, |d| hidden.push(*d));
        assert!(active.borrow().is_none());
        assert!(hidden.is_empty());

        *active.borrow_mut() = Some((2, "B"));
        rollback_presentation(&active, 2, true, |d| hidden.push(*d));
        assert!(active.borrow().is_none());
        assert_eq!(hidden, vec!["B"]);
    }

    #[test]
    fn delayed_completion_of_closed_dialog_does_not_clear_reopened_dialog() {
        let active: RefCell<Option<(usize, &'static str)>> = RefCell::new(Some((1, "A")));
        // Programmatically close A and reopen B before A's completion fires.
        assert_eq!(take_if_active(&active, 1), Some("A"));
        *active.borrow_mut() = Some((2, "B"));

        // Delayed completion for A arrives: must NOT clear B.
        assert_eq!(take_if_active(&active, 1), None);
        assert_eq!(*active.borrow(), Some((2, "B")));

        // Completion for B arrives: clears B.
        assert_eq!(take_if_active(&active, 2), Some("B"));
        assert!(active.borrow().is_none());
    }
}
