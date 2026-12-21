import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { Icon } from "../../components/Icon.jsx";
import { Button, Dialog, check } from "./SettingsControls.jsx";
import "./operationLogs.css";

const label = (key, args) => t(`settings.logs.${key}`, args);
const areas = ["", "mod", "import", "settings", "game", "system"];
const levels = ["", "INFO", "WARN", "ERROR"];
const localTime = time => new Date(time).toLocaleString(undefined, { hour12: false });
const fullText = row => `${localTime(row.time)}  [${row.level}]  ${label(row.area)}\n${row.title}\n${row.detail}`.trimEnd();

export default function OperationLogs({ notify }) {
  const [filter, setFilter] = React.useState({ area: "", level: "", query: "", offset: 0 });
  const [data, setData] = React.useState({ rows: [], days: 7 });
  const [revision, refresh] = React.useReducer(value => value + 1, 0);
  const [busy, setBusy] = React.useState(false);
  const [confirm, setConfirm] = React.useState(false);
  const [selected, select] = React.useState(0);
  const list = React.useRef(null);
  const row = data.rows[selected];
  const update = changes => setFilter(current => ({ ...current, offset: 0, ...changes }));
  React.useEffect(() => {
    let active = true;
    const timer = setTimeout(async () => {
      try {
        const result = check(await window.api.managerLogs(filter));
        if (!active) return;
        setData(result);
        select(0);
        if (list.current) list.current.scrollTop = 0;
      } catch (error) {
        if (active) notify("error", error.message);
      }
    }, filter.query ? 180 : 0);
    return () => { active = false; clearTimeout(timer); };
  }, [filter, notify, revision]);

  async function work(fn) {
    setBusy(true);
    try { await fn(); } catch (error) { notify("error", error.message); }
    finally { setBusy(false); }
  }

  return <section className="operation-logs">
    <header className="settings-page-head">
      <h2 className="settings-page-title">{label("title")}</h2>
      <div className="settings-page-actions">
        <label className="journal-days">{label("retention")}
          <select disabled={busy} value={data.days} onChange={event => {
            const days = Number(event.target.value);
            work(async () => { check(await window.api.managerLogRetention(days)); update({}); });
          }}>
            {[0, 3, 7, 30].map(days => <option key={days} value={days}>{days ? label("days", { days }) : label("off")}</option>)}
          </select>
        </label>
        <Button disabled={busy} onClick={refresh} title={label("refresh")} aria-label={label("refresh")}><Icon name="refresh" size={15} /></Button>
        <Button disabled={busy || !data.rows.length} onClick={() => work(async () => {
          const result = check(await window.api.exportManagerLogs(filter));
          if (!result.canceled) notify("success", label("exported", { count: result.count }));
        })}><Icon name="download" size={15} />{label("export")}</Button>
        <Button disabled={busy} onClick={() => setConfirm(true)}><Icon name="trash" size={15} />{label("clear")}</Button>
      </div>
    </header>
    <div className="journal-filter">
      <div className="journal-tabs">
        {areas.map(area => <button key={area} aria-pressed={area === filter.area}
          onClick={() => update({ area })}>{label(area || "all")}</button>)}
      </div>
      <label className="journal-search"><Icon name="search" size={16} />
        <input type="search" value={filter.query} placeholder={label("search")} aria-label={label("search")}
          onChange={event => update({ query: event.target.value })} />
      </label>
      <select aria-label={label("level")} value={filter.level} onChange={event => update({ level: event.target.value })}>
        {levels.map(value => <option key={value} value={value}>{label(value.toLowerCase() || "level")}</option>)}
      </select>
    </div>
    <div className="journal-grid">
      <div className="journal-list">
        <div className="journal-table" ref={list}>
          {data.rows.map((item, index) => <button key={index} onClick={() => select(index)} aria-current={selected === index} className="journal-entry">
            <span className="journal-status" data-level={item.level}>{label(item.level.toLowerCase())}</span>
            <span className="journal-area">{label(item.area)}</span>
            <time>{localTime(item.time)}</time>
            <strong title={item.title}>{item.title}</strong>
          </button>)}
          {!data.rows.length && <div className="settings-state">{label("nothing")}</div>}
        </div>
        <footer>
          <Button small disabled={!filter.offset} onClick={() => update({ offset: filter.offset - 100 })}>{label("prev")}</Button>
          <span>{label("page", { n: filter.offset / 100 + 1 })}</span>
          <Button small disabled={!data.more} onClick={() => update({ offset: filter.offset + 100 })}>{label("next")}</Button>
        </footer>
      </div>
      <aside>
        <header><strong>{label("details")}</strong>
          <Button small disabled={!row} onClick={() => work(async () => {
            await navigator.clipboard.writeText(fullText(row));
            notify("success", label("copied"));
          })}><Icon name="copy" size={14} />{label("copy")}</Button>
        </header>
        {row && <pre className="selectable">{fullText(row)}</pre>}
      </aside>
    </div>
    {confirm && <Dialog title={label("confirm")} description={label("confirmText")} busy={busy}
      onClose={() => setConfirm(false)} actions={<>
        <Button onClick={() => setConfirm(false)}>{t("common.actions.cancel")}</Button>
        <Button danger disabled={busy} onClick={() => work(async () => {
          check(await window.api.clearManagerLogs());
          setConfirm(false);
          update({});
        })}>{label("clear")}</Button>
      </>} />}
  </section>;
}
