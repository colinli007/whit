use std::path::PathBuf;

use whit::{AppAssets, RecentFolders, ScmState, SettingsStore, Workbench, git_editor, init};

fn main() {
    env_logger::init();
    // Run by git as its commit message editor: no window, only the wait.
    git_editor::exit_if_run_by_git();
    let initial_folder = std::env::args_os().nth(1).map(PathBuf::from);

    gpui_kit::application()
        .with_assets(AppAssets)
        .run(move |cx| {
            init(cx);
            cx.set_global(SettingsStore::load());
            SettingsStore::watch(cx);
            cx.set_global(RecentFolders::load());
            cx.set_global(ScmState::load());
            // Once the last window is gone there is nothing left to use.
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            if let Err(error) = Workbench::open_window(initial_folder, cx) {
                log::error!("failed to open window: {error:#}");
                cx.quit();
            }
            cx.activate(true);
        });
}
