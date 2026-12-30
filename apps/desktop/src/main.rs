//! Songbird for macOS, Windows and Linux.

// A Windows release has no console window behind it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
// An unoptimised build's unwind tables pass the 16 MB that Apple's linker can index compactly,
// so it says panics unwind a little slower there; release builds stay under it.
#![cfg_attr(debug_assertions, allow(linker_messages))]

use std::sync::Arc;

use songbird_desktop::core::media::{AudioInput, LiveKitMedia};
use songbird_desktop::core::platform::Desktop;
use songbird_desktop::core::{config, model};
use songbird_desktop::design::assets::Assets;
use songbird_session::{CallMedia, Config, Core};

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
            runs: songbird_session::Runs::Computer,
            connect: true,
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

    let app = gpui_kit::application().with_assets(Assets);
    // The Dock icon pressed with the window closed or in the menu bar: it comes back.
    app.on_reopen(songbird_desktop::desktop::show_main_window);
    app.run(move |cx| {
        gpui_kit::init(cx);
        model::install(core, media, cx);
        songbird_desktop::lock::install(cx);
        songbird_desktop::calls::install(cx);
        songbird_desktop::desktop::install(cx);
        songbird_desktop::prefs::install(cx);
        songbird_desktop::chat::install(cx);

        // Where it was left, or 1200 by 832 in the middle of the screen.
        let Some(window) = songbird_desktop::desktop::open_main_window(cx) else {
            eprintln!("Songbird couldn't open its window");
            cx.quit();
            return;
        };
        #[cfg(feature = "dev-tls")]
        songbird_desktop::dev::install(window, cx);
        #[cfg(not(feature = "dev-tls"))]
        let _ = window;
        cx.activate(true);
    });
}
