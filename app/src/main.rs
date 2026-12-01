//! Inkreel: a fast desktop manga reader that stays compatible with Mihon.

mod app;
mod app_update;
mod autopilot;
mod books;
mod covers;
mod downloads;
mod fx;
mod mode;
mod pages;
mod runner_handle;
mod screens;
mod ui;
mod update;

fn main() -> iced::Result {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "inkreel=info,inkreel_runner=info,warn".into()),
        )
        .init();

    iced::application(app::App::new, app::App::update, app::App::view)
        .title(app::App::title)
        .subscription(app::App::subscription)
        .theme(app::App::theme)
        .window_size((1280.0, 820.0))
        .exit_on_close_request(false)
        .run()
}
