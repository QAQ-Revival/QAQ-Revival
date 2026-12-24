//! The cursor, the mouse and the window of Arknights.

use qaqr_core::api::arknights::LaunchOption;
use qaqr_ui::prelude::*;

use super::{OptionRow, StartOption};
use crate::registry::{Head, SettingsPart, groups};

pub struct InputPage {
    mouse: [Entity<OptionRow>; 2],
    window: Entity<OptionRow>,
}

impl InputPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut row = |option| cx.new(|cx| OptionRow::new(option, window, cx));
        Self {
            mouse: [row(StartOption::Cursor), row(StartOption::Option(LaunchOption::Mouse))],
            window: row(StartOption::Option(LaunchOption::Window)),
        }
    }

    fn rows(&self) -> impl Iterator<Item = &Entity<OptionRow>> {
        self.mouse.iter().chain([&self.window])
    }
}

impl SettingsPart for InputPage {
    fn head(&mut self, head: Head, _: &mut Window, cx: &mut Context<Self>) -> Head {
        head.action(
            IconButton::new("refresh", Lucide::RefreshCw, t!("arknights.launchOption.refresh")).on_click(cx.listener(
                |page, _, _, cx| {
                    for row in page.rows() {
                        row.update(cx, |row, cx| row.show(true, cx));
                    }
                },
            )),
        )
    }

    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        for row in self.rows() {
            row.update(cx, |row, cx| row.show(shown, cx));
        }
    }
}

impl Render for InputPage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        groups()
            .child(SettingGroup::new(t!("arknights.cursor.title")).children(self.mouse.clone()))
            .child(SettingGroup::new(t!("arknights.window.title")).child(self.window.clone()))
    }
}
