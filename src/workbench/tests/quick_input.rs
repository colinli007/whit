//! The picker and input box, driven through the window as a user would.
use std::{cell::RefCell, rc::Rc};

use super::*;
use crate::workbench::quick_input::{
    self, InputOptions, PickGroup, PickItem, PickList, PickSort, QuickInput, QuickPick, Validation,
};
use core::prelude::v1::test;

/// What a flow received: unset while it still waits, then its answer.
type Answer<T> = Rc<RefCell<Option<Option<T>>>>;

fn sample_list() -> PickList<&'static str> {
    let item = |label: &'static str| (PickItem::new(label), label);
    PickList {
        actions: vec![item("创建新分支..."), item("创建新分支依据...")],
        groups: vec![
            PickGroup {
                label: Some("分支".into()),
                items: vec![item("main"), item("main-next"), item("dev")],
            },
            PickGroup {
                label: Some("远程分支".into()),
                items: vec![item("origin/main")],
            },
        ],
        ..Default::default()
    }
}

impl Harness {
    /// Starts a flow that awaits a picker filled from `list`.
    fn start_pick(
        &self,
        list: impl Future<Output = Result<PickList<&'static str>, GitError>> + 'static,
        cx: &mut TestAppContext,
    ) -> Answer<(&'static str, String)> {
        let answer: Answer<(&'static str, String)> = Rc::default();
        let view = self.view.clone();
        let sink = answer.clone();
        self.update(cx, |window, cx| {
            view.update(cx, |_, cx| {
                cx.spawn_in(window, async move |this, cx| {
                    let picked = quick_input::pick(&this, cx, "选择要签出的分支或标记", list).await;
                    *sink.borrow_mut() = Some(picked.map(|picked| (picked.value, picked.query)));
                })
                .detach()
            })
        });
        cx.run_until_parked();
        answer
    }

    fn start_input(&self, value: &str, cx: &mut TestAppContext) -> Answer<String> {
        let answer: Answer<String> = Rc::default();
        let view = self.view.clone();
        let sink = answer.clone();
        let options = InputOptions {
            placeholder: "分支名称".into(),
            prompt: "请提供新的分支名称".into(),
            value: value.to_owned(),
            validate: Box::new(|value| {
                let name = crate::git::sanitize_branch_name(value);
                if name == "dev" {
                    Validation::Error(format!("分支“{name}”已存在").into())
                } else if name != value {
                    Validation::Info(format!("新分支将为“{name}”").into())
                } else {
                    Validation::Valid
                }
            }),
        };
        self.update(cx, |window, cx| {
            view.update(cx, |_, cx| {
                cx.spawn_in(window, async move |this, cx| {
                    let typed = quick_input::input(&this, cx, options).await;
                    *sink.borrow_mut() = Some(typed);
                })
                .detach()
            })
        });
        cx.run_until_parked();
        answer
    }

    pub(super) fn quick_pick(&self, cx: &mut TestAppContext) -> Option<Entity<QuickPick>> {
        self.view.read_with(cx, |view, _| match &view.quick_input {
            Some((QuickInput::Pick(pick), _)) => Some(pick.clone()),
            _ => None,
        })
    }

    pub(super) fn has_quick_input(&self, cx: &mut TestAppContext) -> bool {
        self.view
            .read_with(cx, |view, _| view.quick_input.is_some())
    }

    pub(super) fn shown(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.update(cx, |window, cx| window.render_frame(cx));
        let pick = self.quick_pick(cx).expect("a picker");
        pick.read_with(cx, |pick, _| pick.shown_labels())
    }

    pub(super) fn type_text(&self, text: &str, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.input(text, cx);
        });
        cx.run_until_parked();
    }

    /// Presses `key` with its modifiers held, as macOS reports them before
    /// the key itself (a picker reads them when it confirms).
    pub(super) fn key(&self, key: &str, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| {
            let held = Keystroke::parse_with_os(key, cx.platform_info().os)
                .map(|keystroke| keystroke.modifiers)
                .unwrap_or_default();
            window.render_frame(cx);
            window.set_modifiers(held);
            window.press(key, cx);
        });
        cx.run_until_parked();
        // Let go only once what the key did has run.
        self.update(cx, |window, _| window.set_modifiers(Modifiers::default()));
    }
}

