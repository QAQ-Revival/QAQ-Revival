import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { Icon } from "../../components/Icon.jsx";

const ArknightsPreviewWindow = React.lazy(() => import("./ArknightsModPreview.jsx").then(module => ({ default: module.ArknightsPreviewWindow })));

// The operator's own resources in the game, and any bundle file the user picks, in the same preview
// as the Mods. A picked file reaches the main process only through its own dialog.
export function ArknightsResourceEntries({ characterName, notify }) {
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
      <button type="button" className="chip sort-option ak-resource-entry" onClick={() => setOpen({ source: { kind: "game", characterName }, title: t("arknights.preview.gameTitle", { name: characterName }), byOutfit: true })}>
        <Icon name="layers" size={13} />
        {t("arknights.preview.gameResources")}
      </button>
      <button type="button" className="chip sort-option ak-resource-entry" onClick={pickFile}>
        <Icon name="file" size={13} />
        {t("arknights.preview.openBundle")}
      </button>
      {open && <React.Suspense fallback={null}>
          <ArknightsPreviewWindow {...open} onClose={() => setOpen(null)} />
        </React.Suspense>}
    </>;
}
