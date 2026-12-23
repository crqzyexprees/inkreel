//! Inkreel: a fast desktop manga reader that stays compatible with Mihon.

mod app;
mod app_update;
mod appearance;
mod autopilot;
mod books;
mod covers;
mod downloads;
mod fx;
mod library_search;
mod mode;
mod novel;
mod pages;
mod runner_handle;
mod screens;
mod ui;
mod update;

fn main() -> iced::Result {
    // `inkreel repack in.cbz out.cbz` / `inkreel restore in.cbz out.cbz`: no window.
    let args = std::env::args().collect::<Vec<_>>();
    if let Some(code) = books::repack::cli(&args).or_else(|| books::repack::cli_page_time(&args)) {
        std::process::exit(code);
    }
    // Before anything else (it may switch this process to X11 for embedded novels).
    if let Ok(profiles) = inkreel_core::Profiles::open(inkreel_core::DataDir::default_location()) {
        novel::startup(&profiles);
    }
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
        .font(ui::FONT_FILES[0])
        .font(ui::FONT_FILES[1])
        .font(ui::FONT_FILES[2])
        .window(window_settings())
        .window_size((1280.0, 820.0))
        .exit_on_close_request(false)
        .run()
}

/// The desktop entry's name (without `.desktop`) and AppStream id: Wayland desktops find the
/// window's icon and name through it. Must match `packaging/appimage/`.
pub const APP_ID: &str = "io.github.crqzyexprees.inkreel";

fn window_settings() -> iced::window::Settings {
    iced::window::Settings {
        // Used where the desktop file isn't (X11, XWayland, dev runs).
        icon: iced::window::icon::from_file_data(include_bytes!("../../assets/icons/inkreel-256.png"), None).ok(),
        #[cfg(target_os = "linux")]
        platform_specific: iced::window::settings::PlatformSpecific { application_id: APP_ID.into(), ..Default::default() },
        ..Default::default()
    }
}
