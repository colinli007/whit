//! Notices with buttons that act on the window. The row of buttons is the
//! notification's own (VS Code's `notification-list-item-buttons-container`).
use std::rc::Rc;

use gpui_kit::component::{button::Button, notification::Notification};
use gpui_kit::*;

use super::Workbench;

/// The id of a file's notice about saving it, keyed by its path: a later
/// one replaces it, and it goes once the file is saved or reverted.
pub(super) struct SaveNotice;

type Run = Rc<dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)>;

/// A button of a notice.
pub(super) struct NoticeButton {
    id: &'static str,
    label: &'static str,
    run: Run,
}

impl NoticeButton {
    pub(super) fn new(
        id: &'static str,
        label: &'static str,
        run: impl Fn(&mut Workbench, &mut Window, &mut Context<Workbench>) + 'static,
    ) -> Self {
        Self {
            id,
            label,
            run: Rc::new(run),
        }
    }
}

/// `notification` with `buttons` below its message. Each button closes the
/// notice, then acts. Whether it stays until answered is the notification's
/// own call: an error with buttons does, as in VS Code.
pub(super) fn with_buttons(
    notification: Notification,
    workbench: WeakEntity<Workbench>,
    buttons: Vec<NoticeButton>,
) -> Notification {
    buttons.into_iter().fold(notification, |notification, button| {
        let workbench = workbench.clone();
        notification.action(move |_, _, cx| {
            let (workbench, run) = (workbench.clone(), button.run.clone());
            Button::new(button.id)
                .label(button.label)
                .on_click(cx.listener(move |notice, _, window, cx| {
                    notice.dismiss(window, cx);
                    if let Some(workbench) = workbench.upgrade() {
                        workbench.update(cx, |workbench, cx| run(workbench, window, cx));
                    }
                }))
        })
    })
}
