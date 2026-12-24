//! What needs the user's decision, below the bar: conflicts, and Mods enabled elsewhere.

use qaqr_core::view::sections;
use qaqr_ui::prelude::*;

use super::ModsView;

impl ModsView {
    pub(super) fn notices(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut notices = Vec::new();
        let mods = self.mods.read(cx);
        if let Some(error) = mods.error().filter(|_| !mods.mods().is_empty()).cloned() {
            notices.push(
                Notice::new(Tone::Danger, t!("mods.library.loadFailed", modsLoadError = format!("：{error}")))
                    .action(Button::new("retry", t!("common.actions.retry")).small().on_click(cx.listener(
                        |this, _, _, cx| this.mods.update(cx, |mods, cx| mods.reload(cx)),
                    )))
                    .into_any_element(),
            );
        }
        let mods = self.mods.read(cx);
        let pending = mods.pending_count();
        if pending > 0 {
            notices.push(
                Notice::new(Tone::Warning, t!("mods.conflicts.pendingHint"))
                    .title(t!("mods.conflicts.pendingCount", count = pending))
                    .action(
                        Button::new("confirm", t!("mods.conflicts.confirmTogether"))
                            .small()
                            .loading(mods.is_confirming())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.mods.update(cx, |mods, cx| mods.confirm_conflicts(cx));
                            })),
                    )
                    .into_any_element(),
            );
        }
        let mods = self.mods.read(cx);
        let mut conflicts = Vec::new();
        for (index, conflict) in mods.loader_conflicts().iter().enumerate() {
            let section = mods.sections().iter().find(|section| section.section_id == conflict.section_id);
            let title = t!("mods.loaderConflicts.title", section = section.map(sections::name).unwrap_or_default());
            let loaders = &mods.loaders().loaders;
            let titles = |items: &[usize]| {
                let names: Vec<_> = items.iter().map(|item| mods.mods()[*item].display_name.as_str()).collect();
                names.join(&t!("common.listSeparator"))
            };
            let lines: Vec<String> = conflict
                .loaders
                .iter()
                .map(|(loader, items)| {
                    t!("mods.loaderConflicts.loaderMods", loader = loaders[*loader].label, mods = titles(items))
                })
                .collect();
            let keep: Vec<_> = conflict
                .loaders
                .iter()
                .map(|(loader, _)| (loaders[*loader].id.clone(), loaders[*loader].label.clone()))
                .collect();
            conflicts.push((index, title, lines.join(&t!("mods.loaderConflicts.separator")), keep));
        }
        for (index, title, detail, keep) in conflicts {
            let buttons = keep.into_iter().map(|(id, label)| {
                Button::new(SharedString::from(format!("keep-{id}")), t!("mods.loaderConflicts.keep", loader = label))
                    .small()
                    .tooltip(t!("mods.loaderConflicts.keepHint", loader = label))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.mods.update(cx, |mods, cx| mods.keep_loader(index, &id, cx));
                    }))
            });
            let buttons = div().flex().gap(px(6.)).children(buttons.collect::<Vec<_>>());
            notices.push(Notice::new(Tone::Warning, detail).title(title).action(buttons).into_any_element());
        }
        notices.extend(self.marks.update(cx, |marks, cx| marks.bar(cx)).map(IntoElement::into_any_element));
        notices
    }
}
