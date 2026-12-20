import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { Icon } from "../../components/Icon.jsx";

const ArknightsPreviewWindow = React.lazy(() => import("./ArknightsModPreview.jsx").then(module => ({ default: module.ArknightsPreviewWindow })));

// How an operator's page is laid out: by part of the game, by whole Mod, or the game's own resources.
// The choice between parts and whole Mods is the user's and holds for every page that offers it.
// The game's own resources are a look taken from a page, not a way pages open.
export const OPERATOR_VIEWS = ["parts", "whole", "game"];
const REMEMBERED = ["parts", "whole"];
const VIEW_KEY = "qaqr.arknights.operatorView";
export function readOperatorView() {
  const stored = localStorage.getItem(VIEW_KEY);
  return REMEMBERED.includes(stored) ? stored : "parts";
}
export function saveOperatorView(view) {
  if (REMEMBERED.includes(view)) localStorage.setItem(VIEW_KEY, view);
}

// The views of an operator's page and any bundle file the user picks, in the same preview as the
// Mods. A picked file reaches the main process only through its own dialog.
export function ArknightsResourceEntries({ characterName, notify, view, views = [], onView }) {
  const [open, setOpen] = React.useState(null);
  // Card pictures of the operator on screen are drawn before the rest of the library.
  React.useEffect(() => { window.api.arknightsPreviewPrioritize(characterName); }, [characterName]);
  // The preview worker starts with the operator pages, and a Mod the pointer or the keyboard rests on
  // is listed before it is clicked.
  React.useEffect(() => {
    window.api.arknightsPreviewWarm?.();
    let timer = 0, last = "";
    const rest = event => {
      const name = event.target?.closest?.("[data-mod-name]")?.dataset.modName;
      if (!name || name === last) return;
      clearTimeout(timer);
      timer = setTimeout(() => { last = name; window.api.arknightsPreviewWarm?.({ kind: "mod", characterName, modName: name }); }, 150);
    };
    document.addEventListener("pointerover", rest);
    document.addEventListener("focusin", rest);
    return () => { clearTimeout(timer); document.removeEventListener("pointerover", rest); document.removeEventListener("focusin", rest); };
  }, [characterName]);
  async function pickFile() {
    const result = await window.api.arknightsPreviewPickFile();
    if (result?.canceled) return;
    if (!result?.success) return notify?.({ type: "error", message: result?.error || t("common.errors.unknown") });
    setOpen({ source: { kind: "file", token: result.token }, title: t("arknights.preview.fileTitle", { name: result.name }) });
  }
  return <>
      {views.length > 1 && <div className="segmented ak-view-switch" role="group" aria-label={t("arknights.views.label")}>
          {views.map(id => <button type="button" key={id} data-ak-view={id} aria-pressed={view === id}
            title={t("arknights.views.hints." + id)} onClick={() => onView(id)}>{t("arknights.views." + id)}</button>)}
        </div>}
      <button type="button" className="icon-btn ak-resource-entry" onClick={pickFile}
        title={t("arknights.preview.openBundle")} aria-label={t("arknights.preview.openBundle")}>
        <Icon name="file" size={15} />
      </button>
      {open && <React.Suspense fallback={null}>
          <ArknightsPreviewWindow {...open} onClose={() => setOpen(null)} />
        </React.Suspense>}
    </>;
}
