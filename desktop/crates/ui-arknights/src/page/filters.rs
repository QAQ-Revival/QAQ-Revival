//! What each list shows of its kind, and the one menu that says so.

use qaqr_core::{
    api::arknights_preview::StoryKind,
    games::arknights::view::{
        items::{Sort, Status},
        listed::Section,
        roster::Class,
        stories::kind_name,
    },
    view::character_list::CharacterSort,
};
use qaqr_ui::prelude::*;

/// More groups than this get a menu of their own.
const INLINE: usize = 10;

/// A kind of thing within a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Group {
    Class(Class),
    Story(StoryKind),
    Section(Section),
}

impl Group {
    pub fn name(self) -> String {
        match self {
            Self::Class(class) => class.name(),
            Self::Story(kind) => kind_name(kind),
            Self::Section(section) => section.name(),
        }
    }
}

/// How one list is looked at. Every kind of thing keeps its own.
#[derive(Clone, Default)]
pub(super) struct Filters {
    pub query: SharedString,
    pub group: Option<Group>,
    /// Nothing until the user chose: things with Mods where there are any, else everything.
    pub status: Option<Status>,
    pub favorites: bool,
    pub sort: Sort,
}

pub(super) fn status_name(status: Status, operators: bool) -> String {
    match status {
        Status::Everything if operators => t!("arknights.categories.allOperators"),
        Status::Everything => t!("arknights.categories.all"),
        Status::WithMods => t!("characters.filter.withContent"),
        Status::Enabled => t!("common.status.enabled"),
        Status::Disabled => t!("common.status.disabled"),
    }
}

pub(super) fn sort_name(sort: Sort) -> String {
    match sort {
        Sort::Recent => t!("characters.sort.usage"),
        Sort::ModCount => t!("characters.sort.modCount"),
        Sort::Name => t!("common.fields.name"),
    }
}

pub(super) fn character_sort(sort: Sort) -> CharacterSort {
    match sort {
        Sort::Recent => CharacterSort::Common,
        Sort::ModCount => CharacterSort::ModCount,
        Sort::Name => CharacterSort::Name,
    }
}

pub(super) fn sort_of(sort: CharacterSort) -> Sort {
    match sort {
        CharacterSort::Common => Sort::Recent,
        CharacterSort::ModCount => Sort::ModCount,
        CharacterSort::Name => Sort::Name,
    }
}

/// What the menu needs to know of the list.
pub(super) struct Choices {
    pub operators: bool,
    /// The kinds there are, with the number of things of each.
    pub groups: Vec<(Group, usize)>,
    pub group: Option<Group>,
    pub status: Status,
    pub favorites: bool,
    pub sort: Sort,
}

#[derive(Clone, Copy)]
pub(super) enum Change {
    Group(Option<Group>),
    Status(Status),
    Favorites(bool),
    Sort(Sort),
}

impl Choices {
    /// What the button says: what is set apart from the usual.
    pub fn summary(&self) -> String {
        let group = self.group.map(Group::name);
        let status = (self.status != Status::Everything).then(|| status_name(self.status, self.operators));
        let favorites = self.favorites.then(|| t!("overlay.library.favorites"));
        let set: Vec<_> = [group, status, favorites].into_iter().flatten().collect();
        if set.is_empty() { t!("desktop.arknights.filter") } else { set.join(" · ") }
    }

    pub fn is_set(&self) -> bool {
        self.group.is_some() || self.favorites || self.status != Status::Everything
    }

    pub fn menu<V: 'static>(self, apply: fn(&mut V, Change, &mut Context<V>), cx: &mut Context<V>) -> Menu {
        let view = cx.weak_entity();
        let entry = move |label: String, chosen: bool, change: Change| {
            let view = view.clone();
            MenuItem::choice(label, chosen).on_click(move |_, _, cx| {
                let _ = view.update(cx, |view, cx| apply(view, change, cx));
            })
        };
        let mut menu = Menu::new().heading(t!("common.fields.display"));
        for status in Status::ALL {
            // The page of operators says how many parts are in use, not which operators.
            menu = menu.item(entry(
                status_name(status, self.operators),
                !self.favorites && status == self.status,
                Change::Status(status),
            ));
        }
        if self.operators {
            menu =
                menu.item(entry(t!("overlay.library.favorites"), self.favorites, Change::Favorites(!self.favorites)));
        }
        if self.groups.len() > 1 || self.group.is_some() {
            let title =
                if self.operators { t!("overlay.library.profession") } else { t!("arknights.categories.group") };
            let groups = std::iter::once((None, t!("arknights.categories.allGroups"), 0))
                .chain(self.groups.iter().map(|(group, count)| (Some(*group), group.name(), *count)))
                .map(|(group, name, count)| {
                    (group, if group.is_none() && self.operators { t!("overlay.library.all") } else { name }, count)
                })
                .collect::<Vec<_>>();
            let chosen = self.group;
            let make = {
                let entry = entry.clone();
                move |(group, name, count): &(Option<Group>, String, usize)| {
                    let item = entry(name.clone(), *group == chosen, Change::Group(*group));
                    if *count > 0 { item.trailing(count.to_string()) } else { item }
                }
            };
            menu = menu.separator();
            menu = if groups.len() > INLINE + 1 {
                let shown = self.group.map_or_else(|| t!("arknights.categories.allGroups"), Group::name);
                menu.item(
                    MenuItem::new(title)
                        .icon(Lucide::Shapes)
                        .trailing(shown)
                        .submenu(move |_, _| Menu::new().items(groups.iter().map(&make))),
                )
            } else {
                menu.heading(title).items(groups.iter().map(make).collect::<Vec<_>>())
            };
        }
        menu = menu.separator().heading(t!("common.fields.sort"));
        for sort in Sort::ALL {
            menu = menu.item(entry(sort_name(sort), sort == self.sort, Change::Sort(sort)));
        }
        menu
    }
}