#[gpui_kit::test]
async fn the_picker_filters_and_orders_like_vs_code(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    let answer = harness.start_pick(async { Ok(sample_list()) }, cx);
    assert_eq!(
        harness.shown(cx),
        [
            "创建新分支...",
            "创建新分支依据...",
            "—",
            "main [分支]",
            "main-next",
            "dev",
            "—",
            "origin/main [远程分支]",
        ]
    );

    // Typing reaches the query field: it has focus as soon as it opens.
    harness.type_text("MAIN", cx);
    assert_eq!(
        harness.shown(cx),
        [
            "main [分支]",
            "main-next",
            "—",
            "origin/main [远程分支]",
            "—",
            "创建新分支...",
            "创建新分支依据...",
        ]
    );

    // The highlight starts on the first match; Down then Enter confirms the next.
    harness.key("down", cx);
    harness.key("enter", cx);
    assert_eq!(
        *answer.borrow(),
        Some(Some(("main-next", "MAIN".to_owned())))
    );
    assert!(!harness.has_quick_input(cx));
}

#[gpui_kit::test]
async fn only_the_actions_remain_when_nothing_matches(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    let _answer = harness.start_pick(async { Ok(sample_list()) }, cx);
    harness.type_text("xyz", cx);
    assert_eq!(harness.shown(cx), ["创建新分支...", "创建新分支依据..."]);
}

#[gpui_kit::test]
async fn escape_clicking_outside_and_leaving_the_window_dismiss(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;

    // Escape closes at once, even with text typed (VS Code does not first
    // clear the query).
    let answer = harness.start_pick(async { Ok(sample_list()) }, cx);
    harness.type_text("ma", cx);
    harness.key("escape", cx);
    assert_eq!(*answer.borrow(), Some(None));
    assert!(!harness.has_quick_input(cx));

    let answer = harness.start_pick(async { Ok(sample_list()) }, cx);
    harness.click("status-branch", cx);
    cx.run_until_parked();
    assert_eq!(*answer.borrow(), Some(None));

    harness.update(cx, |window, _| window.activate_window());
    cx.run_until_parked();
    let answer = harness.start_pick(async { Ok(sample_list()) }, cx);
    VisualTestContext::from_window(harness.handle, cx).deactivate_window();
    cx.run_until_parked();
    assert_eq!(*answer.borrow(), Some(None));
    assert!(!harness.has_quick_input(cx));
}

#[gpui_kit::test]
async fn opening_another_quick_input_answers_the_first_with_nothing(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    let first = harness.start_pick(async { Ok(sample_list()) }, cx);
    let second = harness.start_pick(async { Ok(sample_list()) }, cx);
    assert_eq!(*first.borrow(), Some(None));
    assert_eq!(*second.borrow(), None);
    harness.key("enter", cx);
    assert_eq!(
        *second.borrow(),
        Some(Some(("创建新分支...", String::new())))
    );
}

#[gpui_kit::test]
async fn text_typed_while_loading_filters_the_items_once_they_arrive(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    let (send, receive) = futures_channel::oneshot::channel();
    let answer = harness.start_pick(
        async move { Ok(receive.await.expect("the list is sent")) },
        cx,
    );
    let pick = harness.quick_pick(cx).expect("the picker opens at once");
    assert!(pick.read_with(cx, |pick, cx| pick.is_loading(cx)));
    harness.type_text("dev", cx);

    let _ = send.send(sample_list());
    cx.run_until_parked();
    assert!(!pick.read_with(cx, |pick, cx| pick.is_loading(cx)));
    assert_eq!(
        harness.shown(cx),
        ["dev [分支]", "—", "创建新分支...", "创建新分支依据..."]
    );
    harness.key("enter", cx);
    assert_eq!(*answer.borrow(), Some(Some(("dev", "dev".to_owned()))));
}

