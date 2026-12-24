//! The versions of a component: one row per build of it, the installed version beside the newest one.

use qaqr_core::api::install::PackageUpdates;
use qaqr_ui::{motion, prelude::*, surface::hairline};

/// How an installed version compares.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VersionState {
    /// Not checked, or nothing to compare with.
    #[default]
    Unknown,
    Current,
    Update,
    Failed,
}

/// What a fork's releases mean for the build at hand.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForkRelease {
    /// A newer build can be downloaded. Otherwise an update takes the build at hand.
    pub released: bool,
    pub latest: Option<String>,
    pub state: VersionState,
}

impl ForkRelease {
    /// `held` is the version of the build at hand, `state` how the installed one compares with it. A build at hand
    /// alone tells nothing about the newest one online.
    pub fn new(updates: Option<&PackageUpdates>, held: Option<&str>, state: VersionState) -> Self {
        let latest = updates.and_then(|updates| updates.latest.clone());
        if updates.is_some_and(|updates| updates.update_available) {
            return Self { released: true, latest, state: VersionState::Update };
        }
        if state == VersionState::Update {
            return Self { released: false, latest: held.map(str::to_owned), state };
        }
        let state = match (updates.and_then(|updates| updates.error.as_ref()), &latest) {
            (Some(_), _) => VersionState::Failed,
            (None, Some(_)) => state,
            (None, None) => VersionState::Unknown,
        };
        Self { released: false, latest, state }
    }
}

/// One build of a component.
#[derive(IntoElement)]
pub struct VersionRow {
    id: SharedString,
    name: SharedString,
    in_use: bool,
    loading: bool,
    checked: bool,
    local: Option<SharedString>,
    build: Option<SharedString>,
    latest: Option<SharedString>,
    state: VersionState,
    actions: Vec<AnyElement>,
}

impl VersionRow {
    /// `id` is the one of its [`UpdateItem`](qaqr_core::api::install::UpdateItem), which links lead to.
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            in_use: false,
            loading: false,
            checked: true,
            local: None,
            build: None,
            latest: None,
            state: VersionState::Unknown,
            actions: Vec::new(),
        }
    }
    pub fn in_use(mut self, in_use: bool) -> Self {
        self.in_use = in_use;
        self
    }
    /// Shows placeholders for what is not read yet.
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }
    pub fn local(mut self, version: Option<impl Into<SharedString>>) -> Self {
        self.local = version.map(Into::into).filter(|version: &SharedString| !version.is_empty());
        self
    }
    /// The short source commit after the version.
    pub fn build(mut self, build: Option<impl Into<SharedString>>) -> Self {
        self.build = build.map(Into::into).filter(|build: &SharedString| !build.is_empty());
        self
    }
    pub fn latest(mut self, version: Option<impl Into<SharedString>>, state: VersionState) -> Self {
        self.latest = version.map(Into::into).filter(|version: &SharedString| !version.is_empty());
        self.state = state;
        self
    }
    /// Files nobody publishes versions of, such as the user's own.
    pub fn unpublished(mut self) -> Self {
        self.checked = false;
        self
    }
    pub fn action(mut self, action: Option<impl IntoElement>) -> Self {
        self.actions.extend(action.map(|action| action.into_any_element()));
        self
    }
}

/// How much of a row each of the two versions takes. The name keeps its room in the smallest window.
const COLUMN: f32 = 0.2;
/// Room for two buttons, so the columns of all rows line up.
const ACTIONS: Pixels = px(136.);

/// Space for a version that is being read.
fn placeholder(tokens: &Tokens) -> impl IntoElement {
    div().w(px(72.)).h(px(12.)).rounded(px(4.)).bg(tokens.control)
}

impl RenderOnce for VersionRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let updates = cx.updates();
        let checking = self.checked && updates.read(cx).is_checking();
        // A link to this row lights it up for a moment.
        let lit = window.use_keyed_state(SharedString::from(format!("{}-lit", self.id)), cx, |_, _| false);
        if updates.update(cx, |updates, _| updates.take_target(&self.id)) {
            lit.update(cx, |lit, _| *lit = true);
            let lit = lit.downgrade();
            window
                .spawn(cx, async move |cx| {
                    cx.background_executor().timer(std::time::Duration::from_millis(1600)).await;
                    let _ = lit.update(cx, |lit, cx| {
                        *lit = false;
                        cx.notify();
                    });
                })
                .detach();
        }
        let light = if *lit.read(cx) { 1. } else { 0. };
        let light = motion::animate(SharedString::from(format!("{}-light", self.id)), light, motion::SLOW, window, cx);
        let mark = match self.state {
            VersionState::Unknown => None,
            VersionState::Current => Some((Lucide::Check, Tone::Success, "settings.versions.current")),
            VersionState::Update => Some((Lucide::ArrowUp, Tone::Info, "settings.versions.updateAvailable")),
            VersionState::Failed => Some((Lucide::TriangleAlert, Tone::Warning, "settings.versions.checkFailed")),
        };
        // A build that is not here can be out of date with nothing, and is not up to date either.
        let missing = self.state == VersionState::Current && self.local.is_none();
        let mark = mark.filter(|_| !self.loading && !checking && !missing);
        div()
            .id(self.id.clone())
            .min_h(px(48.))
            .px(px(12.))
            .py(px(8.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(radius::CONTROL)
            .bg(tokens.accent_soft2.opacity(light))
            .child(
                div()
                    .flex_1()
                    .min_w(px(120.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .when(self.in_use, |name| name.font_weight(FontWeight::SEMIBOLD))
                            .child(self.name),
                    )
                    .when(self.in_use, |name| {
                        name.child(Badge::new(t!("settings.versions.inUse")).tone(Tone::Accent))
                    }),
            )
            .child(
                div()
                    .w(relative(COLUMN))
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .map(|local| match self.local {
                        Some(version) => local.child(div().truncate().child(version)),
                        None if self.loading => local.child(placeholder(&tokens)),
                        None => local.child(div().text_color(tokens.fg3).child(t!("settings.mi.notInstalled"))),
                    })
                    .when_some(self.build, |local, build| {
                        local.child(
                            div()
                                .truncate()
                                .font_family(theme::FONT_MONO)
                                .text_size(text::TINY)
                                .text_color(tokens.fg3)
                                .child(build),
                        )
                    }),
            )
            .child(
                div().w(relative(COLUMN)).min_w_0().flex().flex_col().when(self.checked, |latest| {
                    latest
                        .map(|latest| match self.latest {
                            _ if self.loading || checking => latest.child(placeholder(&tokens)),
                            Some(version) => latest.child(div().truncate().child(version)),
                            None if mark.is_some() || missing => latest,
                            None => latest
                                .child(div().text_color(tokens.fg3).child(t!("settings.versions.unchecked"))),
                        })
                        .when_some(mark, |latest, (name, tone, key)| {
                            let color = if tone == Tone::Success { tokens.fg3 } else { tone.color(&tokens) };
                            latest.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .text_size(text::TINY)
                                    .text_color(color)
                                    .child(icon(name, px(12.), color))
                                    .child(t!(key)),
                            )
                        })
                }),
            )
            .child(
                div()
                    .w(ACTIONS)
                    .flex()
                    .flex_none()
                    .justify_end()
                    .gap(px(6.))
                    .when(!self.loading, |cell| cell.children(self.actions)),
            )
    }
}

