//! The status bar: the branch, and the sync entry with its incoming and
//! outgoing commit counts; on the right the blame of the cursor's line and
//! the cursor's position.
//!
//! The branch and sync items are worked out by [`branch_item`] and
//! [`sync_item`] from the snapshot and the change in progress, as VS Code's
//! `CheckoutStatusBar` and `SyncStatusBar` are
//! (`extensions/git/dist/main.js`), and rendering only reads the result.
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, tooltip::Tooltip};
use gpui_kit::{
    Animation, TestSupportExt as _, Transformation, percentage, prelude::FluentBuilder as _, *,
};
use std::time::Duration;

use super::{
    Operation, Repository, RunningOperation, Workbench,
    blame_hover::uncommitted_tooltip,
    folder_name,
    git_blame::LineBlame,
};
use crate::{
    codicons::Codicon,
    git::{Head, InProgress, Snapshot},
    settings::SettingsStore,
};

/// A status bar item of the source control.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct StatusItem {
    pub icon: Codicon,
    pub spinning: bool,
    /// The text after the icon; empty for the icon alone.
    pub label: SharedString,
    /// VS Code's `<folder> (Git) - <tooltip>`, the accessible label too.
    pub tooltip: SharedString,
    /// What a click does; `None` when it cannot be clicked.
    pub click: Option<StatusClick>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StatusClick {
    Checkout,
    Sync,
    Publish,
}

/// VS Code's SCM status bar tooltip: the repository and the provider, then
/// the item's own words.
fn scm_tooltip(folder: &str, tooltip: &str) -> SharedString {
    if tooltip.is_empty() {
        format!("{folder} (Git)").into()
    } else {
        format!("{folder} (Git) - {tooltip}").into()
    }
}

/// The operation that changes what the status bar shows, VS Code's
/// `isCheckoutRunning`, `isCommitRunning` and `isSyncRunning`.
fn running(running: Option<&RunningOperation>) -> Option<&RunningOperation> {
    running.filter(|running| running.operation.locks_status_bar())
}

/// The branch item: HEAD's name with VS Code's `headLabel` marks, its icon,
/// and while a checkout runs, where it goes.
pub(super) fn branch_item(
    folder: &str,
    snapshot: &Snapshot,
    operation: Option<&RunningOperation>,
) -> StatusItem {
    let operation = running(operation);
    let checkout = operation.filter(|running| running.operation == Operation::Checkout);
    let in_progress = snapshot.in_progress;
    let name = match checkout.and_then(|running| running.target.clone()) {
        Some(target) => target,
        None => {
            let head = &snapshot.branch.head;
            format!(
                "{}{}{}{}{}",
                head.name(),
                if snapshot.has_changes { "*" } else { "" },
                if snapshot.has_staged { "+" } else { "" },
                if in_progress.is_some() { "!" } else { "" },
                // VS Code's own parentheses around 「Rebasing」.
                if in_progress == Some(InProgress::Rebase) {
                    format!(" ({})", "正在变基")
                } else {
                    String::new()
                },
            )
            .into()
        }
    };
    let icon = match &snapshot.branch.head {
        _ if checkout.is_some() => Codicon::Loading,
        Head::Branch(_) if in_progress.is_some() => Codicon::GitBranchConflicts,
        Head::Branch(_) if snapshot.has_staged => Codicon::GitBranchStagedChanges,
        Head::Branch(_) if snapshot.has_changes => Codicon::GitBranchChanges,
        Head::Branch(_) => Codicon::GitBranch,
        Head::Detached { tag: Some(_), .. } => Codicon::Tag,
        Head::Detached { tag: None, .. } => Codicon::GitCommit,
    };
    let doing = match operation.map(|running| running.operation) {
        Some(Operation::Checkout) => "正在签出分支/标记...",
        Some(Operation::Commit) => "正在提交更改...",
        Some(_) => "正在同步更改...",
        None => "签出分支/标记...",
    };
    StatusItem {
        icon,
        spinning: checkout.is_some(),
        tooltip: scm_tooltip(folder, &format!("{name}, {doing}")),
        label: name,
        click: operation.is_none().then_some(StatusClick::Checkout),
    }
}

