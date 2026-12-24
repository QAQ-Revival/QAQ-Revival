#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod shell;

use gpui_kit::*;

fn main() {
    if let Err(error) = Ok::<(), String>(()) {
        eprintln!("{error:#}");
    }
    gpui_kit::application().with_assets(qaqr_ui::Assets).run(|cx| {
        gpui_kit::init(cx);
        qaqr_ui::init(cx);
        shell::open(cx);
    });
}
