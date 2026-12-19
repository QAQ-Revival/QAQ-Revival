import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { Icon } from "../../components/Icon.jsx";
import { Button, Section } from "./SettingsControls.jsx";

const field = (key, values) => t("settings.efmiVulkan.runtime." + key, values);

function targets(mask) {
  if (mask == null) return field("missing");
  if (!mask) return field("none");
  return ["watermark", "menu", "card", "menuName", "cardName"]
    .filter((_, index) => mask & (1 << index))
    .map(name => t("settings.efmiVulkan.uid." + name))
    .join(field("separator"));
}

function Version({ value }) {
  if (!value) return field("missing");
  return <>{value.version}{value.build && <> <code>{value.build}</code></>}</>;
}

function Snapshot({ data }) {
  const { installed, loaded, scripts, uid, comparison, partial } = data;
  const mismatch = comparison === "versionMismatch" || comparison === "buildMismatch";
  const history = uid?.seen != null;
  return (
    <div role="status">
      <dl>
        <dt>{field("installed")}</dt><dd><Version value={installed} /></dd>
        <dt>{field("loaded")}</dt><dd><Version value={loaded} /></dd>
        {loaded && !partial && (
          <>
            <dt>{field("entries")}</dt>
            <dd className={scripts?.fallbackPacks ? "settings-warning-text" : undefined}>
              {scripts ? field("counts", scripts) : field("missing")}
            </dd>
            {data.hud && (
              <>
                <dt>{field("hud")}</dt>
                <dd>{field("hudState." + data.hud.state, { key: data.hud.key.toUpperCase() })}</dd>
              </>
            )}
            {uid && (
              <>
                <dt>{field("verified")}</dt><dd>{uid.verified ?? field("missing")}</dd>
                <dt>{field("requested")}</dt><dd>{targets(uid.requested)}</dd>
                <dt>{field("confirmed")}</dt><dd>{targets(uid.confirmed)}</dd>
                {history && (
                  <>
                    <dt>{field("seen")}</dt><dd>{targets(uid.seen)}</dd>
                    <dt>{field("hiddenReadback")}</dt><dd>{targets(uid.hiddenReadback)}</dd>
                    <dt>{field("restored")}</dt><dd>{targets(uid.restored)}</dd>
                  </>
                )}
              </>
            )}
          </>
        )}
      </dl>
      {mismatch && <p className="settings-warning-text">{field(comparison)}</p>}
      {comparison === "versionOnly" && <p>{field("versionOnly")}</p>}
      {partial && <p>{field("partial")}</p>}
      {!partial && !loaded && <p>{field("noRecord")}</p>}
      {uid?.review && <p className="settings-warning-text">{field("legacyWarning")}</p>}
      {uid && !history && <p>{field("noHistory")}</p>}
    </div>
  );
}

function RuntimeCheck({ disabled }) {
  const [data, setData] = React.useState(undefined);
  const [check, setCheck] = React.useState(0);
  React.useEffect(() => {
    let current = true;
    setData(undefined);
    Promise.resolve().then(() => current && window.api.efmiVulkanRuntime()).then(
      result => { if (current) setData(result?.success ? (result.runtime ?? null) : null); },
      () => { if (current) setData(null); },
    );
    return () => { current = false; };
  }, [check]);
  return (
    <>
      {data ? <Snapshot data={data} /> : <p role="status">{field(data === undefined ? "loading" : "unavailable")}</p>}
      <Button small ghost disabled={disabled || data === undefined} onClick={() => setCheck(n => n + 1)}>
        {data?.partial ? field("continue") : t("settings.efmiVulkan.detectAgain")}
      </Button>
    </>
  );
}

// Reading the log can take a while, so it waits until asked.
export function NativeRuntimeStatus({ disabled }) {
  const [open, setOpen] = React.useState(false);
  return (
    <Section id="efmi-native-runtime" title={field("title")}>
      <details className="efmi-runtime-status" onToggle={e => setOpen(e.currentTarget.open)}>
        <summary>{field("show")}<Icon name="chevron-down" size={14} /></summary>
        {open && <RuntimeCheck disabled={disabled} />}
      </details>
    </Section>
  );
}
