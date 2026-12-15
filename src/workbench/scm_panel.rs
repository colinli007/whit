//! The Source Control side bar: title actions, the commit message and button,
//! then the Merge Changes, Staged Changes and Changes groups.
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, Size,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::Textarea,
    menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu},
    spinner::Spinner,
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::{TestSupportExt as _, prelude::FluentBuilder as _, *};

use super::{
    OpenAs,
    Repository, Workbench,
    editor_group::TabKey,
    paths_of, scm_actions,
    scm_open::row_of,
};
use crate::{
    AbortRebase, Checkout, Commit, CommitAmend, CommitAndPush, CommitAndSync,
    CreateBranch, CreateBranchFrom, DeleteBranch, DeleteRemoteBranch, DiscardAll, Fetch,
    MergeBranch, PublishBranch, Pull, Push, RebaseBranch, RenameBranch, ShowGitOutput, StageAll, Sync,
    UnstageAll,
    codicons::Codicon,
    file_icons,
    git::{ChangeGroup, ChangedFile, Head, InProgress, StatusLetter},
    settings::{self, SettingsStore},
    theme::colors,
};

const ROW_HEIGHT: f32 = 22.;
/// Left inset of the message field and the button under it, as VS Code
/// draws them.
const INSET_LEFT: f32 = 19.;
/// Right inset of the title actions, the message field and the button: 12px
/// from the side bar's edge in VS Code, which has no border there; ours sits
/// inside a 1px border.
const INSET_RIGHT: f32 = 11.;
/// VS Code's codicons are 16px in every action bar and button.
const ICON_SIZE: f32 = 16.;
/// A title action: the codicon with `.action-label`'s 3px padding.
pub(super) const TITLE_ACTION_SIZE: f32 = 22.;
/// A row action: the codicon with the source control view's 2px padding.
const ROW_ACTION_SIZE: f32 = 20.;
/// The button under the message field as the user's VS Code draws it.
const TEXT_BUTTON_HEIGHT: f32 = 24.;

/// One row of the changes list: the group headers and the files under the
/// open groups.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Row {
    Group(ChangeGroup),
    File(ChangeGroup, SharedString),
}

impl Row {
    pub(super) fn group(&self) -> ChangeGroup {
        match self {
            Row::Group(group) | Row::File(group, _) => *group,
        }
    }
}

impl ChangeGroup {
    fn title(self) -> &'static str {
        match self {
            ChangeGroup::Merge => "合并更改",
            ChangeGroup::Staged => "暂存的更改",
            ChangeGroup::Changes => "更改",
        }
    }

    /// A stable name for element ids and tests.
    pub(super) fn key(self) -> &'static str {
        match self {
            ChangeGroup::Merge => "merge",
            ChangeGroup::Staged => "staged",
            ChangeGroup::Changes => "changes",
        }
    }

    /// VS Code's `hideWhenEmpty`: the git extension sets it on the merge and
    /// staged groups, never on the working tree's, which stays as 「更改 0」
    /// so that staging everything visibly empties it.
    fn hides_when_empty(self) -> bool {
        match self {
            ChangeGroup::Merge | ChangeGroup::Staged => true,
            ChangeGroup::Changes => false,
        }
    }
}

impl StatusLetter {
    /// VS Code's `gitDecoration.*` color for the letter.
    pub(super) fn color(self) -> Hsla {
        match self {
            StatusLetter::Modified => colors::modified(),
            StatusLetter::Added => colors::added(),
            StatusLetter::Deleted => colors::deleted(),
            StatusLetter::Renamed | StatusLetter::Copied | StatusLetter::Untracked => {
                colors::untracked()
            }
            StatusLetter::Conflicted => colors::conflicting(),
        }
    }
}

/// The button under the commit message, chosen as VS Code's source control
/// action button is: the next thing the repository needs. A merge or rebase
/// that stopped comes first, then changes to commit — the staged ones, and
/// the unstaged ones unless the user chose never to commit them all at once
/// (「从不」 turns `git.suggestSmartCommit` off); with none, a branch
/// without an upstream offers to publish, and one that differs from its
/// upstream offers to sync. With nothing left to do, the commit button
/// stays, disabled, as VS Code's does.
enum ActionButton {
    Continue { unresolved: bool },
    Commit { can_commit: bool },
    Publish,
    Sync { behind: u32, ahead: u32 },
}

