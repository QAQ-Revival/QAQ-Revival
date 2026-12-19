import { t } from "../../../shared/i18n/index.mjs";
import React from "react";
import { ThemeContext } from "../../app/ThemeContext.js";
import { normalizeHex } from "../../app/colorContrast.js";
import {
  DEFAULT_PRESET,
  THEME_PRESETS,
  WALLPAPER_LIMITS,
  accentTokens,
  exportAppearance,
  parseAppearanceImport,
} from "../../app/themePresets.js";
import {
  BACKGROUND_CHANGED_EVENT,
  DEFAULT_BG_FOCUS,
  fileUrlFromPath,
  readScopedBackgroundState,
  writeBackgroundState,
} from "../../app/background.js";
import { check, Button, Section, Row, Range, Notice } from "./SettingsControls.jsx";

const WALLPAPER_EXTENSIONS = ["png", "jpg", "jpeg", "webp", "bmp", "gif", "avif"];
const CROP_RATIOS = ["21 / 9", "16 / 9", "4 / 3"];

// A preset's own colours, scoped to its card, so every card previews itself whatever theme is active.
function presetPreviewStyle(preset, mode) {
  const palette = preset.palettes[mode];
  const accent = accentTokens(palette.accent, mode, palette);
  return {
    "--preview-bg": palette.bg,
    "--preview-surface": palette.surface2,
    "--preview-fg": palette.fg,
    "--preview-fg-2": palette.fg3,
    "--preview-accent": accent.accent,
    "--preview-accent-fg": accent.fg,
  };
}

function AccentControl() {
  const theme = React.useContext(ThemeContext);
  const info = theme.accentInfo;
  const shown = theme.accent || info.requested;
  const [draft, setDraft] = React.useState(shown);
  React.useEffect(() => setDraft(shown), [shown]);
  const valid = !!normalizeHex(draft);
  const commit = () => {
    if (!valid) return;
    if (normalizeHex(draft) !== shown) theme.setAccent(draft);
  };
  return (
    <div className="accent-control">
      <input
        type="color"
        className="accent-swatch"
        aria-label={t("settings.palette.accentPicker")}
        value={shown}
        onChange={(event) => theme.setAccent(event.target.value)}
      />
      <input
        type="text"
        className="input settings-mono-input accent-hex"
        spellCheck={false}
        autoComplete="off"
        maxLength={7}
        aria-label={t("settings.palette.accentHex")}
        aria-invalid={!valid}
        title={valid ? undefined : t("settings.palette.accentInvalid")}
        value={draft}
        onChange={(event) => setDraft(event.target.value.trim())}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === "Enter") commit();
          if (event.key === "Escape") setDraft(shown);
        }}
      />
      <span className="btn btn-primary btn-sm accent-sample" aria-hidden="true">
        {t("settings.palette.accentSample")}
      </span>
      {theme.accent && (
        <Button small ghost onClick={() => theme.setAccent(null)}>
          {t("settings.palette.accentFollow")}
        </Button>
      )}
    </div>
  );
}

function PaletteSection() {
  const theme = React.useContext(ThemeContext);
  if (!theme) return null;
  const info = theme.accentInfo;
  return (
    <Section
      id="palette"
      title={t("settings.palette.title")}
      actions={
        <Button
          small
          ghost
          disabled={theme.preset === DEFAULT_PRESET && !theme.accent}
          onClick={() => {
            theme.setPreset(DEFAULT_PRESET);
            theme.setAccent(null);
          }}
        >
          {t("common.actions.restoreDefault")}
        </Button>
      }
    >
      <Row
        title={t("settings.palette.presets")}
        description={t("settings.palette.presetsHint")}
        stacked
      >
        <div
          className="theme-presets"
          role="group"
          aria-label={t("settings.palette.presets")}
        >
          {THEME_PRESETS.map((preset) => (
            <button
              key={preset.id}
              type="button"
              className="theme-preset"
              data-preset={preset.id}
              aria-pressed={theme.preset === preset.id}
              title={t(`settings.palette.hints.${preset.id}`)}
              style={presetPreviewStyle(preset, theme.resolved)}
              onClick={() => theme.setPreset(preset.id)}
            >
              <span className="theme-preset-sample" aria-hidden="true">
                <span className="theme-preset-card">
                  <span className="theme-preset-line" />
                  <span className="theme-preset-line is-short" />
                </span>
                <span className="theme-preset-accent">Aa</span>
              </span>
              <span className="theme-preset-name">
                {t(`settings.palette.names.${preset.id}`)}
              </span>
            </button>
          ))}
        </div>
      </Row>
      <Row
        title={t("settings.palette.accent")}
        description={t("settings.palette.accentHint")}
        details={
          <p className="accent-contrast" data-adjusted={info.adjusted}>
            {info.adjusted
              ? t("settings.palette.accentAdjusted", { color: info.accent })
              : t("settings.palette.accentContrast", {
                  ratio: info.ratio.toFixed(1),
                })}
          </p>
        }
      >
        <AccentControl />
      </Row>
    </Section>
  );
}

