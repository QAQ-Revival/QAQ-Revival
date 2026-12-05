import { t } from "../../shared/i18n/index.mjs";
import React from "react";

// All Mods, or one loader's. `counts` (total and per loader) adds enabled / total to every segment; "all" counts as
// enabled only what a launch loads.
function LoaderFilter({ loaders, value, onChange, counts }) {
  if (!loaders.length) return null;
  const off = loaders
    .filter((loader) => loader.enabled === false)
    .map((loader) => loader.label)
    .join(t("common.listSeparator"));
  return (
    <div className="segmented loader-filter" role="group" aria-label={t("mods.loaders.label")}>
      {[{ id: "", label: t("mods.loaders.all") }, ...loaders].map((loader) => {
        const own = counts && (loader.id ? counts.loaders?.[loader.id] : counts);
        const enabled = own?.enabledCount || 0;
        const total = own?.modCount || 0;
        return (
          <button
            type="button"
            className={`${value === loader.id ? "active" : ""} ${loader.enabled === false ? "is-off" : ""}`.trim()}
            aria-pressed={value === loader.id}
            data-loader={loader.id || "all"}
            title={[
              counts
                ? t("mods.loaders.countHint", { loader: loader.label, enabled, total })
                : loader.id
                  ? t("mods.loaders.onlyHint", { loader: loader.label })
                  : t("mods.loaders.allHint"),
              loader.enabled === false && t("mods.loaders.offHint", { loader: loader.label }),
              !loader.id && off && t("mods.loaders.allOffHint", { loaders: off }),
            ]
              .filter(Boolean)
              .join("\n")}
            onClick={() => onChange(loader.id)}
            key={loader.id}
          >
            <span className="loader-filter-label">{loader.label}</span>
            {counts && (
              <span className="loader-filter-count">
                <strong className={enabled > 0 && loader.enabled !== false ? "is-lit" : ""}>{enabled}</strong>
                {"/"}
                {total}
              </span>
            )}
          </button>
        );
      })}
    </div>
  );
}
export { LoaderFilter };
