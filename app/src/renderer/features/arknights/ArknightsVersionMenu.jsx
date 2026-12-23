import React from "react";
import { createPortal } from "react-dom";
import { t } from "../../../shared/i18n/index.mjs";
import { Icon } from "../../components/Icon.jsx";
import { BundleQuestion } from "./ArknightsStoryRelations.jsx";
import { modTitle } from "./parts.js";

const label = (id, values) => t("arknights.version." + id, values);

function EditDialog({ field, version, value, onSave, onClose }) {
  const ref = React.useRef(null);
  const [draft, setDraft] = React.useState(value);
  const [saving, setSaving] = React.useState(false);
  React.useLayoutEffect(() => {
    const node = ref.current;
    node.showModal();
    return () => node.close();
  }, []);
  const title = label(field === "name" ? "rename" : "notes");
  const Field = field === "name" ? "input" : "textarea";
  return createPortal(<dialog ref={ref} className="modal-content ak-version-edit" aria-label={title}
    onKeyDown={event => event.stopPropagation()} onClick={event => event.stopPropagation()}
    onCancel={event => { event.preventDefault(); if (!saving) onClose(); }}>
    <form onSubmit={async event => {
      event.preventDefault();
      if (saving) return;
      setSaving(true);
      if (await onSave(draft.trim())) onClose(); else setSaving(false);
    }}>
      <h2 className="dialog-title">{title}</h2>
      <div className="dialog-body">
        <Field className={field === "name" ? "input" : "input ak-version-notes"} aria-label={title} autoFocus maxLength={field === "name" ? 160 : 4000}
          rows={field === "name" ? undefined : 6} value={draft} placeholder={modTitle(version.mod)} onChange={event => setDraft(event.target.value)} />
      </div>
      <div className="dialog-actions">
        <button type="button" className="btn" disabled={saving} onClick={onClose}>{t("common.actions.cancel")}</button>
        <button type="submit" className="btn btn-primary" disabled={saving || (field === "name" && !draft.trim())}>{t("common.actions.save")}</button>
      </div>
    </form>
  </dialog>, document.body);
}

