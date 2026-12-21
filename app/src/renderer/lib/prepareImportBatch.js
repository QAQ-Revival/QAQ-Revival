import { t } from "../../shared/i18n/index.mjs";
import { getBatchImportDisplayPath } from "./batchImportPlan.js";

// Both import reviews keep their original selection order. Each retry has
// local IPC indices, but only replaces the corresponding locked positions.
export async function prepareImportBatch(items, setReview, api = window.api) {
  const rows = items.map(item => ({
    name: item.name,
    importDisplayPath: getBatchImportDisplayPath(item),
    status: "pending",
  }));
  const update = patch => setReview(prev => prev && { ...prev, ...patch });
  update({ phase: "decrypting", decryptProgress: rows.slice() });
  const results = new Array(items.length);
  let indices = items.map((_, i) => i);
  let passwords;
  while (indices.length) {
    const round = indices;
    const cleanup = api.onBatchDecryptProgress?.(data => {
      const index = round[data.idx];
      if (index === undefined) return;
      rows[index] = { ...rows[index], ...data };
      update({ decryptProgress: rows.slice() });
    });
    try {
      const response = await api.batchDecryptAll({
        items: round.map(i => items[i]),
        ...(passwords && { passwords }),
      });
      for (const [j, index] of round.entries()) {
        results[index] = response.results[j];
      }
    } catch (error) {
      if (!passwords) throw error;
      for (const index of round) {
        results[index] = { ...results[index], needsPassword: false, error: error.message };
      }
    } finally {
      cleanup?.();
    }
    const locked = round.filter(index => results[index]?.needsPassword);
    if (!locked.length) break;
    const wrong = !!passwords;
    passwords = undefined;
    const answers = await new Promise(submit => update({
      passwordPrompt: {
        submit,
        ready: results.filter(result => result?.success).length,
        entries: locked.map(index => ({ index, name: getBatchImportDisplayPath(items[index]) || items[index].name, wrong })),
      },
    }));
    update({ passwordPrompt: null });
    indices = locked.filter(index => answers[index]);
    const skipped = locked.filter(index => !answers[index]).map(index => items[index].path);
    if (skipped.length) api.noteSkippedArchives?.(skipped)?.catch(() => {});
    for (const index of locked) {
      if (!answers[index]) {
        results[index] = { ...results[index], needsPassword: false, error: t("characters.import.passwordSkipped") };
        rows[index] = { ...rows[index], status: "skipped", error: null };
      }
    }
    passwords = indices.map(index => answers[index]);
  }
  return { results };
}
