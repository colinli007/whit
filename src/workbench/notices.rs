//! Notices with VS Code's row of buttons: below the message on the right,
//! the first one primary (`notification-list-item-buttons-container`, each
//! button `margin: 4px 5px`). Each button closes the notice, then acts.
use std::rc::Rc;

use gpui_kit::component::{
    Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    notification::Notification,
};
use gpui_kit::{prelude::FluentBuilder as _, *};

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

/// `notification`, staying until answered, with `buttons` below its message.
pub(super) fn with_buttons(
    notification: Notification,
    workbench: WeakEntity<Workbench>,
    buttons: Vec<NoticeButton>,
) -> Notification {
    notification.autohide(false).content(move |_, _, cx| {
        let notice = cx.entity().downgrade();
        h_flex()
            .justify_end()
            .flex_wrap()
            .children(buttons.iter().enumerate().map(|(ix, button)| {
                let (notice, workbench, run) = (notice.clone(), workbench.clone(), button.run.clone());
                div().mx(px(5.)).my(px(4.)).child(
                    Button::new(button.id)
                        .label(button.label)
                        .small()
                        .when(ix == 0, |this| this.primary())
                        .on_click(move |_, window, cx| {
                            if let Some(notice) = notice.upgrade() {
                                notice.update(cx, |notice, cx| notice.dismiss(window, cx));
                            }
                            if let Some(workbench) = workbench.upgrade() {
                                workbench.update(cx, |workbench, cx| run(workbench, window, cx));
                            }
                        }),
                )
            }))
            .into_any_element()
    })
}
