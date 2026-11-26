// Modified by Whit; its patches/ folder holds the changes.
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
    sync::Arc,
};

use gpui::{
    App, AppContext as _, Context, ElementId, EventEmitter, FocusHandle, Focusable, HighlightStyle,
    ListAlignment, ListOffset, ListState, Pixels, ScrollHandle, SharedString, Size, Subscription,
    Task, Window, WindowId, point, px,
};
use gpui_base::{TextSelection, TextSelectionContentKey, TextSelectionEvent, TextSelectionHandle};

use super::overview::RulerDrag;
use super::{
    DiffAnnotation, DiffConflictResolution, DiffFile, DiffFileStatus, DiffInlineUnit,
    DiffLinePosition, DiffLineRange, DiffMode, DiffSide,
    conflict::ConflictPart,
    presentation::{
        DiffSyntaxHighlighter, FilePresentation, PresentationOptions, SyntaxHighlighters,
    },
    selection::SelectionGeometry,
    view_state::{Bias, DiffView, DiffViewState, Moved},
};

/// One virtualized row. Every row belongs to exactly one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DisplayRow {
    /// The file header, with any file-level annotations.
    File(usize),
    /// Binary, metadata-only or empty file summary, for a file without source rows.
    Notice(usize),
    Hunk {
        file: usize,
        hunk: usize,
    },
    Fold {
        file: usize,
        pairs: Range<usize>,
    },
    /// The heading of one part of a merge conflict; for a resolved conflict,
    /// the [`ConflictPart::Current`] heading stands for the whole conflict.
    Conflict {
        file: usize,
        conflict: usize,
        part: ConflictPart,
    },
    Code {
        file: usize,
        original: Option<usize>,
        modified: Option<usize>,
        changed: bool,
    },
}

impl DisplayRow {
    pub(crate) fn file(&self) -> usize {
        match self {
            Self::File(file) | Self::Notice(file) => *file,
            Self::Hunk { file, .. }
            | Self::Fold { file, .. }
            | Self::Conflict { file, .. }
            | Self::Code { file, .. } => *file,
        }
    }
}

/// Which part of a collapsed unchanged range a disclosure reveals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FoldExpansion {
    /// The lines just above the following source.
    Up,
    /// The lines just below the preceding source.
    Down,
    All,
}

/// Notifications from the readonly comparison surface.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum DiffEvent {
    /// A pointer gesture began selecting source lines from a line number.
    SelectionStarted(DiffLineRange),
    /// A pointer, gutter or keyboard operation changed the selected source lines.
    SelectionChanged(Option<DiffLineRange>),
    /// A selection gesture finished; the range is ready to act on.
    SelectionEnded(DiffLineRange),
    /// The user expanded a collapsed file from its header.
    FileExpanded(SharedString),
    /// The user collapsed a file from its header.
    FileCollapsed(SharedString),
    /// The user resolved a merge conflict, or undid its resolution; read it
    /// with [`DiffState::conflict_resolution`].
    ConflictResolved(SharedString, usize),
}

/// Inputs that determine row heights and content width.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LayoutKey {
    rem: Pixels,
    font_size: Pixels,
    font_family: SharedString,
    mode: DiffMode,
    line_number: bool,
    marker_lane: bool,
    soft_wrap: bool,
}

impl LayoutKey {
    pub(crate) fn new(
        rem: Pixels,
        font_size: Pixels,
        font_family: SharedString,
        mode: DiffMode,
        line_number: bool,
        marker_lane: bool,
        soft_wrap: bool,
    ) -> Self {
        Self {
            rem,
            font_size,
            font_family,
            mode,
            line_number,
            marker_lane,
            soft_wrap,
        }
    }
}

/// The row showing each source line, or the disclosure hiding it.
#[derive(Default)]
struct FileRows {
    original: Vec<Option<usize>>,
    modified: Vec<Option<usize>>,
}

/// The selected source lines of one file, resolved for membership tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SelectedLines {
    /// Lines numbered `lines` on one side.
    Side {
        file: usize,
        side: DiffSide,
        lines: Range<usize>,
    },
    /// Patch lines in `patch` order, across both sides.
    Patch { file: usize, patch: Range<usize> },
}

impl SelectedLines {
    pub(crate) fn contains(
        &self,
        files: &[DiffFile],
        file: usize,
        side: DiffSide,
        ix: usize,
    ) -> bool {
        match self {
            Self::Side {
                file: selected,
                side: selected_side,
                lines,
            } => {
                *selected == file
                    && *selected_side == side
                    && lines.contains(&files[file].line_number(side, ix))
            }
            Self::Patch {
                file: selected,
                patch,
            } => *selected == file && patch.contains(&files[file].patch_ix(side, ix)),
        }
    }

    /// The last selected line, where a selection's add-annotation button sits.
    pub(crate) fn is_last(
        &self,
        files: &[DiffFile],
        file: usize,
        side: DiffSide,
        ix: usize,
    ) -> bool {
        match self {
            Self::Side {
                file: selected,
                side: selected_side,
                lines,
            } => {
                *selected == file
                    && *selected_side == side
                    && files[file].line_number(side, ix) + 1 == lines.end
            }
            Self::Patch {
                file: selected,
                patch,
            } => *selected == file && files[file].patch_ix(side, ix) + 1 == patch.end,
        }
    }
}

/// A cursor of VS Code's, which the diff has none of otherwise: where the
/// pointer last pressed in code on one side, as a visible column of a source
/// line (`line` indexes the side's lines).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Caret {
    pub file: usize,
    pub side: DiffSide,
    pub line: usize,
    pub column: u32,
}

/// A place in a modified line: its one-based number and a byte offset into
/// its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DiffTextPosition {
    pub line: usize,
    pub offset: usize,
}

/// Where the modified side of a diff is, for opening its file there, as
/// VS Code's `git.openFile` reads the diff's modified editor: its selection,
/// from start to end and empty for a cursor, and the first line it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiffRevealPosition {
    pub selection: (DiffTextPosition, DiffTextPosition),
    pub first_visible_line: usize,
}

/// One change as VS Code's diff navigation sees it: a run of changed pairs
/// and the modified line it starts at, `lineRangeMapping.modified
/// .startLineNumber`. A deletion alone starts at the line after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ChangeBlock {
    pub file: usize,
    pub line: usize,
    pub pairs: Range<usize>,
}

/// Retained focus, viewport, context expansion and selection for a
/// [`super::Diff`] showing one or more files of a patch.
///
/// Create once in the owning view. Mutations notify observers; the application
/// owns the patch and chooses when to install new files. Syntax and inline
/// emphasis are prepared on a background thread and appear once ready.
pub struct DiffState {
    files: Vec<DiffFile>,
    /// Each path's index in `files`; the first file wins a duplicated path.
    file_ixs: HashMap<SharedString, usize>,
    /// The mode asked for; see [`Self::effective_mode`] for the one shown.
    mode: DiffMode,
    /// VS Code's `renderSideBySideInlineBreakpoint`: the widest a diff is
    /// when it could show inline for want of room.
    inline_breakpoint: Option<Pixels>,
    /// VS Code's `useInlineViewWhenSpaceIsLimited`.
    inline_when_narrow: bool,
    /// The diff's own width as of the last paint.
    width: Pixels,
    context_lines: Option<usize>,
    expansion_lines: usize,
    min_collapsed_lines: usize,
    expanded: Vec<Vec<Range<usize>>>,
    collapsed: HashSet<SharedString>,
    resolutions: HashMap<(SharedString, usize), DiffConflictResolution>,
    file_rows: Vec<FileRows>,
    header_rows: Vec<usize>,
    rows: Rc<Vec<DisplayRow>>,
    /// The changes in navigation order, which depend on the files alone.
    changes: Vec<ChangeBlock>,
    list: ListState,
    horizontal_scroll: ScrollHandle,
    focus: FocusHandle,
    selection: TextSelectionHandle,
    geometry: Rc<RefCell<SelectionGeometry>>,
    selected_lines: Option<DiffLineRange>,
    selection_anchor: Option<DiffLinePosition>,
    selection_cursor: Option<DiffLinePosition>,
    selecting: bool,
    /// Each side's cursor, as VS Code's two editors each keep one; change
    /// navigation reads the modified side's.
    cursors: [Option<Caret>; 2],
    /// The side pressed last, whose cursor the guides follow.
    cursor_side: DiffSide,
    /// A change to center once the viewport has a height.
    pending_reveal: Option<usize>,
    ruler_drag: RulerDrag,
    presentation_options: PresentationOptions,
    syntax_highlighter: Option<DiffSyntaxHighlighter>,
    presentations: Vec<Option<Arc<FilePresentation>>>,
    viewport: Size<Pixels>,
    layout: Option<LayoutKey>,
    code_width: Pixels,
    row_height: Option<Pixels>,
    /// The list width the row-height hint was last applied at.
    hinted_width: Option<Pixels>,
    annotations: HashSet<(Option<DiffLinePosition>, SharedString, ElementId)>,
    window: Option<WindowId>,
    /// Bumped when files or presentation options change, so a preparation
    /// started for earlier ones never installs its results.
    presentation_generation: usize,
    preparing: Option<usize>,
    _presentation: Task<()>,
    _selection_subscription: Subscription,
}

