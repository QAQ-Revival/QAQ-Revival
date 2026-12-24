//! What a published Mod says about itself.

use std::path::PathBuf;

use base64::{Engine as _, prelude::BASE64_STANDARD};
use qaqr_core::{
    api::developer::DevPublishConfig,
    support::dialogs::{self, FileFilter, PickOptions},
    task,
};
use qaqr_ui::{prelude::*, surface::hairline};

use super::{PublishSheet, Tags};
use crate::market::parts::heading;

/// Offered while the server does not say which versions the game has.
const USUAL_VERSIONS: [&str; 4] = ["v1.0", "v1.1", "v1.2", "v2.0"];

fn matches(name: &str, filter: &str) -> bool {
    name.to_lowercase().contains(&filter.trim().to_lowercase())
}

/// The bytes of a `data:` address.
pub(super) fn picture_bytes(url: &str) -> Option<Vec<u8>> {
    BASE64_STANDARD.decode(url.split_once(";base64,")?.1).ok()
}

impl PublishSheet {
    pub(super) fn form(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(div().flex().items_start().gap(px(18.)).child(self.cover(&tokens)).child(self.fields(cx)))
            .child(Labeled::new(t!("market.publish.optionalDescription"), TextArea::new(&self.description).rows(3)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x(px(28.))
                    .gap_y(px(10.))
                    .child(self.option("adult-only", "market.publish.adultOnly", self.adult_only, |this| &mut this.adult_only, cx))
                    .child(self.option("adult-image", "market.publish.adultImage", self.adult_image, |this| &mut this.adult_image, cx)),
            )
            .child(hairline(&tokens))
            .child(self.tag_choice(&tokens, cx))
            .child(hairline(&tokens))
            .child(self.programs(&tokens, cx))
    }

    pub(super) fn cover(&self, tokens: &Tokens) -> impl IntoElement + use<> {
        let picture = self.cover.clone().map(|bytes| {
            let key = ("publish-cover", self.target.folder.clone(), bytes.len());
            Picture::loaded(key, move || Ok(bytes.to_vec())).rounded(radius::CARD).focus(0.5, 0.1)
        });
        div()
            .w(px(168.))
            .h(px(224.))
            .flex_none()
            .rounded(radius::CARD)
            .map(|cover| match picture {
                Some(picture) => cover.shadow(tokens.shadow_card()).child(picture),
                None => cover
                    .bg(tokens.placeholder())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(Lucide::Image, px(24.), tokens.fg3)),
            })
    }