impl ActionButton {
    fn of(repository: &Repository, settings: &settings::Values) -> Self {
        if repository
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.in_progress.is_some())
        {
            return ActionButton::Continue {
                unresolved: repository.group_files(ChangeGroup::Merge).next().is_some(),
            };
        }
        let has_staged = repository.group_files(ChangeGroup::Staged).next().is_some();
        let commits_unstaged = settings.enable_smart_commit || settings.suggest_smart_commit;
        let has_unstaged = repository
            .group_files(ChangeGroup::Changes)
            .next()
            .is_some();
        if has_staged || (commits_unstaged && has_unstaged) {
            return ActionButton::Commit { can_commit: true };
        }
        let nothing_to_commit = ActionButton::Commit { can_commit: false };
        let Some(branch) = repository.branch() else {
            return nothing_to_commit;
        };
        match (&branch.head, &branch.upstream) {
            (Head::Branch(_), None) => ActionButton::Publish,
            (_, Some(upstream)) if upstream.behind > 0 || upstream.ahead > 0 => {
                ActionButton::Sync {
                    behind: upstream.behind,
                    ahead: upstream.ahead,
                }
            }
            _ => nothing_to_commit,
        }
    }
}

/// Such as `同步更改 8↓ 2↑`, leaving out a direction with nothing to move.
fn sync_label(behind: u32, ahead: u32) -> String {
    let mut label = String::from("同步更改");
    if behind > 0 {
        label.push_str(&format!(" {behind}↓"));
    }
    if ahead > 0 {
        label.push_str(&format!(" {ahead}↑"));
    }
    label
}

/// What the 「…」 menu needs to know to enable its items.
#[derive(Clone, Copy)]
struct MoreMenuState {
    busy: bool,
    has_commits: bool,
    on_branch: bool,
    has_upstream: bool,
    in_progress: Option<InProgress>,
}

impl MoreMenuState {
    fn of(repository: &Repository) -> Self {
        let branch = repository.branch();
        Self {
            busy: repository.is_busy(),
            has_commits: branch.is_some_and(|branch| branch.has_commits()),
            on_branch: branch.is_some_and(|branch| matches!(branch.head, Head::Branch(_))),
            has_upstream: branch.is_some_and(|branch| branch.upstream.is_some()),
            in_progress: repository
                .snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.in_progress),
        }
    }
}

/// VS Code's 「…」 menu of the Source Control title, with the items this app
/// implements: the most used actions, then the Commit, Changes, Pull/Push and
/// Branch submenus.
fn more_menu(
    menu: PopupMenu,
    state: MoreMenuState,
    focus: &FocusHandle,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let busy = state.busy;
    let submenu = |build: fn(PopupMenu, MoreMenuState) -> PopupMenu| {
        let focus = focus.clone();
        move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            build(menu.action_context(focus.clone()), state)
        }
    };
    menu.action_context(focus.clone())
        .menu_with_disabled("拉取", Box::new(Pull), busy)
        // 「推送」 even without an upstream, which it asks to publish.
        .menu_with_disabled("推送", Box::new(Push), busy)
        .menu_with_disabled("签出到...", Box::new(Checkout), busy)
        .menu_with_disabled("抓取", Box::new(Fetch), busy)
        .separator()
        .submenu("提交", window, cx, submenu(commit_submenu))
        .submenu("更改", window, cx, submenu(changes_submenu))
        .submenu("拉取，推送", window, cx, submenu(pull_push_submenu))
        .submenu("分支", window, cx, submenu(branch_submenu))
        // git's `3_footer` group.
        .separator()
        .menu("显示 GIT 输出", Box::new(ShowGitOutput))
}

fn commit_submenu(menu: PopupMenu, state: MoreMenuState) -> PopupMenu {
    menu.menu_with_disabled("提交", Box::new(Commit), state.busy)
        .menu_with_disabled(
            "提交(修改)",
            Box::new(CommitAmend),
            state.busy || !state.has_commits,
        )
        .separator()
        .menu_with_disabled(
            "中止变基",
            Box::new(AbortRebase),
            state.busy || state.in_progress != Some(InProgress::Rebase),
        )
}

/// Off only while a change runs, as VS Code's; on an empty group they do
/// nothing.
fn changes_submenu(menu: PopupMenu, state: MoreMenuState) -> PopupMenu {
    menu.menu_with_disabled("暂存所有更改", Box::new(StageAll), state.busy)
        .menu_with_disabled("取消暂存所有更改", Box::new(UnstageAll), state.busy)
        .menu_with_disabled("放弃所有更改", Box::new(DiscardAll), state.busy)
}

fn pull_push_submenu(menu: PopupMenu, state: MoreMenuState) -> PopupMenu {
    menu.menu_with_disabled("同步", Box::new(Sync), state.busy)
        .separator()
        .menu_with_disabled("拉取", Box::new(Pull), state.busy)
        .separator()
        .menu_with_disabled("推送", Box::new(Push), state.busy)
        .separator()
        .menu_with_disabled("抓取", Box::new(Fetch), state.busy)
}

