import { t } from "../../shared/i18n/index.mjs";
import React from "react";
import { Icon } from "./Icon.jsx";
import { Menu, MenuItem } from "./Menu.jsx";
import { getLaunchLoaders } from "../lib/modLoaders.js";
import { usesPak } from "../lib/pakMods.js";
import { usesXxmi } from "../features/settings/gamePages.js";

const LAST_LAUNCH_MODE_PREFIX = "qaqm.lastLaunchMode.";
const BINDING_CHECK_SHOWN = "qaqm.arknights.bindingCheckShown";

function readLastLaunchMode(gameId) {
  if (!gameId) return "DIRECT";
  try {
    // A mode the game no longer offers falls back to its first option.
    return localStorage.getItem(`${LAST_LAUNCH_MODE_PREFIX}${gameId}`) || "DIRECT";
  } catch {}
  return "DIRECT";
}

function writeLastLaunchMode(gameId, mode) {
  if (!gameId) return;
  try {
    localStorage.setItem(`${LAST_LAUNCH_MODE_PREFIX}${gameId}`, mode);
  } catch {}
}

function getDirectLaunchInfo(activeGame) {
  const id = activeGame?.id;
  const { primaryOff, labels } = getLaunchLoaders(activeGame);
  if (primaryOff && labels)
    return {
      label: t("games.launch.loaders", { loaders: labels }),
      hint: t("games.launch.loadersHint", { loaders: labels }),
    };
  if (primaryOff)
    return {
      label: t("games.launch.plain"),
      hint: t("games.launch.plainHint"),
    };
  if (id === "endfield") {
    if (activeGame.primaryLoader === "efmr") {
      return {
        label: t("games.launch.efmr"),
        hint: t("games.launch.efmrHint"),
      };
    }
    if (activeGame.efmiBackend === "vulkan") {
      return {
        label: t("games.launch.vulkanBridge"),
        hint: t("settings.efmiVulkan.vulkanHint"),
      };
    }
    return {
      label: t("games.launch.dx11"),
      hint: t("games.launch.directHint"),
    };
  }
  if (id === "wuthering-waves") {
    if (activeGame.wuwaDx12Enabled === true) {
      return {
        label: t("games.launch.dx12"),
        hint: t("games.launch.dx12Hint"),
      };
    }
    return {
      label: t("games.launch.dx11"),
      hint: t("games.launch.directHint"),
    };
  }
  if (usesPak(activeGame)) {
    return {
      label: t("games.launch.pak"),
      hint: t("games.launch.pakHint"),
    };
  }
  if (id === "azur-promilia") {
    return {
      label: t("games.launch.apmi"),
      hint: t("games.launch.apmiHint"),
    };
  }
  if (id === "genshin-impact" || id === "zzz" || id === "honkai-star-rail") {
    return {
      label: t("games.launch.dx11"),
      hint: t("games.launch.directHint"),
    };
  }
  return {
    label: t("games.launch.mod"),
    hint: t("games.launch.directHint"),
  };
}

function LaunchIcon({ kind, launching }) {
  if (launching) return <span className="spinner launch-spinner" aria-hidden="true" />;
  return <Icon name={kind} size={15} />;
}

