import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { getModTypeLabels } from "../../lib/modPresentation.js";
import { contentSummary, conversionHint, resourceParts } from "./modLibrary.js";
import { ArknightsBundles, bundleName, bundleSummary } from "./ArknightsBundles.jsx";

const label = id => t(`arknights.library.types.${id}`);

export function ArknightsContentTabs({ menu }) {
  if (!menu.tabs.length || menu.tabs[0].count === 0) return null;
  return <div className="ak-content-nav">
    <div className="ak-content-tabs" role="group" aria-label={t("mods.types.label")}>
      {menu.tabs.map(({ id, count }) => <button type="button" key={id}
        className="chip sort-option" data-ak-type={id}
        aria-pressed={menu.type === id} onClick={() => menu.select({ type: id, detail: "" })}>
        {label(id)} <span>{count}</span>
      </button>)}
    </div>
    {(menu.options.length > 1 || menu.detail || (menu.type === "all" && menu.options.length === 1 && menu.tabs.length > 2)) && <div className="ak-content-details" role="group" aria-label={t("arknights.library.narrow")}>
      <button type="button" className="chip sort-option" aria-pressed={!menu.detail} onClick={() => menu.select({ type: menu.type, detail: "" })}>
        {t("arknights.library.noLimit")}
      </button>
      {menu.options.map(option => <button key={option.id} type="button" data-ak-detail={option.id}
        className="chip sort-option" aria-pressed={menu.detail === option.id}
        onClick={() => menu.select({ type: menu.type, detail: option.id })}>{option.name}</button>)}
    </div>}
  </div>;
}

export function ArknightsContentHeading({ heading }) {
  return heading ? <h3 className="ak-content-heading">{label(heading.id)} <small>{heading.count}</small></h3> : null;
}

export function ArknightsScope({ mod, sections, characterName, onChanged }) {
  const scope = mod.arknightsScope;
  if (!scope) return null;
  const names = contentSummary(mod, sections);
  const types = getModTypeLabels(mod).join(" · ");
  const bundles = resourceParts(scope.bundles || [], sections, mod.conflicts || []).map(part =>
    part.name ? part : { ...part, name: bundleName(part.bundle || part.key, sections) });
  return <div className="ak-content-scope">
    {bundles.length <= 1 && <div><strong>{types}</strong>{names && <span>{names}</span>}</div>}
    {scope.needsConversion && <p className="ak-preview-note">{conversionHint(mod)}</p>}
    {bundles.length > 1 && <details className="ak-content-pack" key={mod.name} open={bundles.length <= 8}>
      <summary>{t("arknights.library.selection")} <small>{bundleSummary(bundles)}</small></summary>
      <ArknightsBundles characterName={characterName} modName={mod.name} bundles={bundles} total={bundles.length} onChanged={onChanged} />
    </details>}
  </div>;
}