fn branch_submenu(menu: PopupMenu, state: MoreMenuState) -> PopupMenu {
    let busy = state.busy;
    menu.menu_with_disabled("合并...", Box::new(MergeBranch), busy)
        .menu_with_disabled("变基分支…", Box::new(RebaseBranch), busy)
        .separator()
        .menu_with_disabled("创建分支...", Box::new(CreateBranch), busy)
        .menu_with_disabled(
            "从现有来源创建新的分支...",
            Box::new(CreateBranchFrom),
            busy,
        )
        .separator()
        .menu_with_disabled(
            "重命名分支...",
            Box::new(RenameBranch),
            busy || !state.on_branch,
        )
        .menu_with_disabled("删除分支...", Box::new(DeleteBranch), busy)
        .menu_with_disabled("删除远程分支...", Box::new(DeleteRemoteBranch), busy)
        .separator()
        .menu_with_disabled(
            "发布分支...",
            Box::new(PublishBranch),
            busy || !state.on_branch || state.has_upstream,
        )
}

/// The element id of a changed file's row in the side bar.
pub(super) fn file_row_id(group: ChangeGroup, path: &str) -> SharedString {
    format!("scm-file-{}-{path}", group.key()).into()
}

impl Workbench {
    pub(super) fn render_scm_panel(
        &self,
        repository: &Repository,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (sidebar, sidebar_border) = {
            let theme = cx.theme();
            (theme.sidebar, theme.sidebar_border)
        };
        let busy = repository.is_busy();
        let focus = self.focus_handle.clone();

        let actions = h_flex()
                    .flex_none()
                    .pl(px(4.))
                    .pr(px(INSET_RIGHT))
                    // `.action-item`'s 4px margin.
                    .gap(px(4.))
                    .child(
                        icon_button("scm-commit", Codicon::Check, TITLE_ACTION_SIZE, busy)
                            .tooltip(format!("{} ({})", "提交", "⌘Enter"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.commit(false, super::AfterCommit::Nothing, window, cx)
                            })),
                    )
                    .child(
                        icon_button("scm-refresh", Codicon::Refresh, TITLE_ACTION_SIZE, false)
                            .tooltip("刷新")
                            .on_click(cx.listener(|this, _, window, cx| this.refresh(window, cx))),
                    )
                    .child(
                        icon_button("scm-more", Codicon::Ellipsis, TITLE_ACTION_SIZE, false)
                            .tooltip("更多操作...")
                            .dropdown_menu({
                                let focus = focus.clone();
                                let state = MoreMenuState::of(repository);
                                move |menu: PopupMenu, window, cx| {
                                    more_menu(menu, state, &focus, window, cx)
                                }
                            }),
                    );
        let title = self.side_bar_title(
            repository,
            "SOURCE CONTROL",
            Some(actions.into_any_element()),
            cx,
        );

        let message = div()
            .key_context("CommitMessage")
            .pt(px(4.))
            .pl(px(INSET_LEFT))
            .pr(px(INSET_RIGHT))
            .child(
                // VS Code's input: the 13px workbench font on 20px lines,
                // 26px tall with one line.
                Textarea::new(&repository.message)
                    .small()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .bg(colors::input_background())
                    // Not to be edited while committing, the editor's wait
                    // included, as VS Code's input is not.
                    .disabled(repository.is_committing())
                    .aria_label("源代码管理输入"),
            );

        let action_button = div()
            .pl(px(INSET_LEFT))
            .pr(px(INSET_RIGHT))
            .pt(px(10.))
            .child(self.render_action_button(repository, cx));

        let list_focused = self.scm_list_focus.is_focused(window);
        // One child per row, so that a row's index scrolls it into view.
        let rows: Vec<AnyElement> = repository
            .scm_rows()
            .into_iter()
            .map(|(row, changed)| match changed {
                Some(changed) => self.render_file_row(repository, row, changed, list_focused, cx),
                None => self.render_group_header(repository, row.group(), list_focused, cx),
            })
            .collect();

