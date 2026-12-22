import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { Switch, Row } from "../settings/SettingsControls.jsx";
import { comparisonSides, modTitle } from "./parts.js";

const hd = key => t("arknights.quality." + key);

export function useQuality(characterName) {
  const [policy, setPolicy] = React.useState(null);
  const [error, setError] = React.useState("");
  const [saving, setSaving] = React.useState(false);
  const version = React.useRef(0);
  const read = React.useCallback(async change => {
    const ticket = ++version.current;
    if (change) setSaving(true);
    try {
      const result = await window.api.arknightsQuality({ characterName, ...change });
      if (version.current !== ticket) return;
      if (!result.success) throw Error(result.error);
      setPolicy(result);
      setError("");
    } catch (e) {
      if (version.current === ticket) setError(e.message);
    } finally { if (version.current === ticket) setSaving(false); }
  }, [characterName]);
  React.useEffect(() => {
    const update = () => read();
    update();
    window.addEventListener("focus", update);
    return () => { version.current++; window.removeEventListener("focus", update); };
  }, [read]);
  const operator = !!policy?.operators.length;
  const permitted = policy?.enabled && !policy.operators.some(id => policy.disabledOperators.includes(id));
  function enabled(key) {
    if (!policy) return true;
    const bundle = key.split("::")[0];
    return !!permitted && !policy.disabledParts.includes(key) && !policy.disabledParts.includes(bundle) &&
      !policy.disabledOperators.includes(bundle.match(/char_\d+_[a-z0-9]+/i)?.[0]);
  }
  return { policy, operator, permitted, enabled, error, saving, update: read };
}

export function QualitySwitch({ state, part }) {
  const scope = part ? "part" : "operator";
  const blocked = !state.policy?.enabled || (part && !state.permitted);
  const title = hd(scope);
  return <label className="ak-hd-switch" title={blocked ? hd("blocked") : hd("hint")}>
    {title}
    <Switch label={title} checked={part ? state.enabled(part.key) : !!state.permitted}
      disabled={blocked || state.saving} onChange={enabled => state.update({ scope, part: part?.key, enabled })} />
  </label>;
}

export function QualitySettings({ children }) {
  const state = useQuality();
  return <>
    <Row title={hd("global")} description={hd("description")} details={state.error && <p role="alert">{state.error}</p>}>
      <Switch label={hd("global")} disabled={!state.policy || state.saving} checked={!!state.policy?.enabled}
        onChange={enabled => state.update({ scope: "global", enabled })} />
    </Row>
    <div inert={!state.policy?.enabled} className="ak-original-setting">{children}</div>
  </>;
}

export function useComparison(part, scope) {
  const [comparison, setComparison] = React.useState(null);
  async function compare(version, quality = false) {
    const initial = comparisonSides(part, version);
    if (!quality && initial[0] === initial[1]) return;
    const base = version?.id ?? null;
    setComparison({ base, pending: true });
    try {
      const response = await window.api.arknightsOpenComparison({
        key: part.key, title: part.owner + " · " + part.title, initial, quality,
        characterName: scope.original(part).characterName,
        versions: part.versions.map(v => ({ ...v.owner, title: modTitle(v.mod) }))
      });
      if (!response.success) throw Error(response.error);
      setComparison(null);
    } catch (e) {
      setComparison({ base, error: e.message });
    }
  }
  return { comparison, compare: scope.audio ? null : compare };
}
