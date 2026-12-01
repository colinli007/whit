//! Dragging tabs into another order (`file-editor`「拖动标签」).
use super::sticky::opened_files;
use super::*;

impl Harness {
    fn tab_bounds(&self, name: &str, cx: &mut TestAppContext) -> Bounds<Pixels> {
        let id = tab_id(&self.file_tab(name));
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.find(id).bounds()
        })
    }

    /// Presses on `from` and moves to `to`, letting go there when `drop`.
    fn drag_between(&self, from: Point<Pixels>, to: Point<Pixels>, drop: bool, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            if drop {
                window.drag(from, to, cx);
                return;
            }
            let modifiers = Modifiers::default();
            window.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position: from,
                    modifiers,
                    click_count: 1,
                    first_mouse: false,
                }),
                cx,
            );
            for step in 1..=8 {
                let fraction = step as f32 / 8.;
                let position = point(from.x + (to.x - from.x) * fraction, from.y + (to.y - from.y) * fraction);
                window.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position,
                        pressed_button: Some(MouseButton::Left),
                        modifiers,
                    }),
                    cx,
                );
                window.render_frame(cx);
            }
        });
        cx.run_until_parked();
    }
}

/// A point in the left or right half of `bounds`.
fn half(bounds: Bounds<Pixels>, right: bool) -> Point<Pixels> {
    let x = if right { 0.75 } else { 0.25 };
    point(bounds.left() + bounds.size.width * x, bounds.center().y)
}

/// 「拖到另一个标签右侧」.
#[gpui_kit::test]
async fn a_tab_dropped_on_the_right_half_goes_after_it(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt", "b.txt", "c.txt"], cx).await;
    let from = harness.tab_bounds("a.txt", cx).center();
    let to = half(harness.tab_bounds("b.txt", cx), true);
    harness.drag_between(from, to, false, cx);
    let b = tab_id(&harness.file_tab("b.txt"));
    assert!(harness.shows_element(format!("{b}-drop-right"), cx), "the line is on b's right");
    assert!(!harness.shows_element(format!("{b}-drop-left"), cx));

    harness.update(cx, |window, cx| {
        window.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position: to,
                modifiers: Modifiers::default(),
                click_count: 1,
            }),
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(harness.tabs(cx), harness.file_tabs(&["b.txt", "a.txt", "c.txt"]));
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("a.txt")));
    assert!(!harness.shows_element(format!("{b}-drop-right"), cx), "no line once dropped");
}

/// 「拖进固定区域」.
#[gpui_kit::test]
async fn a_tab_dropped_among_the_pinned_is_pinned(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["p.txt", "a.txt"], cx).await;
    harness.toggle_pin("p.txt", cx);
    let from = harness.tab_bounds("a.txt", cx).center();
    let to = half(harness.tab_bounds("p.txt", cx), false);
    harness.drag_between(from, to, true, cx);
    assert_eq!(harness.tabs(cx), harness.file_tabs(&["a.txt", "p.txt"]));
    assert!(harness.is_sticky(&harness.file_tab("a.txt"), cx));
    assert!(harness.is_sticky(&harness.file_tab("p.txt"), cx));
}

/// Past the last tab, the tab goes to the end; a dragged preview is kept.
#[gpui_kit::test]
async fn a_tab_dropped_past_the_last_goes_to_the_end(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt", "b.txt"], cx).await;
    harness.enable_previews(cx);
    harness.click(tab_id(&harness.file_tab("a.txt")), cx);
    let tail = harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.find("editor-tabs-tail").bounds().center()
    });
    let from = harness.tab_bounds("a.txt", cx).center();
    harness.drag_between(from, tail, true, cx);
    assert_eq!(harness.tabs(cx), harness.file_tabs(&["b.txt", "a.txt"]));
}

/// A drag let go away from the tabs moves nothing and is no click.
#[gpui_kit::test]
async fn a_drag_is_no_click(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt", "b.txt"], cx).await;
    harness.click(tab_id(&harness.file_tab("a.txt")), cx);
    let from = harness.tab_bounds("b.txt", cx).center();
    let below = point(from.x, from.y + px(300.));
    harness.drag_between(from, below, true, cx);
    assert_eq!(harness.tabs(cx), harness.file_tabs(&["a.txt", "b.txt"]));
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("a.txt")));
}
