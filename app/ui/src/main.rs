mod api;
mod app;
mod capture;
mod handoff;
mod language;
mod library;
mod model;
mod onboarding;
mod quick_review;
mod setup;
mod shortcuts;
mod spectrum;
mod status_bar;
mod timeline;
mod transport;
mod workspace;

use app::App;
use leptos::prelude::*;
use status_bar::StatusBar;

fn main() {
    console_error_panic_hook::set_once();
    if status_bar::requested() {
        mount_to_body(StatusBar);
    } else {
        mount_to_body(App);
    }
}

#[cfg(test)]
mod test_view {
    use leptos::prelude::Owner;

    struct DeferredIo;

    impl any_spawner::CustomExecutor for DeferredIo {
        fn spawn(&self, _future: any_spawner::PinnedFuture<()>) {}
        fn spawn_local(&self, _future: any_spawner::PinnedLocalFuture<()>) {}
        fn poll_local(&self) {}
    }

    pub(super) fn owner() -> Owner {
        let _ = any_spawner::Executor::init_custom_executor(DeferredIo);
        Owner::new()
    }
}
