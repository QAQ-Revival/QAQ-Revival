//! Where the UID and the nickname show, as a table of places.

use qaqr_core::api::endfield::{EfmrStatus, NameSettings, Place, ProfileChange, UidSettings, Visibility};
use qaqr_ui::prelude::*;

use super::super::state::Efmr;

const PLACES: [Place; 3] = [Place::Watermark, Place::Menu, Place::Card];

fn text(key: &str) -> String {
    t!(format!("settings.efmr.uid.{key}"))
}

fn place_name(place: Place) -> &'static str {
    match place {
        Place::Watermark => "watermark",
        Place::Menu => "menu",
        Place::Card => "card",
    }
}

/// The nickname does not show beside the picture of the game.
fn nickname(names: &NameSettings, place: Place) -> Option<Visibility> {
    match place {
        Place::Watermark => None,
        Place::Menu => Some(names.menu),
        Place::Card => Some(names.card),
    }
}

fn choice(
    id: String,
    value: Visibility,
    change: impl Fn(Visibility) -> ProfileChange + 'static,
    efmr: &Entity<Efmr>,
) -> impl IntoElement {
    let efmr = efmr.downgrade();
    Visibility::ALL
        .into_iter()
        .fold(Segmented::new(SharedString::from(id), value).small(), |choices, value| {
            choices.option(value, text(value.name())).hint(text(&format!("hints.{}", value.name())))
        })
        .on_change(move |value: &Visibility, _, cx| {
            let change = change(*value);
            let _ = efmr.update(cx, |efmr, cx| efmr.set_profile(vec![change], cx));
        })
}

/// Nothing while the runtime tells nothing about the profile.
pub fn profile(efmr: &Entity<Efmr>, status: &EfmrStatus, cx: &App) -> Option<SettingGroup> {
    let tokens = cx.tokens().clone();
    let uid = status.uid.as_ref()?;
    let names = status.names.as_ref();
    let shows_uid = Some(uid).filter(|uid: &&UidSettings| !uid.read_only);
    let shows_names = names.filter(|names| !names.read_only);

    let mut back = Vec::new();
    if shows_uid.is_some_and(|uid| PLACES.iter().any(|place| uid.get(*place) != Visibility::Inherit)) {
        back.push(ProfileChange::InheritUids);
    }
    if shows_names.is_some_and(|names| [names.menu, names.card].iter().any(|value| *value != Visibility::Inherit)) {
        back.push(ProfileChange::InheritNames);
    }
    let mut group = SettingGroup::new(text("title")).description(text("privacy"));
    if !back.is_empty() {
        let efmr = efmr.downgrade();
        group =
            group.action(Button::new("inherit-all", text("inheritAll")).small().ghost().icon(Lucide::Undo2).on_click(
                move |_, _, cx| {
                    let back = back.clone();
                    let _ = efmr.update(cx, |efmr, cx| efmr.set_profile(back, cx));
                },
            ));
    }

    let column = || div().w(px(150.)).flex().flex_none();
    let line = || div().w_full().min_h(px(44.)).flex().items_center().gap(px(12.));
    if shows_uid.is_some() || shows_names.is_some() {
        let titles = line().min_h(px(28.)).text_size(text::SMALL).text_color(tokens.fg3).child(div().flex_1());
        group = group.child(
            titles
                .when(shows_uid.is_some(), |line| line.child(column().child(text("columns.uid"))))
                .when(shows_names.is_some(), |line| line.child(column().child(text("columns.name")))),
        );
        for place in PLACES {
            let name = place_name(place);
            let uid = shows_uid.map(|uid| {
                choice(format!("uid-{name}"), uid.get(place), move |value| ProfileChange::Uid(place, value), efmr)
            });
            let nick = shows_names.map(|names| {
                let choice = nickname(names, place).map(|value| {
                    choice(format!("name-{name}"), value, move |value| ProfileChange::Name(place, value), efmr)
                });
                match choice {
                    Some(choice) => column().child(choice),
                    None => column().pl(px(10.)).text_color(tokens.fg3).child("—"),
                }
            });
            group = group.child(
                line()
                    .child(div().flex_1().min_w_0().truncate().child(text(&format!("places.{name}"))))
                    .children(uid.map(|choice| column().child(choice)))
                    .children(nick),
            );
        }
    }
    let locked = [
        uid.read_only.then_some("backend.efmr.uidProtected"),
        names.is_some_and(|names| names.read_only).then_some("backend.efmr.namesProtected"),
    ];
    Some(group.children(locked.into_iter().flatten().map(|key| Notice::new(Tone::Warning, t!(key)))))
}