/// The sync item, `None` without remotes. HEAD on a tag is detached here,
/// unlike VS Code, which would push the tag as a branch.
pub(super) fn sync_item(
    folder: &str,
    snapshot: &Snapshot,
    operation: Option<&RunningOperation>,
) -> Option<StatusItem> {
    let branch = &snapshot.branch;
    if !branch.has_remotes {
        return None;
    }
    let mut item = StatusItem {
        icon: Codicon::Sync,
        spinning: false,
        label: SharedString::default(),
        tooltip: SharedString::default(),
        click: None,
    };
    let mut tooltip = String::new();
    if matches!(branch.head, Head::Branch(_)) && branch.has_commits() {
        match &branch.upstream {
            Some(upstream) => {
                let (behind, ahead) = (upstream.behind, upstream.ahead);
                if behind > 0 || ahead > 0 {
                    item.label = format!("{behind}↓ {ahead}↑").into();
                }
                // VS Code names the upstream's remote and its branch there.
                let (remote, branch) = upstream.name.split_once('/').unwrap_or(("", &upstream.name));
                tooltip = match (behind, ahead) {
                    (0, 0) => "同步更改".to_owned(),
                    (_, 0) => format!("从 {remote}/{branch} 拉取 {behind} 个提交"),
                    (0, _) => format!("将 {ahead} 个提交推送到 {remote}/{branch}"),
                    _ => format!("在 {remote}/{branch} 之间拉取 {behind} 个提交并推送 {ahead} 个提交"),
                };
                item.click = Some(StatusClick::Sync);
            }
            None => {
                item.icon = Codicon::CloudUpload;
                tooltip = "发布分支".to_owned();
                item.click = Some(StatusClick::Publish);
            }
        }
    }
    if let Some(running) = running(operation) {
        item.click = None;
        tooltip = match running.operation {
            Operation::Checkout => "正在签出更改...",
            Operation::Commit => "正在提交更改...",
            _ => {
                item.icon = Codicon::Sync;
                item.spinning = true;
                "正在同步更改..."
            }
        }
        .to_owned();
    }
    item.tooltip = scm_tooltip(folder, &tooltip);
    Some(item)
}

/// VS Code's `codicon-modifier-spin`: a turn every 1.5 seconds in 30 steps.
fn status_icon(id: &'static str, icon: Codicon, spinning: bool) -> AnyElement {
    let icon = Icon::new(icon).size(px(14.));
    if !spinning {
        return icon.into_any_element();
    }
    icon.with_animation(
        id,
        Animation::new(Duration::from_millis(1500)).repeat(),
        |icon, delta| {
            let step = (delta * 30.).floor() / 30.;
            icon.transform(Transformation::rotate(percentage(step)))
        },
    )
    .into_any_element()
}

