import { t } from "../../../shared/i18n/index.mjs";
import React from "react";
import { shortcutCodes } from "../../../shared/efmr-shortcuts.mjs";
import { EfmrShortcut, shortcutLabel } from "./EfmrShortcut.jsx";
import { CameraPadControl, CameraPadReset, padLabel } from "./EfmrCameraPad.jsx";
import { openSettings } from "./settingsPreferences.js";
import { Icon } from "../../components/Icon.jsx";
import { PageShown, usePageResult } from "../../hooks/usePageResult.js";
import { Button, Choices, Notice, PageHead, Row, Section, Switch, check } from "./SettingsControls.jsx";

const text = (key, values) => t("settings.efmrKeys." + key, values);
// Key names of the runtime (native/efmr/src/script/virtual_key.cpp) as players know them.
const KEY_LABELS = {
  prior: "Page Up", next: "Page Down", subtract: "Num -", add: "Num +", multiply: "Num *", divide: "Num /", decimal: "Num .",
  numpad_enter: "Num Enter", control: "Ctrl", ctrl: "Ctrl", shift: "Shift", alt: "Alt", menu: "Alt", escape: "Esc",
  return: "Enter", back: "Backspace", space: "Space", tab: "Tab", home: "Home", end: "End", insert: "Insert", delete: "Delete",
  up: "↑", down: "↓", left: "←", right: "→", oem_2: "/", oem_5: "\\",
  ps_square: "□", ps_cross: "✕", ps_circle: "○", ps_triangle: "△", ps_l1: "L1", ps_r1: "R1", ps_l2: "L2", ps_r2: "R2",
  ps_share: "Create", ps_create: "Create", ps_options: "Options", ps_l3: "L3", ps_r3: "R3", ps_ps: "PS", ps_touchpad: "Touchpad",
  ps_mute: "Mute", xb_a: "A", xb_b: "B", xb_x: "X", xb_y: "Y", xb_left_shoulder: "LB", xb_right_shoulder: "RB",
  xb_left_trigger: "LT", xb_right_trigger: "RT", xb_left_thumb: "LS", xb_right_thumb: "RS", xb_start: "Menu", xb_back: "View",
  xb_guide: "Xbox", ns_a: "A", ns_b: "B", ns_x: "X", ns_y: "Y", ns_l: "L", ns_r: "R", ns_zl: "ZL", ns_zr: "ZR", ns_minus: "−",
  ns_plus: "+", ns_left_stick: "L Stick", ns_right_stick: "R Stick", ns_home: "Home", ns_capture: "Capture",
};
const MOUSE = ["lbutton", "rbutton", "mbutton", "xbutton1", "xbutton2", "wheel_up", "wheel_down", "wheel_left", "wheel_right"];
function keyLabel(token) {
  const name = token.replace(/^vk_/, "");
  if (KEY_LABELS[name]) return KEY_LABELS[name];
  if (MOUSE.includes(name)) return text("mouse." + name);
  const dpad = /^(?:ps|xb|ns)_dpad_(up|down|left|right)$/.exec(name);
  if (dpad) return "D-Pad " + KEY_LABELS[dpad[1]];
  if (/^numpad\d$/.test(name)) return "Num " + name.slice(6);
  return name.toUpperCase();
}
// The keys a chord holds down; `no_` tokens only exclude keys.
const chordLabel = (chord) => chord.trim().split(/\s+/).filter((token) => !token.startsWith("no_")).map(keyLabel).join(" + ");
// A keydown as the runtime names the key: one key, no modifiers (efmr-camera.ini takes one key per action).
const RECORDED = {
  ...shortcutCodes, NumpadEnter: null, Space: "space", Enter: "return", Backspace: "back", ShiftLeft: "shift",
  ShiftRight: "shift", ControlLeft: "control", ControlRight: "control", AltLeft: "alt", AltRight: "alt", Slash: "oem_2",
  Backslash: "oem_5",
};
const FILTERS = ["all", "framework", "camera", "mod", "conflict"];
const FILES_PER_PAGE = 20;