impl EventEmitter<DiffEvent> for DiffState {}
impl Focusable for DiffState {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DiffState {
    /// Creates a unified viewer with three unchanged lines around each change.
    pub fn new(files: impl IntoIterator<Item = DiffFile>, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        let selection = TextSelectionHandle::new("", cx);
        let geometry = Rc::new(RefCell::new(SelectionGeometry::default()));
        let weak = cx.entity().downgrade();
        selection.resolve_content_key_with(
            {
                let weak = weak.clone();
                let geometry = geometry.clone();
                move |point, cx| {
                    let state = weak.upgrade()?;
                    let snapshot = state.read(cx).selection.snapshot(cx);
                    let entity = Some(state.read(cx).selection.entity_id());
                    let snapshot =
                        snapshot.filter(|snapshot| snapshot.anchor().entity_id() == entity);
                    let side = snapshot
                        .and_then(|snapshot| snapshot.anchor().content_key())
                        .map(|key| decode_key(key.value()).1);
                    geometry
                        .borrow()
                        .key_at(point, side)
                        .map(TextSelectionContentKey::new)
                        .or_else(|| {
                            snapshot
                                .filter(|snapshot| snapshot.cursor().entity_id() == entity)
                                .and_then(|snapshot| snapshot.cursor().content_key())
                        })
                }
            },
            cx,
        );
        selection.copy_with(
            {
                let weak = weak.clone();
                move |cx| {
                    weak.upgrade()
                        .map_or_else(String::new, |state| state.read(cx).selected_text(cx))
                }
            },
            cx,
        );
        selection.focus_with(
            {
                let focus = focus.clone();
                move |window, cx| window.focus(&focus, cx)
            },
            cx,
        );
        let _selection_subscription = selection.subscribe(
            move |event, cx| {
                let _ = weak.update(cx, |state, cx| {
                    if !state.selection.has_local_selection(cx) {
                        match event {
                            TextSelectionEvent::SelectionChanged(Some(_)) => {
                                let changed = state.selected_lines.take().is_some();
                                // A new text gesture ends the previous gutter anchor.
                                state.selection_anchor = None;
                                state.selection_cursor = None;
                                if changed {
                                    cx.emit(DiffEvent::SelectionChanged(None));
                                }
                            }
                            TextSelectionEvent::Cleared => {
                                // A replacement gutter gesture has local selection and
                                // skips this branch. Keep its anchor for Shift-click,
                                // but report a clear that leaves no replacement range.
                                if state.selected_lines.take().is_some() {
                                    cx.emit(DiffEvent::SelectionChanged(None));
                                }
                            }
                            _ => {}
                        }
                    }
                    cx.notify();
                });
            },
            cx,
        );
        let files = files.into_iter().collect::<Vec<_>>();
        let mut state = Self {
            changes: change_blocks(&files),
            expanded: vec![Vec::new(); files.len()],
            presentations: vec![None; files.len()],
            file_ixs: file_ixs(&files),
            files,
            mode: DiffMode::Unified,
            inline_breakpoint: None,
            inline_when_narrow: true,
            width: px(0.),
            context_lines: Some(3),
            expansion_lines: 20,
            min_collapsed_lines: 2,
            collapsed: HashSet::new(),
            resolutions: HashMap::new(),
            file_rows: Vec::new(),
            header_rows: Vec::new(),
            rows: Rc::default(),
            list: ListState::new(0, ListAlignment::Top, px(0.)),
            horizontal_scroll: ScrollHandle::new(),
            focus,
            selection,
            geometry,
            selected_lines: None,
            selection_anchor: None,
            selection_cursor: None,
            selecting: false,
            cursors: [None; 2],
            cursor_side: DiffSide::Modified,
            pending_reveal: None,
            ruler_drag: RulerDrag::default(),
            presentation_options: PresentationOptions {
                inline_unit: Some(DiffInlineUnit::Word),
                inline_max_line_length: 1000,
                syntax_max_line_length: 1000,
            },
            syntax_highlighter: None,
            viewport: Size::default(),
            layout: None,
            code_width: px(0.),
            row_height: None,
            hinted_width: None,
            annotations: HashSet::new(),
            window: None,
            presentation_generation: 0,
            preparing: None,
            _presentation: Task::ready(()),
            _selection_subscription,
        };
        state.rebuild(true);
        state
    }

    /// Sets the initial display mode. Default is [`DiffMode::Unified`].
    pub fn with_mode(mut self, mode: DiffMode) -> Self {
        self.mode = mode;
        self.rebuild(true);
        self
    }

    /// Sets the initial unchanged context around each change. Default is
    /// `Some(3)`; `None` shows every supplied patch line.
    pub fn with_context_lines(mut self, lines: Option<usize>) -> Self {
        self.context_lines = lines;
        self.rebuild(true);
        self
    }

    /// Sets how many lines an up or down disclosure reveals. Default is 20.
    pub fn with_expansion_lines(mut self, lines: usize) -> Self {
        self.expansion_lines = lines.max(1);
        self
    }

    /// Sets the shortest unchanged range that collapses; shorter ranges stay
    /// visible. Default is 2.
    pub fn with_min_collapsed_lines(mut self, lines: usize) -> Self {
        self.min_collapsed_lines = lines.max(1);
        self.rebuild(true);
        self
    }

    /// Sets the unit inline changes between paired lines are emphasized in,
    /// or `None` to emphasize whole lines only. Default is [`DiffInlineUnit::Word`].
    pub fn with_inline_unit(mut self, unit: Option<DiffInlineUnit>) -> Self {
        self.presentation_options.inline_unit = unit;
        self.reset_presentation();
        self
    }

    /// Sets the longest line, in bytes, compared for inline changes. Default is 1,000.
    pub fn with_inline_max_line_length(mut self, length: usize) -> Self {
        self.presentation_options.inline_max_line_length = length;
        self.reset_presentation();
        self
    }

    /// Sets the longest line, in bytes, given syntax emphasis. Default is 1,000.
    pub fn with_syntax_max_line_length(mut self, length: usize) -> Self {
        self.presentation_options.syntax_max_line_length = length;
        self.reset_presentation();
        self
    }

    /// Highlights syntax with the application's highlighter instead of GPUI
    /// Kit's. Given a file's [language](DiffFile::language) and the source
    /// text of one side of one hunk, it returns byte ranges into that text
    /// with their styles; a range that splits a character is ignored.
    ///
    /// It runs on the background executor, once for each side of each hunk,
    /// so an unterminated comment in one hunk cannot color the next. Styles
    /// are kept as returned rather than resolved against the theme when a line
    /// paints; set a new highlighter when its colors change.
    pub fn with_syntax_highlighter<F>(mut self, highlighter: F) -> Self
    where
        F: Fn(&str, &str) -> Vec<(Range<usize>, HighlightStyle)> + Send + Sync + 'static,
    {
        self.syntax_highlighter = Some(Arc::new(highlighter));
        self.reset_presentation();
        self
    }

    /// Replaces the application's highlighter, preparing syntax again without
    /// resetting selection or scrolling. See [`Self::with_syntax_highlighter`].
    pub fn set_syntax_highlighter<F>(&mut self, highlighter: F, cx: &mut Context<Self>)
    where
        F: Fn(&str, &str) -> Vec<(Range<usize>, HighlightStyle)> + Send + Sync + 'static,
    {
        self.replace_syntax_highlighter(Some(Arc::new(highlighter)), cx);
    }

    /// Returns to GPUI Kit's highlighter, preparing syntax again without
    /// resetting selection or scrolling.
    pub fn clear_syntax_highlighter(&mut self, cx: &mut Context<Self>) {
        self.replace_syntax_highlighter(None, cx);
    }

    fn replace_syntax_highlighter(
        &mut self,
        highlighter: Option<DiffSyntaxHighlighter>,
        cx: &mut Context<Self>,
    ) {
        self.syntax_highlighter = highlighter;
        self.reset_presentation();
        self.ensure_presentation(cx);
        cx.notify();
    }

    /// Changes the number of lines each disclosure reveals, preserving selection and scrolling.
    pub fn set_expansion_lines(&mut self, lines: usize, cx: &mut Context<Self>) {
        let lines = lines.max(1);
        if self.expansion_lines == lines {
            return;
        }
        self.expansion_lines = lines;
        cx.notify();
    }

    /// Changes the shortest unchanged range that collapses, preserving selection and scrolling.
    pub fn set_min_collapsed_lines(&mut self, lines: usize, cx: &mut Context<Self>) {
        let lines = lines.max(1);
        if self.min_collapsed_lines == lines {
            return;
        }
        self.min_collapsed_lines = lines;
        self.rebuild_at_anchor();
        cx.notify();
    }

    /// Changes the inline comparison unit without resetting selection or scrolling.
    pub fn set_inline_unit(&mut self, unit: Option<DiffInlineUnit>, cx: &mut Context<Self>) {
        if self.presentation_options.inline_unit == unit {
            return;
        }
        self.presentation_options.inline_unit = unit;
        self.reset_presentation();
        self.ensure_presentation(cx);
        cx.notify();
    }

    /// Changes the inline comparison line limit in bytes without resetting selection or scrolling.
    pub fn set_inline_max_line_length(&mut self, length: usize, cx: &mut Context<Self>) {
        if self.presentation_options.inline_max_line_length == length {
            return;
        }
        self.presentation_options.inline_max_line_length = length;
        self.reset_presentation();
        self.ensure_presentation(cx);
        cx.notify();
    }

    /// Changes the syntax emphasis line limit in bytes without resetting selection or scrolling.
    pub fn set_syntax_max_line_length(&mut self, length: usize, cx: &mut Context<Self>) {
        if self.presentation_options.syntax_max_line_length == length {
            return;
        }
        self.presentation_options.syntax_max_line_length = length;
        self.reset_presentation();
        self.ensure_presentation(cx);
        cx.notify();
    }