        v_flex()
            .relative()
            .size_full()
            .bg(sidebar)
            .border_r_1()
            .border_color(sidebar_border)
            .child(title)
            .when(repository.is_busy(), |this| this.child(progress_bar("scm-progress", 35.)))
            .child(message)
            .child(action_button)
            .child(
                div()
                    .id("scm-groups")
                    .track_focus(&self.scm_list_focus)
                    .on_key_down(cx.listener(Self::scm_key_down))
                    .flex_1()
                    .min_h_0()
                    .pt(px(6.))
                    .overflow_y_scroll()
                    .track_scroll(&repository.scm_scroll)
                    .children(rows),
            )
    }

    /// The button under the commit message, as [`ActionButton`] picks it.
    fn render_action_button(&self, repository: &Repository, cx: &mut Context<Self>) -> AnyElement {
        let busy = repository.is_busy();
        let has_commits = repository.branch().is_some_and(|branch| branch.has_commits());
        let focus = self.focus_handle.clone();
        match ActionButton::of(repository, SettingsStore::global(cx).values()) {
            ActionButton::Commit { can_commit } => {
                let disabled = busy || !can_commit;
                h_flex()
                    .w_full()
                    .child(
                        text_button("commit", button_icon(Codicon::Check), "提交")
                            .primary()
                            .flex_1()
                            .rounded_r_none()
                            .disabled(disabled)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.commit(false, super::AfterCommit::Nothing, window, cx)
                            })),
                    )
                    .child(
                        menu_half("commit-menu", disabled, cx)
                            .accessibility_label("更多操作...")
                            .dropdown_menu(move |menu, _, _| {
                                menu.action_context(focus.clone())
                                    .menu("提交", Box::new(Commit))
                                    .menu_with_disabled(
                                        "提交(修改)",
                                        Box::new(CommitAmend),
                                        !has_commits,
                                    )
                                    .separator()
                                    .menu("提交和推送", Box::new(CommitAndPush))
                                    .menu("提交和同步", Box::new(CommitAndSync))
                            }),
                    )
                    .into_any_element()
            }
            ActionButton::Continue { unresolved } => {
                text_button("continue", button_icon(Codicon::Check), "继续")
                    .primary()
                    .w_full()
                    .disabled(busy || unresolved)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.continue_in_progress(window, cx)),
                    )
                    .into_any_element()
            }
            ActionButton::Publish => text_button(
                "publish-branch",
                syncing_icon(Codicon::CloudUpload, repository.is_syncing()),
                "发布分支",
            )
            .primary()
            .w_full()
            .loading(repository.is_syncing())
            .disabled(busy)
            .on_click(cx.listener(|this, _, window, cx| this.publish(window, cx)))
            .into_any_element(),
            ActionButton::Sync { behind, ahead } => text_button(
                "sync-changes",
                syncing_icon(Codicon::Sync, repository.is_syncing()),
                sync_label(behind, ahead),
            )
            .primary()
            .w_full()
            .loading(repository.is_syncing())
            .disabled(busy)
            .on_click(cx.listener(|this, _, window, cx| this.sync(window, cx)))
            .into_any_element(),
        }
    }

    /// A group's header: its name and count, and its actions on hover.
    fn render_group_header(
        &self,
        repository: &Repository,
        group: ChangeGroup,
        list_focused: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let files: Vec<ChangedFile> = repository.group_files(group).cloned().collect();
        let (list_active, list_hover) = list_colors(list_focused, cx);
        let collapsed = repository.collapsed_groups.contains(&group);
        let busy = repository.is_busy();
        let row = Row::Group(group);
        let selected = repository.scm_selection.is_selected(&row);
        let focused = list_focused && repository.scm_selection.focus() == Some(&row);
        let header_id: SharedString = format!("scm-group-{}", group.key()).into();
        let actions = self
            .is_scm_row_hovered(&header_id)
            .then(|| self.group_actions(group, &files, busy, cx));

        h_flex()
            .id(header_id.clone())
            .test_support()
            .aria_label(group.title())
            .on_hover(self.scm_row_hover_listener(header_id, cx))
            .relative()
            .h(px(ROW_HEIGHT))
            .pl(px(10.))
            .pr(px(8.))
            .gap(px(4.))
            .cursor_pointer()
            .when(selected, |this| this.bg(list_active))
            .when(!selected, |this| this.hover(move |style| style.bg(list_hover)))
            .when(focused, |this| this.child(focus_outline()))
            .child(
                Icon::new(if collapsed {
                    Codicon::ChevronRight
                } else {
                    Codicon::ChevronDown
                })
                .size(px(16.)),
            )
            .child(div().flex_1().min_w_0().truncate().child(group.title()))
            .children(actions.map(row_actions))
            .child(
                div()
                    .ml(px(4.))
                    .px(px(6.))
                    .min_w(px(18.))
                    .h(px(18.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(colors::badge_background())
                    .text_color(colors::badge_foreground())
                    .text_size(px(11.))
                    .child(files.len().to_string()),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                window.focus(&this.scm_list_focus, cx);
                if let Some(repository) = this.repository.as_mut() {
                    repository.scm_selection.select(Row::Group(group));
                }
                this.toggle_group(group, cx)
            }))
            .on_mouse_down(MouseButton::Right, self.right_click_listener(Row::Group(group), cx))
            .context_menu({
                let this = cx.entity().downgrade();
                move |menu, _, _| scm_actions::group_menu(menu, &this, group, busy)
            })
            .into_any_element()
    }

    fn is_scm_row_hovered(&self, row: &SharedString) -> bool {
        self.scm_hovered_row.as_ref() == Some(row)
    }

    /// Keeps the row under the pointer, whose actions show as VS Code's
    /// `:hover` shows them.
    fn scm_row_hover_listener(
        &self,
        row: SharedString,
        cx: &mut Context<Self>,
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        cx.listener(move |this, hovered: &bool, _, cx| {
            if *hovered {
                this.scm_hovered_row = Some(row.clone());
            } else if this.is_scm_row_hovered(&row) {
                // The next row may report entering before this one reports
                // leaving; only the row still recorded clears it.
                this.scm_hovered_row = None;
            } else {
                return;
            }
            cx.notify();
        })
    }

    /// The buttons a group header shows on hover.
    fn group_actions(
        &self,
        group: ChangeGroup,
        files: &[ChangedFile],
        busy: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let id = |name: &str| SharedString::from(format!("{name}-{}", group.key()));
        let all_paths: Vec<Vec<String>> = files.iter().map(paths_of).collect();
        let mut actions = Vec::new();
        match group {
            ChangeGroup::Staged => actions.push(
                row_button(id("unstage-all"), Codicon::Remove, "取消暂存所有更改", busy)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.unstage(all_paths.clone(), window, cx)
                    }))
                    .into_any_element(),
            ),
            ChangeGroup::Changes => {
                let files = files.to_vec();
                actions.push(
                    row_button(
                        id("discard-all"),
                        Codicon::Discard,
                        "放弃所有更改",
                        busy,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.discard(files.clone(), window, cx)
                    }))
                    .into_any_element(),
                );
                actions.push(
                    row_button(id("stage-all"), Codicon::Add, "暂存所有更改", busy)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.stage(all_paths.clone(), window, cx)
                        }))
                        .into_any_element(),
                );
            }
            ChangeGroup::Merge => {
                let files = files.to_vec();
                actions.push(
                    row_button(id("stage-all"), Codicon::Add, "暂存所有更改", busy)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.stage_changes(files.clone(), window, cx)
                        }))
                        .into_any_element(),
                )
            }
        }
        actions
    }

    fn render_file_row(
        &self,
        repository: &Repository,
        row: Row,
        changed: &ChangedFile,
        list_focused: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (list_active, list_hover) = list_colors(list_focused, cx);
        let muted = cx.theme().muted_foreground;
        let group = changed.group;
        let path = changed.file.path().clone();
        let selected = repository.scm_selection.is_selected(&row);
        let focused = repository.scm_selection.focus() == Some(&row);
        let (directory, name) = match path.rsplit_once('/') {
            Some((directory, name)) => (directory.to_owned(), name.to_owned()),
            None => (String::new(), path.to_string()),
        };
        let row_id = file_row_id(group, &path);
        let rename = changed
            .file
            .original_path()
            .filter(|original| original.as_str() != path.as_str())
            .map(|original| SharedString::from(format!("{original} → {path}")));
        // VS Code shows a row's actions while the pointer is over it or it
        // is selected or focused, and leaves them out of the layout
        // otherwise, so a narrow side bar gives their room to the label.
        let actions = (selected || focused || self.is_scm_row_hovered(&row_id))
            .then(|| self.file_actions(&row, changed, cx));
        let opened = changed.clone();
        let menu_row = row.clone();
        let letter = changed.letter;
        let busy = repository.is_busy();

        h_flex()
            .id(row_id.clone())
            .test_support()
            .aria_label(path.clone())
            .on_hover(self.scm_row_hover_listener(row_id.clone(), cx))
            .relative()
            .h(px(ROW_HEIGHT))
            .pl(px(16.))
            .pr(px(12.))
            .gap(px(6.))
            .cursor_pointer()
            .when(selected, |this| this.bg(list_active))
            .when(focused && list_focused, |this| this.child(focus_outline()))
            .when(!selected, |this| {
                this.hover(move |style| style.bg(list_hover))
            })
            .child(img(file_icons::icon_for(&path)).size(px(16.)).flex_none())
            // As VS Code's label reads on one line cut at its end, the
            // folder gives way first, then the name.
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_none()
                            .max_w_full()
                            .truncate()
                            // VS Code strikes a deleted file through.
                            .when(changed.letter == StatusLetter::Deleted, |this| {
                                this.line_through()
                            })
                            .child(name),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(muted)
                            .child(directory),
                    ),
            )
            .children(actions.map(row_actions))
            .child(
                div()
                    .w(px(12.))
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(changed.letter.color())
                    .child(changed.letter.as_str()),
            )
            .when_some(rename, |this, rename| {
                this.tooltip(move |window, cx| Tooltip::new(rename.clone()).build(window, cx))
            })
            // A click selects the row and opens a preview tab, a double click
            // one for good; ⌘ and ⇧ only change the selection, as in VS Code.
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                window.focus(&this.scm_list_focus, cx);
                let modifiers = event.modifiers();
                let Some(repository) = this.repository.as_mut() else {
                    return;
                };
                if modifiers.platform {
                    repository.scm_selection.toggle(row.clone());
                } else if modifiers.shift {
                    let rows = repository.scm_row_keys();
                    repository.scm_selection.extend(row.clone(), &rows);
                } else {
                    repository.scm_selection.select(row.clone());
                    let open_as = if event.click_count() < 2 { OpenAs::Peek } else { OpenAs::Open };
                    this.open_change(&opened, open_as, window, cx);
                }
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Right, self.right_click_listener(menu_row.clone(), cx))
            .context_menu({
                let this = cx.entity().downgrade();
                move |menu, _, _| scm_actions::file_menu(menu, &this, &menu_row, letter, busy)
            })
            .into_any_element()
    }

    /// A right click on a row outside the selection selects it alone first,
    /// so that the menu acts on it, as in VS Code.
    fn right_click_listener(
        &self,
        row: Row,
        cx: &mut Context<Self>,
    ) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
            window.focus(&this.scm_list_focus, cx);
            if let Some(repository) = this.repository.as_mut()
                && !repository.scm_selection.is_selected(&row)
            {
                repository.scm_selection.select(row.clone());
                cx.notify();
            }
        })
    }

    /// What a row's button acts on: the selected files of its group when it
    /// is selected, itself otherwise.
    pub(super) fn scm_targets(&self, clicked: &Row) -> Vec<ChangedFile> {
        let Some(repository) = self.repository.as_ref() else {
            return Vec::new();
        };
        let rows = repository.scm_row_keys();
        repository
            .scm_selection
            // As VS Code passes a command the selected resources of the clicked
            // one's group.
            .targets(
                clicked,
                rows.iter()
                    .filter(|row| matches!(row, Row::File(..)) && row.group() == clicked.group()),
            )
            .iter()
            .filter_map(|row| match row {
                Row::File(group, path) => repository.file(*group, path).cloned(),
                Row::Group(_) => None,
            })
            .collect()
    }

    /// The changes list's keys while it has focus, as VS Code's tree takes
    /// them: ↑↓ move, ⇧↑↓ extend, Enter opens, ← goes up to the group and
    /// folds it, → unfolds it, ⌘A selects every file.
    fn scm_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        let rows = repository.scm_row_keys();
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        let focus = repository.scm_selection.focus().cloned();
        match (keystroke.key.as_str(), focus) {
            ("down" | "up", _) if !modifiers.platform => {
                let step = if keystroke.key == "down" { 1 } else { -1 };
                if let Some(row) = repository.scm_selection.step(step, modifiers.shift, &rows) {
                    repository.scroll_to_row(&row);
                }
            }
            ("a", _) if modifiers.platform => repository
                .scm_selection
                .select_all(rows.iter().filter(|row| matches!(row, Row::File(..))).cloned()),
            ("enter", Some(Row::File(group, path))) => {
                let Some(changed) = repository.file(group, &path).cloned() else {
                    return;
                };
                self.open_change(&changed, OpenAs::Peek, window, cx);
            }
            ("enter", Some(Row::Group(group))) => self.toggle_group(group, cx),
            ("left", Some(Row::File(group, _))) => {
                let row = Row::Group(group);
                repository.scm_selection.select(row.clone());
                repository.scroll_to_row(&row);
            }
            ("left", Some(Row::Group(group))) if !repository.collapsed_groups.contains(&group) => {
                self.toggle_group(group, cx)
            }
            ("right", Some(Row::Group(group))) if repository.collapsed_groups.contains(&group) => {
                self.toggle_group(group, cx)
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// The buttons a file row shows on hover, by group as in VS Code.
    fn file_actions(
        &self,
        row: &Row,
        changed: &ChangedFile,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let key = format!("{}-{}", changed.group.key(), changed.file.path());
        let id = |name: &str| SharedString::from(format!("{name}-{key}"));
        let mut actions = Vec::new();
        if changed.letter != StatusLetter::Deleted {
            let row = row.clone();
            actions.push(
                row_button(
                    id("open"),
                    Codicon::GoToFile,
                    "打开文件",
                    false,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    for target in this.scm_targets(&row) {
                        if target.letter != StatusLetter::Deleted {
                            this.open_changed_file(target.file.path(), super::OpenFrom::ScmRow, window, cx)
                        }
                    }
                }))
                .into_any_element(),
            );
        }
        match changed.group {
            ChangeGroup::Staged => actions.push(self.target_button(
                id("unstage"),
                Codicon::Remove,
                "取消暂存更改",
                row,
                |this, targets, window, cx| {
                    this.unstage(targets.iter().map(paths_of).collect(), window, cx)
                },
                cx,
            )),
            ChangeGroup::Changes => {
                actions.push(self.target_button(
                    id("discard"),
                    Codicon::Discard,
                    "放弃更改",
                    row,
                    |this, targets, window, cx| this.discard(targets, window, cx),
                    cx,
                ));
                actions.push(self.target_button(
                    id("stage"),
                    Codicon::Add,
                    "暂存更改",
                    row,
                    |this, targets, window, cx| this.stage_changes(targets, window, cx),
                    cx,
                ));
            }
            ChangeGroup::Merge => actions.push(self.target_button(
                id("stage"),
                Codicon::Add,
                "暂存更改",
                row,
                |this, targets, window, cx| this.stage_changes(targets, window, cx),
                cx,
            )),
        }
        actions
    }

    /// A row's button acting on [`Self::scm_targets`] when clicked; off
    /// while another change runs.
    fn target_button(
        &self,
        id: SharedString,
        icon: Codicon,
        tooltip: &'static str,
        row: &Row,
        act: fn(&mut Workbench, Vec<ChangedFile>, &mut Window, &mut Context<Workbench>),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = self.repository.as_ref().is_some_and(Repository::is_busy);
        let row = row.clone();
        row_button(id, icon, tooltip, busy)
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                let targets = this.scm_targets(&row);
                act(this, targets, window, cx)
            }))
            .into_any_element()
    }
}

