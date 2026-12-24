import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { Button, Notice, Row, Section, check } from "./SettingsControls.jsx";

// Updating the Launcher or an importer from a package the user downloaded: pick the package, then the folder it goes to.
export function LocalPackageUpdate({ notify }) {
  const [busy, setBusy] = React.useState(false);
  const [result, setResult] = React.useState("");
  async function update(kind) {
    if (busy) return;
    setBusy(true);
    setResult("");
    try {
      const name =
        kind === "xxmi"
          ? t("settings.game.xxmiLauncher")
          : t("settings.maintenance.gameComponents");
      const source = await window.api.autoinstallSelectUpdateSource(
        t("settings.maintenance.chooseUpdateSource", { name }),
      );
      if (source.canceled) return;
      if (!source.path || source.error)
        throw new Error(source.error || t("settings.maintenance.noUpdateSelected"));
      const target = await window.api.autoinstallSelectFolder(
        kind === "xxmi"
          ? t("settings.maintenance.selectExistingXxmi")
          : t("settings.maintenance.selectExistingGamePackage"),
      );
      if (target.canceled) return;
      check(target);
      check(
        kind === "xxmi"
          ? await window.api.autoinstallUpdateXxmi({
              xxmiRootDir: target.path,
              updateSourcePath: source.path,
            })
          : await window.api.autoinstallUpdateGamePackage({
              packageDir: target.path,
              updateSourcePath: source.path,
            }),
      );
      setResult(t("settings.maintenance.updatedPath", { name, path: target.path }));
    } catch (error) {
      notify("error", error.message);
    } finally {
      setBusy(false);
    }
  }
  return (
    <Section id="updates" title={t("settings.maintenance.loaderUpdates")}>
      <Row
        title={t("settings.maintenance.updateXxmi")}
        description={t("settings.maintenance.updateXxmiHint")}
      >
        <Button disabled={busy} onClick={() => update("xxmi")}>
          {busy ? t("common.status.processing") : t("settings.maintenance.chooseUpdatePackage")}
        </Button>
      </Row>
      <Row
        title={t("settings.maintenance.updateGameComponents")}
        description={t("settings.maintenance.updateGameComponentsHint")}
      >
        <Button disabled={busy} onClick={() => update("game")}>
          {busy ? t("common.status.processing") : t("settings.maintenance.chooseComponentPackage")}
        </Button>
      </Row>
      {result && (
        <Notice kind="success" role="status">
          {result}
        </Notice>
      )}
    </Section>
  );
}
