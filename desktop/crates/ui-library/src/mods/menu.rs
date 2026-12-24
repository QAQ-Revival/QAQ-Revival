//! What the context menu of a Mod offers.

use qaqr_core::view::sections;
use qaqr_ui::prelude::*;

use super::{
    character::{Backups, CharacterMods},
    dialogs,
};

/// An entry that acts on the shared Mods.
fn act(
    item: MenuItem,
    mods: &Entity<CharacterMods>,
    run: impl Fn(&mut CharacterMods, &mut Context<CharacterMods>) + 'static,
) -> MenuItem {
    let mods = mods.clone();
    item.on_click(move |_, _, cx| mods.update(cx, |mods, cx| run(mods, cx)))
}

/// Adds everything that can be done with a Mod. In the in-game window entries that need the main
/// window are left out.
pub fn mod_menu(mods: &Entity<CharacterMods>, name: &str, menu: Menu, _: &mut Window, cx: &mut App) -> Menu {
    let data = mods.read(cx);
    let Some(item) = data.get(name) else { return menu };
    let overlay = data.is_overlay();
    let (companion, pinned, marked) = (item.companion, item.pinned, item.marked);
    let has_scripts = !companion && !item.pak;
    let has_outfits = !companion && data.sections().len() > 1;
    let has_versions = data.collection_of(name).is_some();
    let title = SharedString::from(item.display_name.clone());
    let developer = cx.session().read(cx).developer_mode();
    let name = SharedString::from(name.to_owned());

    let entry = |label: &str, icon: Lucide| MenuItem::new(t!(label)).icon(icon);
    let named = |run: fn(&mut CharacterMods, &str, &mut Context<CharacterMods>)| {
        let name = name.clone();
        move |mods: &mut CharacterMods, cx: &mut Context<CharacterMods>| run(mods, &name, cx)
    };
    let with_dialog = |item: MenuItem, open: fn(&Entity<CharacterMods>, &SharedString, &mut Window, &mut App)| {
        let (mods, name) = (mods.clone(), name.clone());
        item.on_click(move |_, window, cx| open(&mods, &name, window, cx))
    };

    let pin = if pinned { "characters.actions.unpin" } else { "characters.actions.pinShort" };
    let mut menu = menu
        .title(title)
        .item(act(entry(pin, if pinned { Lucide::PinOff } else { Lucide::Pin }), mods, {
            let name = name.clone();
            move |mods, cx| mods.pin(&name, !pinned, cx)
        }))
        .item(with_dialog(entry("mods.actions.rename", Lucide::Pencil).shortcut("F2"), |mods, name, window, cx| {
            dialogs::rename(mods, name, window, cx);
        }));
    if has_versions {
        let (mods, name) = (mods.clone(), name.clone());
        menu = menu.item(
            entry("mods.collections.versionHeading", Lucide::Layers)
                .submenu(move |_, cx| version_menu(&mods, &name, cx)),
        );
    }
    if has_outfits {
        let (mods, name) = (mods.clone(), name.clone());
        menu = menu.item(
            entry("desktop.mods.moveToOutfit", Lucide::Shirt)
                .submenu(move |_, cx| outfit_menu(&mods, vec![name.clone()], true, cx)),
        );
    }
    if !companion && !overlay {
        let run = named(|mods, name, cx| mods.request_move(name, cx));
        menu = menu.item(act(entry("desktop.mods.moveToCharacter", Lucide::UserRound), mods, run));
    }
    menu = menu
        .separator()
        .item(act(
            entry("characters.actions.openSource", Lucide::FolderOpen),
            mods,
            named(|mods, name, cx| mods.open_folder(name, cx)),
        ))
        .item(act(entry("mods.actions.copyPath", Lucide::Copy), mods, named(|mods, name, cx| mods.copy_path(name, cx))))
        .item(act(
            entry("mods.actions.pastePreview", Lucide::ClipboardPaste).shortcut("Ctrl+V"),
            mods,
            named(|mods, name, cx| mods.paste_preview(name, cx)),
        ));
    if has_scripts {
        let (backups, backups_name) = (mods.clone(), name.clone());
        menu = menu
            .separator()
            .item(act(
                entry("characters.fixer.title", Lucide::Wrench),
                mods,
                named(|mods, name, cx| mods.repair(name, cx)),
            ))
            .item(
                entry("mods.rollback.action", Lucide::ArchiveRestore)
                    .submenu(move |_, cx| backup_menu(&backups, &backups_name, cx)),
            )
            .item(act(
                entry("mods.ini.reset", Lucide::RefreshCw),
                mods,
                named(|mods, name, cx| mods.reset_states(name, cx)),
            ));
    }
    menu = menu.separator();
    if developer || overlay {
        let label = if marked { "mods.marked.unmark" } else { "mods.marked.markThisMod" };
        let name = name.clone();
        menu = menu
            .item(act(entry(label, Lucide::Bookmark), mods, move |mods, cx| mods.mark(&name, !marked, cx)));
    }
    if overlay {
        let run = named(|mods, name, cx| mods.show_in_manager(name, cx));
        menu = menu.item(act(entry("overlay.manager.open", Lucide::AppWindow), mods, run));
    } else {
        let name = name.clone();
        menu = menu.item(act(entry("desktop.mods.chooseSeveral", Lucide::ListChecks), mods, move |mods, cx| {
            mods.start_choosing(cx);
            mods.choose(name.clone(), Modifiers::default(), cx);
        }));
    }
    menu.separator().item(with_dialog(
        entry("common.actions.delete", Lucide::Trash).danger().shortcut("Del"),
        |mods, name, window, cx| dialogs::delete(mods, vec![name.clone()], window, cx),
    ))
}

