//! Which of the found things to import, and how a folder is meant.

use std::rc::Rc;

use qaqr_core::{
    api::imports::{ImportItem, ImportKind, ImportMode, InstallContentType, SplitOption},
    install::managed::describe_target,
};
use qaqr_ui::{label::tooltip, prelude::*};

use super::sheet::{INSET, ImportSheet};

/// A line of the list.
#[derive(Clone)]
pub(super) enum Choice {
    /// A folder that can be read in several ways. When it holds several Mods they follow below.
    Folder { source: usize, count: usize, chosen: usize },
    Item { source: usize, item: Rc<ImportItem>, nested: bool },
}

const ITEM: Pixels = px(42.);
/// With a second line.
const TALL_ITEM: Pixels = px(52.);
const FOLDER: Pixels = px(80.);

impl Choice {
    fn height(&self) -> Pixels {
        match self {
            Choice::Folder { .. } => FOLDER,
            Choice::Item { item, .. } if note(item).is_some() => TALL_ITEM,
            Choice::Item { .. } => ITEM,
        }
    }

    pub fn list(items: &[ImportItem]) -> Vec<Self> {
        let mut list = Vec::new();
        for (source, item) in items.iter().enumerate() {
            let planned = item.planned();
            let plan = item.plan.as_ref();
            let open = plan.is_some_and(|plan| !plan.split_options.is_empty() || !plan.integrated_options.is_empty());
            if open {
                let chosen = planned.iter().filter(|entry| entry.selected).count();
                list.push(Choice::Folder { source, count: planned.len(), chosen });
                if item.mode != ImportMode::Multiple {
                    continue;
                }
            }
            list.extend(planned.into_iter().map(|entry| Choice::Item { source, item: Rc::new(entry), nested: open }));
        }
        list
    }

    /// How many things there are, and how many of them are chosen.
    pub fn totals(list: &[Self], items: &[ImportItem]) -> (usize, usize) {
        list.iter().fold((0, 0), |(all, chosen), choice| match choice {
            Choice::Folder { source, count, chosen: ticked } if items[*source].mode != ImportMode::Multiple => {
                (all + count, chosen + ticked)
            }
            Choice::Folder { .. } => (all, chosen),
            Choice::Item { item, .. } => (all + 1, chosen + usize::from(item.selected)),
        })
    }
}

/// What a source is, as a picture.
fn symbol(item: &ImportItem) -> Lucide {
    if item.managed.is_some() {
        return Lucide::Puzzle;
    }
    match item.kind {
        ImportKind::Disguised => Lucide::FileLock,
        ImportKind::Folder | ImportKind::FolderPlan => Lucide::Folder,
        ImportKind::IntegratedPackage => Lucide::Library,
        ImportKind::PakFolder => Lucide::Box,
        ImportKind::File => {
            let extension = item.path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            match extension.as_str() {
                "mp4" | "mkv" | "mov" => Lucide::FileLock,
                "zip" | "rar" | "7z" | "exe" => Lucide::FileArchive,
                _ => Lucide::File,
            }
        }
    }
}

impl ImportSheet {
    pub(super) fn choose(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let choices = self.choices.clone();
        VirtualList::new("choices", &self.list, choices.len(), cx.processor(Self::choice))
            .heights(move |index, _, _| choices[index].height())
            .gap(px(2.))
            .padding(INSET)
            .into_any_element()
    }

    fn choice(&mut self, index: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.choices.get(index).cloned() {
            Some(Choice::Folder { source, count, chosen }) => self.folder(source, count, chosen, cx).into_any_element(),
            Some(Choice::Item { source, item, nested }) => self.item(source, &item, nested, cx).into_any_element(),
            None => div().into_any_element(),
        }
    }

    fn change_item(&mut self, source: usize, change: impl FnOnce(&mut ImportItem), cx: &mut Context<Self>) {
        self.flow.update(cx, |flow, cx| flow.change_item(source, change, cx));
    }