impl Workbench {
    pub(super) fn render_status_bar(
        &self,
        repository: &Repository,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let (foreground, hover) = (theme.foreground, theme.list_hover);
        let (background, border) = (theme.status_bar, theme.status_bar_border);

        let item = |id: &'static str| {
            h_flex()
                .id(id)
                .test_support()
                .h_full()
                .px(px(6.))
                .gap(px(4.))
        };
        // A clickable item has the hover background and the pointer; one
        // that cannot be clicked has neither, as VS Code's `.disabled`.
        // The text is its own element, `<id>-label`, so tests read what shows
        // apart from the tooltip.
        let scm_item = |id: &'static str, status: StatusItem, cx: &mut Context<Self>| {
            let tooltip = status.tooltip.clone();
            item(id)
                .aria_label(status.tooltip)
                .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
                .child(status_icon(id, status.icon, status.spinning))
                .when(!status.label.is_empty(), |this| {
                    this.child(
                        div()
                            .id(SharedString::from(format!("{id}-label")))
                            .test_support()
                            .aria_label(status.label.clone())
                            .child(status.label),
                    )
                })
                .when_some(status.click, |this, click| {
                    this.hover(move |style| style.bg(hover))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, window, cx| match click {
                            StatusClick::Checkout => this.checkout(window, cx),
                            StatusClick::Sync => this.sync(window, cx),
                            StatusClick::Publish => this.publish(window, cx),
                        }))
                })
        };

        let folder = folder_name(&repository.root);
        let operation = repository.operation.as_ref();
        let snapshot = repository.snapshot.as_ref();
        let branch = snapshot.map(|snapshot| {
            scm_item("status-branch", branch_item(&folder, snapshot, operation), cx)
        });
        let sync = snapshot
            .and_then(|snapshot| sync_item(&folder, snapshot, operation))
            .map(|status| scm_item("status-sync", status, cx));

        // VS Code's `git.blame` status bar item, left of the cursor's: the
        // main cursor's line, opening its commit when clicked.
        let values = SettingsStore::global(cx).values();
        let blame = repository
            .blame
            .as_ref()
            .filter(|_| values.blame_status_bar_enabled)
            .and_then(|active| {
                let blame = active.blame.read(cx);
                let line = blame.primary(cx)?;
                let label: SharedString = line.text(&values.blame_status_bar_template).into();
                let item = item("status-blame")
                    .hover(move |style| style.bg(hover))
                    .aria_label(label.clone())
                    .child(Icon::new(Codicon::GitCommit).size(px(14.)))
                    .child(label);
                Some(match line {
                    LineBlame::Commit(commit) => {
                        let hover = blame.hover(commit.clone());
                        let hash: SharedString = commit.hash.clone().into();
                        let path = blame.path().clone();
                        item.cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_commit(hash.clone(), Some(path.clone()), window, cx)
                            }))
                            .hoverable_tooltip(hover.builder())
                    }
                    LineBlame::Uncommitted | LineBlame::Staged => item.tooltip(uncommitted_tooltip),
                })
            });

        // VS Code's「行 12，列 5」for the editor with the cursor.
        let cursor = self
            .editors
            .active_buffer()
            .and_then(|buffer| buffer.read(cx).visible_editor())
            .map(|editor| {
                let position = editor.read(cx).cursor_position();
                let label: SharedString =
                    format!("行 {}，列 {}", position.line + 1, position.character + 1).into();
                item("status-cursor")
                    .hover(move |style| style.bg(hover))
                    .aria_label(label.clone())
                    .child(label)
            });

        h_flex()
            .h(px(22.))
            .flex_none()
            .px(px(4.))
            .bg(background)
            .border_t_1()
            .border_color(border)
            .text_size(px(12.))
            .text_color(foreground)
            .children(branch)
            .children(sync)
            .child(div().flex_1())
            .children(blame)
            .children(cursor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::{BranchStatus, Upstream};
    use core::prelude::v1::test;

    fn on_branch(upstream: Option<(u32, u32)>) -> Snapshot {
        with_head(Head::Branch("main".into()), upstream)
    }

    fn with_head(head: Head, upstream: Option<(u32, u32)>) -> Snapshot {
        Snapshot {
            branch: BranchStatus {
                head,
                upstream: upstream.map(|(behind, ahead)| Upstream {
                    name: "origin/main".into(),
                    ahead,
                    behind,
                }),
                head_oid: Some("05c648e0123456789".into()),
                has_remotes: true,
            },
            files: Vec::new(),
            has_changes: false,
            has_staged: false,
            in_progress: None,
            in_progress_message: None,
            ignored: Vec::new(),
            key: "".into(),
        }
    }

    fn detached(tag: Option<&str>) -> Snapshot {
        let head = Head::Detached {
            commit: "05c648e0".into(),
            tag: tag.map(str::to_owned),
        };
        with_head(head, None)
    }

    fn operation(operation: Operation, target: Option<&str>) -> RunningOperation {
        RunningOperation {
            operation,
            target: target.map(|target| SharedString::from(target.to_owned())),
            _task: Task::ready(()),
        }
    }

    fn branch(snapshot: &Snapshot, running: Option<&RunningOperation>) -> StatusItem {
        branch_item("whit", snapshot, running)
    }

    fn sync(snapshot: &Snapshot, running: Option<&RunningOperation>) -> StatusItem {
        sync_item("whit", snapshot, running).expect("a sync item")
    }

    #[test]
    fn the_branch_marks_its_groups() {
        let mut snapshot = on_branch(Some((0, 0)));
        let item = branch(&snapshot, None);
        assert_eq!((item.icon, item.label.as_ref()), (Codicon::GitBranch, "main"));
        assert_eq!(item.click, Some(StatusClick::Checkout));
        assert!(!item.spinning);

        snapshot.has_changes = true;
        let item = branch(&snapshot, None);
        assert_eq!((item.icon, item.label.as_ref()), (Codicon::GitBranchChanges, "main*"));

        snapshot.has_staged = true;
        let item = branch(&snapshot, None);
        assert_eq!((item.icon, item.label.as_ref()), (Codicon::GitBranchStagedChanges, "main*+"));
        assert_eq!(item.tooltip, "whit (Git) - main*+, 签出分支/标记...");

        snapshot.has_changes = false;
        assert_eq!(branch(&snapshot, None).label, "main+");
    }

    #[test]
    fn a_merge_in_conflict() {
        let mut snapshot = on_branch(Some((0, 0)));
        snapshot.in_progress = Some(InProgress::Merge);
        let item = branch(&snapshot, None);
        assert_eq!((item.icon, item.label.as_ref()), (Codicon::GitBranchConflicts, "main!"));
    }

    #[test]
    fn a_detached_head_or_a_tag() {
        let item = branch(&detached(None), None);
        assert_eq!((item.icon, item.label.as_ref()), (Codicon::GitCommit, "05c648e0"));
        let item = branch(&detached(Some("v1.0")), None);
        assert_eq!((item.icon, item.label.as_ref()), (Codicon::Tag, "v1.0"));

        // Neither has a branch to sync, a tag included.
        for snapshot in [detached(None), detached(Some("v1.0"))] {
            let item = sync(&snapshot, None);
            assert_eq!((item.icon, item.label.as_ref()), (Codicon::Sync, ""));
            assert_eq!(item.click, None);
            assert_eq!(item.tooltip, "whit (Git)");
        }
    }

    #[test]
    fn a_rebase_stopped_on_a_conflict() {
        let mut snapshot = detached(None);
        snapshot.branch.head = Head::Detached { commit: "9f3a2b1c".into(), tag: None };
        snapshot.in_progress = Some(InProgress::Rebase);
        let item = branch(&snapshot, None);
        assert_eq!((item.icon, item.label.as_ref()), (Codicon::GitCommit, "9f3a2b1c! (正在变基)"));
    }

    #[test]
    fn the_sync_item_counts_and_says_which_way() {
        let item = sync(&on_branch(Some((0, 2))), None);
        assert_eq!((item.icon, item.label.as_ref()), (Codicon::Sync, "0↓ 2↑"));
        assert_eq!(item.tooltip, "whit (Git) - 将 2 个提交推送到 origin/main");
        assert_eq!(item.click, Some(StatusClick::Sync));

        let item = sync(&on_branch(Some((2, 1))), None);
        assert_eq!(item.tooltip, "whit (Git) - 在 origin/main 之间拉取 2 个提交并推送 1 个提交");
        let item = sync(&on_branch(Some((3, 0))), None);
        assert_eq!(item.tooltip, "whit (Git) - 从 origin/main 拉取 3 个提交");

        // In step: the icon alone.
        let item = sync(&on_branch(Some((0, 0))), None);
        assert_eq!(item.label, "");
        assert_eq!(item.tooltip, "whit (Git) - 同步更改");
    }

    #[test]
    fn a_new_branch_publishes_from_the_icon() {
        let item = sync(&on_branch(None), None);
        assert_eq!((item.icon, item.label.as_ref()), (Codicon::CloudUpload, ""));
        assert_eq!(item.tooltip, "whit (Git) - 发布分支");
        assert_eq!(item.click, Some(StatusClick::Publish));
    }

    #[test]
    fn no_remotes_no_sync_item_and_no_commits_no_click() {
        let mut snapshot = on_branch(None);
        snapshot.branch.has_remotes = false;
        assert_eq!(sync_item("whit", &snapshot, None), None);

        let mut snapshot = on_branch(None);
        snapshot.branch.head_oid = None;
        let item = sync(&snapshot, None);
        assert_eq!((item.icon, item.click), (Codicon::Sync, None));
    }

    #[test]
    fn while_checking_out() {
        let snapshot = on_branch(Some((0, 1)));
        let running = operation(Operation::Checkout, Some("dev"));
        let item = branch(&snapshot, Some(&running));
        assert_eq!((item.icon, item.label.as_ref()), (Codicon::Loading, "dev"));
        assert!(item.spinning);
        assert_eq!(item.tooltip, "whit (Git) - dev, 正在签出分支/标记...");
        assert_eq!(item.click, None);
        let item = sync(&snapshot, Some(&running));
        assert_eq!(item.tooltip, "whit (Git) - 正在签出更改...");
        assert_eq!((item.click, item.spinning), (None, false));
    }

    #[test]
    fn while_committing() {
        let snapshot = on_branch(Some((0, 0)));
        let running = operation(Operation::Commit, None);
        let item = branch(&snapshot, Some(&running));
        assert_eq!(item.tooltip, "whit (Git) - main, 正在提交更改...");
        assert_eq!((item.icon, item.click), (Codicon::GitBranch, None));
        let item = sync(&snapshot, Some(&running));
        assert_eq!(item.tooltip, "whit (Git) - 正在提交更改...");
        assert_eq!(item.click, None);
    }

    #[test]
    fn while_publishing_or_syncing() {
        let snapshot = on_branch(None);
        for running in [Operation::Publish, Operation::Sync, Operation::Pull, Operation::Push] {
            let running = operation(running, None);
            let item = sync(&snapshot, Some(&running));
            assert_eq!((item.icon, item.spinning), (Codicon::Sync, true));
            assert_eq!(item.tooltip, "whit (Git) - 正在同步更改...");
            assert_eq!(item.click, None);
            let item = branch(&snapshot, Some(&running));
            assert_eq!(item.tooltip, "whit (Git) - main, 正在同步更改...");
            assert_eq!(item.click, None);
        }
        // The counts stay while it spins.
        let running = operation(Operation::Sync, None);
        assert_eq!(sync(&on_branch(Some((1, 0))), Some(&running)).label, "1↓ 0↑");
    }

    #[test]
    fn fetching_or_staging_change_nothing() {
        let snapshot = on_branch(Some((0, 0)));
        for running in [Operation::Fetch, Operation::Stage, Operation::DeleteRemoteBranch] {
            let running = operation(running, None);
            assert_eq!(branch(&snapshot, Some(&running)), branch(&snapshot, None));
            assert_eq!(sync(&snapshot, Some(&running)), sync(&snapshot, None));
        }
    }
}