/// VS Code's infinite `.monaco-progress-container` under the view's title:
/// 2 pixels tall, a bit 2% wide crossing it every 4 seconds, stretched to
/// three times its width halfway (its `@keyframes progress`). Laid over the
/// view, so it moves nothing.
/// `top` is where the view has it.
pub(super) fn progress_bar(id: &'static str, top: f32) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .absolute()
        .top(px(top))
        .left_0()
        .w_full()
        .h(px(2.))
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top_0()
                .h_full()
                .bg(colors::progress_bar())
                .with_animation(
                    "scm-progress-bit",
                    Animation::new(std::time::Duration::from_secs(4)).repeat(),
                    |bit, delta| {
                        let (left, width) = progress_bit(delta);
                        bit.left(relative(left)).w(relative(width))
                    },
                ),
        )
}

/// Where the bit is at `delta` of the animation, as fractions of the bar:
/// `translate(0) scaleX(1)` → `translate(2500%) scaleX(3)` →
/// `translate(4900%) scaleX(1)`, the translation in bit widths and the
/// scaling about the bit's center.
fn progress_bit(delta: f32) -> (f32, f32) {
    const WIDTH: f32 = 0.02;
    let (translate, scale) = if delta < 0.5 {
        let t = delta / 0.5;
        (25. * t, 1. + 2. * t)
    } else {
        let t = (delta - 0.5) / 0.5;
        (25. + 24. * t, 3. - 2. * t)
    };
    let width = WIDTH * scale;
    (WIDTH * translate + (WIDTH - width) / 2., width)
}

