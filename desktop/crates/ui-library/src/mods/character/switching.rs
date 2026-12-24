//! Switching Mods on and off.
//!
//! Everything one click switches goes out as one request list, those to switch off first, so
//! that a swap is no conflict.

use std::collections::HashMap;

use qaqr_core::{
    api::mods::{BUSY, ModSwitch, ToggleState, Toggled, confirm_mod_conflicts, toggle_mods},
    error::{Result, error_code},
    task,
    view::{
        character_list::CharacterPreferences,
        overlap::{self, ExclusiveMode},
        switches,
    },
};
use qaqr_ui::prelude::*;

use super::CharacterMods;
use crate::mods::say;

/// What the user is told once the switches are done.
enum Purpose {
    /// One Mod. `displaced` were switched off for it by the page.
    One { name: String, displaced: Vec<String> },
    Several { enable: bool },
    /// Something that follows from what was told already.
    Quiet,
}

impl CharacterMods {
    fn say_queued(enable: bool, cx: &mut Context<Self>) {
        say::info(t!(if enable { "mods.queue.enabling" } else { "mods.queue.disabling" }), cx);
    }

    /// Clicks the switch of a Mod.
    pub fn switch(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(item) = self.get(name).cloned() else { return };
        let state = self.state(&item);
        if state.dormant {
            return say::info(
                t!("mods.loaders.dormantHint", loader = item.loader_label.as_deref().unwrap_or_default()),
                cx,
            );
        }
        let enable = !state.on;
        let displaced = if enable { self.displaced_by(&item) } else { Vec::new() };
        let mut sent = Vec::new();
        for other in &displaced {
            if self.switches.request(other, false) {
                sent.push(ModSwitch { mod_name: other.clone(), enable: false, displace: false });
            }
        }
        let displace = enable
            && self.exclusive() == ExclusiveMode::Part
            && overlap::is_checked_by_service(&item, &self.loaders.loaders);
        if self.switches.request(name, enable) {
            sent.push(ModSwitch { mod_name: name.into(), enable, displace });
        } else if self.switches.wanted(name) != Some(enable) {
            // Another window's request for it is on its way.
            Self::say_queued(!enable, cx);
        }
        self.send(sent, Purpose::One { name: name.into(), displaced }, cx);
    }

    /// Names of the Mods that go off when `item` is enabled, as far as the page decides it.
    fn displaced_by(&self, item: &qaqr_core::api::mods::Mod) -> Vec<String> {
        let mode = self.exclusive();
        let enabled = overlap::displaced_by(&self.mods, item, mode, &self.loaders.loaders);
        let mut names: Vec<_> = enabled.into_iter().map(|index| self.mods[index].name.clone()).collect();
        if mode == ExclusiveMode::Character {
            // Those that are only just being enabled.
            let starting = self.mods.iter().filter(|other| {
                !other.enabled && other.name != item.name && self.switches.wanted(&other.name) == Some(true)
            });
            names.extend(starting.map(|other| other.name.clone()));
        }
        names.retain(|name| self.switches.wanted(name) != Some(false));
        names
    }

    /// Switches several Mods to one state. Those that have it already are left out.
    pub fn switch_many(&mut self, names: &[SharedString], enable: bool, cx: &mut Context<Self>) {
        let mut sent = Vec::new();
        for name in names {
            let Some(state) = self.get(name).map(|item| self.state(item)) else { continue };
            if state.dormant || state.on == enable {
                continue;
            }
            if self.switches.request(name, enable) {
                sent.push(ModSwitch { mod_name: name.to_string(), enable, displace: false });
            }
        }
        self.send(sent, Purpose::Several { enable }, cx);
    }

    /// Keeps one loader's Mods of an outfit and switches the others' off.
    pub fn keep_loader(&mut self, conflict: usize, loader: &str, cx: &mut Context<Self>) {
        let Some(conflict) = self.loader_conflicts.get(conflict) else { return };
        let others = conflict.loaders.iter().filter(|(index, _)| self.loaders.loaders[*index].id != loader);
        let names: Vec<SharedString> =
            others.flat_map(|(_, mods)| mods).map(|index| self.mods[*index].name.clone().into()).collect();
        self.switch_many(&names, false, cx);
    }

    /// Puts back what a click in single-select mode changed.
    fn undo_displaced(&mut self, name: &str, displaced: &[String], cx: &mut Context<Self>) {
        let mut sent = Vec::new();
        let back = displaced.iter().map(|other| (other.as_str(), true));
        for (name, enable) in std::iter::once((name, false)).chain(back) {
            if self.switches.request(name, enable) {
                sent.push(ModSwitch { mod_name: name.into(), enable, displace: false });
            }
        }
        self.send(sent, Purpose::Quiet, cx);
    }

