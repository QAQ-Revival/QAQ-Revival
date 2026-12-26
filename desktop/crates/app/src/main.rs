#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod native;
mod route;
mod services;
mod shell;
mod start;
mod window;

use qaqr_core::desktop::window_state::{self, WindowState};

fn prepare() -> (impl FnOnce(&mut gpui_kit::App) + Send, WindowState) {
    services::prepare();
    (qaqr_ui::prepare(), window_state::read((u32::MAX, u32::MAX)))
}

fn main() {
    start::choose_data_folder();
    // The program is its own helper for several things. Those processes must not get any further.
    if let Some(code) = qaqr_site_browser::run_if_requested().or_else(qaqr_core::helpers::run_if_requested) {
        std::process::exit(code);
    }
    let started = start::begin();
    // GPUI starts DirectWrite and D3D on this thread before the callback. The games can be
    // configured in the meantime, but must be ready before the session asks for its first list.
    let preparing = std::thread::Builder::new().name("prepare".into()).spawn(prepare);
    let application = gpui_kit::application().with_assets(qaqr_ui::Assets);
    // Resolve the first window's fonts while Windows connects the graphics device.
    // DirectWrite can do this on a worker and GPUI shares the result with text layout.
    let text = application.text_system();
    qaqr_core::task::detach("window-fonts", move || {
        use qaqr_ui::theme::{FONT, FONT_CJK, FONT_DISPLAY, FONT_MONO};
        text.prewarm_fonts(&["Consolas", FONT, FONT_CJK, FONT_DISPLAY, FONT_MONO].map(gpui_kit::font));
    });
    application.run(move |cx| {
        gpui_kit::init(cx);
        let (init_ui, saved) = match preparing {
            Ok(thread) => thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
            Err(_) => prepare(),
        };
        init_ui(cx);
        qaqr_ui_downloads::market::init(cx);
        window::open(started, saved, cx);
    });
}