function clampPercent(value) {
  return Math.round(Math.min(100, Math.max(0, value)));
}

// Full image with a draggable focal point, plus how the window would crop it at common shapes.
function FocusEditor({ url, x, y, onChange }) {
  const stage = React.useRef(null);
  const [draft, setDraft] = React.useState({ x, y });
  const [natural, setNatural] = React.useState(null);
  const dragging = React.useRef(false);
  React.useEffect(() => setDraft({ x, y }), [x, y]);
  const fromPointer = (event) => {
    const rect = stage.current.getBoundingClientRect();
    return {
      x: clampPercent(((event.clientX - rect.left) / rect.width) * 100),
      y: clampPercent(((event.clientY - rect.top) / rect.height) * 100),
    };
  };
  const finish = (event) => {
    if (!dragging.current) return;
    dragging.current = false;
    const next = fromPointer(event);
    setDraft(next);
    onChange(next);
  };
  return (
    <div className="wallpaper-focus">
      <div
        ref={stage}
        className="wallpaper-focus-stage"
        style={{
          aspectRatio: natural ? `${natural.width} / ${natural.height}` : "16 / 9",
        }}
        onPointerDown={(event) => {
          if (event.button !== 0) return;
          dragging.current = true;
          event.currentTarget.setPointerCapture(event.pointerId);
          setDraft(fromPointer(event));
        }}
        onPointerMove={(event) => {
          if (dragging.current) setDraft(fromPointer(event));
        }}
        onPointerUp={finish}
        onPointerCancel={() => {
          dragging.current = false;
          setDraft({ x, y });
        }}
      >
        <img
          src={url}
          alt=""
          draggable={false}
          onLoad={(event) =>
            setNatural({
              width: event.currentTarget.naturalWidth || 16,
              height: event.currentTarget.naturalHeight || 9,
            })
          }
        />
        <span
          className="wallpaper-focus-dot"
          role="slider"
          tabIndex={0}
          aria-label={t("settings.wallpaper.focusLabel")}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={draft.x}
          aria-valuetext={t("settings.wallpaper.focusValue", {
            x: draft.x,
            y: draft.y,
          })}
          style={{ left: `${draft.x}%`, top: `${draft.y}%` }}
          onKeyDown={(event) => {
            const step = event.shiftKey ? 10 : 1;
            const moves = {
              ArrowLeft: [-step, 0],
              ArrowRight: [step, 0],
              ArrowUp: [0, -step],
              ArrowDown: [0, step],
            };
            const move = moves[event.key];
            if (!move) return;
            event.preventDefault();
            const next = {
              x: clampPercent(draft.x + move[0]),
              y: clampPercent(draft.y + move[1]),
            };
            setDraft(next);
            onChange(next);
          }}
        />
      </div>
      <div className="wallpaper-crops" aria-hidden="true">
        {CROP_RATIOS.map((ratio) => (
          <figure key={ratio} className="wallpaper-crop">
            <div
              className="wallpaper-crop-frame"
              style={{
                aspectRatio: ratio,
                backgroundImage: `url("${url}")`,
                backgroundPosition: `${draft.x}% ${draft.y}%`,
              }}
            />
            <figcaption>{ratio.replace(" / ", ":")}</figcaption>
          </figure>
        ))}
      </div>
    </div>
  );
}

