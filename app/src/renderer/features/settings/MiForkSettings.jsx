import React from "react";
import { usePageResult } from "../../hooks/usePageResult.js";
import { t } from "../../../shared/i18n/index.mjs";
import { useGameUpdates } from "../../hooks/useGameUpdates.js";
import { Icon } from "../../components/Icon.jsx";
import { EfmiRuntimeCard } from "./EfmiRuntimeCard.jsx";
import { WuwaRuntimeCard } from "./WuwaRuntimeCard.jsx";
import { loaderName } from "./gamePages.js";
import {
  Button,
  ComponentCard,
  Dialog,
  Notice,
  Section,
  VersionRow,
  forkRelease,
} from "./SettingsControls.jsx";

// Games whose Mods can load through another renderer than DX11. Their runtime card carries the switch
// and can preview either runtime. On DX11 that is the card below.
const RUNTIME_CARDS = {
  endfield: EfmiRuntimeCard,
  "wuthering-waves": WuwaRuntimeCard,
};

// One component, one line per variant: both stay listed with their own version whichever is in use.
// `switcher` is the backend switch of a runtime card and `children` what that switch had to say.
function MiComponentCard({
  component,
  note,
  locked,
  switcher,
  preview = false,
  loading = false,
  children,
  onChoose,
  onUpdate,
  onUpdateFork,
  onOpenLauncher,
}) {
  const { id, name, local, official, fork, updates, forkUpdates } = component;
  const switchable = component.switchable !== false;
  const outdated = local.kind === "outdated";
  // The fork released a later fix than the one QAQR holds, bundled or downloaded.
  const release = forkRelease(forkUpdates, fork?.version, fork && outdated ? "update" : "current");
  // Once a check found the official version current there is nothing for Update to do.
  const current = !!updates?.latest && !updates.updateAvailable && !updates.error;
  const useButton = (target, allowed) =>
    !preview && local.kind !== target && (
      <Button
        small={true}
        data-action="use"
        disabled={locked || !allowed}
        aria-label={t("settings.versions.useNamed", {
          name,
          target: t(`settings.mi.fork.kinds.${target}`),
        })}
        onClick={() => onChoose(component, target)}
      >
        {t("settings.versions.use")}
      </Button>
    );
  const rows = [];
  // A file that is neither variant still gets its own line, so what is on disk is never hidden.
  if (!preview && ["other", "vulkan"].includes(local.kind))
    rows.push(
      <VersionRow
        key="local"
        channel={local.kind}
        name={t(`settings.mi.fork.kinds.${local.kind}`)}
        inUse={true}
        local={local.version}
        latest="—"
      />,
    );
  rows.push(
    <VersionRow
      key="official"
      updateId={id + "-official"}
      loading={loading}
      channel="official"
      name={t("settings.mi.fork.kinds.official")}
      inUse={!preview && switchable && local.kind === "official"}
      local={local.kind === "official" ? local.version : official?.version}
      latest={updates?.latest}
      status={
        updates?.error
          ? "error"
          : updates?.updateAvailable
            ? "update"
            : updates?.latest
              ? "current"
              : undefined
      }
      actions={
        <React.Fragment>
          {switchable && useButton("official", component.canUseOfficial)}
          {component.canUpdateOfficial && !current && (
            <Button
              small={true}
              data-action="update"
              primary={!!updates?.updateAvailable}
              disabled={locked}
              title={t(
                `settings.mi.fork.${id}.${switchable ? "updateHint" : "officialUpdateHint"}`,
              )}
              aria-label={t("settings.mi.fork.updateNamedOfficial", { name })}
              onClick={() => onUpdate(component)}
            >
              {t("settings.mi.update")}
            </Button>
          )}
        </React.Fragment>
      }
    />,
  );
  if (switchable)
    rows.push(
      <VersionRow
        key="fork"
        updateId={id + "-fork"}
        loading={loading}
        channel="fork"
        name={t("settings.mi.fork.kinds.fork")}
        inUse={!preview && (local.kind === "fork" || outdated)}
        local={outdated ? local.version : fork?.version}
        build={outdated ? undefined : fork?.build}
        latest={release.latest}
        status={release.status}
        actions={
          release.released ? (
            // Downloads the released fix. One in use is replaced with it; the official variant stays as it is.
            <React.Fragment>
              {!outdated && useButton("fork", component.canUseFork)}
              <Button
                small={true}
                data-action="update"
                primary={true}
                disabled={locked}
                title={t("settings.versions.downloadForkHint")}
                aria-label={t("settings.versions.updateNamedFork", { name })}
                onClick={() => onUpdateFork(component)}
              >
                {t("settings.mi.update")}
              </Button>
            </React.Fragment>
          ) : // An old fix on a Core the bundle does not match is brought up to date through the official line instead.
          outdated ? (
            component.canUseFork && <Button
              small={true}
              data-action="update"
              primary={true}
              disabled={locked}
              title={t("settings.versions.updateForkHint")}
              aria-label={t("settings.versions.updateNamedFork", { name })}
              onClick={() => onChoose(component, "fork")}
            >
              {t("settings.mi.update")}
            </Button>
          ) : (
            useButton("fork", component.canUseFork)
          )
        }
      />,
    );
  return (
    <ComponentCard
      data-component={id}
      data-backend={switcher ? "dx11" : undefined}
      name={name}
      tag={t(`settings.mi.fork.${id}.tag`)}
      description={t(
        `settings.mi.fork.${id}.${switchable ? "description" : "officialDescription"}`,
      )}
      actions={
        <React.Fragment>
          {switcher}
          {component.source && <Button
            ghost={true}
            small={true}
            onClick={() => window.api.openExternalUrl(component.source)}
          >
            <Icon name="external" size={13} />
            {t("settings.mi.fork.source")}
          </Button>}
        </React.Fragment>
      }
      rows={rows}
    >
      {component.reason && !preview && (
        <p className="settings-warning-text">{component.reason}</p>
      )}
      {note && <p role="status">{note}</p>}
      {updates?.error && (
        <p className="settings-error">{t("games.updates.failed")}</p>
      )}
      {component.needsApproval && !preview && (
        <Notice kind="warning">
          <p>{t("settings.mi.fork.approvalHint")}</p>
          <Button small={true} disabled={locked} onClick={onOpenLauncher}>
            {t("settings.mi.open")}
          </Button>
        </Notice>
      )}
      {children}
    </ComponentCard>
  );
}