    fn send(&mut self, switches: Vec<ModSwitch>, purpose: Purpose, cx: &mut Context<Self>) {
        self.count();
        self.emit_counts(cx);
        cx.notify();
        if switches.is_empty() {
            return;
        }
        let (character, overlay) = (self.character.to_string(), self.overlay);
        cx.spawn(async move |this, cx| {
            let requests = switches.clone();
            let answers = task::attempt(move || Ok(toggle_mods(&character, requests, overlay))).await;
            let answers = answers.unwrap_or_else(|error| {
                let text = error.to_string();
                switches.iter().map(|_| Err(anyhow::Error::msg(text.clone()))).collect()
            });
            let _ = this.update(cx, |this, cx| this.finish(switches, answers, purpose, cx));
        })
        .detach();
    }

    fn finish(
        &mut self,
        switches: Vec<ModSwitch>,
        answers: Vec<Result<Toggled>>,
        purpose: Purpose,
        cx: &mut Context<Self>,
    ) {
        let mut again = Vec::new();
        for (switch, answer) in switches.iter().zip(&answers) {
            let accepted = answer.is_ok();
            if let Ok(toggled) = answer {
                switches::apply(&mut self.mods, &switch.mod_name, switch.enable, toggled);
            }
            if let Some(enable) = self.switches.answered(&switch.mod_name, accepted)
                && self.switches.request(&switch.mod_name, enable)
            {
                again.push(ModSwitch { mod_name: switch.mod_name.clone(), enable, displace: false });
            }
        }
        self.count();
        self.emit_counts(cx);
        cx.notify();

        let answers: HashMap<&str, &Result<Toggled>> =
            switches.iter().map(|switch| switch.mod_name.as_str()).zip(&answers).collect();
        self.tell(&answers, &purpose, cx);
        if !again.is_empty() {
            self.send(again, Purpose::Quiet, cx);
        }
    }

    fn tell(&mut self, answers: &HashMap<&str, &Result<Toggled>>, purpose: &Purpose, cx: &mut Context<Self>) {
        let done = |toggled: &Toggled| matches!(toggled.state, ToggleState::Applied | ToggleState::AlreadyInState);
        let count = answers.values().filter(|answer| answer.as_ref().is_ok_and(done)).count();
        if !matches!(purpose, Purpose::Quiet) {
            CharacterPreferences::record_usage(&self.game_id, &self.character, count);
        }
        let failed = answers.values().filter_map(|answer| answer.as_ref().err()).find(|error| error_code(error) != Some(BUSY));
        if let Some(error) = failed {
            return say::error(t!("common.errors.operationWithReason", error = error), cx);
        }
        if let Some(error) = answers.values().filter_map(|answer| answer.as_ref().ok()?.reload.error.as_ref()).next() {
            return say::error(t!("arknights.reloadToggleFailed", error = error), cx);
        }
        match purpose {
            Purpose::One { name, displaced } => match answers.get(name.as_str()) {
                Some(Err(_)) => Self::say_queued(false, cx),
                // The page shows what waits until it is decided.
                Some(Ok(toggled)) if toggled.state == ToggleState::Pending => {}
                Some(Ok(toggled)) => {
                    let mut displaced = displaced.clone();
                    displaced.extend(toggled.displaced.iter().cloned());
                    if !displaced.is_empty() {
                        self.offer_undo(name.clone(), displaced, cx);
                    }
                }
                None => {}
            },
            Purpose::Several { enable } if count > 0 => {
                let status = t!(if *enable { "common.actions.enable" } else { "common.actions.disable" });
                say::success(t!("mods.status.batchToggled", status = status, count = count), cx);
            }
            _ => {}
        }
    }

    fn offer_undo(&mut self, name: String, displaced: Vec<String>, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let title = self.get(&name).map_or(name.clone(), |item| item.display_name.clone());
        let text = t!("mods.library.exclusiveDisplaced", modName = title, count = displaced.len());
        let undo = move |cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.undo_displaced(&name, &displaced, cx));
        };
        say::offer(text, t!("mods.library.exclusiveUndo"), undo, cx);
    }

    /// Enables a waiting Mod and switches those off that it overlaps.
    pub fn replace_conflicting(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.switches.request(name, true) {
            let switch = ModSwitch { mod_name: name.into(), enable: true, displace: true };
            self.send(vec![switch], Purpose::One { name: name.into(), displaced: Vec::new() }, cx);
        }
    }

    /// Enables every Mod that waits because of a conflict.
    pub fn confirm_conflicts(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.confirming, true) {
            return;
        }
        cx.notify();
        let (character, overlay) = (self.character.to_string(), self.overlay);
        cx.spawn(async move |this, cx| {
            let result = task::attempt(move || confirm_mod_conflicts(&character, overlay)).await;
            let _ = this.update(cx, |this, cx| {
                this.confirming = false;
                match result.map(|confirmed| confirmed.reload.error) {
                    Ok(None) => say::success(t!("mods.conflicts.confirmed"), cx),
                    Ok(Some(error)) => say::error(t!("arknights.reloadToggleFailed", error = error), cx),
                    Err(error) => say::error(error.to_string(), cx),
                }
                this.reload(cx);
                cx.notify();
            });
        })
        .detach();
    }
}