function pathFromFileUrl(url) {
  if (!url?.startsWith("file:")) return url || "";
  try {
    return decodeURIComponent(url.replace(/^file:\/\/\/?/, "")).replace(/\//g, "\\");
  } catch {
    return url;
  }
}

function loadImage(url) {
  return new Promise((resolve, reject) => {
    const image = new Image();
    image.onload = resolve;
    image.onerror = reject;
    image.src = url;
  });
}

function WallpaperSection({ gameId, hidden, notify }) {
  const [state, setState] = React.useState(() =>
    readScopedBackgroundState(gameId),
  );
  React.useEffect(() => {
    const read = () => setState(readScopedBackgroundState(gameId));
    read();
    window.addEventListener(BACKGROUND_CHANGED_EVENT, read);
    return () => window.removeEventListener(BACKGROUND_CHANGED_EVENT, read);
  }, [gameId]);
  const label = t("settings.wallpaper.image");
  async function pick() {
    const result = await window.api.selectFile({
      title: t("settings.wallpaper.pickTitle"),
      filters: [
        { name: t("settings.wallpaper.imageFilter"), extensions: WALLPAPER_EXTENSIONS },
      ],
    });
    if (result?.canceled) return;
    check(result);
    const url = fileUrlFromPath(result.filePath);
    try {
      await loadImage(url);
    } catch {
      notify("error", t("settings.wallpaper.loadFailed"));
      return;
    }
    writeBackgroundState({
      customBg: url,
      focusX: DEFAULT_BG_FOCUS,
      focusY: DEFAULT_BG_FOCUS,
    });
  }
  return (
    <Section id="wallpaper" title={t("settings.wallpaper.title")}>
      {hidden && (
        <Notice kind="info" role="status">
          {t("settings.wallpaper.compatibilityHidden")}
        </Notice>
      )}
      <Row title={label} description={t("settings.wallpaper.imageHint")} path>
        <div className="path-control">
          <input
            className="system-path"
            readOnly
            aria-label={label}
            value={pathFromFileUrl(state.customBg)}
            placeholder={t("settings.wallpaper.none")}
            title={pathFromFileUrl(state.customBg) || t("settings.wallpaper.none")}
          />
          {state.customBg && (
            <Button
              data-action="clear-wallpaper"
              onClick={() => writeBackgroundState({ customBg: null })}
            >
              {t("common.actions.clear")}
            </Button>
          )}
          <Button
            data-action="choose-wallpaper"
            aria-label={t("common.actions.selectNamed", { label })}
            onClick={() =>
              pick().catch((error) => notify("error", error.message))
            }
          >
            {t("common.actions.select")}
          </Button>
        </div>
      </Row>
      {state.customBg && (
        <React.Fragment>
          <Row
            title={t("settings.wallpaper.overlay")}
            description={t("settings.wallpaper.overlayHint")}
          >
            <Range
              label={t("settings.wallpaper.overlay")}
              value={Math.round(
                Math.min(WALLPAPER_LIMITS.overlay[1], Math.max(0, state.bgOverlay)) * 100,
              )}
              min={0}
              max={WALLPAPER_LIMITS.overlay[1] * 100}
              step={5}
              onChange={(value) => writeBackgroundState({ bgOverlay: value / 100 })}
            />
          </Row>
          <Row title={t("settings.wallpaper.blur")}>
            <Range
              label={t("settings.wallpaper.blur")}
              value={Math.round(
                Math.min(WALLPAPER_LIMITS.blur[1], Math.max(0, state.bgBlur)),
              )}
              min={0}
              max={WALLPAPER_LIMITS.blur[1]}
              suffix="px"
              onChange={(value) => writeBackgroundState({ bgBlur: value })}
            />
          </Row>
          <Row
            title={t("settings.wallpaper.focus")}
            description={t("settings.wallpaper.focusHint")}
            stacked
          >
            <FocusEditor
              url={state.customBg}
              x={clampPercent(state.focusX)}
              y={clampPercent(state.focusY)}
              onChange={(next) =>
                writeBackgroundState({ focusX: next.x, focusY: next.y })
              }
            />
            <Button
              small
              ghost
              disabled={state.focusX === 50 && state.focusY === 50}
              onClick={() =>
                writeBackgroundState({
                  focusX: DEFAULT_BG_FOCUS,
                  focusY: DEFAULT_BG_FOCUS,
                })
              }
            >
              {t("settings.wallpaper.center")}
            </Button>
          </Row>
        </React.Fragment>
      )}
    </Section>
  );
}

function ThemeShareSection({ gameId, notify }) {
  const theme = React.useContext(ThemeContext);
  if (!theme) return null;
  async function exportFile() {
    const background = readScopedBackgroundState(gameId);
    const data = exportAppearance({
      mode: theme.mode,
      preset: theme.preset,
      accent: theme.accent,
      wallpaper: {
        focusX: background.focusX,
        focusY: background.focusY,
        overlay: background.bgOverlay,
        blur: background.bgBlur,
      },
    });
    const result = await window.api.appearanceExport(JSON.stringify(data, null, 2));
    if (result?.canceled) return;
    check(result);
    notify("success", t("settings.themeShare.exported"));
  }
  async function importFile() {
    const result = await window.api.appearanceImport();
    if (result?.canceled) return;
    check(result);
    const parsed = parseAppearanceImport(result.text);
    if (!parsed.ok) {
      notify(
        "error",
        t(`settings.themeShare.errors.${parsed.error}`, { field: parsed.field || "" }),
      );
      return;
    }
    const { value } = parsed;
    if (value.mode) theme.setMode(value.mode);
    if (value.preset) theme.setPreset(value.preset);
    if (Object.hasOwn(value, "accent")) theme.setAccent(value.accent);
    if (value.wallpaper && Object.keys(value.wallpaper).length) {
      const names = { focusX: "focusX", focusY: "focusY", overlay: "bgOverlay", blur: "bgBlur" };
      writeBackgroundState(
        Object.fromEntries(
          Object.entries(value.wallpaper).map(([key, number]) => [names[key], number]),
        ),
      );
    }
    notify(
      "success",
      parsed.ignored.length
        ? t("settings.themeShare.importedIgnored", {
            fields: parsed.ignored.join(", "),
          })
        : t("settings.themeShare.imported"),
    );
  }
  const run = (action) => () =>
    action().catch((error) => notify("error", error.message));
  return (
    <Section
      id="theme-share"
      title={t("settings.themeShare.title")}
      description={t("settings.themeShare.description")}
    >
      <Row title={t("settings.themeShare.file")}>
        <Button data-action="export-appearance" onClick={run(exportFile)}>
          {t("common.actions.export")}
        </Button>
        <Button data-action="import-appearance" onClick={run(importFile)}>
          {t("common.actions.import")}
        </Button>
      </Row>
    </Section>
  );
}

export { PaletteSection, WallpaperSection, ThemeShareSection };
