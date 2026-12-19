import React from "react";
import { t } from "../../../../shared/i18n/index.mjs";
import { Icon } from "../../../components/Icon.jsx";
import { categories } from "../model/arknightsCategories.js";

const categoryName = id => t(`arknights.categories.${id}`);

export function ArknightsCategories({ view, rail = false }) {
  if (!view) return null;
  if (rail) return (
    <select className="select character-rail-category" aria-label={t("arknights.categories.label")}
      value={view.category} onChange={event => view.select(event.target.value)}>
      {categories.map(id => <option key={id} value={id}>{categoryName(id)}</option>)}
    </select>
  );
  return (
    <div className="segmented character-categories" role="group" aria-label={t("arknights.categories.label")}>
      {categories.map(id => (
        <button key={id} type="button" data-arknights-category={id}
          aria-pressed={view.category === id} onClick={() => view.select(id)}>
          {categoryName(id)}
        </button>
      ))}
    </div>
  );
}

export function ArknightsSubjects({ view, query, target, rail = false }) {
  if (view.error || view.loading || !view.subjects.length) {
    const message = view.error || (view.loading ? t("common.status.loading")
      : query ? t("characters.search.noMatches") : t("arknights.categories.empty"));
    return <div className={rail ? "character-rail-empty" : "empty-state"} role="status">{message}</div>;
  }
  return (
    <div className="character-subjects">
      {view.subjects.map(({ key, name, path, mods, enabled }) => (
        <section className="character-subject" key={key} data-subject={key}>
          <header title={path || name}>
            <strong>{name}</strong>
            {enabled > 1 && <span className="subject-stacked" title={t("arknights.categories.stacked")} aria-label={t("arknights.categories.stacked")}>
              <Icon name="alert" size={14} />
            </span>}
            <span className="character-rail-count"
              title={t("arknights.categories.enabled", { active: enabled, total: mods.length })}>
              {enabled}/{mods.length}
            </span>
          </header>
          {path && !rail && <div className="subject-path" title={path}>{path}</div>}
          {mods.map(mod => {
            const { characterName, modName } = mod;
            const status = t(mod.enabled ? "common.status.enabled" : "common.status.disabled");
            const open = t("arknights.categories.open", { character: characterName, mod: modName });
            const current = target?.subjectKey === key && target.characterName === characterName && target.modName === modName;
            return (
              <button type="button" key={characterName + "/" + modName}
                className={`character-rail-item subject-mod${mod.enabled ? " is-lit" : ""}`}
                title={`${name} · ${open} · ${status}`}
                aria-label={`${name} · ${open} · ${status}`}
                data-character={characterName} data-subject-mod={modName}
                aria-current={current || undefined}
                onClick={() => view.open(mod, key)}>
                <span className="character-rail-avatar">
                  {rail ? modName.charAt(0).toUpperCase() : <Icon name={mod.enabled ? "check" : "box"} size={15} />}
                </span>
                <span className="character-rail-name">{modName}<small>{characterName}</small></span>
                {!rail && <Icon name="chevron-right" size={14} />}
              </button>
            );
          })}
        </section>
      ))}
    </div>
  );
}
