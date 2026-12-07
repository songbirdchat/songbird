//! Songbird for macOS, Windows and Linux.

// A Windows release has no console window behind it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::sync::Arc;

use gpui_kit::{
    AppContext as _, Bounds, TitlebarOptions, WindowBounds, WindowOptions, point, px, size,
};
use songbird_desktop::core::media::{AudioInput, LiveKitMedia};
use songbird_desktop::core::platform::Desktop;
use songbird_desktop::core::{config, model};
use songbird_desktop::design::assets::Assets;
use songbird_desktop::shell::root::Root;
use songbird_session::{CallMedia, Config, Core};

/// The main window's first size (NSH's).
const WINDOW: (f32, f32) = (1200., 832.);
/// The smallest the main window goes: one column.
const WINDOW_MIN: (f32, f32) = (380., 560.);

fn main() {
    // What a support ticket carries is collected from the start.
    songbird_session::install_app_log();
    let data_dir = config::data_dir();
    let media = Arc::new(LiveKitMedia::new(AudioInput::Microphone));
    let core = match Core::start(
        Arc::new(Desktop::new(data_dir.clone())),
        Config {
            data_dir,
            endpoint: config::endpoint(),
            media: Some(Arc::clone(&media) as Arc<dyn CallMedia>),
        },
    ) {
        Ok(core) => Arc::new(core),
        Err(e) => {
            eprintln!("Songbird couldn't start: {e}");
            std::process::exit(1);
        }
    };
    {
        // Quiet hours follow this computer's clock.
        let minutes = chrono::Local::now().offset().local_minus_utc() / 60;
        let told = Arc::clone(&core);
        drop(core.spawn(async move {
            if let Err(e) = told.set_utc_offset(minutes).await {
                log::debug!("the clock's offset: {e}");
            }
        }));
    }

    gpui_kit::application().with_assets(Assets).run(move |cx| {
        gpui_kit::init(cx);
        model::install(core, media, cx);
        songbird_desktop::lock::install(cx);
        songbird_desktop::calls::install(cx);
        songbird_desktop::desktop::install(cx);
        songbird_desktop::prefs::install(cx);

        let bounds = Bounds::centered(None, size(px(WINDOW.0), px(WINDOW.1)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(WINDOW_MIN.0), px(WINDOW_MIN.1))),
            titlebar: Some(TitlebarOptions {
                title: Some("Songbird".into()),
                // On macOS the panes float under the traffic lights (SH-6); Windows and
                // Linux keep their own title bar (D-0248: the platform's window chrome).
                appears_transparent: cfg!(target_os = "macos"),
                traffic_light_position: Some(point(px(12.), px(12.))),
            }),
            ..Default::default()
        };
        let opened = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Root::new(window, cx))
        });
        let window = match opened {
            Ok(window) => window,
            Err(e) => {
                eprintln!("Songbird couldn't open its window: {e}");
                cx.quit();
                return;
            }
        };
        #[cfg(feature = "dev-tls")]
        songbird_desktop::dev::install(window.0, cx);
        #[cfg(not(feature = "dev-tls"))]
        let _ = window;
        cx.activate(true);
    });
}
