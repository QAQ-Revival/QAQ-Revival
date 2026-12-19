import { t } from "../../shared/i18n/index.mjs";

// The Mods' own menu buttons, sliders, keys, actions and values, used through
// EFMR and EFF without the game in front. Each item carries the `target` the
// main process gives back to the runtime that listed it. Names come from Mod authors and are only ever set as text.
// The list is fetched when the panel opens and after each use, never polled.

const element = (tag, className, text) => {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
};
const formatValue = (value) =>
  Number.isInteger(value) ? String(value) : value.toFixed(2);

export function createModControls({ panel, body, showToast }) {
  let state = null;
  let busy = false;
  let request = 0;

  function message(text) {
    body.replaceChildren(element("div", "empty-state", text));
  }

  function action(label, className, disabled, run) {
    const button = element("button", `btn btn-sm ${className}`, label);
    button.type = "button";
    button.disabled = disabled;
    button.addEventListener("click", run);
    return button;
  }

  function row(title, hint, controls) {
    const node = element("div", "settings-row mod-control-row");
    const copy = element("div", "settings-switch-copy");
    copy.append(element("div", "settings-label", title));
    if (hint) copy.append(element("div", "settings-switch-hint", hint));
    node.append(copy, controls);
    return node;
  }

  function keyRow(item) {
    const controls = element("div", "mod-control-actions");
    const disabled = busy || !item.enabled;
    if (item.back)
      controls.append(
        action(t("overlay.controls.previous"), "btn-ghost", disabled, () =>
          use({ ...item.target, back: true }),
        ),
      );
    controls.append(
      action(t("overlay.controls.press"), "", disabled, () =>
        use(item.target),
      ),
    );
    const hint = [item.chords.join(" / ").toUpperCase()];
    if (item.type === "cycle" && item.steps && item.current !== null)
      hint.push(t("overlay.controls.step", { current: item.current + 1, steps: item.steps }));
    if (item.type === "toggle" && item.on !== null)
      hint.push(t(item.on ? "overlay.controls.on" : "overlay.controls.off"));
    return row(item.label, hint.join(" · "), controls);
  }

  function buttonRow(item) {
    const controls = element("div", "mod-control-actions");
    const disabled = busy || !item.enabled;
    if (item.secondary)
      controls.append(
        action(t("overlay.controls.secondary"), "btn-ghost", disabled, () =>
          use({ ...item.target, secondary: true }),
        ),
      );
    if (item.primary) {
      const button = action(
        item.selected ? t("overlay.controls.selected") : t("overlay.controls.use"),
        item.selected ? "btn-primary" : "",
        disabled,
        () => use(item.target),
      );
      if (item.selected !== null) button.setAttribute("aria-pressed", String(item.selected));
      controls.append(button);
    }
    return row(item.label, [item.menuName, item.detail].filter(Boolean).join(" · "), controls);
  }

  function sliderRow(item) {
    const controls = element("div", "settings-slider-row");
    const slider = element("input", "settings-slider");
    const value = element("span", "settings-value", formatValue(item.value));
    slider.type = "range";
    slider.min = String(item.min);
    slider.max = String(item.max);
    slider.step = String(item.step || (item.max - item.min) / 100 || 1);
    slider.value = String(item.value);
    slider.disabled = busy || !item.enabled;
    slider.setAttribute("aria-label", item.label);
    slider.addEventListener("input", () => {
      value.textContent = formatValue(Number(slider.value));
    });
    // One request when the drag ends; the game takes one per frame.
    slider.addEventListener("change", () => {
      const next = Math.min(item.max, Math.max(item.min, Number(slider.value)));
      use({ ...item.target, value: next });
    });
    controls.append(slider, value);
    return row(item.label, item.menuName, controls);
  }

  // A value without a range on both sides.
  function numberRow(item) {
    const controls = element("div", "settings-slider-row");
    const input = element("input", "hotkey-input");
    input.type = "number";
    if (item.min !== null) input.min = String(item.min);
    if (item.max !== null) input.max = String(item.max);
    input.step = item.step ? String(item.step) : "any";
    input.value = String(item.value);
    input.disabled = busy || !item.enabled;
    input.setAttribute("aria-label", item.label);
    input.addEventListener("change", () => {
      const next = Number(input.value);
      if (input.value !== "" && Number.isFinite(next)) use({ ...item.target, value: next });
    });
    controls.append(input);
    return row(item.label, "", controls);
  }

  function render() {
    if (!state) return;
    if (!state.groups.length) return message(t("overlay.controls.empty"));
    const nodes = [];
    if (state.hidden) nodes.push(element("div", "mod-control-note", t("overlay.controls.hiddenNote")));
    for (const note of state.notes || []) nodes.push(element("div", "mod-control-note", note));
    for (const group of state.groups) {
      const section = element("div", "settings-group mod-control-group");
      section.append(element("div", "mod-control-title", group.title));
      for (const item of group.items)
        section.append(item.kind === "key" ? keyRow(item) : item.kind === "slider" ? sliderRow(item) : item.kind === "number" ? numberRow(item) : buttonRow(item));
      nodes.push(section);
    }
    body.replaceChildren(...nodes);
  }

  async function load() {
    const current = ++request;
    if (!state) message(t("overlay.loading.pending"));
    let result;
    try {
      result = await window.overlayApi.getModControls();
    } catch {
      result = { success: false, error: t("overlay.quick.errors.failed") };
    }
    if (current !== request) return;
    if (!result?.success) {
      state = null;
      return message(result?.error || t("overlay.quick.errors.failed"));
    }
    state = result.controls;
    render();
  }

  async function use(item) {
    if (busy || !state) return;
    busy = true;
    render();
    const current = ++request;
    let result;
    try {
      result = await window.overlayApi.useModControl(item);
    } catch {
      result = { success: false, error: t("overlay.quick.errors.failed") };
    }
    busy = false;
    if (current !== request) return;
    if (result?.controls) state = result.controls;
    else if (!result?.success && result?.code !== "remote") state = null;
    if (state) render();
    else message(result?.error || t("overlay.quick.errors.failed"));
    showToast(result?.success ? t("overlay.controls.applied") : result?.error || t("overlay.quick.errors.failed"));
  }

  return {
    open() {
      panel.classList.add("visible");
      load();
    },
    close() {
      panel.classList.remove("visible");
      request++;
      busy = false;
      state = null;
    },
    isOpen: () => panel.classList.contains("visible"),
    refresh: load,
  };
}