/// The selected row's background, `list.activeSelectionBackground` while
/// the list has focus, and the hovered row's.
fn list_colors(list_focused: bool, cx: &App) -> (Hsla, Hsla) {
    let theme = cx.theme();
    let active = if list_focused {
        colors::list_focused_selection()
    } else {
        theme.list_active
    };
    (active, theme.list_hover)
}

/// `list.focusOutline` around the focused row, drawn inside it as VS Code's
/// `outline-offset: -1px` does, so it shifts nothing.
fn focus_outline() -> Div {
    div()
        .absolute()
        .inset_0()
        .border_1()
        .border_color(colors::list_focus_outline())
}

impl Repository {
    /// The list's rows in order, each file with its change: the groups git
    /// reported (none before its first answer, when 「更改 0」 would claim a
    /// clean tree), their files unless folded.
    pub(super) fn scm_rows(&self) -> Vec<(Row, Option<&ChangedFile>)> {
        let mut rows = Vec::new();
        if self.snapshot.is_none() {
            return rows;
        }
        for group in [ChangeGroup::Merge, ChangeGroup::Staged, ChangeGroup::Changes] {
            let mut files = self.group_files(group).peekable();
            if files.peek().is_none() && group.hides_when_empty() {
                continue;
            }
            rows.push((Row::Group(group), None));
            if !self.collapsed_groups.contains(&group) {
                rows.extend(files.map(|changed| {
                    (Row::File(group, changed.file.path().clone()), Some(changed))
                }));
            }
        }
        rows
    }