    fn fields(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let usual = USUAL_VERSIONS.map(SharedString::from);
        let versions = if self.versions.is_empty() { &usual[..] } else { &self.versions[..] };
        let chosen = versions.iter().map(|version| {
            let pick = version.clone();
            Chip::new(SharedString::from(format!("version-{version}")), version.clone())
                .selected(self.version == *version)
                .on_click(cx.listener(move |this, _, _, cx| this.choose_version(pick.clone(), true, cx)))
        });
        let version = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                TextField::new("version", self.version.clone())
                    .placeholder(t!("market.publish.customVersion"))
                    .on_change(cx.listener(|this, value: &SharedString, _, cx| this.choose_version(value.clone(), false, cx)))
                    .on_commit(cx.listener(|this, value: &SharedString, _, cx| this.choose_version(value.clone(), true, cx))),
            )
            .child(chips().children(chosen));
        let mode = Segmented::new("mode", self.pak)
            .option(false, "3dm")
            .option(true, "Pak")
            .on_change(cx.listener(|this, pak: &bool, _, cx| {
                (this.pak, this.dirty) = (*pak, true);
                cx.notify();
            }));
        let authors = self.preferences.authors.iter().map(|author| Suggestion::new(author.name.clone()));
        let author = SuggestField::new("author", self.author.clone())
            .placeholder(t!("market.publish.authorName"))
            .suggestions(authors.collect::<Vec<_>>())
            .on_change(cx.listener(|this, value: &SharedString, _, cx| {
                (this.author, this.dirty) = (value.clone(), true);
                cx.notify();
            }));
        let sources = self.preferences.sources(&self.author).into_iter().map(|(url, author)| {
            let suggestion = Suggestion::new(url.to_owned());
            if author.is_empty() { suggestion } else { suggestion.detail(author.to_owned()) }
        });
        let source = SuggestField::new("source", self.source.clone())
            .placeholder("https://…")
            .suggestions(sources.collect::<Vec<_>>())
            .on_change(cx.listener(|this, value: &SharedString, _, cx| {
                (this.source, this.dirty) = (value.clone(), true);
                // An address that was published before brings its author along.
                if this.author.trim().is_empty()
                    && let Some(author) = this.preferences.author_of(value)
                {
                    this.author = author.to_owned().into();
                }
                cx.notify();
            }));
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(Labeled::new(t!("market.publish.gameVersion"), version))
            .child(Labeled::new(t!("characters.mode.title"), div().flex().child(mode)))
            .child(Labeled::new(t!("market.publish.optionalAuthor"), author))
            .child(Labeled::new(t!("market.publish.optionalSource"), source))
    }

    /// `remember` offers the version for the next Mod too.
    fn choose_version(&mut self, version: SharedString, remember: bool, cx: &mut Context<Self>) {
        if self.version != version {
            (self.version, self.version_chosen, self.dirty) = (version, true, true);
        }
        if remember && !self.version.trim().is_empty() {
            self.preferences.remember(&self.version, "", "");
            self.preferences.save(&self.target.game_id);
        }
        cx.notify();
    }

    fn tag_choice(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let hint = (self.local_tags > 0 && matches!(self.tags, Tags::Loaded(_)))
            .then(|| t!("market.publish.localTagsSelected", localTagsCount = self.local_tags));
        let end = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .children(hint.map(|hint| div().text_size(text::SMALL).text_color(tokens.fg3).child(hint)))
            .child(
                SearchField::new("tag-filter", self.tag_filter.clone()).small().width(px(150.)).on_change(cx.listener(
                    |this, value: &SharedString, _, cx| {
                        this.tag_filter = value.clone();
                        cx.notify();
                    },
                )),
            )
            .child(
                IconButton::new("reload-tags", Lucide::RefreshCw, t!("common.actions.refresh"))
                    .small()
                    .loading(matches!(self.tags, Tags::Loading))
                    .on_click(cx.listener(|this, _, _, cx| this.reload_tags(cx))),
            );
        let quiet = |text: String| div().text_size(text::SMALL).text_color(tokens.fg3).child(text).into_any_element();
        let content = match &self.tags {
            Tags::Loading => quiet(t!("market.publish.connectingTagServer")),
            Tags::Failed(error) => {
                let this = cx.weak_entity();
                InlineError::new(error.clone())
                    .on_retry(move |_, cx| {
                        this.update(cx, |this, cx| this.reload_tags(cx)).ok();
                    })
                    .into_any_element()
            }
            Tags::Loaded(tags) if tags.is_empty() => quiet(t!("market.publish.noServerTags")),
            Tags::Loaded(tags) => chips()
                .children(tags.iter().filter(|tag| matches(&tag.name, &self.tag_filter)).map(|tag| {
                    let id = tag.id.clone();
                    Chip::new(SharedString::from(format!("tag-{id}")), tag.name.clone())
                        .selected(self.chosen.contains(&id))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.chosen.remove(&id) {
                                this.chosen.insert(id.clone());
                            }
                            this.dirty = true;
                            cx.notify();
                        }))
                }))
                .into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(heading(t!("market.fields.tags"), Some(end.into_any_element()), tokens))
            .child(content)
    }

    fn option(
        &self,
        id: &'static str,
        label: &str,
        on: bool,
        field: fn(&mut Self) -> &mut bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        Checkbox::new(id, on).label(t!(label)).on_change(cx.listener(move |this, value: &bool, _, cx| {
            *field(this) = *value;
            this.dirty = true;
            cx.notify();
        }))
    }

    /// The programs the script uses, folded away because they rarely change.
    fn programs(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let arrow = if self.show_tools { Lucide::ChevronDown } else { Lucide::ChevronRight };
        let toggle = Button::new("programs", t!("desktop.developer.programs")).ghost().small().icon(arrow).on_click(
            cx.listener(|this, _, _, cx| {
                this.show_tools = !this.show_tools;
                cx.notify();
            }),
        );
        let rows = self.show_tools.then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(self.program("Python", "python", &self.tools.python_path, |tools| &mut tools.python_path, cx))
                .child(self.program(
                    "WinRAR",
                    r"C:\Program Files\WinRAR\WinRAR.exe",
                    &self.tools.winrar_path,
                    |tools| &mut tools.winrar_path,
                    cx,
                ))
                // The script always is the one of the developer kit.
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(div().w(px(64.)).flex_none().text_color(tokens.fg2).child(t!("market.publish.script")))
                        .child(
                            TextField::new("script", self.tools.script_path.clone())
                                .placeholder(t!("market.publish.scriptPath"))
                                .readonly(),
                        ),
                )
        });
        div().flex().flex_col().gap(px(10.)).child(div().flex().ml(px(-10.)).child(toggle)).children(rows)
    }

    fn program(
        &self,
        label: &'static str,
        placeholder: &'static str,
        path: &str,
        field: fn(&mut DevPublishConfig) -> &mut String,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let browse = IconButton::new(("browse", label.len()), Lucide::FolderOpen, t!("common.actions.selectNamed", label = label))
            .small()
            .on_click(cx.listener(move |_, _, _, cx| {
                let options = PickOptions {
                    title: t!("common.actions.selectNamed", label = label),
                    filters: vec![FileFilter { name: "All".into(), extensions: vec!["*".into()] }],
                    ..Default::default()
                };
                cx.spawn(async move |this, cx| {
                    let picked: Option<PathBuf> = task::run(move || dialogs::pick_file(&options)).await;
                    if let Some(path) = picked {
                        this.update(cx, |this, cx| {
                            *field(&mut this.tools) = path.to_string_lossy().into_owned();
                            cx.notify();
                        })
                        .ok();
                    }
                })
                .detach();
            }));
        let tokens = cx.tokens();
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(div().w(px(64.)).flex_none().text_color(tokens.fg2).child(label))
            .child(
                TextField::new(label, path.to_owned()).placeholder(placeholder).suffix(browse).on_change(cx.listener(
                    move |this, value: &SharedString, _, cx| {
                        *field(&mut this.tools) = value.to_string();
                        cx.notify();
                    },
                )),
            )
    }
}
