#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod route;
mod shell;
mod window;

fn main() {
    if let Some(code) = qaqr_core::helpers::run_if_requested() {
        std::process::exit(code);
    }
    gpui_kit::application().with_assets(qaqr_ui::Assets).run(|cx| {
        gpui_kit::init(cx);
        qaqr_ui::init(cx);
        window::open(cx);
    });
}
