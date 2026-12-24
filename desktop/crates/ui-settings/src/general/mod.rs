//! The pages that apply to every game.

mod about;
mod appearance;
mod basics;
mod capabilities;
mod logs;
mod maintenance;
mod overlay;
mod persist;

use qaqr_ui::prelude::*;

use crate::registry::PageDef;

pub fn pages() -> Vec<PageDef> {
    vec![
        PageDef::program("general", |_, cx| cx.new(|_| basics::BasicsPage::default()).into())
            .finds("", basics::BasicsPage::FINDS),
        PageDef::program("appearance", |_, cx| cx.new(|_| appearance::AppearancePage::new()).into())
            .finds("", appearance::AppearancePage::FINDS),
        PageDef::program("shortcuts", |_, cx| cx.new(|_| overlay::OverlayPage::default()).into())
            .finds("", overlay::OverlayPage::FINDS),
        PageDef::program("persist", |window, cx| cx.new(|cx| persist::PersistPage::new(window, cx)).into())
            .finds("", persist::PersistPage::FINDS),
        PageDef::program("capabilities", |_, cx| cx.new(|_| capabilities::CapabilitiesPage::default()).into()),
        PageDef::program("logs", |_, cx| cx.new(logs::LogsPage::new).into()).fill().finds("", logs::LogsPage::FINDS),
        PageDef::program("maintenance", |_, cx| cx.new(|_| maintenance::MaintenancePage::default()).into())
            .finds("", maintenance::MaintenancePage::FINDS),
        PageDef::program("about", |_, cx| cx.new(about::AboutPage::new).into()).finds("", about::AboutPage::FINDS),
    ]
}