    /// The files in patch order.
    pub fn files(&self) -> &[DiffFile] {
        &self.files
    }
    /// The mode asked for, side by side even while narrow enough to show
    /// inline.
    pub fn mode(&self) -> DiffMode {
        self.mode
    }
    /// The mode shown: inline instead of side by side while the diff is no
    /// wider than its inline breakpoint, as VS Code's `renderSideBySide`
    /// observable is.
    pub fn effective_mode(&self) -> DiffMode {
        if self.inline_when_narrow && self.breakpoint_reached() {
            DiffMode::Unified
        } else {
            self.mode
        }
    }
    /// Whether the diff is side by side and no wider than its inline
    /// breakpoint, VS Code's `diffEditorRenderSideBySideInlineBreakpointReached`,
    /// which shows the menu item that turns showing inline then on and off.
    pub fn breakpoint_reached(&self) -> bool {
        self.mode == DiffMode::Split
            && self
                .inline_breakpoint
                .is_some_and(|breakpoint| self.width > px(0.) && self.width <= breakpoint)
    }
    pub fn context_lines(&self) -> Option<usize> {
        self.context_lines
    }
    pub fn expansion_lines(&self) -> usize {
        self.expansion_lines
    }
    pub fn min_collapsed_lines(&self) -> usize {
        self.min_collapsed_lines
    }
    pub fn inline_unit(&self) -> Option<DiffInlineUnit> {
        self.presentation_options.inline_unit
    }
    pub fn inline_max_line_length(&self) -> usize {
        self.presentation_options.inline_max_line_length
    }
    pub fn syntax_max_line_length(&self) -> usize {
        self.presentation_options.syntax_max_line_length
    }
    pub fn selected_lines(&self) -> Option<DiffLineRange> {
        self.selected_lines.clone()
    }
    /// Whether the file at `path` shows only its header.
    pub fn is_file_collapsed(&self, path: &str) -> bool {
        self.collapsed.contains(path)
    }

    pub(crate) fn rows(&self) -> &Rc<Vec<DisplayRow>> {
        &self.rows
    }
    pub(crate) fn list(&self) -> &ListState {
        &self.list
    }
    pub(crate) fn horizontal_scroll(&self) -> &ScrollHandle {
        &self.horizontal_scroll
    }
    pub(crate) fn selection(&self) -> &TextSelectionHandle {
        &self.selection
    }
    pub(crate) fn geometry(&self) -> &Rc<RefCell<SelectionGeometry>> {
        &self.geometry
    }
    /// The cursor of the side pressed last; the guides follow it.
    pub(crate) fn caret(&self) -> Option<Caret> {
        self.cursors[self.cursor_side as usize]
    }
    /// The cursor of `side`.
    pub(crate) fn cursor(&self, side: DiffSide) -> Option<Caret> {
        self.cursors[side as usize]
    }
    /// Moves the cursor of the side pressed, as a click in either of VS
    /// Code's editors moves only that editor's cursor.
    pub(crate) fn set_caret(&mut self, caret: Caret, cx: &mut Context<Self>) {
        if self.caret() != Some(caret) {
            self.cursors[caret.side as usize] = Some(caret);
            self.cursor_side = caret.side;
            cx.notify();
        }
    }
    pub(crate) fn ruler_drag(&self) -> &RulerDrag {
        &self.ruler_drag
    }
    pub(crate) fn presentations(&self) -> &[Option<Arc<FilePresentation>>] {
        &self.presentations
    }
    /// The body's size as of the last paint.
    pub(crate) fn viewport(&self) -> Size<Pixels> {
        self.viewport
    }
    /// The text width of the widest source line; zero while wrapping.
    pub(crate) fn code_width(&self) -> Pixels {
        self.code_width
    }
    pub(crate) fn set_code_width(&mut self, width: Pixels) {
        self.code_width = width;
    }
    /// Records the painted body size and widest painted line. Returns whether
    /// either changed, so the frame must be laid out again.
    pub(crate) fn record_paint(&mut self, viewport: Size<Pixels>, painted_width: Pixels) -> bool {
        let wider = painted_width > self.code_width;
        if wider {
            self.code_width = painted_width;
        }
        let resized = self.viewport != viewport;
        self.viewport = viewport;
        // The first viewport with a height centers a change asked for
        // before there was one.
        let revealed = viewport.height > px(0.)
            && self
                .pending_reveal
                .take()
                .is_some_and(|change| self.reveal_change(change));
        wider || resized || revealed
    }

    /// Replaces the files and resets expansion, selection and viewport.
    /// Collapsed files stay collapsed when their path is still present.
    pub fn set_files(&mut self, files: impl IntoIterator<Item = DiffFile>, cx: &mut Context<Self>) {
        self.show(files, DiffView::Fresh, cx);
    }

    /// What the diff shows apart from its files, to give back to
    /// [`Self::show`] later, as VS Code's diff editor saves the view state
    /// of the input it leaves.
    pub fn view_state(&self, cx: &App) -> DiffViewState {
        let top = self.list.logical_scroll_top();
        DiffViewState {
            files: self.files.clone(),
            presentations: self.presentations.clone(),
            presentation_options: self.presentation_options,
            syntax_highlighter: self.syntax_highlighter.clone(),
            top,
            top_line: self.row_position(top.item_ix),
            horizontal: self.horizontal_scroll.offset(),
            cursors: self.cursors,
            cursor_side: self.cursor_side,
            pending_reveal: self.pending_reveal,
            selected_lines: self.selected_lines.clone(),
            selection_anchor: self.selection_anchor.clone(),
            selection_cursor: self.selection_cursor.clone(),
            text_selection: self.text_selection_keys(cx),
            expanded: self.expanded.clone(),
            collapsed: self.collapsed.clone(),
            resolutions: self.resolutions.clone(),
        }
    }

    /// Shows `files`, at the top with nothing selected, or as a view state
    /// left them. Restored onto the files it was taken with, everything is as
    /// it was, prepared syntax included. Onto files that changed, each
    /// position moves with its text: the line at the top of the viewport stays
    /// there, and the cursors, selected lines, selected text and revealed
    /// regions follow their lines.
    pub fn show(
        &mut self,
        files: impl IntoIterator<Item = DiffFile>,
        view: DiffView,
        cx: &mut Context<Self>,
    ) {
        let files: Vec<DiffFile> = files.into_iter().collect();
        let saved = match view {
            DiffView::Fresh => None,
            DiffView::Restore(saved) => Some(saved),
        };
        // The text selection carries over only when it is still the one the
        // view state was taken with: the diff shows the same files, changed.
        let keep_selection = saved.as_ref().is_some_and(|saved| {
            saved.text_selection.is_some() && saved.text_selection == self.text_selection_keys(cx)
        });
        if !keep_selection
            && let Some(window) = self.window
            && self.selection_is_local(cx)
        {
            TextSelection::clear_for_window(window, cx);
        }
        self.files = files;
        self.file_ixs = file_ixs(&self.files);
        self.changes = change_blocks(&self.files);
        self.reset_presentation();
        self.layout = None;
        self.annotations.clear();
        self.selection.set_local_selection(false, cx);
        self.selection.set_fallback_copy_text("", cx);
        self.selecting = false;
        self.geometry.borrow_mut().clear();
        match saved {
            None => {
                self.collapsed
                    .retain(|path| self.file_ixs.contains_key(path));
                self.resolutions.clear();
                self.expanded = vec![Vec::new(); self.files.len()];
                self.selected_lines = None;
                self.selection_anchor = None;
                self.selection_cursor = None;
                self.cursors = [None; 2];
                self.pending_reveal = None;
                self.rebuild(true);
                self.horizontal_scroll.set_offset(point(px(0.), px(0.)));
            }
            Some(saved) => self.restore(saved, keep_selection, cx),
        }
        self.ensure_presentation(cx);
        cx.notify();
    }

    /// Applies a view state to the files just installed.
    fn restore(&mut self, saved: DiffViewState, keep_selection: bool, cx: &mut Context<Self>) {
        let same = saved.files.len() == self.files.len()
            && saved.files.iter().zip(&self.files).all(|(old, new)| old.same(new));
        let top_line;
        if same {
            if saved.presentation_options == self.presentation_options
                && same_highlighter(&saved.syntax_highlighter, &self.syntax_highlighter)
            {
                self.presentations = saved.presentations;
            }
            self.expanded = saved.expanded;
            self.cursors = saved.cursors;
            self.selected_lines = saved.selected_lines;
            self.selection_anchor = saved.selection_anchor;
            self.selection_cursor = saved.selection_cursor;
            self.pending_reveal = saved.pending_reveal;
            self.resolutions = saved.resolutions;
            top_line = saved.top_line;
        } else {
            let moved = Moved::new(&saved.files, &self.files);
            self.expanded = (0..self.files.len())
                .map(|file| moved.expanded(file, &saved.expanded))
                .collect();
            self.cursors = saved.cursors.map(|caret| caret.and_then(|caret| moved.caret(caret)));
            self.selected_lines = saved.selected_lines.and_then(|range| moved.range(&range));
            self.selection_anchor =
                saved.selection_anchor.and_then(|position| moved.position(&position));
            self.selection_cursor =
                saved.selection_cursor.and_then(|position| moved.position(&position));
            self.pending_reveal = None;
            self.resolutions.clear();
            top_line = saved.top_line.and_then(|position| moved.position(&position));
            if keep_selection {
                // A selection's start takes text inserted at it, and its end
                // text inserted at it too: the selection grows.
                self.selection.remap_content_keys(
                    |key, start| {
                        let (file, side, offset) = decode_key(key.value());
                        let bias = if start { Bias::Before } else { Bias::After };
                        let (file, offset) =
                            moved.offset(file, side, offset, bias).unwrap_or((file, offset));
                        TextSelectionContentKey::new(encode_key(file, side, offset))
                    },
                    cx,
                );
            }
        }
        self.selection
            .set_local_selection(self.selected_lines.is_some(), cx);
        self.collapsed = saved.collapsed;
        self.collapsed
            .retain(|path| self.file_ixs.contains_key(path));
        self.cursor_side = saved.cursor_side;
        self.rebuild(true);
        // The top line keeps its place in the viewport, wherever its row
        // went; at the very top, above any line, the list stays there.
        let top = top_line
            .filter(|_| saved.top != ListOffset::default())
            .and_then(|line| self.source_row(&line))
            .map_or(saved.top, |item_ix| ListOffset {
                item_ix,
                offset_in_item: saved.top.offset_in_item,
            });
        self.list.scroll_to(top);
        self.horizontal_scroll.set_offset(saved.horizontal);
    }

