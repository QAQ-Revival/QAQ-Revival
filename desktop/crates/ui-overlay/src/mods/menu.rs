//! How the Mods are listed: layout, order, filters and the rules of switching.

use qaqr_core::view::{mod_list::ModSort, overlap::ExclusiveMode};
use qaqr_ui::prelude::*;
use qaqr_ui_library::mods::CharacterMods;

use super::{Layout, ModsPage};

impl ModsPage {
    pub(super) fn view_menu(&mut self, cx: &mut Context<Self>) -> Menu {
        let Some(mods) = self.mods.clone() else { return Menu::new() };
        let shown = mods.read(cx);
        let layout = |layout: Layout, icon: Lucide, label: String| {
            MenuItem::choice(label, self.layout == layout)
                .icon(icon)
                .on_click(cx.listener(move |this, _, _, cx| this.set_layout(layout, cx)))
        };
        let menu = Menu::new()
            .item(layout(Layout::Gallery, Lucide::LayoutGrid, t!("overlay.view.gallery")))
            .item(layout(Layout::List, Lucide::List, t!("overlay.view.list")))
            .separator()
            .item(sort_menu(&mods, shown.sort()))
            .item(exclusive_menu(&mods, shown.exclusive()))
            .item(tag_menu(&mods, cx))
            .items(loader_menu(&mods, cx));
        let is_on = shown.shows_collections();
        let collections = {
            let mods = mods.clone();
            MenuItem::check(t!("overlay.collections.description"), is_on)
                .on_click(move |_, _, cx| mods.update(cx, |mods, cx| mods.set_collections(!is_on, cx)))
        };
        menu.separator().item(collections)
    }
}

fn sort_menu(mods: &Entity<CharacterMods>, current: ModSort) -> MenuItem {
    let mods = mods.clone();
    let label = |sort: ModSort| match sort {
        ModSort::Name => t!("overlay.sort.name"),
        ModSort::Enabled => t!("overlay.sort.status"),
        ModSort::Time => t!("overlay.sort.time"),
        ModSort::Custom => t!("overlay.sort.custom"),
    };
    MenuItem::new(t!("overlay.sort.title")).icon(Lucide::ArrowUpDown).trailing(label(current)).submenu(move |_, _| {
        Menu::new().items(ModSort::ALL.map(|sort| {
            let mods = mods.clone();
            MenuItem::choice(label(sort), sort == current)
                .on_click(move |_, _, cx| mods.update(cx, |mods, cx| mods.set_sort(sort, cx)))
        }))
    })
}

fn exclusive_menu(mods: &Entity<CharacterMods>, current: ExclusiveMode) -> MenuItem {
    let mods = mods.clone();
    MenuItem::new(t!("overlay.selection.single"))
        .icon(Lucide::CircleDot)
        .trailing(match current {
            ExclusiveMode::Off => t!("overlay.controls.off"),
            ExclusiveMode::Character => t!("desktop.overlay.wholeCharacter"),
            ExclusiveMode::Part => t!("desktop.overlay.samePart"),
        })
        .submenu(move |_, _| {
            let modes = [
                (ExclusiveMode::Off, t!("mods.library.exclusiveOff")),
                (ExclusiveMode::Character, t!("mods.library.exclusiveCharacter")),
                (ExclusiveMode::Part, t!("mods.library.exclusivePart")),
            ];
            Menu::new().items(modes.map(|(mode, label)| {
                let mods = mods.clone();
                MenuItem::choice(label, mode == current)
                    .on_click(move |_, _, cx| mods.update(cx, |mods, cx| mods.set_exclusive(mode, cx)))
            }))
        })
}

fn tag_menu(mods: &Entity<CharacterMods>, cx: &App) -> MenuItem {
    let (tags, chosen) = (mods.read(cx).tags().clone(), mods.read(cx).tag_filter().len());
    let mods = mods.clone();
    MenuItem::new(t!("mods.library.selectTags"))
        .icon(Lucide::Tag)
        .disabled(tags.is_empty())
        .trailing(match chosen {
            0 => String::new(),
            count => count.to_string(),
        })
        .submenu(move |_, cx| {
            let chosen = mods.read(cx).tag_filter().clone();
            Menu::new().items(tags.iter().map(|(key, name)| {
                let (mods, key) = (mods.clone(), key.clone());
                MenuItem::check(name.clone(), chosen.contains(&key))
                    .on_click(move |_, _, cx| mods.update(cx, |mods, cx| mods.toggle_tag(&key, cx)))
            }))
        })
}

/// Which loader's Mods to show, in games with several.
fn loader_menu(mods: &Entity<CharacterMods>, cx: &App) -> Option<MenuItem> {
    let loaders = mods.read(cx).loaders().clone();
    if loaders.loaders.len() < 2 {
        return None;
    }
    let mods = mods.clone();
    let current = loaders.loaders.iter().find(|loader| loader.id == loaders.filter);
    let current = current.map_or_else(|| t!("mods.loaders.all"), |loader| loader.label.clone());
    let entry = MenuItem::new(t!("mods.loaders.label")).icon(Lucide::Boxes).trailing(current).submenu(move |_, _| {
        let all = (String::new(), t!("mods.loaders.all"));
        let own = loaders.loaders.iter().map(|loader| (loader.id.clone(), loader.label.clone()));
        Menu::new().items(std::iter::once(all).chain(own).map(|(id, label)| {
            let mods = mods.clone();
            MenuItem::choice(label, id == loaders.filter)
                .on_click(move |_, _, cx| mods.update(cx, |mods, cx| mods.choose_loader(&id, cx)))
        }))
    });
    Some(entry)
}