    pub(super) fn scm_row_keys(&self) -> Vec<Row> {
        self.scm_rows().into_iter().map(|(row, _)| row).collect()
    }

    pub(super) fn scroll_to_row(&self, row: &Row) {
        if let Some(ix) = self.scm_row_keys().iter().position(|shown| shown == row) {
            self.scm_scroll.scroll_to_item(ix);
        }
    }

    /// VS Code's `scm.autoReveal`: selects the row of the file `active`
    /// shows, unfolding its group, and scrolls to it.
    pub(super) fn reveal_row_of(&mut self, active: &TabKey) {
        let Some((group, path)) = row_of(active, self.files(), &self.root) else {
            return;
        };
        self.collapsed_groups.retain(|collapsed| *collapsed != group);
        let row = Row::File(group, path);
        self.scm_selection.select(row.clone());
        self.scroll_to_row(&row);
    }
}

fn row_button(
    id: SharedString,
    icon: impl Into<Icon>,
    tooltip: &'static str,
    disabled: bool,
) -> Button {
    icon_button(id, icon, ROW_ACTION_SIZE, disabled).tooltip(tooltip)
}

fn row_actions(actions: Vec<AnyElement>) -> impl IntoElement {
    h_flex().flex_none().children(actions)
}

/// A VS Code action bar item: the 16px icon centered in a square, in
/// `icon.foreground`, at 60% opacity when disabled (`.action-item.disabled
/// .action-label.icon`). The icon goes in as a child, since `Button::icon`
/// sizes it from the button's size; its own color also keeps the button's
/// disabled color off it, hence the opacity.
pub(super) fn icon_button(
    id: impl Into<ElementId>,
    icon: impl Into<Icon>,
    size: f32,
    disabled: bool,
) -> Button {
    Button::new(id)
        .ghost()
        .size(px(size))
        .p_0()
        .disabled(disabled)
        .when(disabled, |this| this.opacity(0.6))
        .child(
            icon.into()
                .size(px(ICON_SIZE))
                .text_color(colors::icon_foreground()),
        )
}

