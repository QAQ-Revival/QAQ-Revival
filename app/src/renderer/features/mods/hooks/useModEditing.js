import { t } from "../../../../shared/i18n/index.mjs";
import React from "react";
export function useModEditing({
  selectedMod,
  setToast,
  setSelectedMod,
  setMods,
  characterName,
  loadModDetails,
}) {
  const [isEditingNotes, setIsEditingNotes] = React.useState(false);
  const [notesDraft, setNotesDraft] = React.useState("");
  const [notesSaving, setNotesSaving] = React.useState(false);
  const [editingAliasSection, setEditingAliasSection] = React.useState(null);
  const [aliasDraft, setAliasDraft] = React.useState("");
  const [aliasSaving, setAliasSaving] = React.useState(false);
  async function handleSaveModNotes() {
    if (!selectedMod) return;
    setNotesSaving(true);
    try {
      const result = await window.api.setModMeta(selectedMod.path, {
        notes: notesDraft,
      });
      if (!result?.success) {
        setToast({
          type: "error",
          message: t("mods.notes.saveFailed", {
            error: result?.error || t("common.errors.unknown"),
          }),
        });
        return;
      }
      setSelectedMod((prev) =>
        prev
          ? {
              ...prev,
              notes: notesDraft,
            }
          : prev,
      );
      setMods((prev) =>
        prev.map((m) =>
          m.path === selectedMod.path
            ? {
                ...m,
                notes: notesDraft,
              }
            : m,
        ),
      );
      setIsEditingNotes(false);
      setToast({
        type: "success",
        message: notesDraft ? t("mods.notes.saved") : t("mods.notes.cleared"),
      });
    } catch (e) {
      setToast({
        type: "error",
        message: t("mods.notes.saveException", {
          message: e?.message || String(e),
        }),
      });
    } finally {
      setNotesSaving(false);
    }
  }
  async function handleSaveHotkeyAlias(section) {
    if (!selectedMod || !section) return;
    setAliasSaving(true);
    try {
      const trimmed = (aliasDraft || "").trim();
      const patch = {
        [section]: trimmed,
      };
      const result = await window.api.setModMeta(selectedMod.path, {
        hotkeyAliases: patch,
      });
      if (!result?.success) {
        setToast({
          type: "error",
          message: t("mods.hotkeys.saveNameFailed", {
            error: result?.error || t("common.errors.unknown"),
          }),
        });
        return;
      }
      const mergeAliases = (prev) => {
        const current =
          prev && typeof prev.hotkeyAliases === "object" && prev.hotkeyAliases
            ? prev.hotkeyAliases
            : {};
        const next = {
          ...current,
        };
        if (trimmed) next[section] = trimmed;
        else delete next[section];
        return {
          ...prev,
          hotkeyAliases: next,
        };
      };
      setSelectedMod((prev) => (prev ? mergeAliases(prev) : prev));
      setMods((prev) =>
        prev.map((m) => (m.path === selectedMod.path ? mergeAliases(m) : m)),
      );
      setEditingAliasSection(null);
      setAliasDraft("");
      setToast({
        type: "success",
        message: trimmed
          ? t("mods.hotkeys.nameSaved")
          : t("mods.hotkeys.defaultNameRestored"),
      });
    } catch (e) {
      setToast({
        type: "error",
        message: t("mods.hotkeys.saveNameException", {
          message: e?.message || String(e),
        }),
      });
    } finally {
      setAliasSaving(false);
    }
  }
  return {
    isEditingNotes,
    setIsEditingNotes,
    notesDraft,
    setNotesDraft,
    notesSaving,
    editingAliasSection,
    setEditingAliasSection,
    aliasDraft,
    setAliasDraft,
    aliasSaving,
    handleSaveModNotes,
    handleSaveHotkeyAlias,
  };
}
