//! VS Code's own icons, the codicons: every icon Whit draws is the one VS
//! Code draws in the same place. The SVGs in `assets/codicons/icons` are
//! copied unmodified from the `@vscode/codicons` package; add one there to use
//! it here.
//!
//! Whit's own views name their codicon with [`Codicon`], picked by place as
//! VS Code picks it: the same Lucide refresh arrows were `refresh` on the
//! source control title and `sync` on the sync button. The component
//! library's views draw Lucide icons by name, so [`for_component_icon`] swaps
//! those for codicons when they load, as a VS Code product icon theme swaps
//! glyphs under the icon ids.
use gpui_kit::{SharedString, assets::IconNamed};

/// The SVGs, served at `codicons/<name>.svg`.
#[derive(rust_embed::RustEmbed)]
#[folder = "assets/codicons/icons"]
#[prefix = "codicons/"]
pub(crate) struct CodiconAssets;

/// A codicon, named as VS Code names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Codicon {
    /// Who wrote a commit, in the blame hover.
    Account,
    Add,
    ArrowDown,
    ArrowUp,
    /// 「仅在打开的编辑器中搜索」.
    Book,
    CaseSensitive,
    Check,
    ChevronDown,
    ChevronRight,
    ClearAll,
    Close,
    Cloud,
    CloudUpload,
    CollapseAll,
    /// The blame hover's copy of the hash.
    Copy,
    DebugDisconnect,
    /// The commit tab, VS Code's multi-diff editor.
    DiffMultiple,
    Discard,
    Ellipsis,
    /// 「使用“排除设置”与“忽略文件”」.
    Exclude,
    ExpandAll,
    Files,
    Filter,
    FolderOpened,
    Gear,
    GitBranch,
    /// The status bar's branch while the 「更改」 group has files.
    GitBranchChanges,
    /// … while a merge or rebase is in progress.
    GitBranchConflicts,
    /// … while the 「暂存的更改」 group has files.
    GitBranchStagedChanges,
    /// Blame's commit, in the status bar and the hover.
    GitCommit,
    GoToFile,
    /// When a commit was made, in the blame hover.
    History,
    /// 「以列表形式查看」.
    ListFlat,
    /// 「以树形式查看」.
    ListTree,
    /// The status bar's branch while a checkout runs, spinning.
    Loading,
    /// A diff's「切换折叠未更改的区域」.
    Map,
    /// The explorer's 「新建文件...」.
    NewFile,
    /// The explorer's 「新建文件夹...」.
    NewFolder,
    /// A sticky tab's 「取消固定」.
    Pinned,
    /// A sticky tab's 「取消固定」 while its file has unsaved edits.
    PinnedDirty,
    PreserveCase,
    /// An SVG's「以图像预览形式重新打开」.
    Preview,
    Refresh,
    Regex,
    Remove,
    Replace,
    ReplaceAll,
    /// The activity bar's search.
    SearchLarge,
    /// 「取消搜索」.
    SearchStop,
    /// The settings editor's tab.
    Settings,
    /// The activity bar's Manage.
    SettingsGear,
    SourceControl,
    /// Two panes side by side.
    SplitHorizontal,
    /// Two panes one above the other.
    SplitVertical,
    Sync,
    Tag,
    Warning,
    /// A diff's「显示前导/尾随空格差异」.
    Whitespace,
    WholeWord,
    /// 「打开最近的文件」: a folder open in another window.
    Window,
    /// … and in this one.
    WindowActive,
}

impl Codicon {
    fn name(self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Add => "add",
            Self::ArrowDown => "arrow-down",
            Self::ArrowUp => "arrow-up",
            Self::Book => "book",
            Self::CaseSensitive => "case-sensitive",
            Self::Check => "check",
            Self::ChevronDown => "chevron-down",
            Self::ChevronRight => "chevron-right",
            Self::ClearAll => "clear-all",
            Self::Close => "close",
            Self::Cloud => "cloud",
            Self::CloudUpload => "cloud-upload",
            Self::CollapseAll => "collapse-all",
            Self::Copy => "copy",
            Self::DebugDisconnect => "debug-disconnect",
            Self::DiffMultiple => "diff-multiple",
            Self::Discard => "discard",
            Self::Ellipsis => "ellipsis",
            Self::Exclude => "exclude",
            Self::ExpandAll => "expand-all",
            Self::Files => "files",
            Self::Filter => "filter",
            Self::FolderOpened => "folder-opened",
            Self::Gear => "gear",
            Self::GitBranch => "git-branch",
            Self::GitBranchChanges => "git-branch-changes",
            Self::GitBranchConflicts => "git-branch-conflicts",
            Self::GitBranchStagedChanges => "git-branch-staged-changes",
            Self::GitCommit => "git-commit",
            Self::GoToFile => "go-to-file",
            Self::History => "history",
            Self::ListFlat => "list-flat",
            Self::ListTree => "list-tree",
            Self::Loading => "loading",
            Self::Map => "map",
            Self::NewFile => "new-file",
            Self::NewFolder => "new-folder",
            Self::Pinned => "pinned",
            Self::PinnedDirty => "pinned-dirty",
            Self::PreserveCase => "preserve-case",
            Self::Preview => "preview",
            Self::Refresh => "refresh",
            Self::Regex => "regex",
            Self::Remove => "remove",
            Self::Replace => "replace",
            Self::ReplaceAll => "replace-all",
            Self::SearchLarge => "search-large",
            Self::SearchStop => "search-stop",
            Self::Settings => "settings",
            Self::SettingsGear => "settings-gear",
            Self::SourceControl => "source-control",
            Self::SplitHorizontal => "split-horizontal",
            Self::SplitVertical => "split-vertical",
            Self::Sync => "sync",
            Self::Tag => "tag",
            Self::Warning => "warning",
            Self::Whitespace => "whitespace",
            Self::WholeWord => "whole-word",
            Self::Window => "window",
            Self::WindowActive => "window-active",
        }
    }
}