// A separate request only while the disclosure is open. Never show a partial response or reuse
// a search result from before a refresh, page change or reload.
function LoadedScripts({ generation }) {
  const [open, setOpen] = React.useState(false);
  return (
    <details className="efmr-runtime-status" data-efmr-loaded-scripts="" onToggle={event => setOpen(event.currentTarget.open)}>
      <summary>{text("scripts.title")}<Icon name="chevron-down" size={14} /></summary>
      {open && <ScriptList generation={generation} />}
    </details>
  );
}

function ScriptList({ generation }) {
  const [files, setFiles] = React.useState(null);
  const [error, setError] = React.useState("");
  const [query, setQuery] = React.useState("");
  const [page, setPage] = React.useState(0);
  React.useEffect(() => {
    let current = true;
    async function read() {
      try {
        const result = check(await window.api.efmrLoadedScripts(generation));
        if (result.generation !== generation) throw Error(text("scripts.stale"));
        if (current) setFiles(result.files);
      } catch (e) {
        if (current) setError(e.message);
      }
    }
    Promise.resolve().then(() => current && read());
    return () => { current = false; };
  }, [generation]);
  const matches = React.useMemo(() => {
    const needle = query.trim().replaceAll("/", "\\").toLowerCase();
    return needle ? files?.filter(file => file.toLowerCase().includes(needle)) : files;
  }, [files, query]);
  if (error) return <p role="alert" className="settings-warning-text">{error}</p>;
  if (!files) return <p role="status">{t("common.status.loading")}</p>;
  if (!files.length) return <p role="status">{text("scripts.empty")}</p>;
  const pages = Math.ceil(matches.length / FILES_PER_PAGE);
  return (
    <>
      <div className="efmr-keys-toolbar">
        <div className="search-field">
          <Icon name="search" size={14} />
          <input type="search" aria-label={text("scripts.search")} placeholder={text("scripts.search")} value={query}
            onChange={event => { setQuery(event.target.value); setPage(0); }} />
        </div>
        <span role="status">{text("scripts.count", { matched: matches.length, total: files.length })}</span>
        {pages > 1 && (
          <div className="persist-pagination">
            <Button small disabled={page === 0} onClick={() => setPage(page - 1)}>{t("common.actions.previousPage")}</Button>
            <span>{page + 1} / {pages}</span>
            <Button small disabled={page + 1 >= pages} onClick={() => setPage(page + 1)}>{t("common.actions.nextPage")}</Button>
          </div>
        )}
      </div>
      {!matches.length && <p>{t("common.status.noResults")}</p>}
      {matches.slice(page * FILES_PER_PAGE, (page + 1) * FILES_PER_PAGE).map(file => (
        <div className="settings-mono-line" key={file}>{file}</div>
      ))}
    </>
  );
}

