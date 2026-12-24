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
    services::prepare();
    gpui_kit::application().with_assets(qaqr_ui::Assets).run(|cx| {
        gpui_kit::init(cx);
        qaqr_ui::init(cx);
        qaqr_ui_downloads::market::init(cx);
        window::open(started, cx);
    });
}
