//! The bar over the wall: the category, the search, the order and what happens to adult content.

use qaqr_core::api::sites::{AdultMode, SEARCH_ORDERS, SORTS};
use qaqr_ui::prelude::*;

use super::BananaView;
use crate::sites::bar::{ContentBar, title};

/// An order as the site calls it, and as the user reads it. The first one is the site's own.
fn orders(searching: bool) -> Vec<(Option<&'static str>, String)> {
    let label = |order: &str| match order {
        "Generic_Newest" => t!("downloads.gamebanana.sortNewest"),
        "Generic_LatestUpdated" => t!("downloads.gamebanana.sortLatestUpdated"),
        "Generic_MostLiked" => t!("downloads.gamebanana.sortMostLiked"),
        "Generic_MostViewed" => t!("downloads.gamebanana.sortMostViewed"),
        "Generic_MostDownloaded" => t!("downloads.gamebanana.sortMostDownloaded"),
        "Generic_MostCommented" => t!("downloads.gamebanana.sortMostCommented"),
        "Generic_LatestComment" => t!("downloads.gamebanana.sortLatestComment"),
        "Generic_Alphabetically" => t!("downloads.gamebanana.sortAlphabetically"),
        "Generic_ReverseAlphabetically" => t!("downloads.gamebanana.sortReverseAlphabetically"),
        "Generic_Oldest" => t!("downloads.gamebanana.sortOldest"),
        "best_match" => t!("downloads.gamebanana.orderBestMatch"),
        "popularity" => t!("downloads.gamebanana.orderPopularity"),
        "date" => t!("downloads.gamebanana.orderDate"),
        "udate" => t!("downloads.gamebanana.orderUpdated"),
        _ => t!("downloads.gamebanana.sortNewAndUpdated"),
    };
    let names: &[&'static str] = if searching { &SEARCH_ORDERS } else { &SORTS };
    names.iter().enumerate().map(|(index, order)| ((index > 0).then_some(*order), label(order))).collect()
}

impl BananaView {
    pub(super) fn render_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let name = self.category_name().unwrap_or_else(|| t!("desktop.downloads.allMods"));
        let hidden = (self.hidden > 0).then(|| t!("desktop.downloads.hiddenAdult", count = self.hidden));
        ContentBar::new(title(name, hidden, cx))
            .tool(
                div().flex_1().min_w(px(120.)).max_w(px(300.)).child(
                    SearchField::new("search", self.typed.clone())
                        .placeholder(t!("downloads.site.searchCurrentGame"))
                        .max_length(100)
                        .on_change(cx.listener(|this, text: &SharedString, _, cx| this.type_query(text, cx)))
                        .on_submit(cx.listener(|this, _: &SharedString, _, cx| this.search(cx))),
                ),
            )
            .tool(
                IconButton::new("filter", Lucide::ListFilter, t!("desktop.downloads.sortAndFilter"))
                    .filled()
                    .active(self.sort.is_some() || self.adult != AdultMode::Hide)
                    .align_end()
                    .menu(view_menu(cx, |this, _, cx| this.filter_menu(cx))),
            )
    }

    fn filter_menu(&self, cx: &mut Context<Self>) -> Menu {
        let modes = [
            (AdultMode::Hide, t!("downloads.gamebanana.adultHide")),
            (AdultMode::Blur, t!("downloads.gamebanana.adultBlur")),
            (AdultMode::Show, t!("downloads.gamebanana.adultShow")),
        ];
        Menu::new()
            .heading(t!("downloads.gamebanana.sort"))
            .items(orders(!self.query.is_empty()).into_iter().map(|(order, label)| {
                MenuItem::choice(label, self.sort == order)
                    .on_click(cx.listener(move |this, _, _, cx| this.sort_by(order, cx)))
            }))
            .separator()
            .heading(t!("downloads.gamebanana.adult"))
            .items(modes.map(|(mode, label)| {
                MenuItem::choice(label, self.adult == mode)
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_adult(mode, cx)))
            }))
    }
}