impl IconNamed for Codicon {
    fn path(self) -> SharedString {
        codicon_path(self.name()).into()
    }
}

fn codicon_path(name: &str) -> String {
    format!("codicons/{name}.svg")
}

/// The component library's Lucide icons that show in Whit, by file name,
/// with the codicon VS Code draws for the same thing: menu check marks and
/// submenu arrows, notification severities and close buttons, the diff's
/// unchanged lines, spinners and the editor's find widget.
const COMPONENT_ICONS: &[(&str, &str)] = &[
    ("arrow-down", "arrow-down"),
    ("arrow-up", "arrow-up"),
    ("case-sensitive", "case-sensitive"),
    ("check", "check"),
    ("chevron-down", "chevron-down"),
    ("chevron-left", "chevron-left"),
    ("chevron-right", "chevron-right"),
    ("chevron-up", "chevron-up"),
    ("chevrons-up-down", "unfold"),
    ("circle-check", "pass"),
    ("circle-x", "error"),
    ("close", "close"),
    ("copy", "copy"),
    ("ellipsis", "ellipsis"),
    ("external-link", "link-external"),
    ("info", "info"),
    ("loader", "loading"),
    ("minus", "remove"),
    ("plus", "add"),
    ("replace", "replace"),
    ("search", "search"),
    ("triangle-alert", "warning"),
];

/// The codicon to load in place of the component library's icon at `path`
/// (`icons/<name>.svg`), if VS Code draws one there.
pub(crate) fn for_component_icon(path: &str) -> Option<String> {
    let name = path.strip_prefix("icons/")?.strip_suffix(".svg")?;
    COMPONENT_ICONS
        .iter()
        .find(|(lucide, _)| *lucide == name)
        .map(|(_, codicon)| codicon_path(codicon))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn every_codicon_is_bundled() {
        use Codicon::*;
        let named = [
            Account,
            Add,
            ArrowDown,
            ArrowUp,
            Book,
            CaseSensitive,
            Check,
            ChevronDown,
            ChevronRight,
            ClearAll,
            Close,
            Cloud,
            CloudUpload,
            CollapseAll,
            Copy,
            DebugDisconnect,
            DiffMultiple,
            Discard,
            Ellipsis,
            Exclude,
            ExpandAll,
            Files,
            Filter,
            FolderOpened,
            Gear,
            GitBranch,
            GitBranchChanges,
            GitBranchConflicts,
            GitBranchStagedChanges,
            GitCommit,
            GoToFile,
            History,
            ListFlat,
            ListTree,
            Loading,
            Map,
            Pinned,
            PinnedDirty,
            PreserveCase,
            Preview,
            Refresh,
            Regex,
            Remove,
            Replace,
            ReplaceAll,
            SearchLarge,
            SearchStop,
            Settings,
            SettingsGear,
            SourceControl,
            SplitHorizontal,
            SplitVertical,
            Sync,
            Tag,
            Warning,
            Whitespace,
            WholeWord,
            Window,
            WindowActive,
        ];
        let paths = named.into_iter().map(|icon| icon.path().to_string()).chain(
            COMPONENT_ICONS
                .iter()
                .map(|(_, codicon)| codicon_path(codicon)),
        );
        for path in paths {
            assert!(CodiconAssets::get(&path).is_some(), "{path} is not bundled");
        }
    }

    #[test]
    fn component_icons_load_as_codicons() {
        assert_eq!(
            for_component_icon("icons/chevrons-up-down.svg").as_deref(),
            Some("codicons/unfold.svg")
        );
        assert_eq!(for_component_icon("icons/battery.svg"), None);
        assert_eq!(for_component_icon("file-icons/rust.svg"), None);
    }
}
