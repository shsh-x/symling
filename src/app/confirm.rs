use crate::AppWindow;
use slint::ComponentHandle;
use std::cell::RefCell;
use std::rc::Rc;

type ConfirmCallback = Box<dyn FnOnce(&AppWindow)>;

struct PendingConfirm {
    on_primary: ConfirmCallback,
    on_secondary: Option<ConfirmCallback>,
}

#[derive(Clone, Default)]
pub(crate) struct ConfirmState {
    pending: Rc<RefCell<Option<PendingConfirm>>>,
}

impl ConfirmState {
    pub(crate) fn bind(&self, ui: &AppWindow) {
        let ui_weak = ui.as_weak();
        let pending = Rc::clone(&self.pending);
        ui.on_confirm_primary_clicked(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            ui.set_confirm_open(false);
            let action = pending.borrow_mut().take();
            if let Some(p) = action {
                (p.on_primary)(&ui);
            }
        });

        let ui_weak = ui.as_weak();
        let pending = Rc::clone(&self.pending);
        ui.on_confirm_secondary_clicked(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            ui.set_confirm_open(false);
            let action = pending.borrow_mut().take();
            if let Some(p) = action {
                if let Some(cb) = p.on_secondary {
                    cb(&ui);
                }
            }
        });

        let ui_weak = ui.as_weak();
        let pending = Rc::clone(&self.pending);
        ui.on_confirm_cancel_clicked(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            ui.set_confirm_open(false);
            let _ = pending.borrow_mut().take();
        });
    }

    pub(crate) fn confirm_or_run(
        &self,
        ui: &AppWindow,
        title: &str,
        message: &str,
        detail: &str,
        primary_text: &str,
        on_confirm: impl FnOnce(&AppWindow) + 'static,
    ) {
        if !ui.get_settings_confirm_destructive_actions() {
            on_confirm(ui);
            return;
        }
        self.confirm_always(ui, title, message, detail, primary_text, on_confirm);
    }

    pub(crate) fn confirm_always(
        &self,
        ui: &AppWindow,
        title: &str,
        message: &str,
        detail: &str,
        primary_text: &str,
        on_confirm: impl FnOnce(&AppWindow) + 'static,
    ) {
        *self.pending.borrow_mut() = Some(PendingConfirm {
            on_primary: Box::new(on_confirm),
            on_secondary: None,
        });
        ui.set_confirm_title(title.into());
        ui.set_confirm_message(message.into());
        ui.set_confirm_detail(detail.into());
        ui.set_confirm_primary_text(primary_text.into());
        ui.set_confirm_secondary_text("".into());
        ui.set_confirm_cancel_text("Cancel".into());
        ui.set_confirm_open(true);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ask_choice(
        &self,
        ui: &AppWindow,
        title: &str,
        message: &str,
        detail: &str,
        primary_text: &str,
        secondary_text: &str,
        on_primary: impl FnOnce(&AppWindow) + 'static,
        on_secondary: impl FnOnce(&AppWindow) + 'static,
    ) {
        *self.pending.borrow_mut() = Some(PendingConfirm {
            on_primary: Box::new(on_primary),
            on_secondary: Some(Box::new(on_secondary)),
        });
        ui.set_confirm_title(title.into());
        ui.set_confirm_message(message.into());
        ui.set_confirm_detail(detail.into());
        ui.set_confirm_primary_text(primary_text.into());
        ui.set_confirm_secondary_text(secondary_text.into());
        ui.set_confirm_cancel_text("Cancel".into());
        ui.set_confirm_open(true);
    }
}
