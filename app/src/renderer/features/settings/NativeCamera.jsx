import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { Button, Choices, Notice, Range, Row, Section, Switch } from "./SettingsControls.jsx";
import { CameraPadSettings, padLabel } from "./EfmrCameraPad.jsx";

const text = (key, values) => t("settings.efmr.camera." + key, values);
const keys = ["off", "f6", "f7", "f8", "f9"];
// The field of view offered when it is first turned on.
const FOV = 60;
// The focus distance offered when it is first fixed, in metres.
const FOCUS = 5;
const PATH_DEFAULTS = { path_mode: "normal", path_subject_distance: 5, path_target_fov: 35 };

// Both modes share the path switch, recorded frames, playback key and segment duration.
function PathPreset({ settings, disabled, save }) {
  const dolly = settings.path_mode === "dolly_zoom";
  const customized = Object.entries(PATH_DEFAULTS).some(([name, value]) => settings[name] !== value);
  return (
    <>
      <Row title={text("path_mode")} description={text(dolly ? "hints.dollyZoom" : "hints.normal")}>
        <span data-camera-option="path_mode">
          <Choices label={text("path_mode")} value={settings.path_mode} disabled={disabled}
            options={[{ value: "normal", label: text("normal") }, { value: "dolly_zoom", label: text("dollyZoom") }]}
            onChange={value => value !== settings.path_mode && save({ path_mode: value })} />
        </span>
        {customized && (
          <Button small ghost data-path-reset="" disabled={disabled} onClick={() => save(PATH_DEFAULTS)}>
            {text("resetPreset")}
          </Button>
        )}
      </Row>
      {dolly && (
        <>
          <Row title={text("path_subject_distance")} description={text("hints.path_subject_distance")}>
            <span data-camera-option="path_subject_distance">
              <Range label={text("path_subject_distance")} value={settings.path_subject_distance} min={0.1} max={1000}
                step={0.1} suffix={text("metres")} disabled={disabled} onChange={value => save({ path_subject_distance: value })} />
            </span>
          </Row>
          <Row title={text("path_target_fov")} description={text("hints.path_target_fov")}>
            <span data-camera-option="path_target_fov">
              <Range label={text("path_target_fov")} value={settings.path_target_fov} min={1} max={150}
                step={0.1} suffix="°" disabled={disabled} onChange={value => save({ path_target_fov: value })} />
            </span>
          </Row>
        </>
      )}
    </>
  );
}