// What can be done with one version besides using it: its name and notes, its folder, its source,
// a reload in the running game, the conversion tools and its removal. Both windows use it.
export function useVersionMenu({ notify, onChanged, onTools }) {
  const [menu, setMenu] = React.useState(null);
  const [edit, setEdit] = React.useState(null);
  const [removing, setRemoving] = React.useState(null);
  const latest = React.useRef(0);
  const box = React.useRef(null);
  React.useEffect(() => {
    if (!menu) return;
    const close = event => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopImmediatePropagation();
      setMenu(null);
    };
    window.addEventListener("keydown", close, true);
    return () => window.removeEventListener("keydown", close, true);
  }, [menu]);
  // Keep the menu inside the window, whichever edge it was opened at.
  React.useLayoutEffect(() => {
    const node = box.current;
    if (!node) return;
    const { width, height } = node.getBoundingClientRect();
    node.style.left = Math.max(8, Math.min(menu.x, window.innerWidth - width - 8)) + "px";
    node.style.top = Math.max(8, Math.min(menu.y, window.innerHeight - height - 8)) + "px";
  }, [menu]);
  async function open(version, event) {
    event.preventDefault();
    event.stopPropagation();
    const ticket = ++latest.current;
    const place = event.currentTarget.getBoundingClientRect();
    const at = event.type === "contextmenu" ? { x: event.clientX, y: event.clientY } : { x: place.right - 220, y: place.bottom + 4 };
    setMenu({ version, ...at, details: null });
    const result = await window.api.arknightsVersion(version.owner).catch(() => null);
    if (latest.current === ticket && result?.success) setMenu(current => current && { ...current, details: result });
  }
  async function run(work, done) {
    try {
      const result = await work();
      if (!result?.success) throw Error(result?.error || t("common.errors.unknown"));
      if (done) notify?.({ type: "success", message: done(result) });
      await onChanged?.();
      return true;
    } catch (error) {
      notify?.({ type: "error", message: error.message });
      return false;
    }
  }
  const { version, details } = menu || {};
  const shared = (version?.mod.arknightsScope?.bundles || version?.mod.bundles || []).length > 1;
  const act = action => () => { setMenu(null); action(); };
  const { characterName, modName } = version?.owner || {};
  const element = <>
    {menu && createPortal(<div className="mod-context-backdrop" onClick={() => setMenu(null)} onContextMenu={event => { event.preventDefault(); setMenu(null); }}>
      <div ref={box} className="mod-context-menu ak-version-menu" role="menu" onClick={event => event.stopPropagation()}>
        {(details?.tags.length > 0 || details?.notes || details?.archiveInfo) && <div className="ak-version-about">
          {details.tags.length > 0 && <span>{details.tags.map(tag => "#" + tag).join(" ")}</span>}
          {details.notes && <p>{details.notes}</p>}
          {["file", "password"].filter(field => details.archiveInfo?.[field]).map(field => <button type="button" key={field} title={t("settings.logs.copy")}
            onClick={() => navigator.clipboard.writeText(details.archiveInfo[field])}>{label("archive." + field, { value: details.archiveInfo[field] })}</button>)}
        </div>}
        {version.enabled && <button type="button" role="menuitem" onClick={act(() => run(() => window.api.arknightsReloadMod(version.owner), result => t("arknights.reloaded", result)))}>{t("arknights.reloadMod")}</button>}
        <button type="button" role="menuitem" onClick={act(() => setEdit({ version, field: "name", value: modTitle(version.mod) }))}>{t("common.actions.rename")}</button>
        <button type="button" role="menuitem" disabled={!details} onClick={act(() => setEdit({ version, field: "notes", value: details.notes || "" }))}>{label("notes")}</button>
        <button type="button" role="menuitem" onClick={act(() => window.api.openModFolder(characterName, modName))}>{label("folder")}</button>
        {details?.sourceUrl && <button type="button" role="menuitem" onClick={act(() => window.api.openExternalUrl(details.sourceUrl))}>{label("source")}</button>}
        {window.overlayApi?.openManagerView && <button type="button" role="menuitem" onClick={act(() => window.overlayApi.openManagerView(characterName, modName))}>{t("overlay.library.showManager")}</button>}
        {onTools && <button type="button" role="menuitem" onClick={act(() => onTools({ name: modName, displayName: modTitle(version.mod), characterName }))}>{t("arknights.tools")}</button>}
        <div className="mod-context-menu-content" />
        {shared ? <div className="ak-version-about"><p>{label("shared")}</p></div> :
          <button type="button" role="menuitem" className="mod-context-menu-delete" onClick={act(() => setRemoving(version))}>{t("common.actions.delete")}</button>}
      </div>
    </div>, document.body)}
    {edit && <EditDialog key={edit.field + edit.version.id} {...edit} onClose={() => setEdit(null)} onSave={value => run(() => edit.field === "name"
      ? window.api.renameMod(edit.version.owner.characterName, edit.version.owner.modName, value)
      : window.api.arknightsVersion({ ...edit.version.owner, notes: value }))} />}
    {removing && <BundleQuestion title={label("remove", { name: modTitle(removing.mod) })} description={t("mods.delete.recycleHint")} items={[]}
      action={t("common.actions.recycle")} onAnswer={ok => {
        setRemoving(null);
        if (ok) run(() => window.api.deleteMod(removing.owner.characterName, removing.owner.modName, removing.group?.key), () => t("mods.delete.recycled"));
      }} />}
  </>;
  return { open, element };
}

export function VersionMenuButton({ onOpen }) {
  return <button type="button" className="icon-btn icon-btn-sm" data-ak-version-menu="" aria-haspopup="menu" title={label("more")} aria-label={label("more")} onClick={onOpen}>
    <Icon name="more" size={15} />
  </button>;
}
