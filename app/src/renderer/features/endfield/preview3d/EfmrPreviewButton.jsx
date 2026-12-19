import React from "react";
import { t } from "../../../../shared/i18n/index.mjs";
import { Icon } from "../../../components/Icon.jsx";

const Preview = React.lazy(() => import("./EfmrPreview.jsx"));

export default function EfmrPreviewButton({ characterName, mod }) {
  const [open, setOpen] = React.useState(false);
  return <>
    <button type="button" className="btn btn-sm" style={{ margin: "10px 14px 0", flex: "none" }}
      aria-haspopup="dialog" onClick={() => setOpen(true)}>
      <Icon name="box" size={15} />{t("mods.efmr3d.title")}
    </button>
    {open && <React.Suspense fallback={null}>
      <Preview characterName={characterName} mod={mod} onClose={() => setOpen(false)} />
    </React.Suspense>}
  </>;
}
