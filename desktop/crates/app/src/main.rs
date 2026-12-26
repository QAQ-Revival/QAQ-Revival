#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod native;
mod route;
mod services;
mod shell;
mod start;
mod window;

fn main() {
    start::choose_data_folder();
    // The program is its own helper for several things. Those processes must not get any further.
    if let Some(code) = qaqr_site_browser::run_if_requested().or_else(qaqr_core::helpers::run_if_requested) {
        std::process::exit(code);
    }
    let started = start::begin();
    // GPUI starts DirectWrite and D3D on this thread before the callback. The games can be
    // configured in the meantime, but must be ready before the session asks for its first list.
    let preparing = std::thread::Builder::new().name("prepare".into()).spawn(services::prepare);
    gpui_kit::application().with_assets(qaqr_ui::Assets).run(move |cx| {
        gpui_kit::init(cx);
        match preparing {
            Ok(thread) => {
                if let Err(panic) = thread.join() {
                    std::panic::resume_unwind(panic);
                }
            }
            Err(_) => services::prepare(),
        }
        qaqr_ui::init(cx);
        qaqr_ui_downloads::market::init(cx);
        window::open(started, cx);
    });
}
