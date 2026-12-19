import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { Button, Notice, PageHead, Section, lastChecked } from "./SettingsControls.jsx";
import "./LoaderCapabilities.css";

const colors = { supported: "badge-success", outdated: "badge-warning", noProtocol: "badge-warning" };
const states = { true: "installed", false: "missing", null: "unknown" };

function Version({ value }) {
  return (
    <span className="cap-version">
      {value.version || t("capabilities.unknownVersion")}
      {value.build && <code>{value.build}</code>}
    </span>
  );
}

function Evidence({ loader }) {
  const efmr = loader.id === "efmr";
  const match = efmr ? loader.runtimeMatchesPackage : loader.matchesPackage;
  return (
    <dl className="cap-evidence">
      <div>
        <dt>{t(efmr ? "capabilities.onDiskDll" : "capabilities.onDisk")}</dt>
        <dd>
          <Version value={loader} />
          {match !== null && <span>{t(match ? "capabilities.sameFiles" : "capabilities.otherFiles")}</span>}
        </dd>
      </div>
      {efmr && (
        <div>
          <dt>EFMRLoader.exe</dt>
          <dd>{loader.loaderMatchesPackage === null ? t("capabilities.states.unknown") :
            t(loader.loaderMatchesPackage ? "capabilities.sameFiles" : "capabilities.otherFiles")}</dd>
        </div>
      )}
      {loader.core && (
        <div>
          <dt>EFMI Core</dt>
          <dd>
            <Version value={loader.core} />
            {loader.core.channel && t(`capabilities.${loader.core.channel}`)}
          </dd>
        </div>
      )}
      {loader.packages.map(item => (
        <div key={item.name}>
          <dt>{t("capabilities.package")}</dt>
          <dd>
            <code>{item.name}</code>
            {item.origin ? (
              <>
                <Version value={item} />
                <span>{t(`capabilities.packages.${item.origin}`)}</span>
              </>
            ) : t(`capabilities.packages.${item.status}`)}
          </dd>
        </div>
      ))}
    </dl>
  );
}

function FeatureTable({ loader }) {
  if (!loader.rows.length) return <p className="cap-hint">{t("capabilities.noRequirements")}</p>;
  return (
    <table className="cap-table" aria-label={loader.label}>
      <thead>
        <tr>
          <th scope="col">{t("capabilities.feature")}</th>
          <th scope="col">{t("capabilities.result")}</th>
          <th scope="col">{t("capabilities.requires")}</th>
        </tr>
      </thead>
      <tbody>
        {loader.rows.map(row => (
          <tr key={row.id}>
            <th scope="row">{t(`capabilities.features.${row.id}`)}</th>
            <td>
              <span className={`badge ${colors[row.state] || ""}`}>
                {t(`capabilities.states.${row.state}`)}
              </span>
            </td>
            <td><code>{row.minimumVersion ? "≥ " + row.minimumVersion : row.protocol}</code></td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function LoaderCard({ loader, primary }) {
  const issues = loader.issues.map(code =>
    code === "rendererMismatch" && loader.backend === "vulkan" ? "rendererVulkan" : code,
  );
  if (loader.rows.some(row => row.state === "outdated") && !issues.includes("versionTooOld"))
    issues.push("versionTooOld");
  if (loader.rows.some(row => row.state === "noProtocol") && !issues.includes("buildUnsupported"))
    issues.push("protocolMissing");
  if (!issues.length && loader.installed === false) issues.push("notInstalled");
  if (!issues.length && (loader.installed === null || loader.rows.some(row => row.state === "unknown")))
    issues.push("unknown");
  return (
    <article className="component-card" data-capability-loader={loader.id}>
      <header className="component-head">
        <h3 className="component-name">
          {loader.label}
          {loader.backend && <span className="badge">{loader.backend}</span>}
          <span className="badge">{t(`capabilities.states.${states[loader.installed]}`)}</span>
          {primary && <span className="badge badge-accent">{t("capabilities.primary")}</span>}
        </h3>
        <span className={`badge ${loader.enabled ? "badge-success" : ""}`}>
          {loader.enabled === null ? t("capabilities.switchUnknown") :
            t(loader.enabled ? "common.status.enabled" : "capabilities.off")}
        </span>
      </header>
      <Evidence loader={loader} />
      <FeatureTable loader={loader} />
      {issues.length > 0 && (
        <ul className="cap-advice">
          {issues.map(code => <li key={code}>{t(`capabilities.advice.${code}`)}</li>)}
        </ul>
      )}
    </article>
  );
}

export function LoaderCapabilities({ activeGameId }) {
  const [matrix, setMatrix] = React.useState(null);
  const [selected, setSelected] = React.useState(null);
  const [loading, setLoading] = React.useState(true);
  const [failed, setFailed] = React.useState(false);
  const [revision, setRevision] = React.useState(0);
  React.useEffect(() => {
    let current = true;
    async function load() {
      setLoading(true);
      setFailed(false);
      try {
        const result = await window.api.gameLoaderCapabilities(revision > 0);
        if (!current) return;
        if (result?.success) setMatrix(result);
        else setFailed(true);
      } catch {
        if (current) setFailed(true);
      } finally {
        if (current) setLoading(false);
      }
    }
    load();
    return () => { current = false; };
  }, [revision]);

  const current = activeGameId || matrix?.activeGameId;
  const games = [...(matrix?.games || [])].sort((a, b) => Number(b.id === current) - Number(a.id === current));
  const game = games.find(item => item.id === selected) || games[0];
  return (
    <div className="settings-page cap-page" data-page="capabilities" aria-busy={loading}>
      <PageHead
        title={t("capabilities.title")}
        description={t("capabilities.description")}
        actions={
          <Button disabled={loading} onClick={() => setRevision(value => value + 1)}>
            {loading ? t("common.status.refreshing") : t("common.actions.refresh")}
          </Button>
        }
      />
      {failed && <Notice kind="error" role="alert">{t("capabilities.unavailable")}</Notice>}
      {!matrix && loading && <div className="settings-state" role="status">{t("capabilities.checking")}</div>}
      {game && (
        <>
          <div className="cap-games" role="group" aria-label={t("capabilities.chooseGame")}>
            {games.map(item => (
              <Button
                key={item.id}
                small
                aria-pressed={game.id === item.id}
                onClick={() => setSelected(item.id)}
              >
                {item.name}
                {item.id === current && <span className="badge badge-accent">{t("common.status.current")}</span>}
              </Button>
            ))}
          </div>
          {!matrix.configKnown && <Notice kind="warning">{t("capabilities.advice.configUnavailable")}</Notice>}
          {current && !games.some(item => item.id === current) && (
            <Notice kind="info">{t("capabilities.customGame")}</Notice>
          )}
          <Section
            id="capability-list"
            plain
            title={game.name}
            description={game.launchMode && t("capabilities.launch", { mode: game.launchMode })}
            actions={<span className="settings-save-status" role="status">{lastChecked({ lastCheckedAt: matrix.checkedAt })}</span>}
          >
            {game.loaders.map(loader => (
              <LoaderCard key={loader.id} loader={loader} primary={loader.id === game.currentLoader} />
            ))}
          </Section>
        </>
      )}
    </div>
  );
}