// Until the worker reports local versions, the importer's known rows are already visible.
function initialRows(gameId, checked) {
  const importer = loaderName(gameId);
  return ["runtime", "core"].map(id => {
    const runtime = id === "runtime";
    const updates = checked?.find(row => row.id === (runtime ? "XXMI" : importer));
    return {
      id, name: runtime ? "XXMI-Libs" : importer + "-Package",
      local: {}, official: { version: updates?.installed }, updates,
      switchable: runtime ? ["EFMI", "WWMI", "GIMI"].includes(importer) : importer === "EFMI",
    };
  });
}
export function MiForkSettings({
  state,
  gameId,
  busy,
  notify,
  onOpenLauncher,
  loading,
}) {
  const updates = useGameUpdates();
  const [error, setError] = usePageResult();
  const [confirming, setConfirming] = React.useState(null);
  // What a switch had to say about the pair it made, kept under that component until the next action or until the page is left.
  const [note, setNote] = usePageResult(null);
  const RuntimeCard = RUNTIME_CARDS[gameId];
  const locked = busy;
  async function change({ component, target }, confirmed = false) {
    setConfirming(null);
    setError("");
    setNote(null);
    try {
      await updates.perform("mi", () => window.api.xxmiForkSwitch({
          gameId,
          component: component.id,
          target,
          confirmed,
      }));
      if (component.note) setNote({ id: component.id, text: component.note });
      notify(
        "success",
        t(
          component.local.kind === "outdated"
            ? "settings.versions.forkUpdated"
            : "settings.mi.fork.switched",
          {
            name: component.name,
            target: t(`settings.mi.fork.${target}`),
          },
        ),
      );
    } catch (failure) {
      setError(failure.message);
    }
  }
  async function update(component) {
    if (locked) return;
    setError("");
    setNote(null);
    try {
      const result = await updates.perform("mi", () => window.api.xxmiUpdateOfficial({ gameId, component: component.id }));
      notify("success", t("settings.mi.fork.officialUpdated", { name: component.name, version: result.version }));
    } catch (failure) {
      setError(failure.message);
    }
  }
  async function updateFork(component) {
    if (locked) return;
    setError("");
    setNote(null);
    try {
      const result = await updates.perform("mi", () => window.api.xxmiForkUpdate({ gameId, component: component.id }));
      notify(
        "success",
        t(result.applied ? "settings.versions.forkUpdated" : "settings.versions.forkDownloaded", {
          name: component.name,
          version: result.version,
        }),
      );
    } catch (failure) {
      setError(failure.message);
    }
  }
  function choose(component, target) {
    if (locked || component.local.kind === target) return;
    if (component.confirmReplace) setConfirming({ component, target });
    else change({ component, target });
  }
  const components = state?.components || initialRows(gameId, updates.state?.components);
  const runtime = components.find((component) => component.id === "runtime");
  const card = (component, extra) => (
    <MiComponentCard
      key={component.id}
      component={{
        ...component,
        updates: updates.state?.components?.find(item =>
          item.id === (component.id === "runtime" ? "XXMI" : loaderName(gameId))
        ) || component.updates,
      }}
      loading={loading}
      note={note?.id === component.id ? note.text : null}
      locked={locked}
      onChoose={choose}
      onUpdate={update}
      onUpdateFork={updateFork}
      onOpenLauncher={onOpenLauncher}
      {...extra}
    />
  );
  return (
    <Section
      id="mi-forks"
      title={t("settings.mi.fork.title", {
        importer: state?.importer || loaderName(gameId),
      })}
      description={t("settings.mi.fork.scope")}
      plain
    >
      {error && (
        <Notice kind="danger" role="alert">
          {error}
        </Notice>
      )}
      {state?.error && <Notice kind="warning">{state.error}</Notice>}
      {RuntimeCard && (
        <RuntimeCard
          dx11={(extra) => card(runtime, { ...extra, locked: locked || extra.locked })}
          locked={updates.busy}
        />
      )}
      {components
        .filter((component) => component !== runtime || !RuntimeCard)
        .map((component) => card(component))}
      {confirming && (
        <Dialog
          title={t("settings.mi.fork.confirmTitle")}
          description={t("settings.mi.fork.confirmDescription", {
            name: confirming.component.name,
            target: t(`settings.mi.fork.${confirming.target}`),
          })}
          onClose={() => setConfirming(null)}
          actions={
            <React.Fragment>
              <Button onClick={() => setConfirming(null)}>
                {t("common.actions.cancel")}
              </Button>
              <Button
                danger={true}
                onClick={() => change(confirming, true)}
              >
                {t("settings.mi.fork.confirmAction")}
              </Button>
            </React.Fragment>
          }
        />
      )}
    </Section>
  );
}