fn button_icon(icon: impl Into<Icon>) -> AnyElement {
    icon.into().size(px(ICON_SIZE)).into_any_element()
}

/// `icon` until a sync runs, then the turning sync icon.
fn syncing_icon(icon: impl Into<Icon>, syncing: bool) -> AnyElement {
    if syncing {
        Spinner::new()
            .icon(Icon::new(Codicon::Sync))
            .with_size(Size::Size(px(ICON_SIZE)))
            .into_any_element()
    } else {
        button_icon(icon)
    }
}

/// The menu half of VS Code's `.monaco-button-dropdown`: its 1px separator,
/// inset 4px top and bottom in `button.separator` (the button foreground at
/// 40%, dimmed like the rest when disabled), then the 16px chevron with 4px
/// either side.
fn menu_half(id: impl Into<ElementId>, disabled: bool, cx: &App) -> Button {
    let separator = cx
        .theme()
        .primary_foreground
        .opacity(if disabled { 0.4 * 0.4 } else { 0.4 });
    Button::new(id)
        .primary()
        .rounded_l_none()
        .h(px(TEXT_BUTTON_HEIGHT))
        .w(px(1. + 4. + ICON_SIZE + 4.))
        .pl_0()
        .pr(px(4.))
        .disabled(disabled)
        // One child, as `Button` spaces its children wider than 4px.
        .child(
            h_flex()
                .gap(px(4.))
                .child(div().w(px(1.)).h(px(TEXT_BUTTON_HEIGHT - 8.)).bg(separator))
                .child(button_icon(Codicon::ChevronDown)),
        )
}

/// VS Code's `.monaco-text-button`: 4px 8px padding, the 16px codicon with
/// its 0.2em margin, then 12px text cut short when the side bar is narrow.
/// Icon and label go in as one child, since `Button` sizes both from its own
/// size, smaller than these, and spaces its children wider.
fn text_button(
    id: impl Into<ElementId>,
    icon: AnyElement,
    label: impl Into<SharedString>,
) -> Button {
    let label = label.into();
    Button::new(id)
        .h(px(TEXT_BUTTON_HEIGHT))
        .px(px(8.))
        .accessibility_label(label.clone())
        .child(
            h_flex()
                .min_w_0()
                .gap(px(3.2))
                .child(icon)
                .child(div().min_w_0().truncate().text_size(px(12.)).child(label)),
        )
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::progress_bit;

    #[test]
    fn the_progress_bit_crosses_as_vs_code_animates_it() {
        let close = |(left, width): (f32, f32), expected: (f32, f32)| {
            (left - expected.0).abs() < 1e-5 && (width - expected.1).abs() < 1e-5
        };
        assert!(close(progress_bit(0.), (0., 0.02)));
        // Halfway, 25 widths along and three times as wide about its center.
        assert!(close(progress_bit(0.5), (0.48, 0.06)));
        assert!(close(progress_bit(1.), (0.98, 0.02)));
    }
}
