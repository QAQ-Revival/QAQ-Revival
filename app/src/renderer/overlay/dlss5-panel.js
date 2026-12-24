import { t } from "../../shared/i18n/index.mjs";
import { DLSS5_PARAMETERS, dlss5Defaults, dlss5HotkeyLabel } from "../../shared/dlss5.mjs";

// DLSS 5 while playing: its switch and every value, applied to the running game at once.
const text = (key, values) => t("settings.enhance." + key, values);
const element = (tag, className, words) => {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (words !== undefined) node.textContent = words;
  return node;
};
const parameters = Object.entries(DLSS5_PARAMETERS);
// A drag sends at most this often; the last position always goes out.
const SEND_EVERY = 100;
const POLL_EVERY = 1000;
const choiceLabel = (name, item, option) =>
  !item.named ? dlss5Value(item, option) : item.named[option] ? text(`parameters.${name}.options.${item.named[option]}`) : String(option);
const dlss5Value = (item, value) => (item.percent ? `${Math.round(value * 100)}%` : `${Number(value).toFixed(2).replace(/\.?0+$/, "")}×`);

export function createDlss5Panel({ panel, body, button, showToast }) {
  let state = null;
  let timer = null;
  let sending = null;
  let queued = null;
  let lastSent = 0;
  let sendTimer = null;
  let nodes = {};

  const visible = () => panel.classList.contains("visible");

  function message(words) {
    nodes = {};
    body.replaceChildren(element("div", "empty-state", words));
  }
  function row(title, hint, control) {
    const node = element("div", "settings-row mod-control-row");
    const copy = element("div", "settings-switch-copy");
    copy.append(element("div", "settings-label", title));
    if (hint) copy.append(element("div", "settings-switch-hint", hint));
    node.append(copy, control);
    return node;
  }
  function toggle(label, checked, disabled, change) {
    const holder = element("label", "dlss5-switch");
    const input = element("input", "settings-switch-input");
    input.type = "checkbox";
    input.checked = checked;
    input.disabled = disabled;
    input.setAttribute("aria-label", label);
    input.addEventListener("change", () => change(input.checked));
    holder.append(input, element("span", "settings-switch"));
    return holder;
  }
  function choices(name, item, value) {
    const group = element("div", "segmented dlss5-choices");
    group.setAttribute("role", "group");
    group.setAttribute("aria-label", text(`parameters.${name}.title`));
    for (const option of item.choices) {
      const choice = element("button", `sort-btn${option === value ? " active" : ""}`, choiceLabel(name, item, option));
      choice.type = "button";
      choice.setAttribute("aria-pressed", String(option === value));
      choice.addEventListener("click", () => {
        for (const other of group.children) {
          other.classList.toggle("active", other === choice);
          other.setAttribute("aria-pressed", String(other === choice));
        }
        send({ [name]: option });
      });
      group.append(choice);
    }
    return group;
  }
  function slider(name, item, value) {
    const holder = element("div", "settings-slider-row");
    const input = element("input", "settings-slider");
    // A value the model takes from another one starts there once it is moved.
    const following = value === item.follow;
    const shown = element("span", "settings-value", following ? text("follows") : dlss5Value(item, value));
    Object.assign(input, { type: "range", min: String(item.min), max: String(item.max), step: String(item.step) });
    input.value = String(following ? state.settings.structure : value);
    input.setAttribute("aria-label", text(`parameters.${name}.title`));
    input.addEventListener("input", () => {
      shown.textContent = dlss5Value(item, Number(input.value));
      send({ [name]: Number(input.value) });
    });
    holder.append(input, shown);
    return holder;
  }

  function status() {
    const { live, hotkey } = state;
    const key = dlss5HotkeyLabel(hotkey);
    return [
      !live ? text("live.absent") : live.reason ? text("live.failed", { detail: live.reason }) : !live.enabled ? text("live.off")
        : !live.running ? text("live.starting") : live.cost ? text("live.cost", { cost: live.cost.toFixed(1) }) : text("live.on"),
      key && live ? text("live.key", { key }) : "",
    ].filter(Boolean).join(" · ");
  }
  function syncLive() {
    if (!nodes.live) return;
    nodes.live.checked = !!state.live?.enabled;
    nodes.live.disabled = !state.live;
    nodes.status.textContent = status();
  }
  function render() {
    if (!state?.available) return message(text("live.unavailable"));
    const head = element("div", "settings-group");
    const control = toggle(text("live.title"), !!state.live?.enabled, !state.live, (live) => send({ live }));
    const top = row(text("live.title"), status(), control);
    nodes = { live: control.querySelector("input"), status: top.querySelector(".settings-switch-hint") };
    head.append(top);
    const values = element("div", "settings-group mod-control-group");
    for (const [name, item] of parameters) {
      const value = state.settings[name];
      values.append(row(text(`parameters.${name}.title`), text(`parameters.${name}.hint`),
        item.toggle ? toggle(text(`parameters.${name}.title`), value, false, (next) => send({ [name]: next })) : item.choices ? choices(name, item, value) : slider(name, item, value)));
    }
    const reset = element("button", "btn btn-sm btn-ghost", text("resetParameters"));
    reset.type = "button";
    reset.addEventListener("click", async () => {
      await send({ ...dlss5Defaults });
      render();
    });
    values.append(reset);
    body.replaceChildren(head, values);
  }

  async function request(action) {
    try {
      const result = await action();
      if (!result?.success) throw Error(result?.error);
      state = result;
      return true;
    } catch (error) {
      if (visible()) showToast(error?.message || t("overlay.quick.errors.failed"));
      return false;
    }
  }
  // One request at a time. What arrives meanwhile is merged, so the game ends on the last position.
  async function flush() {
    clearTimeout(sendTimer);
    sendTimer = null;
    if (sending || !queued) return sending;
    const change = queued;
    queued = null;
    lastSent = Date.now();
    sending = request(() => window.overlayApi.setDlss5(change));
    const ok = await sending;
    sending = null;
    if (queued) return flush();
    if (ok) syncLive();
    else if (visible()) await load();
    return ok;
  }
  function send(change) {
    queued = { ...queued, ...change };
    const wait = lastSent + SEND_EVERY - Date.now();
    if (wait <= 0 || Object.hasOwn(change, "live")) return flush();
    sendTimer ||= setTimeout(flush, wait);
    return Promise.resolve();
  }

  async function load() {
    if (!state) message(t("overlay.loading.pending"));
    if (await request(() => window.overlayApi.getDlss5())) render();
    else if (!state) message(t("overlay.quick.errors.failed"));
  }
  // The key in the game can flip the switch while the panel is open. Values are the panel's own.
  async function poll() {
    if (!visible() || sending || queued) return;
    const had = state?.available;
    if (await request(() => window.overlayApi.getDlss5())) had === state.available ? syncLive() : render();
  }

  return {
    async refreshButton() {
      let result;
      try { result = await window.overlayApi.getDlss5(); } catch { /* No panel then. */ }
      button.hidden = !result?.available;
      if (button.hidden && visible()) this.close();
    },
    open() {
      state = null;
      panel.classList.add("visible");
      load();
      clearInterval(timer);
      timer = setInterval(poll, POLL_EVERY);
    },
    close() {
      panel.classList.remove("visible");
      clearInterval(timer);
      timer = null;
      flush();
    },
    isOpen: visible,
  };
}