    /// The text selection's keys while it is the diff's.
    fn text_selection_keys(&self, cx: &App) -> Option<(u64, u64)> {
        let snapshot = self.selection.snapshot(cx)?;
        let entity = Some(self.selection.entity_id());
        (snapshot.anchor().entity_id() == entity && snapshot.cursor().entity_id() == entity)
            .then(|| {
                Some((
                    snapshot.anchor().content_key()?.value(),
                    snapshot.cursor().content_key()?.value(),
                ))
            })
            .flatten()
    }

    /// Changes the display mode while preserving source-line selection and a
    /// nearby source row.
    pub fn set_mode(&mut self, mode: DiffMode, cx: &mut Context<Self>) {
        if self.mode != mode {
            self.update_mode(|state| state.mode = mode);
            cx.notify();
        }
    }

    /// Sets the widest the diff is when it could show inline instead of side
    /// by side; `None`, the default, never does.
    pub fn set_inline_breakpoint(&mut self, breakpoint: Option<Pixels>, cx: &mut Context<Self>) {
        if self.inline_breakpoint != breakpoint {
            self.update_mode(|state| state.inline_breakpoint = breakpoint);
            cx.notify();
        }
    }

    /// Sets whether the diff shows inline once it is no wider than its
    /// inline breakpoint. Default is `true`.
    pub fn set_inline_when_narrow(&mut self, inline: bool, cx: &mut Context<Self>) {
        if self.inline_when_narrow != inline {
            self.update_mode(|state| state.inline_when_narrow = inline);
            cx.notify();
        }
    }

    /// Records the diff's own width. Returns whether the mode shown changed,
    /// so the frame must be laid out again.
    pub(crate) fn record_width(&mut self, width: Pixels) -> bool {
        self.width != width && self.update_mode(|state| state.width = width)
    }

    /// Applies a change that may change the mode shown, keeping the top
    /// source row when it does. Returns whether it did.
    fn update_mode(&mut self, change: impl FnOnce(&mut Self)) -> bool {
        let shown = self.effective_mode();
        change(self);
        let changed = self.effective_mode() != shown;
        if changed {
            self.rebuild_at_anchor();
            self.horizontal_scroll.set_offset(point(px(0.), px(0.)));
        }
        changed
    }

    /// Sets surrounding context. `None` shows every supplied patch line.
    pub fn set_context_lines(&mut self, lines: Option<usize>, cx: &mut Context<Self>) {
        if self.context_lines == lines {
            return;
        }
        self.context_lines = lines;
        self.expanded.iter_mut().for_each(Vec::clear);
        self.rebuild_at_anchor();
        cx.notify();
    }

    /// Reveals all unchanged source while preserving the configured context count.
    pub fn expand_unchanged(&mut self, cx: &mut Context<Self>) {
        for (expanded, file) in self.expanded.iter_mut().zip(&self.files) {
            *expanded = vec![0..file.pairs().len()];
        }
        self.rebuild_at_anchor();
        cx.notify();
    }

    /// Restores the configured context disclosures.
    pub fn collapse_unchanged(&mut self, cx: &mut Context<Self>) {
        self.expanded.iter_mut().for_each(Vec::clear);
        self.rebuild_at_anchor();
        cx.notify();
    }

    /// Collapses the file at `path` to its header, or expands it, without
    /// emitting a user event.
    pub fn set_file_collapsed(&mut self, path: &str, collapsed: bool, cx: &mut Context<Self>) {
        let Some(file) = self.file_ix(path) else {
            return;
        };
        let path = self.files[file].path().clone();
        let changed = if collapsed {
            self.collapsed.insert(path)
        } else {
            self.collapsed.remove(&path)
        };
        if changed {
            self.rebuild_at_anchor();
            cx.notify();
        }
    }

    /// The resolution of conflict `ix` in the file at `path`, if any.
    /// Use [`DiffFile::conflicts`] to enumerate valid indices; `None` means
    /// unresolved, or that the file or index does not exist.
    pub fn conflict_resolution(&self, path: &str, ix: usize) -> Option<DiffConflictResolution> {
        let file = &self.files[self.file_ix(path)?];
        self.resolutions.get(&(file.path().clone(), ix)).copied()
    }

    /// Resolves conflict `ix` (an index in [`DiffFile::conflicts`]) in the file
    /// at `path`, or clears its resolution
    /// with `None`, without emitting a user event.
    pub fn resolve_conflict(
        &mut self,
        path: &str,
        ix: usize,
        resolution: Option<DiffConflictResolution>,
        cx: &mut Context<Self>,
    ) {
        let Some(file) = self.file_ix(path) else {
            return;
        };
        if ix >= self.files[file].conflicts().len() {
            return;
        }
        let key = (self.files[file].path().clone(), ix);
        let previous = match resolution {
            Some(resolution) => self.resolutions.insert(key, resolution),
            None => self.resolutions.remove(&key),
        };
        if previous != resolution {
            self.rebuild_at_anchor();
            cx.notify();
        }
    }

    /// The working file with every conflict replaced by its resolution, or
    /// `None` while a conflict is unresolved or `path` names no conflicted file.
    pub fn resolved_text(&self, path: &str) -> Option<String> {
        let file = &self.files[self.file_ix(path)?];
        if file.status() != DiffFileStatus::Conflicted {
            return None;
        }
        let lines = file.lines(DiffSide::Modified);
        let source = file.source(DiffSide::Modified);
        let mut text = String::with_capacity(source.len());
        let mut ix = 0;
        for (conflict_ix, conflict) in file.conflicts().iter().enumerate() {
            let resolution = *self.resolutions.get(&(file.path().clone(), conflict_ix))?;
            for line in &lines[ix..conflict.source_lines().start] {
                text.push_str(&source[line.source()]);
            }
            for range in conflict.kept(resolution) {
                for line in &lines[range] {
                    text.push_str(&source[line.source()]);
                }
            }
            ix = conflict.source_lines().end;
        }
        for line in &lines[ix..] {
            text.push_str(&source[line.source()]);
        }
        Some(text)
    }

    /// Synchronizes source-line selection without emitting a user event.
    /// Clips to supplied patch lines; a range containing none clears selection.
    pub fn set_selected_lines(&mut self, range: Option<DiffLineRange>, cx: &mut Context<Self>) {
        let range = range.and_then(|range| self.clip_range(&range));
        if self.selected_lines == range {
            return;
        }
        self.selection_anchor = range.as_ref().map(DiffLineRange::start_position);
        self.selection_cursor = range.as_ref().map(DiffLineRange::end_position);
        self.selection.set_local_selection(range.is_some(), cx);
        self.selected_lines = range;
        cx.notify();
    }

    /// Returns selected source without gutters, diff markers or annotation content.
    pub fn selected_text(&self, cx: &App) -> String {
        if self.selection.has_local_selection(cx)
            && let Some(selected) = self.selected_span()
        {
            return match selected {
                SelectedLines::Side { file, side, lines } => {
                    self.files[file].text_for_lines(side, lines.start, lines.end - 1)
                }
                SelectedLines::Patch { file, patch } => {
                    let file = &self.files[file];
                    let mut text = String::new();
                    for line in &file.patch_lines()[patch] {
                        // An unchanged line reads the same on both sides.
                        let (side, ix) = match line.line(DiffSide::Modified) {
                            Some(ix) => (DiffSide::Modified, ix),
                            None => (
                                DiffSide::Original,
                                line.line(DiffSide::Original).unwrap_or(0),
                            ),
                        };
                        // A side's unterminated final line can precede the
                        // other side's lines in patch order.
                        if !text.is_empty() && !text.ends_with('\n') {
                            text.push('\n');
                        }
                        text.push_str(&file.source(side)[file.lines(side)[ix].source()]);
                    }
                    text
                }
            };
        }
        let Some((file, side, range)) =
            super::selection::selected_source_range(&self.selection, cx)
        else {
            return String::new();
        };
        self.files
            .get(file)
            .and_then(|file| file.source(side).get(range))
            .unwrap_or("")
            .to_owned()
    }

    /// Reveals and scrolls to a source line, expanding its file and hidden
    /// context if needed.
    pub fn scroll_to_line(&mut self, position: DiffLinePosition, cx: &mut Context<Self>) {
        if self.line_index(&position).is_none() {
            return;
        }
        if self.collapsed.remove(position.path().as_str()) {
            self.rebuild_at_anchor();
        }
        if self.expand_line(&position).is_some() {
            self.reveal_line(&position);
            cx.notify();
        }
    }

    /// Scrolls to the header of the file at `path`, a [`DiffFile::path`].
    /// The modified cursor moves to the file's first line, so change
    /// navigation goes on from there.
    pub fn scroll_to_file(&mut self, path: &str, cx: &mut Context<Self>) {
        let Some((file, item_ix)) = self
            .file_ix(path)
            .and_then(|file| Some((file, self.header_rows.get(file).copied()?)))
        else {
            return;
        };
        self.list.scroll_to(ListOffset {
            item_ix,
            offset_in_item: px(0.),
        });
        if self.files[file].lines_count(DiffSide::Modified) > 0 {
            self.cursors[DiffSide::Modified as usize] = Some(Caret {
                file,
                side: DiffSide::Modified,
                line: 0,
                column: 0,
            });
        }
        cx.notify();
    }