/// Carries out the keys that [`mod_menu`] names. False for any other key.
pub fn mod_key(
    mods: &Entity<CharacterMods>,
    targets: Vec<SharedString>,
    event: &KeyDownEvent,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let keys = &event.keystroke;
    match (keys.key.as_str(), keys.modifiers.control) {
        ("delete", false) if !targets.is_empty() => dialogs::delete(mods, targets, window, cx),
        ("f2", false) if targets.len() == 1 => dialogs::rename(mods, &targets[0], window, cx),
        ("v", true) if targets.len() == 1 => mods.update(cx, |mods, cx| mods.paste_preview(&targets[0], cx)),
        _ => return false,
    }
    true
}

/// What can be done with all chosen Mods.
pub fn chosen_menu(mods: &Entity<CharacterMods>, _: &mut Window, cx: &mut App) -> Menu {
    let data = mods.read(cx);
    let names = data.chosen_in_order();
    let has_outfits = data.sections().len() > 1;
    let switch = |label: &str, icon: Lucide, enable: bool| {
        let names = names.clone();
        act(MenuItem::new(t!(label)).icon(icon), mods, move |mods, cx| mods.switch_many(&names, enable, cx))
    };
    let mut menu = Menu::new()
        .title(t!("desktop.mods.chosen", count = names.len()))
        .item(switch("common.actions.enable", Lucide::ToggleRight, true))
        .item(switch("common.actions.disable", Lucide::ToggleLeft, false));
    if has_outfits {
        let (mods, names) = (mods.clone(), names.clone());
        menu = menu.item(
            MenuItem::new(t!("desktop.mods.moveToOutfit"))
                .icon(Lucide::Shirt)
                .submenu(move |_, cx| outfit_menu(&mods, names.clone(), false, cx)),
        );
    }
    let deleted = mods.clone();
    menu.separator().item(
        MenuItem::new(t!("common.actions.delete"))
            .icon(Lucide::Trash)
            .danger()
            .shortcut("Del")
            .on_click(move |_, window, cx| dialogs::delete(&deleted, names.clone(), window, cx)),
    )
}

/// The outfits a Mod can be sorted under. With `follow` the chosen one opens.
pub fn outfit_menu(mods: &Entity<CharacterMods>, names: Vec<SharedString>, follow: bool, cx: &mut App) -> Menu {
    let data = mods.read(cx);
    let own: Vec<_> = names.iter().filter_map(|name| data.get(name)).map(|item| &item.appearance_section_id).collect();
    let entries = data.sections().iter().map(|section| {
        let is_own = own.iter().all(|id| **id == section.section_id);
        let (id, names) = (section.section_id.clone(), names.clone());
        let item = MenuItem::choice(sections::name(section), is_own);
        let item = match section.cover.clone() {
            Some(cover) => item.picture(move || Picture::source(&cover).rounded(px(4.)).focus(0.5, 0.12)),
            None => item.icon(Lucide::Shirt),
        };
        act(item, mods, move |mods, cx| mods.move_to_section(names.clone(), &id, follow, cx))
    });
    Menu::new().items(entries.collect::<Vec<_>>())
}

/// The versions that share the card of a Mod.
pub fn version_menu(mods: &Entity<CharacterMods>, name: &str, cx: &mut App) -> Menu {
    let data = mods.read(cx);
    let Some(collection) = data.collection_of(name) else { return Menu::new() };
    let has = |name: &str| {
        let mut items = collection.variants.iter().filter_map(|variant| data.mods().get(variant.index));
        items.any(|item| item.name == name)
    };
    let shown = data.selected().map(|item| item.name.clone()).filter(|name| has(name));
    let entries = collection.variants.iter().filter_map(|variant| {
        let item = data.mods().get(variant.index)?;
        let is_shown = shown.as_ref().map_or(item.name == name, |shown| *shown == item.name);
        let entry = MenuItem::choice(variant.label(), is_shown);
        let entry = if data.state(item).on { entry.trailing(t!("desktop.mods.on")) } else { entry };
        let (identity, name) = (collection.identity.clone(), item.name.clone());
        Some(act(entry, mods, move |mods, cx| mods.choose_version(&identity, &name, cx)))
    });
    Menu::new().title(collection.name.clone()).items(entries.collect::<Vec<_>>())
}

/// The backups repair programs left of a Mod's scripts. They are read when the menu opens.
fn backup_menu(mods: &Entity<CharacterMods>, name: &SharedString, cx: &mut App) -> Menu {
    let state = mods.update(cx, |mods, cx| mods.backups(name, cx));
    let remark = |text: SharedString| Menu::new().item(MenuItem::new(text).disabled(true));
    match state {
        Backups::Reading => remark(t!("mods.rollback.loading").into()),
        Backups::Failed(error) => remark(error),
        Backups::Read(backups) if backups.is_empty() => remark(t!("mods.rollback.empty").into()),
        Backups::Read(backups) => Menu::new().items(backups.iter().map(|backup| {
            let label = if backup.label.is_empty() { &backup.stamp } else { &backup.label };
            let (mods, name, backup) = (mods.clone(), name.clone(), backup.clone());
            MenuItem::new(label.clone())
                .trailing(t!("common.count.files", fileCount = backup.file_count))
                .on_click(move |_, window, cx| dialogs::export_backup(&mods, &name, &backup, window, cx))
        })),
    }
}
