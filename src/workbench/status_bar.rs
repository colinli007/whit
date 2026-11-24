//! The status bar: the branch, and the sync entry with its incoming and
//! outgoing commit counts; on the right the blame of the cursor's line and
//! the cursor's position.
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex};
use gpui_kit::{
    Animation, TestSupportExt as _, Transformation, percentage, prelude::FluentBuilder as _, *,
};
use std::time::Duration;

use super::{
    Repository, Workbench,
    blame_hover::uncommitted_tooltip,
    git_blame::LineBlame,
};
use crate::{codicons::Codicon, git::Head, settings::SettingsStore};

impl Workbench {
    pub(super) fn render_status_bar(
        &self,
        repository: &Repository,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let foreground = theme.foreground;
        let hover = theme.list_hover;
        let syncing = repository.is_syncing();
        let busy = repository.is_busy();

        let item = |id: &'static str| {
            h_flex()
                .id(id)
                .test_support()
                .h_full()
                .px(px(6.))
                .gap(px(4.))
                .hover(move |style| style.bg(hover))
        };

        let branch = repository.branch().map(|branch| {
            let name = match &branch.head {
                Head::Branch(name) | Head::Detached(name) => name.clone(),
            };
            let label: SharedString =
                format!("{name}{}", if branch.dirty { "*" } else { "" }).into();
            item("status-branch")
                .aria_label(label.clone())
                .child(Icon::new(Codicon::GitBranch).size(px(14.)))
                .child(label)
                .when(!busy, |this| {
                    this.cursor_pointer()
                        .on_click(cx.listener(|this, _, window, cx| this.checkout(window, cx)))
                })
        });

        // A detached HEAD is no branch: nothing to sync or publish, so VS Code
        // shows no sync entry then (a stopped rebase included).
        let sync = repository
            .branch()
            .filter(|branch| matches!(branch.head, Head::Branch(_)))
            .map(|branch| {
                let (icon, label): (Codicon, SharedString) = match &branch.upstream {
                    Some(upstream) => (
                        Codicon::Sync,
                        format!("{}↓ {}↑", upstream.behind, upstream.ahead).into(),
                    ),
                    None => (Codicon::CloudUpload, "发布分支".into()),
                };
                // In step with its upstream, VS Code shows the icon alone; the
                // counts stay in the accessible label.
                let in_step = branch
                    .upstream
                    .as_ref()
                    .is_some_and(|upstream| upstream.behind == 0 && upstream.ahead == 0);
                let icon = Icon::new(icon).size(px(14.));
                item("status-sync")
                    .aria_label(label.clone())
                    .map(|this| {
                        if syncing {
                            this.child(icon.with_animation(
                                "status-sync-spin",
                                Animation::new(Duration::from_secs(1)).repeat(),
                                |icon, delta| {
                                    icon.transform(Transformation::rotate(percentage(delta)))
                                },
                            ))
                        } else {
                            this.child(icon)
                        }
                    })
                    .when(!in_step, |this| this.child(label))
                    .when(!busy, |this| {
                        this.cursor_pointer()
                            .on_click(cx.listener(|this, _, window, cx| this.sync(window, cx)))
                    })
            });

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
            .and_then(|buffer| buffer.read(cx).editor())
            .map(|editor| {
                let position = editor.read(cx).cursor_position();
                let label: SharedString =
                    format!("行 {}，列 {}", position.line + 1, position.character + 1).into();
                item("status-cursor").aria_label(label.clone()).child(label)
            });

        h_flex()
            .h(px(22.))
            .flex_none()
            .px(px(4.))
            .bg(theme.status_bar)
            .border_t_1()
            .border_color(theme.status_bar_border)
            .text_size(px(12.))
            .text_color(foreground)
            .children(branch)
            .children(sync)
            .child(div().flex_1())
            .children(blame)
            .children(cursor)
    }
}
