use std::path::PathBuf;

use whit::{
    AppAssets, RecentFolders, ScmState, SessionStore, SettingsStore, git_editor, init,
    install_app_handlers, open_urls, reopen, restore_or_open,
};

fn main() {
    env_logger::init();
    // Run by git as its commit message editor: no window, only the wait.
    git_editor::exit_if_run_by_git();
    let initial_folder = std::env::args_os().nth(1).map(PathBuf::from);

    let app = gpui_kit::application().with_assets(AppAssets);
    app.on_reopen(reopen);
    // `whit://` links and the files of `open -a Whit <file>`: macOS hands
    // them over outside the app's context, as early as before the first
    // window, so they go through a channel to a task that opens them, as Zed's
    // `OpenListener` does (`crates/zed/src/zed/open_listener.rs`).
    let (links, opened) = async_channel::unbounded::<String>();
    app.on_open_urls(move |urls| {
        for url in urls {
            if links.try_send(url).is_err() {
                log::warn!("a link came after the app stopped taking them");
            }
        }
    });
    app.run(move |cx| {
            init(cx);
            cx.set_global(SettingsStore::load());
            SettingsStore::watch(cx);
            cx.set_global(RecentFolders::load());
            cx.set_global(ScmState::load());
            cx.set_global(SessionStore::load());
            install_app_handlers(cx);

            let restored = restore_or_open(initial_folder, cx);
            open_urls(opened, restored, cx);
            cx.activate(true);
        });
}
