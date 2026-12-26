"use strict";
const i18n = require("i18next").createInstance();
i18n.init({
  lng: "zh-CN",
  resources: { "zh-CN": { translation: {
    backend: require("../../../../desktop/locales/base/zh-CN/backend.json"),
    settings: require("../../../../desktop/locales/base/zh-CN/settings.json"),
    games: require("../../../../desktop/locales/base/zh-CN/games.json"),
    arknights: require("../../../../desktop/locales/base/zh-CN/arknights.json"),
  } } },
  initAsync: false,
  interpolation: { escapeValue: false }
});
module.exports = i18n;