    /// Where the modified side of the first file is: the selected text on
    /// it, or else its selected lines, or else its cursor, at line 1 without
    /// one, as an editor's position; and its first line in view, or with
    /// unchanged regions folded, that of the run of lines in view that meets
    /// the selection, as `visibleRanges` with a fold has a range each side.
    pub fn reveal_position(&self, cx: &App) -> Option<DiffRevealPosition> {
        let document = self.files.first()?;
        let lines = document.lines(DiffSide::Modified);
        let at = |ix: usize, offset: usize| DiffTextPosition {
            line: lines[ix].line_number(),
            offset: offset.min(lines[ix].text().len()),
        };
        let line_at = |offset: usize| {
            lines
                .partition_point(|line| line.source().end <= offset)
                .min(lines.len().saturating_sub(1))
        };
        let text = super::selection::selected_source_range(&self.selection, cx)
            .filter(|(file, side, _)| *file == 0 && *side == DiffSide::Modified)
            .filter(|_| !lines.is_empty())
            .map(|(_, _, range)| {
                let (start, end) = (line_at(range.start), line_at(range.end));
                (
                    at(start, range.start - lines[start].source().start),
                    at(end, range.end - lines[end].source().start),
                )
            });
        let selected_lines = || {
            let range = self.selected_lines.as_ref()?;
            let modified = range.is_single_side() && range.side() == DiffSide::Modified;
            if !modified || range.path() != document.path() {
                return None;
            }
            let start = document.line_index(DiffSide::Modified, range.start().min(range.end()))?;
            let end = document.line_index(DiffSide::Modified, range.start().max(range.end()))?;
            // Whole lines, as a click on line numbers selects them.
            let end = match lines.get(end + 1) {
                Some(_) => at(end + 1, 0),
                None => at(end, usize::MAX),
            };
            Some((at(start, 0), end))
        };
        let cursor = || {
            let caret = self.cursor(DiffSide::Modified).filter(|caret| caret.file == 0)?;
            let offset = display_offset(lines.get(caret.line)?.display(), caret.column);
            let position = at(caret.line, lines[caret.line].source_offset(offset));
            Some((position, position))
        };
        let start = DiffTextPosition { line: 1, offset: 0 };
        let selection = text
            .or_else(selected_lines)
            .or_else(cursor)
            .unwrap_or((start, start));
        let runs = self.visible_line_runs();
        let first_visible_line = runs
            .iter()
            .find(|(first, last)| *first <= selection.1.line && selection.0.line <= *last)
            .or(runs.first())
            .map_or(selection.0.line, |(first, _)| *first);
        Some(DiffRevealPosition {
            selection,
            first_visible_line,
        })
    }

    /// The runs of modified lines of the first file in the viewport, one-based
    /// and inclusive, split where a fold hides lines.
    fn visible_line_runs(&self) -> Vec<(usize, usize)> {
        let Some(document) = self.files.first() else {
            return Vec::new();
        };
        let top = self.list.logical_scroll_top();
        let mut runs: Vec<(usize, usize)> = Vec::new();
        let mut split = true;
        let mut remaining = self.viewport.height.max(px(1.)) + top.offset_in_item;
        let mut ix = top.item_ix;
        while ix < self.rows.len() && remaining > px(0.) {
            match &self.rows[ix] {
                DisplayRow::Code {
                    file: 0,
                    modified: Some(line),
                    ..
                } => {
                    let line = document.line_number(DiffSide::Modified, *line);
                    match runs.last_mut().filter(|_| !split) {
                        Some(run) => run.1 = line,
                        None => runs.push((line, line)),
                    }
                    split = false;
                }
                DisplayRow::Fold { .. } => split = true,
                _ => {}
            }
            remaining -= self.row_height_at(ix);
            ix += 1;
        }
        runs
    }

    /// Whether there is a change to go to; VS Code's `hasChanges`, which
    /// enables its previous / next change buttons.
    pub fn has_changes(&self) -> bool {
        !self.changes.is_empty()
    }

    /// Goes to the next change, or the previous one, from the modified
    /// side's cursor, wrapping around; VS Code's `goToDiff`. The cursor moves
    /// to the change's first line, and the change is centered.
    pub fn go_to_change(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(change) = self.change_from_cursor(forward) {
            self.go_to(change);
            cx.notify();
        }
    }

    /// Goes to the first change, as VS Code's `revealFirstDiff` does when a
    /// diff first shows; nothing happens without changes.
    pub fn go_to_first_change(&mut self, cx: &mut Context<Self>) {
        if self.has_changes() {
            self.go_to(0);
            cx.notify();
        }
    }

    /// The change `goToDiff` picks. Its base is the modified cursor's line,
    /// line 1 of the first file without one, as a fresh editor's position.
    fn change_from_cursor(&self, forward: bool) -> Option<usize> {
        let changes = &self.changes;
        if changes.is_empty() {
            return None;
        }
        let (file, line) = self
            .cursor(DiffSide::Modified)
            .and_then(|caret| {
                let line = self.files.get(caret.file)?.lines(DiffSide::Modified).get(caret.line)?;
                Some((caret.file, line.line_number()))
            })
            .unwrap_or((0, 1));
        let key = |change: &ChangeBlock| (change.file, change.line);
        if forward {
            // `getLineCount() === lineNumber` goes back to the first change.
            let next = if line == line_count(&self.files[file]) {
                changes.iter().position(|change| change.file > file)
            } else {
                changes.iter().position(|change| key(change) > (file, line))
            };
            Some(next.unwrap_or(0))
        } else {
            Some(
                changes
                    .iter()
                    .rposition(|change| key(change) < (file, line))
                    .unwrap_or(changes.len() - 1),
            )
        }
    }

    /// Puts the modified cursor at the first line of `change`, at column 1,
    /// and centers the change; VS Code's `_goTo`.
    fn go_to(&mut self, change: usize) {
        let ChangeBlock { file, line, .. } = self.changes[change].clone();
        let lines = self.files[file].lines(DiffSide::Modified);
        // A deletion at the end starts past the last line, which a cursor
        // clamps to, as an editor's position does.
        let ix = lines.partition_point(|source| source.line_number() < line);
        if let Some(ix) = ix.min(lines.len()).checked_sub(usize::from(ix == lines.len())) {
            self.cursors[DiffSide::Modified as usize] = Some(Caret {
                file,
                side: DiffSide::Modified,
                line: ix,
                column: 0,
            });
            self.cursor_side = DiffSide::Modified;
        }
        if self.collapsed.remove(self.files[file].path().as_str()) {
            self.rebuild_at_anchor();
        }
        if !self.reveal_change(change) {
            self.pending_reveal = Some(change);
        }
    }

    /// Scrolls `change` to the middle of the viewport, or its first row to
    /// the top when it is taller; VS Code's `revealRangeInCenter`. Returns
    /// `false` while the viewport has no height to center in.
    fn reveal_change(&mut self, change: usize) -> bool {
        let viewport = self.viewport.height;
        let Some(rows) = self.changes.get(change).and_then(|change| self.change_rows(change)) else {
            return true;
        };
        if viewport <= px(0.) {
            return false;
        }
        let height = rows.clone().map(|row| self.row_height_at(row)).fold(px(0.), |a, b| a + b);
        let top = if height > viewport {
            ListOffset {
                item_ix: rows.start,
                offset_in_item: px(0.),
            }
        } else {
            self.offset_above(rows.start, (viewport - height) / 2.)
        };
        self.list.scroll_to(top);
        true
    }

    /// The rows showing a change: from its first to its last line on either side.
    fn change_rows(&self, change: &ChangeBlock) -> Option<Range<usize>> {
        let file = &self.files[change.file];
        let rows = self.file_rows.get(change.file)?;
        let shown = file.pairs()[change.pairs.clone()].iter().flat_map(|pair| {
            [
                pair.original().and_then(|ix| rows.original.get(ix).copied().flatten()),
                pair.modified().and_then(|ix| rows.modified.get(ix).copied().flatten()),
            ]
        });
        let (first, last) = shown.flatten().fold((usize::MAX, 0), |(first, last), row| {
            (first.min(row), last.max(row))
        });
        (first <= last).then(|| first..last + 1)
    }

    /// The scroll position that leaves `distance` above row `ix`, stopping at
    /// the top of the list: the walk up covers one viewport of rows at most.
    fn offset_above(&self, ix: usize, distance: Pixels) -> ListOffset {
        let mut remaining = distance;
        let mut item_ix = ix;
        while item_ix > 0 && remaining > px(0.) {
            let height = self.row_height_at(item_ix - 1);
            item_ix -= 1;
            if height > remaining {
                return ListOffset {
                    item_ix,
                    offset_in_item: height - remaining,
                };
            }
            remaining -= height;
        }
        ListOffset {
            item_ix,
            offset_in_item: px(0.),
        }
    }

    /// A row's measured height, or the code-row height for one not measured.
    fn row_height_at(&self, ix: usize) -> Pixels {
        self.list
            .bounds_for_item(ix)
            .map(|bounds| bounds.size.height)
            .or(self.row_height)
            .unwrap_or(px(20.))
    }

    /// Reveals part or all of a collapsed unchanged range.
    pub(crate) fn expand_fold(
        &mut self,
        file: usize,
        pairs: Range<usize>,
        expansion: FoldExpansion,
        cx: &mut Context<Self>,
    ) {
        let lines = self.expansion_lines;
        let revealed = match expansion {
            FoldExpansion::All => pairs,
            FoldExpansion::Up => pairs.end.saturating_sub(lines).max(pairs.start)..pairs.end,
            FoldExpansion::Down => pairs.start..(pairs.start + lines).min(pairs.end),
        };
        if let Some(expanded) = self.expanded.get_mut(file) {
            expanded.push(revealed);
            self.rebuild_at_anchor();
            cx.notify();
        }
    }

    /// Resolves a conflict from its heading and reports the user's change.
    pub(crate) fn choose_conflict(
        &mut self,
        file: usize,
        ix: usize,
        resolution: Option<DiffConflictResolution>,
        cx: &mut Context<Self>,
    ) {
        let path = self.files[file].path().clone();
        self.resolve_conflict(&path, ix, resolution, cx);
        cx.emit(DiffEvent::ConflictResolved(path, ix));
    }

    /// Toggles a file from its header and reports the user's change.
    pub(crate) fn toggle_file_collapsed(&mut self, file: usize, cx: &mut Context<Self>) {
        let path = self.files[file].path().clone();
        let collapsed = !self.collapsed.contains(&path);
        self.set_file_collapsed(&path, collapsed, cx);
        cx.emit(if collapsed {
            DiffEvent::FileCollapsed(path)
        } else {
            DiffEvent::FileExpanded(path)
        });
    }

