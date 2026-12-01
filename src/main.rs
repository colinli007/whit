use std::path::PathBuf;

use whit::{
    AppAssets, RecentFolders, ScmState, SessionStore, SettingsStore, git_editor, init,
    install_app_handlers, reopen, restore_or_open,
};

fn main() {
    env_logger::init();
    // Run by git as its commit message editor: no window, only the wait.
    git_editor::exit_if_run_by_git();
    let initial_folder = std::env::args_os().nth(1).map(PathBuf::from);

    let app = gpui_kit::application().with_assets(AppAssets);
    app.on_reopen(reopen);
    app.run(move |cx| {
            init(cx);
            cx.set_global(SettingsStore::load());
            SettingsStore::watch(cx);
            cx.set_global(RecentFolders::load());
            cx.set_global(ScmState::load());
            cx.set_global(SessionStore::load());
            install_app_handlers(cx);

            restore_or_open(initial_folder, cx);
            cx.activate(true);
        });
}
