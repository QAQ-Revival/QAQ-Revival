import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { Icon } from "../../components/Icon.jsx";
import { normalizeSearchValue } from "../characters/model/characterHelpers.js";
import { BundleQuestion, useStoryImpact } from "./ArknightsStoryRelations.jsx";

export function bundleName(key, sections = []) {
  const file = key.split("/").at(-1).replace(/\.ab$/i, "");
  const skin = sections.find(section => section.aliases?.some(alias => alias.replace(/[@#]/g, "_").toLowerCase() === file.replace(/[@#]/g, "_")));
  if (key.startsWith("arts/dynchars/")) return t("arknights.preview.labels.dynamic") + " · " + (skin?.nameZh || skin?.name || (/_[12]$/.test(file) ? t("arknights.preview.labels.original") : file));
  if (key.startsWith("chararts/")) return t("arknights.preview.labels.original") + " · " + file;
  if (key.startsWith("skinpack/")) return t("arknights.library.types.skins") + " · " + file;
  if (key.startsWith("avg/images/")) return file.replace(/^(\d+)_i(\d+)(?:_(\d+))?$/i,
    (_, album, image, variant) => "CG " + album + " · " + image + (variant ? " · " + variant : ""));
  if (file === "char_empty") return t("arknights.categories.blank");
  if (key.startsWith("avg/characters/")) return file.replace(/^avg_npc_(\d+)(?:_(\d+))?$/, (_, id, variant) => variant ? "NPC " + id + " · " + variant : "NPC " + id);
  return file;
}

export function bundleSummary(bundles) {
  const enabled = bundles.filter(bundle => bundle.enabled).length;
  const state = !enabled ? "disabled" : enabled === bundles.length ? "full" : "partial";
  return t(`arknights.library.${state}`) + " · " + enabled + "/" + bundles.length;
}

// Both entry points operate on the same logical keys. The folder-level
// switch keeps its selection on disable; these explicit bulk actions set it.
export function ArknightsBundles({ modName, characterName, bundles, total, onChanged, children, storyIndex, compact = false, label, previewKey, onPreview, packageEnabled }) {
  const impact = useStoryImpact(storyIndex);
  const [query, setQuery] = React.useState("");
  const [onlyConflicts, setOnlyConflicts] = React.useState(false);
  const [busy, setBusy] = React.useState(false);
  const [pending, setPending] = React.useState(null);
  const [error, setError] = React.useState("");
  const enabled = packageEnabled === undefined ? bundles.filter(b => b.enabled).length : Number(packageEnabled);
  const needle = normalizeSearchValue(query);
  const rows = bundles.filter(b => (!onlyConflicts || b.conflict) && (!needle || normalizeSearchValue((b.group || "") + b.name + b.key).includes(needle)));
  const bulk = bundles.length === total ? null : bundles.map(b => b.key);
  const groups = new Map();
  for (const bundle of bundles) {
    if (!groups.has(bundle.group)) groups.set(bundle.group, []);
    groups.get(bundle.group).push(bundle);
  }
  const locked = busy || !!pending;
  const searchLabel = t(onPreview ? "arknights.library.findResource" : "arknights.library.find");
  async function apply(keys, enable, confirmedConflictIds) {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      // A conflict retry continues the same approved selection.
      if (!confirmedConflictIds && !(await impact.confirm([{ characterName, modName, bundles, keys, enable }]))) return;
      const result = await window.api.arknightsSetBundles({ characterName, modName, keys, enable, confirmedConflictIds });
      if (!result?.success && result?.conflicts?.length) {
        setPending({ keys, enable, conflicts: result.conflicts });
        return;
      }
      setPending(null);
      if (!result?.success) throw Error(result?.error || t("mods.errors.read"));
      await onChanged?.();
      if (result.reloadError) setError(t("arknights.reloadToggleFailed", { error: result.reloadError }));
    } catch (failure) {
      setPending(null);
      setError(failure.message);
    } finally {
      setBusy(false);
    }
  }
  function toggle(bundle) {
    return <button type="button" role="switch" data-ak-bundle={bundle.key}
      aria-label={[bundle.group, bundle.name || bundleName(bundle.bundle || bundle.key)].filter(Boolean).join(" · ")} disabled={locked}
      aria-checked={bundle.enabled} className={`toggle-switch-refined ${bundle.enabled ? "active" : ""}`}
      onClick={event => { event.stopPropagation(); apply([bundle.key], !bundle.enabled); }} />;
  }
  const retry = () => apply(pending.keys, pending.enable, pending.conflicts.map(c => c.id));
  const conflicts = pending && [...new Set(pending.conflicts.flatMap(c => c.mods))];
  if (compact) return <>
    {bundles.length === 1 ? toggle(bundles[0]) :
      <button type="button" role="switch" aria-checked={enabled > 0} disabled={locked}
        aria-label={label || modName} title={bundles.length ? bundleSummary(bundles) : t("arknights.library.wholeMod")}
        className={`toggle-switch-refined${enabled ? " active" : ""}`}
        onClick={event => { event.stopPropagation(); apply(bulk, enabled === 0); }} />}
    {impact.dialog}
    {pending && !busy && <BundleQuestion title={t("arknights.library.conflict", { count: pending.conflicts.length })}
      items={conflicts} action={t("common.actions.confirm")} onAnswer={ok => ok ? retry() : setPending(null)} />}
    {error && <span className="ak-bundle-error" role="alert">{error}</span>}
  </>;
  return <div className="ak-bundles" aria-busy={busy}>
    {impact.dialog}
    <div className="ak-bundle-actions">
      <span>{children ? bundleSummary(bundles) : groups.size === 1 ? bundles[0].group : ""}</span>
      <button type="button" className="btn btn-sm" disabled={locked || enabled === bundles.length} onClick={() => apply(bulk, true)}>{t("arknights.library.enableAll")}</button>
      <button type="button" className="btn btn-sm" disabled={locked || !enabled} onClick={() => apply(bulk, false)}>{t("arknights.library.disableAll")}</button>
    </div>
    {(query || onlyConflicts || bundles.length > 6 || bundles.some(bundle => bundle.conflict)) && <div className="ak-bundle-search">
      <div className="search-field">
        <Icon name="search" size={14} />
        <input type="search" value={query} onChange={event => setQuery(event.target.value)} aria-label={searchLabel} placeholder={searchLabel} />
      </div>
      <label><input type="checkbox" checked={onlyConflicts} onChange={event => setOnlyConflicts(event.target.checked)} />{t("arknights.library.onlyConflicts")}</label>
    </div>}
    {pending && <div className="ak-bundle-confirm" role="alert">
      <strong>{t("arknights.library.conflict", { count: pending.conflicts.length })}</strong>
      <p>{conflicts.join(" · ")}</p>
      <button type="button" className="btn btn-sm" disabled={busy} onClick={() => setPending(null)}>{t("common.actions.cancel")}</button>
      <button type="button" className="btn btn-sm btn-primary" disabled={busy} onClick={retry}>{t("common.actions.confirm")}</button>
    </div>}
    {error && <p className="ak-bundle-error" role="alert">{error}</p>}
    <div className="ak-bundle-list">
      {!rows.length && <p>{t("characters.search.noMatches")}</p>}
      {rows.map((bundle, i) => <div key={bundle.key} className="ak-bundle-entry">
        {groups.size > 1 && bundle.group && rows[i - 1]?.group !== bundle.group && <div className="ak-bundle-group">
          <strong>{bundle.group}</strong>
          {(() => {
            const group = groups.get(bundle.group);
            if (group.length === 1) return null;
            const selected = group.filter(b => b.enabled).length;
            const keys = group.map(b => b.key);
            return <>
              <span>{selected}/{group.length}</span>
              {selected < group.length && <button type="button" className="link-btn" disabled={locked}
                onClick={() => apply(keys, true)}>{t("arknights.library.enableAll")}</button>}
              {selected > 0 && <button type="button" className="link-btn" disabled={locked}
                onClick={() => apply(keys, false)}>{t("arknights.library.disableAll")}</button>}
            </>;
          })()}
        </div>}
        <div className="ak-bundle-row">
          {onPreview ? <button type="button" className="ak-work-preview-link" title={bundle.bundle || bundle.key}
            aria-current={bundle.key === previewKey || undefined} onClick={() => onPreview(bundle.key)}>{bundle.name}</button> :
            <span title={bundle.bundle || bundle.key}>{bundle.name}</span>}
          {bundle.conflict && <span className="subject-stacked" title={t("arknights.categories.stacked")}><Icon name="alert" size={14} /></span>}
          {toggle(bundle)}
        </div>
        {children?.(bundle)}
      </div>)}
    </div>
  </div>;
}