    /// Starts a line-number selection gesture, extending the current anchor in
    /// the same file when `extend` is set.
    pub(crate) fn begin_line_selection(
        &mut self,
        position: DiffLinePosition,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.line_index(&position).is_none() {
            return;
        }
        let anchor = self
            .selection_anchor
            .clone()
            .filter(|anchor| extend && self.can_extend(anchor, &position))
            .unwrap_or_else(|| position.clone());
        TextSelection::clear(window, cx);
        window.focus(&self.focus, cx);
        self.selecting = true;
        cx.emit(DiffEvent::SelectionStarted(range_between(
            &anchor, &position,
        )));
        self.select_user_range(anchor, position, cx);
    }

    /// Extends an active line-number gesture to `position` in the same file.
    pub(crate) fn drag_line_selection(
        &mut self,
        position: DiffLinePosition,
        cx: &mut Context<Self>,
    ) {
        let Some(anchor) = self.selection_anchor.clone() else {
            return;
        };
        if !self.selecting
            || !self.can_extend(&anchor, &position)
            || self.selection_cursor.as_ref() == Some(&position)
            || self.line_index(&position).is_none()
        {
            return;
        }
        self.select_user_range(anchor, position, cx);
    }

    /// Whether a selection anchored at `anchor` may extend to `position`:
    /// within one file, and across sides only in Unified mode, whose rows
    /// follow patch order.
    fn can_extend(&self, anchor: &DiffLinePosition, position: &DiffLinePosition) -> bool {
        anchor.path() == position.path()
            && (anchor.side() == position.side() || self.effective_mode() == DiffMode::Unified)
    }

    /// Finishes an active line-number gesture.
    pub(crate) fn end_line_selection(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.selecting) {
            return;
        }
        self.move_cursor_to_selection_end();
        if let Some(range) = self.selected_lines.clone() {
            cx.emit(DiffEvent::SelectionEnded(range));
        }
    }

    /// Puts the cursor of the side a line selection ended on at the start of
    /// its last line, as selecting lines in an editor leaves its cursor there.
    fn move_cursor_to_selection_end(&mut self) {
        let Some(end) = self.selection_cursor.clone() else {
            return;
        };
        let (Some(file), Some(line)) = (self.file_ix(end.path()), self.line_index(&end)) else {
            return;
        };
        self.cursors[end.side() as usize] = Some(Caret {
            file,
            side: end.side(),
            line,
            column: 0,
        });
        self.cursor_side = end.side();
    }

    /// Selects one line, or extends to it, as a complete gesture.
    #[cfg(test)]
    pub(crate) fn click_line(
        &mut self,
        position: DiffLinePosition,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.begin_line_selection(position, extend, window, cx);
        self.end_line_selection(cx);
    }

    pub(crate) fn keyboard_select(
        &mut self,
        direction: isize,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((file, side)) = self.active_side(cx) else {
            return;
        };
        let count = self.files[file].lines_count(side);
        let ix = self
            .selection_cursor
            .as_ref()
            .filter(|position| {
                position.side() == side && self.file_ix(position.path()) == Some(file)
            })
            .and_then(|position| self.line_index(position))
            .map(|ix| ix.saturating_add_signed(direction).min(count - 1))
            .unwrap_or(0);
        let position = self.position(file, side, ix);
        let anchor = self
            .selection_anchor
            .clone()
            .filter(|anchor| extend && anchor.path() == position.path())
            .unwrap_or_else(|| position.clone());
        TextSelection::clear(window, cx);
        window.focus(&self.focus, cx);
        let range = self.select_user_range(anchor, position.clone(), cx);
        self.move_cursor_to_selection_end();
        cx.emit(DiffEvent::SelectionEnded(range));
        if let Some(row) = self.expand_line(&position) {
            self.list.scroll_to_reveal_item(row);
        }
    }

