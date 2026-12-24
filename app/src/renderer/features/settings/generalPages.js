import { t } from "../../../shared/i18n/index.mjs";

// The pages that apply to every game, in two groups: how the manager looks and behaves, then what it keeps and how to
// look after it. Page ids are stable; other views and tests open pages by them.
function getGeneralModules() {
  const page = ([id, icon, label]) => ({ id, icon, label });
  return [
    {
      id: "app",
      label: t("settings.scope.general"),
      pages: [
        ["general", "sliders", t("settings.categories.basics")],
        ["appearance", "palette", t("settings.categories.appearance")],
        ["shortcuts", "layers", t("settings.categories.overlay")],
      ].map(page),
    },
    {
      id: "upkeep",
      label: t("settings.scope.upkeep"),
      pages: [
        ["persist", "database", t("settings.categories.persist")],
        ["capabilities", "list", t("capabilities.title")],
        ["logs", "history", t("settings.logs.title")],
        ["maintenance", "wrench", t("settings.categories.maintenance")],
        ["about", "info", t("settings.categories.about")],
      ].map(page),
    },
  ];
}

export { getGeneralModules };
