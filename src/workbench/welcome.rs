//! The page shown until a folder is open, after VS Code's welcome page: a
//! "Start" column with Open (on macOS VS Code's `openFileFolder`, files and
//! folders) and a "Recent" column of folders.
use std::path::Path;

use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, tooltip::Tooltip, v_flex};
use gpui_kit::{TestSupportExt as _, prelude::FluentBuilder as _, *};

use super::{Workbench, scm_panel::icon_button};
use crate::{
    OpenRecent,
    codicons::Codicon,
    recent::{RecentFolders, display_parts, display_path},
};

/// How many recent folders show before "More…".
const RECENT_SHOWN: usize = 10;
/// `.recently-opened li { padding-right: 24px }`: room for the remove button.
const ROW_END_PADDING: f32 = 24.;
/// `.recently-opened-delete-button`: a 16px codicon, 3px padding around.
const REMOVE_BUTTON_SIZE: f32 = 22.;

/// A recent folder's row, as VS Code's welcome page draws it: the name as a
/// link that opens it (⌘ or ⌃ for a new window, VS Code's
/// `forceNewWindow: e.ctrlKey || e.metaKey`), its parent, both with the
/// whole path as their tooltip, and at the end a remove button shown while
/// the pointer is on the row (`li:hover`), keeping its place when hidden.
fn recent_row(
    ix: usize,
    folder: &Path,
    home: Option<&Path>,
    link: Hsla,
    muted: Hsla,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let (name, parent) = display_parts(folder, home);
    let full: SharedString = display_path(folder, home).into();
    let row_group = SharedString::from(format!("recent-row-{ix}"));
    let tooltip = move |full: SharedString| move |window: &mut Window, cx: &mut App| Tooltip::new(full.clone()).build(window, cx);
    let open = folder.to_path_buf();
    let remove = folder.to_path_buf();
    h_flex()
        .id(("recent-row", ix))
        .group(row_group.clone())
        .relative()
        .w_full()
        .gap(px(12.))
        .pr(px(ROW_END_PADDING))
        .child(
            div()
                .id(("recent-folder", ix))
                .test_support()
                .aria_label(name.clone())
                .flex_none()
                .text_color(link)
                .cursor_pointer()
                .hover(|style| style.underline())
                .child(name)
                .tooltip(tooltip(full.clone()))
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    let modifiers = event.modifiers();
                    let open_in = if modifiers.platform || modifiers.control {
                        super::OpenIn::NewWindow
                    } else {
                        super::OpenIn::ThisWindow
                    };
                    this.open_recent(open.clone(), open_in, window, cx)
                })),
        )
        .child(
            div()
                .id(("recent-folder-path", ix))
                .test_support()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(muted)
                .child(parent)
                .tooltip(tooltip(full)),
        )
        .child(
            div()
                .absolute()
                .right_0()
                .top_0()
                .bottom_0()
                .flex()
                .items_center()
                .invisible()
                .group_hover(row_group, |style| style.visible())
                .child(
                    icon_button(("recent-remove", ix), Codicon::Close, REMOVE_BUTTON_SIZE, false)
                        .tooltip("从最近打开中删除")
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            cx.update_global::<RecentFolders, _>(|recent, _| recent.remove(&remove));
                        }),
                ),
        )
}

impl Workbench {
    pub(super) fn render_welcome(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (link, muted, danger, background) =
            (theme.link, theme.muted_foreground, theme.danger, theme.background);

        let start = v_flex().gap(px(8.)).child(heading("启动")).child(
            h_flex()
                .id("open-folder")
                .test_support()
                .aria_label("打开...")
                .gap(px(6.))
                .text_color(link)
                .cursor_pointer()
                .hover(|style| style.underline())
                .child(Icon::new(Codicon::FolderOpened).size(px(16.)))
                .child("打开...")
                .on_click(cx.listener(|this, _, window, cx| this.prompt_open(window, cx))),
        );

        let folders = cx.global::<RecentFolders>().folders().to_vec();
        let shown = folders.len().min(RECENT_SHOWN);
        let home = dirs::home_dir();
        let recent = v_flex()
            .gap(px(8.))
            .child(heading("最近"))
            .when(folders.is_empty(), |this| {
                this.child(div().text_color(muted).child("没有最近打开的文件夹"))
            })
            .children(folders[..shown].iter().enumerate().map(|(ix, folder)| {
                recent_row(ix, folder, home.as_deref(), link, muted, cx)
            }))
            .when(shown < folders.len(), |this| {
                this.child(
                    div()
                        .id("recent-more")
                        .test_support()
                        .aria_label("更多...")
                        .text_color(link)
                        .cursor_pointer()
                        .hover(|style| style.underline())
                        .child("更多...")
                        .tooltip(|window, cx| Tooltip::new("显示所有最近使用的文件夹 (⌃R)").build(window, cx))
                        .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenRecent), cx)),
                )
            });

        div()
            .id("welcome")
            .size_full()
            .overflow_y_scroll()
            .bg(background)
            .child(
                h_flex()
                    .w_full()
                    .pt(px(140.))
                    .pb(px(40.))
                    .justify_center()
                    .items_start()
                    .gap(px(120.))
                    .child(
                        v_flex()
                            .w(px(360.))
                            .gap(px(32.))
                            .child(
                                v_flex()
                                    .child(div().text_size(px(32.)).child(crate::APP_NAME))
                                    .child(
                                        div()
                                            .text_size(px(18.))
                                            .text_color(muted)
                                            .child("查看改动，提交上传"),
                                    ),
                            )
                            .when_some(self.open_error.clone(), |this, message| {
                                this.child(
                                    div()
                                        .id("open-error")
                                        .test_support()
                                        .aria_label(message.clone())
                                        .text_color(danger)
                                        .child(message),
                                )
                            })
                            .child(start),
                    )
                    .child(div().w(px(420.)).pt(px(68.)).child(recent)),
            )
    }
}

fn heading(text: &'static str) -> impl IntoElement {
    div().text_size(px(19.)).child(text)
}