// The free camera and the game camera's field of view. A missing file is off; turning it on creates the file.
export function NativeCamera({ settings, disabled, run }) {
  if (settings.readOnly) {
    return (
      <Section id="efmr-native-camera" title={text("title")}>
        <Notice kind="warning" role="status">{t("backend.efmr.cameraProtected")}</Notice>
      </Section>
    );
  }
  const save = (change) => run(() => window.api.efmrSetCamera(change), text("saved"));
  const locked = disabled || !settings.exists;
  // A key from a hand-edited file stays selectable so the page shows what the file says.
  const keyChoices = (field, other) => [...keys, ...(keys.includes(settings[field]) ? [] : [settings[field]])]
    .map((value) => ({
      value,
      label: value === "off" ? text("off") : value.toUpperCase(),
      disabled: value !== "off" && value === settings[other],
    }));
  const keyControl = (field, other) => (
    <span data-camera-option={field}>
      <Choices label={text(field)} value={settings[field]} disabled={locked} options={keyChoices(field, other)}
        onChange={(value) => value !== settings[field] && save({ [field]: value })} />
    </span>
  );
  const flag = (field) => (
    <Switch data-camera-option={field} label={text(field)} checked={settings[field] === "on"} disabled={locked}
      onChange={(on) => save({ [field]: on ? "on" : "off" })} />
  );
  const fovOn = settings.fov !== "off";
  // Groups the installed runtime reads; `blocked` explains a key clash that keeps one from being turned on.
  const feature = (id) => settings.features?.[id];
  const groupSwitch = (id) => (
    <Switch data-camera-option={id} label={text(id)} checked={settings[id] === "on"}
      disabled={locked || (settings[id] !== "on" && !!feature(id).blocked)}
      onChange={(on) => save({ [id]: on ? "on" : "off" })} />
  );
  const blockedNotice = (id) => settings[id] !== "on" && feature(id).blocked && (
    <Notice kind="warning" role="status">{feature(id).blocked}</Notice>
  );
  const focusFixed = settings.dof_focus !== "auto";
  return (
    <Section id="efmr-native-camera" title={text("title")} description={text("summary")}>
      <Row title={text("enabled")} description={text("hints.enabled")}>
        <Switch data-camera-option="enabled" label={text("enabled")} checked={settings.enabled === "on"} disabled={disabled}
          onChange={(on) => save({ enabled: on ? "on" : "off" })} />
      </Row>
      <Row title={text("toggle")} description={text("hints.toggle")}>{keyControl("toggle", "hold")}</Row>
      <Row title={text("pad_toggle")} description={feature("pad")
        ? t("settings.efmrKeys.pad.toggle", { key: padLabel("pad_chord", settings.pad_chord) })
        : text("hints.pad_toggle")}>{flag("pad_toggle")}</Row>
      {settings.exists && settings.toggle === "off" && settings.pad_toggle === "off" && (
        <Notice kind="warning" role="status">{text("noSwitch")}</Notice>
      )}
      {feature("pad") && settings.exists && <CameraPadSettings settings={settings} disabled={locked} save={save} />}
      <Row title={text("hold")} description={text("hints.hold")}>{keyControl("hold", "toggle")}</Row>
      <Row title={text("follow")} description={text("hints.follow")}>{flag("follow")}</Row>
      <Row title={text("fov")} description={text("hints.fov")}>
        <span data-camera-option="fov">
          <Choices label={text("fov")} value={fovOn ? "custom" : "off"} disabled={locked}
            options={[{ value: "off", label: text("fovGame") }, { value: "custom", label: text("fovCustom") }]}
            onChange={(value) => value !== (fovOn ? "custom" : "off") && save({ fov: value === "off" ? "off" : FOV })} />
        </span>
        {fovOn && (
          <Range label={text("fov")} value={settings.fov} min={11} max={150} suffix="°" disabled={locked}
            onChange={(value) => save({ fov: value })} />
        )}
      </Row>
      <Row title={text("move_speed")} description={text("hints.move_speed")}>
        <Range label={text("move_speed")} value={settings.move_speed} min={0.5} max={50} step={0.5}
          suffix={text("metresPerSecond")} disabled={locked} onChange={(value) => save({ move_speed: value })} />
      </Row>
      <Row title={text("mouse_turn")} description={text("hints.mouse_turn")}>
        <Range label={text("mouse_turn")} value={settings.mouse_turn} min={0.01} max={1} step={0.01}
          suffix="°" disabled={locked} onChange={(value) => save({ mouse_turn: value })} />
      </Row>
      {feature("dof") && (
        <React.Fragment>
          <Row title={text("dof")} description={text("hints.dof")}>{groupSwitch("dof")}</Row>
          {blockedNotice("dof")}
          {settings.dof === "on" && (
            <React.Fragment>
              <Row title={text("dof_focus")} description={text("hints.dof_focus")}>
                <span data-camera-option="dof_focus">
                  <Choices label={text("dof_focus")} value={focusFixed ? "fixed" : "auto"} disabled={locked}
                    options={[{ value: "auto", label: text("focusAuto") }, { value: "fixed", label: text("focusFixed") }]}
                    onChange={(value) => value !== (focusFixed ? "fixed" : "auto") && save({ dof_focus: value === "auto" ? "auto" : FOCUS })} />
                </span>
                {focusFixed && (
                  <Range label={text("dof_focus")} value={settings.dof_focus} min={0.5} max={200} step={0.5}
                    suffix={text("metres")} disabled={locked} onChange={(value) => save({ dof_focus: value })} />
                )}
              </Row>
              <Row title={text("dof_far")} description={text("hints.dof_far")}>
                <Range label={text("dof_far")} value={settings.dof_far} min={0} max={10} step={0.5} suffix=""
                  disabled={locked} onChange={(value) => save({ dof_far: value })} />
              </Row>
            </React.Fragment>
          )}
        </React.Fragment>
      )}
      {feature("path") && (
        <React.Fragment>
          <Row title={text("path")} description={text("hints.path")}>{groupSwitch("path")}</Row>
          {blockedNotice("path")}
          {settings.path === "on" && (
            <React.Fragment>
              {feature("dolly") && <PathPreset settings={settings} disabled={locked} save={save} />}
              <Row title={text("path_segment")} description={text(settings.path_mode === "dolly_zoom" ? "hints.dollyDuration" : "hints.path_segment")}>
                <Range label={text("path_segment")} value={settings.path_segment} min={0.2} max={60} step={0.1}
                  suffix={text("seconds")} disabled={locked} onChange={(value) => save({ path_segment: value })} />
              </Row>
              <Row title={text("path_loop")} description={text("hints.path_loop")}>{flag("path_loop")}</Row>
            </React.Fragment>
          )}
        </React.Fragment>
      )}
    </Section>
  );
}