#[gpui_kit::test]
async fn jumping_to_the_ends_and_by_pages(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    let answer = harness.start_pick(async { Ok(sample_list()) }, cx);
    harness.key("cmd-down", cx);
    harness.key("cmd-up", cx);
    harness.key("cmd-down", cx);
    harness.key("enter", cx);
    assert_eq!(*answer.borrow(), Some(Some(("origin/main", String::new()))));

    let answer = harness.start_pick(async { Ok(sample_list()) }, cx);
    harness.key("pagedown", cx);
    harness.key("pageup", cx);
    harness.key("enter", cx);
    assert_eq!(
        *answer.borrow(),
        Some(Some(("创建新分支...", String::new())))
    );
}

#[gpui_kit::test]
async fn the_input_box_validates_as_it_is_typed(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    let validation = |harness: &Harness, cx: &mut TestAppContext| {
        harness
            .view
            .read_with(cx, |view, cx| match &view.quick_input {
                Some((QuickInput::Input(input), _)) => input.read(cx).validation().clone(),
                _ => panic!("an input box"),
            })
    };

    // The initial value is selected, so typing replaces it.
    let answer = harness.start_input("old", cx);
    harness.type_text("dev", cx);
    assert_eq!(
        validation(&harness, cx),
        Validation::Error("分支“dev”已存在".into())
    );

    // Clicking elsewhere leaves it open.
    harness.click("scm-refresh", cx);
    cx.run_until_parked();
    assert!(harness.has_quick_input(cx));

    harness.update(cx, |window, cx| {
        let Some((QuickInput::Input(input), _)) = &harness.view.read(cx).quick_input else {
            panic!("an input box");
        };
        let input = input.clone();
        input.update(cx, |input, cx| input.focus_for_test(window, cx));
    });
    harness.key("cmd-a", cx);
    harness.type_text("fix login", cx);
    assert_eq!(
        validation(&harness, cx),
        Validation::Info("新分支将为“fix-login”".into())
    );

    // An error only shows: Enter takes the value all the same.
    harness.key("cmd-a", cx);
    harness.type_text("dev", cx);
    assert_eq!(
        validation(&harness, cx),
        Validation::Error("分支“dev”已存在".into())
    );
    harness.key("enter", cx);
    assert_eq!(*answer.borrow(), Some(Some("dev".to_owned())));
    assert!(!harness.has_quick_input(cx));

    let answer = harness.start_input("", cx);
    harness.key("escape", cx);
    assert_eq!(*answer.borrow(), Some(None));
}