    /// The folder and the question what it is.
    fn folder(&mut self, source: usize, count: usize, chosen: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let flow = self.flow.read(cx);
        let item = &flow.items[source];
        let Some(plan) = item.plan.as_deref() else { return div() };
        let name = if plan.root_name.is_empty() { item.name.clone() } else { plan.root_name.clone() };
        let path = item.path.display().to_string();
        let mode = item.mode;
        let split = item.split_option.or(plan.default_split).and_then(|option| plan.split_options.get(option));
        let several = match split {
            Some(option) => t!("desktop.import.severalMods", count = option.items.len()),
            None => t!("characters.import.multipleMods"),
        };
        let readings = Segmented::new(("reading", source), mode)
            .small()
            .option(ImportMode::Single, t!("desktop.import.oneMod"))
            .option(ImportMode::Multiple, several)
            .disabled(plan.split_options.is_empty())
            .option(ImportMode::Integrated, t!("characters.import.integratedPackage"))
            .disabled(plan.integrated_options.is_empty())
            .on_change(cx.listener(move |this, mode: &ImportMode, _, cx| {
                let mode = *mode;
                this.change_item(source, |item| item.set_mode(mode), cx);
            }));
        let level = match mode {
            ImportMode::Multiple if plan.split_options.len() > 1 => split.map(level_name),
            ImportMode::Integrated if plan.integrated_options.len() > 1 => {
                let chosen = item.integrated_option.or(plan.default_integrated).unwrap_or(0);
                plan.integrated_options.get(chosen).map(|option| place_name(&option.label, &option.path_label))
            }
            _ => None,
        };
        let check = Checkbox::new(("folder", source), chosen == count).mixed(chosen > 0 && chosen < count).on_change(
            cx.listener(move |this, checked: &bool, _, cx| {
                let checked = *checked;
                this.change_item(
                    source,
                    |item| {
                        for entry in item.planned() {
                            item.set_selected(&entry.path, checked);
                        }
                    },
                    cx,
                );
            }),
        );
        let title = div()
            .id(("folder-name", source))
            .flex_1()
            .min_w_0()
            .truncate()
            .font_weight(FontWeight::SEMIBOLD)
            .child(name)
            .tooltip(tooltip(path));
        div()
            .size_full()
            .px(px(12.))
            .pt(px(10.))
            .pb(px(8.))
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(check)
                    .child(icon(Lucide::Folder, px(16.), tokens.fg2))
                    .child(title),
            )
            .child(
                div().pl(px(54.)).flex().items_center().gap(px(8.)).child(readings).children(level.map(|label| {
                    Button::new(("level", source), label)
                        .small()
                        .ghost()
                        .menu(view_menu(cx, move |this, _, cx| this.levels(source, cx)))
                })),
            )
    }

    /// At which depth the Mods or the pack lie.
    fn levels(&mut self, source: usize, cx: &mut Context<Self>) -> Menu {
        let Some(item) = self.flow.read(cx).items.get(source) else { return Menu::new() };
        let Some(plan) = item.plan.clone() else { return Menu::new() };
        let pack = item.mode == ImportMode::Integrated;
        let (chosen, options): (_, Vec<(String, String)>) = if pack {
            let options = plan.integrated_options.iter();
            let named = options.map(|option| (place_name(&option.label, &option.path_label), option.description.clone()));
            (item.integrated_option.or(plan.default_integrated), named.collect())
        } else {
            let named = plan.split_options.iter().map(|option| (level_name(option), option.description.clone()));
            (item.split_option.or(plan.default_split), named.collect())
        };
        Menu::new().items(options.into_iter().enumerate().map(|(index, (label, description))| {
            MenuItem::choice(label, chosen == Some(index)).description(description).on_click(cx.listener(
                move |this, _, _, cx| {
                    let choose = |item: &mut ImportItem| {
                        *(if pack { &mut item.integrated_option } else { &mut item.split_option }) = Some(index);
                    };
                    this.change_item(source, choose, cx);
                },
            ))
        }))
    }

    fn item(&mut self, source: usize, item: &ImportItem, nested: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let path = item.path.clone();
        let full_path = SharedString::from(path.display().to_string());
        let selected = item.selected;
        let managed = item.managed.clone();
        let note = note(item).map(|(note, failed)| (note, if failed { tokens.danger } else { tokens.fg3 }));
        div()
            .id(ElementId::from(full_path.clone()))
            .size_full()
            .pl(px(if nested { 40. } else { 12. }))
            .pr(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(radius::CONTROL)
            .cursor_pointer()
            .hover(|style| style.bg(tokens.hover))
            .tooltip(tooltip(full_path))
            .on_click(cx.listener({
                let path = path.clone();
                move |this, _, _, cx| this.change_item(source, |item| item.set_selected(&path, !selected), cx)
            }))
            .child(Checkbox::new("check", selected).on_change(cx.listener(move |this, checked: &bool, _, cx| {
                let checked = *checked;
                this.change_item(source, |item| item.set_selected(&path, checked), cx);
            })))
            .child(icon(symbol(item), px(16.), tokens.fg2))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(!selected, |text| text.opacity(0.5))
                    .child(div().truncate().child(item.name.clone()))
                    .children(note.map(|(note, color)| {
                        div().truncate().text_size(text::TINY).text_color(color).child(note)
                    })),
            )
            .when(item.disguised == Some(true), |row| {
                row.child(Badge::new(t!("characters.import.encryptedMod")).tone(Tone::Info))
            })
            .when(item.kind == ImportKind::IntegratedPackage || item.integrated.is_some(), |row| {
                row.child(Badge::new(t!("characters.import.integratedPackage")).tone(Tone::Warning))
            })
            .children(managed.filter(|target| target.suggested != InstallContentType::Mod).map(|target| {
                Button::new("install-as", target.content_type.label())
                    .small()
                    .menu(view_menu(cx, move |this, _, cx| this.install_as(source, cx)))
            }))
    }

    /// A component or a repair program can also be meant as a Mod.
    fn install_as(&mut self, source: usize, cx: &mut Context<Self>) -> Menu {
        let flow = self.flow.read(cx);
        let Some(target) = flow.items.get(source).and_then(|item| item.managed.clone()) else { return Menu::new() };
        let game = flow.game_id().to_owned();
        Menu::new().items(InstallContentType::ALL.into_iter().map(|content| {
            let (target, game) = (target.clone(), game.clone());
            MenuItem::choice(content.label(), content == target.content_type).on_click(cx.listener(move |this, _, _, cx| {
                // The importer that was recognised only holds for what was recognised.
                let keeps = content == InstallContentType::GamePackageUpdate && target.suggested == content;
                let (game, importer) =
                    if keeps { (target.game_id.as_str(), target.importer.as_str()) } else { (game.as_str(), "") };
                let mut next = describe_target(content, game, importer);
                next.suggested = target.suggested;
                this.change_item(source, |item| item.managed = Some(next), cx);
            }))
        }))
    }
}

/// The second line of a source: where it goes, or where it comes from. True when it cannot go there.
fn note(item: &ImportItem) -> Option<(String, bool)> {
    if let Some(target) = &item.managed {
        if let Some(error) = &target.error {
            return Some((error.clone(), true));
        }
        if target.content_type != InstallContentType::Mod && !target.label.is_empty() {
            return Some((t!("characters.import.managedTarget", managedTargetLabel = target.label), false));
        }
    }
    (!item.display_path.is_empty() && item.display_path != item.name).then(|| (item.display_path.clone(), false))
}

fn place_name(label: &str, path: &str) -> String {
    if path.is_empty() { label.into() } else { format!("{label} · {path}") }
}

fn level_name(option: &SplitOption) -> String {
    let status = if option.path_label.is_empty() { String::new() } else { format!(" · {}", option.path_label) };
    t!("characters.import.levelOption", label = option.label, itemCount = option.items.len(), status = status)
}