/// A component with its builds.
#[derive(IntoElement)]
pub struct Component {
    name: SharedString,
    tag: Option<SharedString>,
    description: Option<SharedString>,
    actions: Vec<AnyElement>,
    rows: Vec<VersionRow>,
    notes: Vec<AnyElement>,
}

impl Component {
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            tag: None,
            description: None,
            actions: Vec::new(),
            rows: Vec::new(),
            notes: Vec::new(),
        }
    }
    /// What kind of part it is, after the name.
    pub fn tag(mut self, tag: impl Into<SharedString>) -> Self {
        self.tag = Some(tag.into());
        self
    }
    pub fn description(mut self, text: impl Into<SharedString>) -> Self {
        self.description = Some(text.into());
        self
    }
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
    pub fn row(mut self, row: VersionRow) -> Self {
        self.rows.push(row);
        self
    }
    pub fn rows(mut self, rows: impl IntoIterator<Item = VersionRow>) -> Self {
        self.rows.extend(rows);
        self
    }
    /// Something to say below the rows.
    pub fn note(mut self, note: Option<impl IntoElement>) -> Self {
        self.notes.extend(note.map(|note| note.into_any_element()));
        self
    }
}

impl RenderOnce for Component {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let head = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(220.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().text_size(text::LARGE).font_weight(FontWeight::SEMIBOLD).child(self.name))
                            .children(self.tag.map(Badge::new)),
                    )
                    .children(self.description.map(|text| {
                        div().text_size(text::SMALL).text_color(tokens.fg3).child(text)
                    })),
            )
            .when(!self.actions.is_empty(), |head| {
                head.child(div().flex().flex_none().items_center().gap(px(6.)).children(self.actions))
            });
        let title = |key: &str| div().w(relative(COLUMN)).child(t!(key));
        let titles = div()
            .px(px(12.))
            .flex()
            .gap(px(12.))
            .text_size(text::TINY)
            .text_color(tokens.fg3)
            .child(title("settings.versions.variant").w_auto().flex_1().min_w(px(120.)))
            .child(title("settings.versions.local"))
            .child(title("settings.versions.latest"))
            .child(div().w(ACTIONS).flex_none());
        let mut rows = div().flex().flex_col();
        for (index, row) in self.rows.into_iter().enumerate() {
            if index > 0 {
                rows = rows.child(div().px(px(12.)).child(hairline(&tokens)));
            }
            rows = rows.child(row);
        }
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(head)
            .child(div().flex().flex_col().gap(px(2.)).child(titles).child(rows))
            .when(!self.notes.is_empty(), |component| {
                component.child(div().px(px(12.)).flex().flex_col().gap(px(8.)).children(self.notes))
            })
    }
}

#[cfg(test)]
mod tests {
    // The prelude of the interface has another `test`.
    use super::{ForkRelease, PackageUpdates, VersionState};

    #[test]
    fn a_build_at_hand_says_nothing_about_the_newest_one() {
        assert_eq!(ForkRelease::new(None, Some("1.0"), VersionState::Current).state, VersionState::Unknown);
        let mut updates = PackageUpdates { latest: Some("1.0".into()), ..Default::default() };
        assert_eq!(ForkRelease::new(Some(&updates), Some("1.0"), VersionState::Current).state, VersionState::Current);
        // An older build in use is brought up to the one at hand.
        let behind = ForkRelease::new(Some(&updates), Some("1.0"), VersionState::Update);
        assert_eq!((behind.released, behind.latest.as_deref()), (false, Some("1.0")));
        updates.update_available = true;
        updates.latest = Some("1.1".into());
        let released = ForkRelease::new(Some(&updates), Some("1.0"), VersionState::Update);
        assert_eq!((released.released, released.latest.as_deref()), (true, Some("1.1")));
    }
}
