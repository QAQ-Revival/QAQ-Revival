import { t } from "../../../shared/i18n/index.mjs";

// What a part of an outfit is called: its role, and for the default look's artwork which elite
// stage it is the picture of.
const STAGES = { "1": "stageDefault", "1+": "stageElite1", "2": "stageElite2" };
export function partName(part) {
  if (!["illustration", "dynamic", "battle", "base"].includes(part.kind)) return "";
  const name = t(`arknights.library.parts.${part.kind}`);
  return STAGES[part.stage] ? t(`arknights.preview.labels.${STAGES[part.stage]}`) + " · " + name : name;
}

export function resourceParts(bundles, sections) {
  const normalized = value => value.toLowerCase().replace(/[@#]/g, "_");
  const roles = ["illustration", "dynamic", "battle", "base"];
  return bundles.map(bundle => {
    const skin = bundle.skin || "";
    const outfit = skin && sections.find(section => section.aliases?.some(alias => normalized(alias) === normalized(skin)));
    const form = { char_002_amiya: "caster", char_1001_amiya2: "warrior", char_1037_amiya3: "medic" }[skin];
    const group = !skin ? "" : outfit?.nameZh || outfit?.name || (form ? t(`arknights.preview.forms.${form}`) :
      /^char_\d+_[a-z0-9]+$/.test(skin) ? t("arknights.preview.labels.original") : skin);
    const name = partName(bundle) || bundle.resourceName || "";
    return { ...bundle, group, name };
  }).sort((a, b) => a.group.localeCompare(b.group, undefined, { numeric: true }) ||
    roles.indexOf(a.kind) - roles.indexOf(b.kind) || a.key.localeCompare(b.key, "en", { numeric: true }));
}