function LaunchControls({ activeGame }) {
  const [launching, setLaunching] = React.useState(null);
  const [switching, setSwitching] = React.useState(null);
  const [error, setError] = React.useState("");
  const [notice, setNotice] = React.useState("");
  const [preferredMode, setPreferredMode] = React.useState(() =>
    readLastLaunchMode(activeGame?.id),
  );
  const inFlight = React.useRef(false);
  const gameId = React.useRef(activeGame?.id);
  gameId.current = activeGame?.id;
  const { switches, primaryOff, severalLabels } = getLaunchLoaders(activeGame);
  // XXMI opens only for a loader it starts: EFMR is started by the manager itself.
  const supportsXxmi =
    !primaryOff && activeGame?.primaryLoader !== "efmr" && usesXxmi(activeGame?.id);
  React.useEffect(() => {
    setError("");
    setNotice("");
    setPreferredMode(readLastLaunchMode(activeGame?.id));
  }, [activeGame?.id]);
  // After a game update, say once which Arknights Mods the launch will leave out.
  React.useEffect(() => {
    if (activeGame?.id !== "arknights" || !window.api.arknightsCheckBindings) return;
    let live = true;
    window.api
      .arknightsCheckBindings()
      .then((result) => {
        if (!live || !result?.notice || gameId.current !== "arknights") return;
        try {
          if (localStorage.getItem(BINDING_CHECK_SHOWN) === result.signature) return;
          localStorage.setItem(BINDING_CHECK_SHOWN, result.signature);
        } catch {}
        setNotice((current) => current || result.notice);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [activeGame?.id]);

  const direct = getDirectLaunchInfo(activeGame);
  const options = [
    {
      mode: "DIRECT",
      label: direct.label,
      hint: severalLabels
        ? t("games.launch.loadersHint", { loaders: severalLabels })
        : direct.hint,
      icon: "play",
    },
    ...(supportsXxmi
      ? [
          {
            mode: "XXMI",
            label: t("games.launch.xxmi"),
            hint: t("games.launch.xxmiHint"),
            icon: "layers",
          },
        ]
      : []),
    {
      mode: "OFFICIAL",
      label: t("games.launch.official"),
      hint: t("games.launch.officialHint"),
      icon: "external",
    },
  ];
  const primary =
    options.find((option) => option.mode === preferredMode) || options[0];
  const secondary = options.filter((option) => option.mode !== primary.mode);

  async function launch(mode) {
    if (inFlight.current) return;
    const requestedGameId = activeGame?.id;
    inFlight.current = true;
    setLaunching(mode);
    setError("");
    setNotice("");
    try {
      const result = await window.api.launchGame({
        launchMode: mode,
        gameId: requestedGameId,
      });
      if (!result?.success)
        throw new Error(result?.error || t("games.launch.checkPaths"));
      writeLastLaunchMode(requestedGameId, mode);
      if (gameId.current === requestedGameId) {
        setPreferredMode(mode);
        if (result.notice) setNotice(result.notice);
      }
    } catch (err) {
      if (gameId.current === requestedGameId)
        setError(err.message || t("native.startup.failed"));
    } finally {
      inFlight.current = false;
      setLaunching(null);
    }
  }
  async function setLoaderEnabled(loader, enabled) {
    if (inFlight.current) return;
    const requestedGameId = activeGame?.id;
    inFlight.current = true;
    setSwitching(loader.id);
    setError("");
    setNotice("");
    try {
      const result = await window.api.gameSetLoaderEnabled({
        gameId: requestedGameId,
        loaderId: loader.id,
        enabled,
      });
      if (!result?.success) throw new Error(result?.error);
    } catch (err) {
      if (gameId.current === requestedGameId) setError(err.message);
    } finally {
      inFlight.current = false;
      setSwitching(null);
    }
  }
  const busy = !!launching || !!switching || !activeGame?.id;
  return (
    <div className="launch-actions">
      <div className="launch-split">
        <button
          type="button"
          className="btn btn-primary launch-button launch-button-direct"
          data-launch-mode={primary.mode}
          aria-label={primary.label}
          title={primary.hint}
          disabled={busy}
          onClick={() => launch(primary.mode)}
        >
          <LaunchIcon kind="play" launching={launching === primary.mode} />
          <span className="launch-button-label">
            {launching === primary.mode ? t("games.launch.launching") : primary.label}
          </span>
        </button>
        <Menu
          label={t("games.launch.moreOptions")}
          minWidth={220}
          trigger={({ props }) => (
            <button
              type="button"
              className="btn btn-primary launch-menu-trigger"
              aria-label={t("games.launch.moreOptions")}
              title={t("games.launch.moreOptions")}
              {...props}
            >
              <Icon name="chevron-down" size={14} />
            </button>
          )}
        >
          {switches.length > 0 && (
            <div role="group" aria-label={t("games.launch.loadersTitle")} className="launch-loaders">
              <div className="menu-label">{t("games.launch.loadersTitle")}</div>
              {switches.map((loader) => (
                <label className="menu-item launch-loader" data-loader={loader.id} key={loader.id}>
                  <span>{loader.label}</span>
                  <input
                    type="checkbox"
                    role="switch"
                    className={`toggle-switch-refined${loader.enabled ? " active" : ""}`}
                    aria-label={t("games.launch.loadLoader", { loader: loader.label })}
                    checked={loader.enabled}
                    disabled={busy}
                    onChange={(event) => setLoaderEnabled(loader, event.target.checked)}
                  />
                </label>
              ))}
              <div className="menu-sep" />
            </div>
          )}
          {secondary.map((option) => (
            <MenuItem
              key={option.mode}
              className="launch-button"
              data-launch-mode={option.mode}
              aria-label={option.label}
              icon={<LaunchIcon kind={option.icon} launching={launching === option.mode} />}
              hint={option.hint}
              disabled={busy}
              onClick={() => launch(option.mode)}
            >
              {launching === option.mode ? t("games.launch.launching") : option.label}
            </MenuItem>
          ))}
        </Menu>
      </div>
      {(error || notice) && (
        <div
          className={`launch-popover ${error ? "launch-error" : "launch-notice"}`}
          role={error ? "alert" : "status"}
        >
          <Icon name={error ? "alert" : "info"} size={15} />
          <span>{error || notice}</span>
          <button
            type="button"
            className="icon-btn icon-btn-sm"
            aria-label={t("common.actions.close")}
            onClick={() => {
              setError("");
              setNotice("");
            }}
          >
            <Icon name="x" size={14} />
          </button>
        </div>
      )}
    </div>
  );
}
export { LaunchControls };