// EFMR's in-game keys: the runtime's shortcuts, the free camera and every key the Mods declare, with conflicts and
// what the runtime does about them. This is the only page that changes a key; the feature pages link here, and `focus`
// carries the group they ask for.
function EfmrHotkeysSettings({ focus }) {
  const pageShown = React.useContext(PageShown);
  const [data, setData] = React.useState(null);
  const [error, setError] = React.useState("");
  const [busy, setBusy] = React.useState(false);
  const [notice, setNotice] = usePageResult();
  const [query, setQuery] = React.useState("");
  const [filter, setFilter] = React.useState("all");
  const [recording, setRecording] = React.useState("");
  const [draft, setDraft] = React.useState("");
  const latestRead = React.useRef(0);
  React.useEffect(() => {
    if (!FILTERS.includes(focus?.part)) return;
    setFilter(focus.part);
    setQuery("");
  }, [focus]);
  const load = React.useCallback(async () => {
    const read = ++latestRead.current;
    setError("");
    setBusy(true);
    try {
      const result = check(await window.api.efmrHotkeys());
      if (read === latestRead.current) setData({ ...result, read });
    } catch (e) {
      if (read === latestRead.current) setError(e.message);
    } finally {
      if (read === latestRead.current) setBusy(false);
    }
  }, []);
  React.useEffect(() => {
    // The feature pages write the same files while this page stays mounted.
    if (pageShown) load();
  }, [load, pageShown]);
  async function save(action) {
    if (busy) return;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      check(await action());
      setRecording("");
      setNotice(text("saved"));
      await load();
    } catch (e) {
      setError(e.message);
    } finally {
      setBusy(false);
    }
  }
  const setOption = (field, value) => save(() => window.api.efmrSetOption({ field, value }));
  const saveCamera = change => save(() => window.api.efmrSetCamera(change));
  const setCamera = (field, value) => saveCamera({ [field]: value });

  const rows = data?.rows || [];
  const savedShortcuts = Object.fromEntries(rows.filter(row => row.edit?.kind === "option").map(row => [row.edit.field, row.edit.value]));
  const savedPad = Object.fromEntries(rows.filter(row => row.edit?.kind === "cameraPad").map(row => [row.edit.field, row.edit.value]));
  const byId = new Map(rows.map((row) => [row.id, row]));
  const conflicted = new Set((data?.conflicts || []).flatMap((item) => item.rows));
  const title = (row) =>
    row.source === "mod" ? row.label : t(`settings.efmrKeys.${row.source === "camera" ? "camera" : "actions"}.${row.action}`);
  const groupTitle = (row) => (row.source === "mod" ? row.group.title : row.source === "camera" ? text("sources.camera") : text("sources.framework"));
  const menuEvent = (row) => row.type === "move" && Number.isFinite(row.dx) && Number.isFinite(row.dy)
    ? text("moveBy", { dx: row.dx, dy: row.dy })
    : text("menuEvents." + row.type, { page: row.page ?? "" });
  const itemName = (row) => text("conflict.item", {
    name: row.kind === "menu" ? [title(row), menuEvent(row)].join(" · ") : title(row),
    group: groupTitle(row),
  });
  const allLabels = (row) => [...row.layout.keyboard, ...row.layout.ps, ...row.layout.xb, ...row.layout.ns].map(chordLabel);
  const shown = (row) => {
    if (filter === "conflict" ? !conflicted.has(row.id) : filter !== "all" && row.source !== filter) return false;
    const needle = query.trim().toLowerCase();
    return !needle || [itemName(row), row.file || "", row.edit?.value || "", ...allLabels(row)].some((value) => value.toLowerCase().includes(needle));
  };

  function description(row) {
    const parts = [];
    if (row.source === "mod") {
      parts.push(row.kind === "menu" ? menuEvent(row) : text("types." + row.type));
      if (row.kind === "menu" && row.state && row.active) {
        if (!row.state.active) parts.push(text("state.menuInactive"));
        else if (row.state.open) parts.push(text("state.menuOpen", { page: row.state.page }));
        else parts.push(text("state.menuClosed"));
        if (typeof row.state.enabled === "boolean") parts.push(text(row.state.enabled ? "state.enabled" : "state.disabled"));
      }
      if (row.state?.current !== null && row.state?.current !== undefined && row.state.steps)
        parts.push(text("state.step", { current: row.state.current + 1, steps: row.state.steps }));
      else if (row.kind === "script" && row.state && row.type === "toggle") parts.push(text(row.state.on ? "state.on" : "state.off"));
    } else if (["reload", "hud_key", "hud_escape", "mods_key", "outline_key", "capture", "skip"].includes(row.action)) {
      parts.push(text("hints." + row.action + (row.persists ? "_saved" : "")));
    }
    else if (["toggle", "hold", "pad_pad_toggle"].includes(row.action)) parts.push(text("hints." + row.action));
    if (row.inactive) parts.push(text("inactive." + row.inactive));
    const current = row.key ?? row.chords[0]?.split(/\s+/)[0] ?? "off";
    if (row.pad) {
      if (row.action === "pad_chord") parts.push(text("pad.chord"));
      if (row.edit && (row.reported || row.legacyPad) && current !== rowValue(row))
        parts.push(text(row.legacyPad ? "pad.legacy" : "currentKey", { key: padLabel(row.action, current) }));
    } else if (row.reported && current !== rowValue(row) && !["dof", "path"].includes(row.inactive))
      parts.push(text("currentKey", { key: row.source === "framework" ? shortcutLabel(current) : current === "off" ? text("off") : keyLabel(current) }));
    if (row.disabledBy) {
      const winner = byId.get(row.disabledBy.row);
      const name = winner ? itemName(winner) : row.disabledBy.row;
      parts.push(text(row.reported ? "disabledBy" : "estimatedDisabledBy", { name }));
      if (winner?.file && rows.some((other) => other !== winner && other.group?.id === winner.group.id &&
          other.label === winner.label && other.file !== winner.file)) parts.push(winner.file);
    }
    const pads = [["ps", "PS"], ["xb", "Xbox"], ["ns", "Switch"]]
      .filter(([family]) => row.layout[family].length)
      .map(([family, name]) => `${name} ${row.layout[family].map(chordLabel).join(" / ")}`);
    if (pads.length) parts.push(pads.join(" · "));
    else if (row.pad && row.edit?.kind !== "cameraSwitch" && (!row.edit || row.key === rowValue(row)))
      parts.push(padLabel(row.action, row.key));
    if (row.fixed) parts.push(text("fixed." + row.fixed));
    return parts.join(" · ");
  }

  function control(row) {
    // Editable controls always show the saved setting, including before the next reload.
    const keyboard = row.edit?.kind === "camera" ? (rowValue(row) === "off" ? [] : [rowValue(row)]) : row.layout.keyboard;
    const keys = keyboard.map((chord, index) => (
      <kbd key={index} className="kbd-key" data-hotkey={row.id} title={chord}>
        {chordLabel(chord)}
      </kbd>
    ));
    const edit = row.edit;
    if (edit?.kind === "option") {
      return (
        <span data-efmr-key={edit.field} style={{ display: "contents" }}>
          <EfmrShortcut field={edit.field} label={title(row)} value={edit.value} settings={savedShortcuts}
            extended={edit.extended} disabled={busy || data.optionsReadOnly} hotkey={row.id} onChange={value => setOption(edit.field, value)} />
        </span>
      );
    }
    if (edit?.kind === "cameraPad")
      return <CameraPadControl field={edit.field} settings={savedPad} disabled={busy || data.cameraReadOnly} save={saveCamera} />;
    if (edit?.kind === "cameraSwitch")
      return (
        <>
          {savedPad.pad_chord && <CameraPadReset settings={savedPad} disabled={busy || data.cameraReadOnly} save={saveCamera} />}
          <Switch data-efmr-key={edit.field} label={title(row)} checked={edit.value === "on"} disabled={busy || data.cameraReadOnly}
            onChange={(on) => setCamera(edit.field, on ? "on" : "off")} />
        </>
      );
    if (edit?.kind === "camera" && edit.choices)
      return (
        <span data-efmr-key={edit.field}>
          <Choices label={title(row)} value={rowValue(row)} disabled={busy || data.cameraReadOnly}
            options={[...edit.choices, ...(edit.choices.includes(rowValue(row)) ? [] : [rowValue(row)])].map((value) => ({
              value,
              label: value === "off" ? text("off") : keyLabel(value),
            }))}
            onChange={(value) => value !== rowValue(row) && setCamera(edit.field, value)} />
        </span>
      );
    if (edit?.kind === "camera")
      return (
        <React.Fragment>
          {keys.length ? keys : <kbd className="kbd-key" data-hotkey={row.id}>{text("off")}</kbd>}
          <Button small={true} disabled={busy || data.cameraReadOnly} aria-label={text("changeNamed", { name: title(row) })}
            onClick={() => {
              setRecording(row.id);
              setDraft("");
            }}>
            {text("change")}
          </Button>
          {rowValue(row) !== edit.defaultKey && (
            <Button small={true} ghost={true} disabled={busy || data.cameraReadOnly} aria-label={text("restoreNamed", { name: title(row) })}
              onClick={() => setCamera(edit.field, edit.defaultKey)}>
              {t("common.actions.restoreDefault")}
            </Button>
          )}
        </React.Fragment>
      );
    return keys;
  }
  function rowValue(row) {
    return row.edit?.value ?? row.chords[0]?.split(/\s+/)[0] ?? "off";
  }

  function recorder(row) {
    return (
      <Row title={text("record")} description={text("recordHint")} path={true}>
        <div className="path-control">
          <input autoFocus={true} readOnly={true} className="input settings-mono-input" aria-label={text("record")}
            value={draft ? keyLabel(draft) : ""} placeholder={text("pressKey")}
            onKeyDown={(event) => {
              if (event.key === "Tab") return;
              event.preventDefault();
              event.stopPropagation();
              if (event.code === "Escape") return setRecording("");
              if (RECORDED[event.code]) setDraft(RECORDED[event.code]);
            }} />
          <Button onClick={() => setRecording("")}>{t("common.actions.cancel")}</Button>
          <Button small={false} disabled={busy} onClick={() => setCamera(row.edit.field, "off")}>{text("unbind")}</Button>
          <Button primary={true} disabled={busy || !draft} onClick={() => setCamera(row.edit.field, draft)}>
            {t("common.actions.save")}
          </Button>
        </div>
      </Row>
    );
  }

  const rowView = (row) => (
    <React.Fragment key={row.id}>
      <Row title={title(row)} description={description(row)}
        details={
          <>
            {row.file && <p style={{ overflowWrap: "anywhere" }}>{text(data.source === "game" ? "loadedFile" : "scannedFile", { file: row.file })}</p>}
            {conflicted.has(row.id) && <p className="settings-warning-text">{text("inConflict")}</p>}
          </>
        }>
        {control(row)}
      </Row>
      {recording === row.id && recorder(row)}
    </React.Fragment>
  );
  const visible = rows.filter(shown);
  const visibleIds = new Set(visible.map((row) => row.id));
  const conflicts = (data?.conflicts || []).filter((item) => item.rows.some((id) => visibleIds.has(id)));
  const section = (source) => visible.filter((row) => row.source === source);
  // The switch and hold keys come first: the others only answer once the camera flies.
  const cameraKeys = section("camera").filter((row) => !row.pad)
    .sort((a, b) => ["hold", "toggle"].indexOf(b.action) - ["hold", "toggle"].indexOf(a.action));
  const cameraPad = section("camera").filter((row) => row.pad);
  const modGroups = [];
  for (const row of visible.filter((item) => item.source === "mod")) {
    let group = modGroups.find((item) => item.id === row.group.id);
    if (!group) modGroups.push((group = { id: row.group.id, title: row.group.title, rows: [] }));
    group.rows.push(row);
  }
  const conflictSentence = (item) => {
    const names = (ids) => {
      const labels = ids.slice(0, 4).map((id) => itemName(byId.get(id))).join(t("common.listSeparator"));
      return ids.length > 4 ? text("conflict.more", { names: labels, count: ids.length }) : labels;
    };
    return [
      item.disabled.length ? text(item.disabled.every((id) => byId.get(id).reported) ? "conflict.disabled" : "conflict.estimated", { names: names(item.disabled) }) : "",
      item.together.length > 1 ? text("conflict.together", { names: names(item.together) }) : item.together.length ? text("conflict.wins", { names: names(item.together) }) : "",
    ].filter(Boolean).join(" ");
  };

  return (
    <React.Fragment>
      <PageHead title={text("title")} description={text("description")} />
      {!data && error && (
        <Notice kind="danger" role="alert">
          {error}
        </Notice>
      )}
      {data && (
        <Section id="efmr-keys" plain>
          <div className="efmr-keys-toolbar">
            <div className="search-field">
              <Icon name="search" size={14} />
              <input type="search" aria-label={text("search")} placeholder={text("search")} value={query}
                onChange={(event) => setQuery(event.target.value)} />
            </div>
            <span data-efmr-keys-filter="">
              <Choices label={text("filter")} value={filter}
                options={FILTERS.map((value) => ({ value, label: text("filters." + value) }))} onChange={setFilter} />
            </span>
            <Button small={true} disabled={busy} onClick={load}>{t("common.actions.refresh")}</Button>
          </div>
          <p className="settings-footnote">{text(data.source === "game" ? "fromGame" : data.source === "list" ? "fromList" : "fromDisk")}</p>
          {pageShown && !busy && !error && data.source === "game" && Number.isInteger(data.generation) && (
            <LoadedScripts key={data.read} generation={data.generation} />
          )}
          {data.tooLarge && <p className="settings-footnote">{text("tooLarge")}</p>}
          {data.hidden && <Notice kind="warning" role="status">{text("hidden")}</Notice>}
          {(data.optionsReadOnly || data.cameraReadOnly) && (
            <Notice kind="warning" role="status">
              {[text("readOnly"), data.optionsReadOnly && t("backend.efmr.optionsProtected"),
                data.cameraReadOnly && t("backend.efmr.cameraProtected")].filter(Boolean).join(" ")}
            </Notice>
          )}
          {notice && (
            <Notice kind="success" role="status">
              {notice}
            </Notice>
          )}
          {error && (
            <Notice kind="danger" role="alert">
              {error}
            </Notice>
          )}
        </Section>
      )}
      {conflicts.length > 0 && (filter === "all" || filter === "conflict") && (
        <Section id="efmr-keys-conflicts" title={text("conflictsTitle")} description={text("conflictsHint")}>
          {conflicts.map((item) => (
            <Row key={item.key} title={keyLabel(item.key)} description={conflictSentence(item)} />
          ))}
        </Section>
      )}
      {data && section("framework").length > 0 && (
        <Section id="efmr-keys-framework" title={text("sources.framework")} description={text("frameworkHint")}>
          {section("framework").map(rowView)}
        </Section>
      )}
      {data && cameraKeys.length > 0 && (
        <Section id="efmr-keys-camera" title={text("sources.camera")} description={text("cameraHint")}>
          {cameraKeys.map(rowView)}
        </Section>
      )}
      {data && cameraPad.length > 0 && (
        <Section id="efmr-keys-camera-pad" title={text("sources.cameraPad")} description={savedPad.pad_chord && text("pad.hint")}>
          {cameraPad.map(rowView)}
        </Section>
      )}
      {data && !data.cameraExists && (filter === "all" || filter === "camera") && (
        <Section id="efmr-keys-camera-off" title={text("sources.camera")}>
          <Row title={text("cameraMissing")} description={text("cameraMissingHint")}>
            <Button small onClick={() => openSettings({ section: "efmr-camera" })}>{text("openCamera")}</Button>
          </Row>
        </Section>
      )}
      {data && (filter === "all" || filter === "mod") && (
        <Section id="efmr-keys-mods" title={text("sources.mod")} description={text("modHint")}>
          {data.menuOnlySupported && (
            <Row title={t("settings.efmr.options.menu_only")} description={t("settings.efmr.options.hints.menu_only")}>
              <Switch data-efmr-key="menu_only" label={t("settings.efmr.options.menu_only")} checked={data.menuOnly}
                disabled={busy || data.optionsReadOnly} onChange={(on) => setOption("menu_only", on ? "on" : "off")} />
            </Row>
          )}
          {data.menuOnlySupported && data.runtimeMenuOnly !== undefined && data.runtimeMenuOnly !== data.menuOnly && (
            <p className="settings-footnote">{text(data.runtimeMenuOnly ? "state.on" : "state.off")}</p>
          )}
          {!modGroups.length && <p className="settings-footnote">{text("noModKeys")}</p>}
        </Section>
      )}
      {modGroups.map((group) => (
        <Section key={group.id} id={`efmr-keys-mod-${modGroups.indexOf(group)}`} title={group.title}>
          {group.rows.map(rowView)}
        </Section>
      ))}
    </React.Fragment>
  );
}

export { EfmrHotkeysSettings };
