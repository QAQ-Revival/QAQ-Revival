import { t } from "../../../shared/i18n/index.mjs";
import React from "react";
import { Icon } from "../../components/Icon.jsx";

function Count({ value }) {
  return value > 0 && (
    <span className="settings-category-count" title={t("games.updates.availableCount", { count: value })}>
      {value}
    </span>
  );
}

// One group of pages under a quiet label. `state` belongs to a Mod loader that shares its game with others: the label
// then says whether it is in use and folds its pages, which start out folded while the loader is not. The page that is
// showing always keeps its group open.
function NavModule({ module, state, current, attribute, counts = {}, disabled, onChoose }) {
  const [choice, setChoice] = React.useState(null);
  const listId = React.useId();
  const holdsCurrent = module.pages.some((item) => item.id === current);
  // Switching the loader sets the group back to what fits its new state.
  React.useEffect(() => setChoice(null), [state]);
  const open = !state || holdsCurrent || (choice ?? state === "enabled");
  const total = module.pages.reduce((sum, item) => sum + (counts[item.id] || 0), 0);
  return (
    <div className="settings-module" data-module={module.id} role="group" aria-label={module.label}>
      {state ? (
        <button
          type="button"
          className="settings-module-head is-loader"
          data-loader-state={state}
          aria-expanded={open}
          aria-controls={listId}
          disabled={holdsCurrent}
          onClick={() => setChoice(!open)}
        >
          <span>{module.label}</span>
          <span className="settings-module-state">{t(`settings.loaders.states.${state}`)}</span>
          {!open && <Count value={total} />}
          <Icon name="chevron-down" size={13} />
        </button>
      ) : (
        <div className="settings-module-head" aria-hidden="true">
          {module.label}
        </div>
      )}
      <div id={listId} className="settings-categories" hidden={!open}>
        {module.pages.map((item) => (
          <button
            key={item.id}
            type="button"
            className="settings-category"
            {...{ [attribute]: item.id }}
            aria-current={current === item.id ? "page" : undefined}
            disabled={disabled}
            onClick={() => onChoose(item.id)}
          >
            <Icon name={item.icon} size={15} />
            <span>{item.label}</span>
            <Count value={counts[item.id]} />
          </button>
        ))}
      </div>
    </div>
  );
}

export { NavModule };
