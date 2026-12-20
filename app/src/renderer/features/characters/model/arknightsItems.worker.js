import { categoryItems } from "./arknightsItems.js";
import { setLanguage } from "../../../../shared/i18n/index.mjs";

// Only immutable game data crosses this boundary. Installed Mods and switches
// are joined in the window, so a toggle never rescans or re-sorts game files.
self.onmessage = ({ data: { files, names, refs, language } }) => {
  setLanguage(language);
  const items = categoryItems({ category: "all", listings: { files }, names, refs });
  self.postMessage(items);
};