    pub(crate) fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((file, side)) = self.active_side(cx) else {
            return;
        };
        let count = self.files[file].lines_count(side);
        TextSelection::clear(window, cx);
        window.focus(&self.focus, cx);
        let range = self.select_user_range(
            self.position(file, side, 0),
            self.position(file, side, count - 1),
            cx,
        );
        cx.emit(DiffEvent::SelectionEnded(range));
    }

    /// The selected lines, resolved for membership tests.
    pub(crate) fn selected_span(&self) -> Option<SelectedLines> {
        let range = self.selected_lines.as_ref()?;
        let file = self.file_ix(range.path())?;
        if range.is_single_side() {
            let (start, end) = (
                range.start().min(range.end()),
                range.start().max(range.end()),
            );
            return Some(SelectedLines::Side {
                file,
                side: range.side(),
                lines: start..end + 1,
            });
        }
        let document = &self.files[file];
        let start = document.patch_ix(
            range.side(),
            document.line_index(range.side(), range.start())?,
        );
        let end = document.patch_ix(
            range.end_side(),
            document.line_index(range.end_side(), range.end())?,
        );
        Some(SelectedLines::Patch {
            file,
            patch: start.min(end)..start.max(end) + 1,
        })
    }

    /// Records the window that renders this state, for clearing its text selection.
    pub(crate) fn set_window(&mut self, window: WindowId) {
        self.window = Some(window);
    }

    /// Updates width and row-height measurement when fonts or layout change.
    /// Returns whether content width must be measured again.
    pub(crate) fn update_layout(&mut self, key: LayoutKey, row_height: Pixels) -> bool {
        if self.layout.as_ref() == Some(&key) {
            return false;
        }
        if self.layout.is_some() {
            self.list.remeasure();
        }
        self.layout = Some(key);
        self.row_height = Some(row_height);
        self.apply_row_height_hint();
        true
    }

    /// Re-measures rows whose annotations were added, removed or replaced.
    /// Visible rows are re-measured every frame, so content changes inside an
    /// annotation need no notification.
    pub(crate) fn sync_annotations(&mut self, annotations: &[DiffAnnotation]) {
        let current = annotations
            .iter()
            .map(|annotation| {
                (
                    annotation.position().cloned(),
                    annotation.path().clone(),
                    annotation.id().clone(),
                )
            })
            .collect::<HashSet<_>>();
        if current == self.annotations {
            return;
        }
        let rows = current
            .symmetric_difference(&self.annotations)
            .filter_map(|(position, path, _)| match position {
                Some(position) => self.source_row(position),
                None => self
                    .file_ix(path)
                    .and_then(|file| self.header_rows.get(file).copied()),
            })
            .collect::<Vec<_>>();
        for row in rows {
            self.list.remeasure_items(row..row + 1);
        }
        self.annotations = current;
    }

    pub(crate) fn position(&self, file: usize, side: DiffSide, ix: usize) -> DiffLinePosition {
        let document = &self.files[file];
        DiffLinePosition::new(
            document.path().clone(),
            side,
            document.line_number(side, ix),
        )
    }

    fn file_ix(&self, path: &str) -> Option<usize> {
        self.file_ixs.get(path).copied()
    }

    fn line_index(&self, position: &DiffLinePosition) -> Option<usize> {
        self.files[self.file_ix(position.path())?].line_index(position.side(), position.line())
    }

    /// Clips a range to supplied lines, normalizing a single-side range.
    fn clip_range(&self, range: &DiffLineRange) -> Option<DiffLineRange> {
        let file = &self.files[self.file_ix(range.path())?];
        let first_at_or_after = |side: DiffSide, line: usize| {
            let lines = file.lines(side);
            lines
                .get(lines.partition_point(|source| source.line_number() < line))
                .map(|source| source.line_number())
        };
        let last_at_or_before = |side: DiffSide, line: usize| {
            let lines = file.lines(side);
            lines
                .partition_point(|source| source.line_number() <= line)
                .checked_sub(1)
                .map(|ix| lines[ix].line_number())
        };
        if range.is_single_side() {
            let (start, end) = (
                range.start().min(range.end()),
                range.start().max(range.end()),
            );
            let start = first_at_or_after(range.side(), start)?;
            let end = last_at_or_before(range.side(), end)?;
            return (start <= end)
                .then(|| DiffLineRange::new(range.path().clone(), range.side(), start, end));
        }
        let start = first_at_or_after(range.side(), range.start())
            .or_else(|| last_at_or_before(range.side(), range.start()))?;
        let end = last_at_or_before(range.end_side(), range.end())
            .or_else(|| first_at_or_after(range.end_side(), range.end()))?;
        Some(
            DiffLineRange::new(range.path().clone(), range.side(), start, end)
                .with_end_side(range.end_side()),
        )
    }

    fn selection_is_local(&self, cx: &App) -> bool {
        let entity = Some(self.selection.entity_id());
        self.selection
            .snapshot(cx)
            .is_some_and(|snapshot| snapshot.anchor().entity_id() == entity)
    }

    /// The file and side that keyboard selection and Select All act on.
    fn active_side(&self, cx: &App) -> Option<(usize, DiffSide)> {
        let (file, side) = self
            .selection_cursor
            .as_ref()
            .and_then(|cursor| Some((self.file_ix(cursor.path())?, Some(cursor.side()))))
            .filter(|_| self.selected_lines.is_some())
            .or_else(|| {
                super::selection::selected_source_range(&self.selection, cx)
                    .map(|(file, side, _)| (file, Some(side)))
            })
            .or_else(|| {
                let top = self.list.logical_scroll_top().item_ix;
                self.rows.get(top).map(|row| (row.file(), None))
            })?;
        let document = self.files.get(file)?;
        let side = side.unwrap_or(if document.lines_count(DiffSide::Modified) > 0 {
            DiffSide::Modified
        } else {
            DiffSide::Original
        });
        (document.lines_count(side) > 0).then_some((file, side))
    }

    fn expand_line(&mut self, position: &DiffLinePosition) -> Option<usize> {
        let row = self.source_row(position)?;
        if let Some(DisplayRow::Fold { file, pairs }) = self.rows.get(row) {
            let (file, pairs) = (*file, pairs.clone());
            self.expanded[file].push(pairs);
            self.rebuild_at_anchor();
        }
        self.source_row(position)
    }

    /// Selects from `anchor` to `cursor` in one file and reports a change.
    fn select_user_range(
        &mut self,
        anchor: DiffLinePosition,
        cursor: DiffLinePosition,
        cx: &mut Context<Self>,
    ) -> DiffLineRange {
        let range = range_between(&anchor, &cursor);
        let changed = self.selected_lines.as_ref() != Some(&range);
        self.selected_lines = Some(range.clone());
        self.selection_anchor = Some(anchor);
        self.selection_cursor = Some(cursor);
        self.selection.set_local_selection(true, cx);
        if changed {
            cx.emit(DiffEvent::SelectionChanged(Some(range.clone())));
        }
        cx.notify();
        range
    }

    /// The source line shown by a row, looking past headers within its file.
    fn row_position(&self, ix: usize) -> Option<DiffLinePosition> {
        let row = self.rows.get(ix)?;
        let file = row.file();
        let pair_position = |original: Option<usize>, modified: Option<usize>| {
            modified
                .map(|ix| self.position(file, DiffSide::Modified, ix))
                .or_else(|| original.map(|ix| self.position(file, DiffSide::Original, ix)))
        };
        match row {
            DisplayRow::Code {
                original, modified, ..
            } => pair_position(*original, *modified),
            DisplayRow::Fold { pairs, .. } => self.files[file]
                .pairs()
                .get(pairs.start)
                .and_then(|pair| pair_position(pair.original(), pair.modified())),
            DisplayRow::File(_)
            | DisplayRow::Notice(_)
            | DisplayRow::Hunk { .. }
            | DisplayRow::Conflict { .. } => self
                .rows
                .get(ix + 1)
                .filter(|next| next.file() == file)
                .and_then(|_| self.row_position(ix + 1)),
        }
    }

    pub(crate) fn source_row(&self, position: &DiffLinePosition) -> Option<usize> {
        let rows = self.file_rows.get(self.file_ix(position.path())?)?;
        let rows = match position.side() {
            DiffSide::Original => &rows.original,
            DiffSide::Modified => &rows.modified,
        };
        rows.get(self.line_index(position)?).copied().flatten()
    }

    fn reveal_line(&self, position: &DiffLinePosition) {
        if let Some(item_ix) = self.source_row(position) {
            self.list.scroll_to(ListOffset {
                item_ix,
                offset_in_item: px(0.),
            });
        }
    }

    /// Rebuilds rows and restores the source line at the top of the viewport.
    fn rebuild_at_anchor(&mut self) {
        let anchor = self.row_position(self.list.logical_scroll_top().item_ix);
        self.rebuild(false);
        if let Some(anchor) = anchor {
            self.reveal_line(&anchor);
        }
    }

    /// Projects rows. Without `reset`, only the changed middle is spliced so
    /// measured heights of unchanged rows survive disclosure changes.
    fn rebuild(&mut self, reset: bool) {
        let rows = self.project_rows();
        self.file_rows = source_rows(&self.files, &rows);
        self.header_rows = rows
            .iter()
            .enumerate()
            .filter_map(|(ix, row)| matches!(row, DisplayRow::File(_)).then_some(ix))
            .collect();
        if reset {
            self.list.reset(rows.len());
        } else {
            let old = &self.rows;
            let prefix = old.iter().zip(&rows).take_while(|(a, b)| a == b).count();
            let suffix = old
                .iter()
                .rev()
                .zip(rows.iter().rev())
                .take(old.len().min(rows.len()) - prefix)
                .take_while(|(a, b)| a == b)
                .count();
            self.list
                .splice(prefix..old.len() - suffix, rows.len() - prefix - suffix);
        }
        self.rows = Rc::new(rows);
        self.apply_row_height_hint();
    }

    fn project_rows(&self) -> Vec<DisplayRow> {
        let mut rows = Vec::new();
        for (ix, file) in self.files.iter().enumerate() {
            rows.push(DisplayRow::File(ix));
            if self.collapsed.contains(file.path()) {
                continue;
            }
            if file.pairs().is_empty() {
                rows.push(DisplayRow::Notice(ix));
            } else if file.status() == DiffFileStatus::Unchanged {
                rows.extend((0..file.pairs().len()).map(|line| DisplayRow::Code {
                    file: ix,
                    original: None,
                    modified: Some(line),
                    changed: false,
                }));
            } else if file.status() == DiffFileStatus::Conflicted {
                let resolutions = (0..file.conflicts().len())
                    .map(|conflict| {
                        self.resolutions
                            .get(&(file.path().clone(), conflict))
                            .copied()
                    })
                    .collect::<Vec<_>>();
                let visible = visible_pairs(
                    file,
                    self.context_lines,
                    self.min_collapsed_lines,
                    &self.expanded[ix],
                );
                project_conflicts(&mut rows, ix, file, &visible, &resolutions);
            } else {
                project_file(
                    &mut rows,
                    ix,
                    file,
                    self.effective_mode(),
                    self.context_lines,
                    self.min_collapsed_lines,
                    &self.expanded[ix],
                );
            }
        }
        rows
    }

    /// Applies the row-height hint again once the list has laid out at a new
    /// width. Returns whether it did, so the frame must be laid out again.
    ///
    /// A list that lays out at a new width forgets every row height, hints
    /// included, which happens on its first layout too. The patch then
    /// measures only the rows rendered so far, and scrolling stops once the
    /// last of them reaches the bottom of the viewport. Call this after the
    /// list's prepaint, so the hint is back before the next wheel event.
    pub(crate) fn keep_row_height_hint(&mut self) -> bool {
        let width = self.list.viewport_bounds().size.width;
        if self.row_height.is_none() || self.hinted_width == Some(width) {
            return false;
        }
        self.hinted_width = Some(width);
        self.apply_row_height_hint();
        true
    }

    /// Gives unmeasured rows a code-row height so the scrollbar is sized for
    /// the whole patch before every row has been rendered.
    fn apply_row_height_hint(&self) {
        if let Some(height) = self.row_height {
            let _ = self.list.clone().with_uniform_item_height(height);
        }
    }

    /// Discards prepared emphasis after files or options change.
    fn reset_presentation(&mut self) {
        self.presentations = vec![None; self.files.len()];
        self.presentation_generation += 1;
        self.preparing = None;
        self._presentation = Task::ready(());
    }

    /// Prepares syntax and inline emphasis for files that lack it, one file at
    /// a time on the background executor, reusing highlighters per language.
    /// Starts on first render, so builders applied after `new` take effect.
    pub(crate) fn ensure_presentation(&mut self, cx: &mut Context<Self>) {
        let generation = self.presentation_generation;
        if self.preparing == Some(generation) {
            return;
        }
        let pending = self
            .presentations
            .iter()
            .enumerate()
            .filter(|(_, presentation)| presentation.is_none())
            .map(|(ix, _)| (ix, self.files[ix].clone()))
            .collect::<Vec<_>>();
        if pending.is_empty() {
            return;
        }
        let options = self.presentation_options;
        let custom = self.syntax_highlighter.clone();
        self.preparing = Some(generation);
        self._presentation = cx.spawn(async move |this, cx| {
            let mut highlighters = Some(SyntaxHighlighters::default());
            for (ix, file) in pending {
                let mut moved = highlighters.take();
                let custom = custom.clone();
                let (presentation, returned) = cx
                    .background_spawn(async move {
                        let presentation = FilePresentation::prepare(
                            &file,
                            options,
                            moved.get_or_insert_default(),
                            custom.as_ref(),
                        );
                        (presentation, moved)
                    })
                    .await;
                highlighters = returned;
                let current = this.update(cx, |state, cx| {
                    if state.presentation_generation != generation {
                        return false;
                    }
                    if let Some(slot) = state.presentations.get_mut(ix) {
                        *slot = Some(Arc::new(presentation));
                    }
                    cx.notify();
                    true
                });
                if !matches!(current, Ok(true)) {
                    return;
                }
            }
        });
    }
}

/// The range from `anchor` to `cursor`, normalized when both are on one side.
fn range_between(anchor: &DiffLinePosition, cursor: &DiffLinePosition) -> DiffLineRange {
    if anchor.side() == cursor.side() {
        DiffLineRange::new(
            cursor.path().clone(),
            cursor.side(),
            anchor.line().min(cursor.line()),
            anchor.line().max(cursor.line()),
        )
    } else {
        DiffLineRange::new(
            cursor.path().clone(),
            anchor.side(),
            anchor.line(),
            cursor.line(),
        )
        .with_end_side(cursor.side())
    }
}

/// Whether two highlighters are the same one.
fn same_highlighter(a: &Option<DiffSyntaxHighlighter>, b: &Option<DiffSyntaxHighlighter>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

fn file_ixs(files: &[DiffFile]) -> HashMap<SharedString, usize> {
    let mut ixs = HashMap::with_capacity(files.len());
    for (ix, file) in files.iter().enumerate() {
        ixs.entry(file.path().clone()).or_insert(ix);
    }
    ixs
}

/// Every source line maps to its code row or the disclosure hiding it; lines
/// of a collapsed file have no row. Disjoint folds visit each pair once, so
/// building the maps is linear.
fn source_rows(files: &[DiffFile], rows: &[DisplayRow]) -> Vec<FileRows> {
    let mut file_rows = files
        .iter()
        .map(|file| FileRows {
            original: vec![None; file.lines_count(DiffSide::Original)],
            modified: vec![None; file.lines_count(DiffSide::Modified)],
        })
        .collect::<Vec<_>>();
    for (row_ix, row) in rows.iter().enumerate() {
        let mut map = |file: usize, original: Option<usize>, modified: Option<usize>| {
            if let Some(line) = original {
                file_rows[file].original[line] = Some(row_ix);
            }
            if let Some(line) = modified {
                file_rows[file].modified[line] = Some(row_ix);
            }
        };
        match row {
            DisplayRow::Code {
                file,
                original,
                modified,
                ..
            } => map(*file, *original, *modified),
            DisplayRow::Fold { file, pairs } => {
                for pair in &files[*file].pairs()[pairs.clone()] {
                    map(*file, pair.original(), pair.modified());
                }
            }
            DisplayRow::File(_)
            | DisplayRow::Notice(_)
            | DisplayRow::Hunk { .. }
            | DisplayRow::Conflict { .. } => {}
        }
    }
    file_rows
}

/// The byte offset in `display` of the visible column `column`.
fn display_offset(display: &str, column: u32) -> usize {
    let mut width = 0;
    for (offset, ch) in display.char_indices() {
        if width >= column {
            return offset;
        }
        width += unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0) as u32;
    }
    display.len()
}