/// A row's button runs and takes the row out, the picker staying open;
/// ⌘Enter confirms and hands back the ⌘ (VS Code's `onKeyMods`).
#[gpui_kit::test]
async fn a_row_button_and_cmd_enter(cx: &mut TestAppContext) {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    use gpui_kit::component::Icon;

    use crate::{codicons::Codicon, workbench::quick_input::PickButton};

    let harness = open_window(None, cx);
    let pressed = Arc::new(AtomicBool::new(false));
    let button = PickButton {
        icon: Icon::new(Codicon::Close),
        tooltip: "从最近打开中删除".into(),
        always_visible: false,
        on_click: Arc::new({
            let pressed = pressed.clone();
            move |_, _| {
                pressed.store(true, Ordering::SeqCst);
                true
            }
        }),
    };
    let list = PickList {
        groups: vec![PickGroup {
            label: None,
            items: vec![(PickItem::new("a").button(button), "a"), (PickItem::new("b"), "b")],
        }],
        ..Default::default()
    };
    let answer: Answer<(&'static str, bool)> = Rc::default();
    let view = harness.view.clone();
    let sink = answer.clone();
    harness.update(cx, |window, cx| {
        view.update(cx, |_, cx| {
            cx.spawn_in(window, async move |this, cx| {
                let picked = quick_input::pick(&this, cx, "选择", async { Ok(list) }).await;
                *sink.borrow_mut() = Some(picked.map(|picked| (picked.value, picked.modifiers.platform)));
            })
            .detach()
        })
    });
    cx.run_until_parked();

    harness.click("pick-button-0-0", cx);
    assert!(pressed.load(Ordering::SeqCst));
    assert_eq!(harness.shown(cx), ["b"]);
    assert!(harness.has_quick_input(cx), "still open");

    harness.key("cmd-enter", cx);
    assert_eq!(*answer.borrow(), Some(Some(("b", true))));
}

/// VS Code's quick pick: the pointer shows the hover background only, Enter
/// confirms the highlighted row, a click the row clicked.
#[gpui_kit::test]
async fn hovering_does_not_move_the_highlight(cx: &mut TestAppContext) {
    use gpui_kit::component::IndexPath;

    let harness = open_window(None, cx);
    let answer = harness.start_pick(async { Ok(sample_list()) }, cx);
    let pick = harness.quick_pick(cx).expect("a picker");
    // `dev`, the fifth item.
    let dev = IndexPath::new(4);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.hover(dev, cx);
    });
    cx.run_until_parked();
    pick.read_with(cx, |pick, cx| {
        assert_eq!(pick.hovered(cx).as_deref(), Some("dev"));
        assert_eq!(pick.highlighted(cx).as_deref(), Some("创建新分支..."));
    });

    // The pointer still on `dev`, ↓ and Enter confirm the next row.
    harness.key("down", cx);
    harness.key("enter", cx);
    assert_eq!(*answer.borrow(), Some(Some(("创建新分支依据...", String::new()))));

    let answer = harness.start_pick(async { Ok(sample_list()) }, cx);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.click(dev, cx);
    });
    cx.run_until_parked();
    assert_eq!(*answer.borrow(), Some(Some(("dev", String::new()))));
}

/// Local branches `labels`, then the remote branches `remote`.
fn branches(labels: &[&'static str], remote: &[&'static str], sort: PickSort) -> PickList<&'static str> {
    let items = |labels: &[&'static str]| labels.iter().map(|&label| (PickItem::new(label), label)).collect();
    PickList {
        actions: vec![(PickItem::new("创建新分支..."), "创建新分支...")],
        groups: vec![
            PickGroup { label: Some("分支".into()), items: items(labels) },
            PickGroup { label: Some("远程分支".into()), items: items(remote) },
        ],
        sort,
        ..Default::default()
    }
}

#[gpui_kit::test]
async fn filtering_as_vs_code_matches(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    let list = || branches(&["main", "main-next", "dev"], &[], PickSort::Keep);
    harness.start_pick(async move { Ok(list()) }, cx);
    harness.type_text("MAIN", cx);
    assert_eq!(harness.shown(cx), ["main [分支]", "main-next", "—", "创建新分支..."]);

    let list = || branches(&["feature/login", "feature/logout", "fix/login"], &[], PickSort::Keep);
    harness.start_pick(async move { Ok(list()) }, cx);
    harness.type_text("f*login", cx);
    assert_eq!(harness.shown(cx), ["feature/login [分支]", "fix/login", "—", "创建新分支..."]);

    let list = || branches(&["featureLogin", "feature-login", "dev"], &[], PickSort::Keep);
    harness.start_pick(async move { Ok(list()) }, cx);
    harness.type_text("fl", cx);
    assert_eq!(harness.shown(cx), ["featureLogin [分支]", "feature-login", "—", "创建新分支..."]);
}

#[gpui_kit::test]
async fn sorting_by_label_lists_the_best_matches_first(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    let list = |sort| branches(&["main", "main-next", "domain"], &["origin/main"], sort);
    harness.start_pick(async move { Ok(list(PickSort::ByLabel)) }, cx);
    harness.type_text("main", cx);
    // One list, no groups, the action after the matches.
    assert_eq!(
        harness.shown(cx),
        ["main", "main-next", "domain", "origin/main", "创建新分支..."]
    );

    // Kept, the groups stay.
    harness.start_pick(async move { Ok(list(PickSort::Keep)) }, cx);
    harness.type_text("main", cx);
    assert_eq!(
        harness.shown(cx),
        ["main [分支]", "main-next", "domain", "—", "origin/main [远程分支]", "—", "创建新分支..."]
    );
}