/// Every change of every file, in file then line order.
fn change_blocks(files: &[DiffFile]) -> Vec<ChangeBlock> {
    let mut changes = Vec::new();
    for (file_ix, file) in files.iter().enumerate() {
        let pairs = file.pairs();
        let modified_line = |pair: &super::document::LinePair| {
            pair.modified()
                .map(|ix| file.line_number(DiffSide::Modified, ix))
        };
        let hunks = if file.hunks().is_empty() {
            vec![0..pairs.len()]
        } else {
            file.hunks().iter().map(|hunk| hunk.pairs()).collect()
        };
        for hunk in hunks {
            // The modified line before the current run.
            let mut before = None;
            let mut ix = hunk.start;
            while ix < hunk.end {
                if !pairs[ix].is_changed() {
                    before = modified_line(&pairs[ix]).or(before);
                    ix += 1;
                    continue;
                }
                let start = ix;
                while ix < hunk.end && pairs[ix].is_changed() {
                    ix += 1;
                }
                let run = &pairs[start..ix];
                let line = run
                    .iter()
                    .find_map(modified_line)
                    .or_else(|| pairs[ix..hunk.end].iter().find_map(modified_line))
                    .or(before.map(|line| line + 1))
                    .unwrap_or(1);
                before = run.iter().rev().find_map(modified_line).or(before);
                changes.push(ChangeBlock {
                    file: file_ix,
                    line,
                    pairs: start..ix,
                });
            }
        }
    }
    changes
}

/// The modified side's line count as an editor counts it: a final line
/// ending starts one more, empty line.
fn line_count(file: &DiffFile) -> usize {
    let lines = file.lines(DiffSide::Modified);
    match lines.last() {
        Some(last) => {
            last.line_number() + usize::from(file.source(DiffSide::Modified).ends_with('\n'))
        }
        None => 1,
    }
}

const SIDE_BIT: u64 = 1 << 40;
const OFFSET_MASK: u64 = SIDE_BIT - 1;

/// Packs a source offset into a selection key, ordered by file, side and offset.
pub(crate) fn encode_key(file: usize, side: DiffSide, offset: usize) -> u64 {
    ((file as u64) << 41)
        | if side == DiffSide::Modified {
            SIDE_BIT
        } else {
            0
        }
        | (offset as u64 & OFFSET_MASK)
}
pub(crate) fn decode_key(key: u64) -> (usize, DiffSide, usize) {
    (
        (key >> 41) as usize,
        if key & SIDE_BIT == 0 {
            DiffSide::Original
        } else {
            DiffSide::Modified
        },
        (key & OFFSET_MASK) as usize,
    )
}

/// The end of the hunk containing each pair; a fixture without hunks is one.
fn hunk_ends(document: &DiffFile) -> Vec<usize> {
    let pairs = document.pairs();
    let mut hunk_end = vec![pairs.len(); pairs.len()];
    for hunk in document.hunks() {
        hunk_end[hunk.pairs()].fill(hunk.pairs().end);
    }
    hunk_end
}

/// Which pairs show as code: changes with their context, expanded ranges,
/// and collapsed ranges shorter than `min_collapsed_lines`.
fn visible_pairs(
    document: &DiffFile,
    context: Option<usize>,
    min_collapsed_lines: usize,
    expanded: &[Range<usize>],
) -> Vec<bool> {
    let pairs = document.pairs();
    let hunks = document.hunks();
    let mut hunk_end = vec![pairs.len(); pairs.len()];
    let mut hunk_start = vec![0; pairs.len()];
    for hunk in hunks {
        hunk_start[hunk.pairs()].fill(hunk.pairs().start);
        hunk_end[hunk.pairs()].fill(hunk.pairs().end);
    }
    // Interval boundaries avoid repeatedly filling overlapping context windows.
    // Projection remains linear in source lines plus the number of disclosures.
    let mut boundaries = vec![0isize; pairs.len() + 1];
    if let Some(context) = context {
        let mut ix = 0;
        while ix < pairs.len() {
            if !pairs[ix].is_changed() {
                ix += 1;
                continue;
            }
            let start = ix;
            while ix < pairs.len() && ix < hunk_end[start] && pairs[ix].is_changed() {
                ix += 1;
            }
            boundaries[start.saturating_sub(context).max(hunk_start[start])] += 1;
            boundaries[ix.saturating_add(context).min(hunk_end[start])] -= 1;
        }
    } else {
        boundaries[0] += 1;
        boundaries[pairs.len()] -= 1;
    }
    for range in expanded {
        let start = range.start.min(pairs.len());
        let end = range.end.min(pairs.len());
        if start < end {
            boundaries[start] += 1;
            boundaries[end] -= 1;
        }
    }
    let mut active = 0;
    let mut visible = boundaries[..pairs.len()]
        .iter()
        .map(|boundary| {
            active += boundary;
            active > 0
        })
        .collect::<Vec<_>>();
    // A disclosure shorter than the threshold would hide almost nothing.
    let mut ix = 0;
    while ix < pairs.len() {
        if visible[ix] {
            ix += 1;
            continue;
        }
        let start = ix;
        while ix < pairs.len() && ix < hunk_end[start] && !visible[ix] {
            ix += 1;
        }
        if ix - start < min_collapsed_lines {
            visible[start..ix].fill(true);
        }
    }
    visible
}

fn project_file(
    rows: &mut Vec<DisplayRow>,
    file: usize,
    document: &DiffFile,
    mode: DiffMode,
    context: Option<usize>,
    min_collapsed_lines: usize,
    expanded: &[Range<usize>],
) {
    let pairs = document.pairs();
    let hunks = document.hunks();
    let hunk_end = hunk_ends(document);
    let visible = visible_pairs(document, context, min_collapsed_lines, expanded);
    let mut hunk_ix = 0;
    let mut ix = 0;
    while ix < pairs.len() {
        while let Some(hunk) = hunks.get(hunk_ix) {
            if hunk.pairs().start != ix {
                break;
            }
            rows.push(DisplayRow::Hunk {
                file,
                hunk: hunk_ix,
            });
            hunk_ix += 1;
        }
        if !visible[ix] {
            let start = ix;
            while ix < pairs.len() && ix < hunk_end[start] && !visible[ix] {
                ix += 1;
            }
            rows.push(DisplayRow::Fold {
                file,
                pairs: start..ix,
            });
        } else if mode == DiffMode::Unified && pairs[ix].is_changed() {
            let start = ix;
            while ix < pairs.len() && ix < hunk_end[start] && pairs[ix].is_changed() {
                ix += 1;
            }
            for pair in &pairs[start..ix] {
                if let Some(original) = pair.original() {
                    rows.push(DisplayRow::Code {
                        file,
                        original: Some(original),
                        modified: None,
                        changed: true,
                    });
                }
            }
            for pair in &pairs[start..ix] {
                if let Some(modified) = pair.modified() {
                    rows.push(DisplayRow::Code {
                        file,
                        original: None,
                        modified: Some(modified),
                        changed: true,
                    });
                }
            }
        } else {
            let pair = pairs[ix];
            rows.push(DisplayRow::Code {
                file,
                original: pair.original(),
                modified: pair.modified(),
                changed: pair.is_changed(),
            });
            ix += 1;
        }
    }
}

/// Projects a conflicted working file: shared lines fold like context, and
/// each conflict shows its parts, or only the kept lines once resolved.
fn project_conflicts(
    rows: &mut Vec<DisplayRow>,
    file: usize,
    document: &DiffFile,
    visible: &[bool],
    resolutions: &[Option<DiffConflictResolution>],
) {
    // Each line of a conflicted file is its own pair.
    let code = |line: usize, changed: bool| DisplayRow::Code {
        file,
        original: None,
        modified: Some(line),
        changed,
    };
    let conflicts = document.conflicts();
    let mut next = 0;
    let mut ix = 0;
    while ix < visible.len() {
        if let Some(conflict) = conflicts.get(next)
            && conflict.source_lines().start == ix
        {
            match resolutions[next] {
                None => {
                    for part in [
                        ConflictPart::Current,
                        ConflictPart::Base,
                        ConflictPart::Incoming,
                    ] {
                        if let Some(lines) = conflict.part(part) {
                            rows.push(DisplayRow::Conflict {
                                file,
                                conflict: next,
                                part,
                            });
                            rows.extend(lines.map(|line| code(line, true)));
                        }
                    }
                }
                Some(resolution) => {
                    rows.push(DisplayRow::Conflict {
                        file,
                        conflict: next,
                        part: ConflictPart::Current,
                    });
                    for lines in conflict.kept(resolution) {
                        rows.extend(lines.map(|line| code(line, false)));
                    }
                }
            }
            ix = conflict.source_lines().end;
            next += 1;
            continue;
        }
        if visible[ix] {
            rows.push(code(ix, false));
            ix += 1;
            continue;
        }
        let start = ix;
        while ix < visible.len() && !visible[ix] {
            ix += 1;
        }
        rows.push(DisplayRow::Fold {
            file,
            pairs: start..ix,
        });
    }
}
