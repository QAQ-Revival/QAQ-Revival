import React from "react";
import { t } from "../../../../shared/i18n/index.mjs";
import { textureName } from "../../../../shared/arknights-art.mjs";
import { Icon } from "../../../components/Icon.jsx";
import { previewFilter } from "../../characters/model/arknightsResources.js";
import { itemGroup, itemSectionName } from "../../characters/model/arknightsItems.js";
import { ArknightsInlinePreview, usePreview } from "../ArknightsModPreview.jsx";
import { PartCard, PartThumb } from "../ArknightsParts.jsx";
import { QualitySwitch, useQuality, useComparison } from "../ArknightsQuality.jsx";
import { bundleName } from "../ArknightsBundles.jsx";
import { withResourceNames } from "../listed.js";
import { BundleQuestion, useStoryImpact } from "../ArknightsStoryRelations.jsx";
import { portraitsElsewhere, storyRelations } from "../storyRelations.js";
import { contentGroups, resourceParts } from "../modLibrary.js";
import { bundleParts, modTitle, operatorParts, partCards, partChanges, partRequest, partSummary, settle, storyParts, storyPicture } from "../parts.js";
import { Action, Chips, FileCover, Header, Menu, Portrait, categoryName, idOf, label, ownerOf, useLibrary } from "./Library.jsx";

const partsLabel = id => t("arknights.parts." + id);
const gameLabel = () => t("arknights.views.game");
const modSource = mod => ({ kind: "mod", ...ownerOf(mod) });
const modBundles = mod => mod.arknightsScope?.bundles || mod.bundles || [];
const groupOf = part => part.kind === "story" ? "story" : part.kind === "cg" || part.kind === "background" ? part.kind :
  /^char_\d+_[a-z0-9]+$/.test(part.skin) ? "original" : "skins";
const groupTitle = id => ["original", "skins", "all"].includes(id) ? label(id) :
  ["story", "cg", "background"].includes(id) ? partsLabel("sections." + id) : t("arknights.library.types." + id);
const date = mod => mod.addedAtMs ? new Date(mod.addedAtMs).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" }) : mod.characterName;

export function useOperations(refresh, index) {
  const [busy, setBusy] = React.useState(false);
  const [error, setError] = React.useState("");
  const [question, setQuestion] = React.useState(null);
  const [edit, setEdit] = React.useState(null);
  const impact = useStoryImpact(index);
  function ask(title, items = []) {
    return new Promise(resolve => setQuestion({ title, items, onAnswer: ok => { setQuestion(null); resolve(ok); } }));
  }
  async function run(work, changes = []) {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      if (changes.length && !(await impact.confirm(changes))) return;
      let result = await work();
      if (!result?.success && result?.conflicts?.length) {
        const conflicts = result.conflicts;
        if (!await ask(t("arknights.library.conflict", { count: conflicts.length }), [...new Set(conflicts.flatMap(c => c.mods))])) return;
        result = await work(conflicts.map(c => c.id));
      }
      if (!result?.success) throw Error(result?.error || t("mods.errors.read"));
      if (result.reloadError) setError(t("arknights.reloadToggleFailed", { error: result.reloadError }));
      refresh();
      return true;
    } catch (e) { setError(e.message); refresh(); }
    finally { setBusy(false); }
  }
  const toggle = (mod, enable, keys = null) => {
    const change = { ...ownerOf(mod), keys, enable };
    return run(confirmedConflictIds => window.api.arknightsSetBundles({ ...change, confirmedConflictIds }),
      [{ ...change, bundles: modBundles(mod) }]);
  };
  const choose = (part, chosen) => run(confirmedConflictIds => window.api.arknightsUsePart({ ...partRequest(part, chosen), confirmedConflictIds }),
    partChanges(part, chosen));
  const dialogs = <>
    {impact.dialog}
    {question && <BundleQuestion {...question} action={t("common.actions.confirm")} />}
    {edit && <div className="amr-shade"><form className="amr-menu amr-form" onSubmit={async event => {
      event.preventDefault();
      if (await run(() => window.api.renameMod(edit.characterName, edit.modName, edit.title.trim()))) setEdit(null);
    }}>
      <strong>{label("rename")}</strong>
      <input autoFocus maxLength="160" value={edit.title} onChange={event => setEdit({ ...edit, title: event.target.value })} />
      <div><button type="button" onClick={() => setEdit(null)}>{t("common.actions.cancel")}</button>
        <button disabled={busy || !edit.title.trim()}>{t("common.actions.confirm")}</button></div>
    </form></div>}
    {error && <button className="amr-error" role="alert" onClick={() => setError("")}>{error}</button>}
  </>;
  return { busy, ask, run, toggle, choose, rename: mod => setEdit({ ...ownerOf(mod), title: modTitle(mod) }), dialogs };
}

function Switch({ mod, keys, checked = mod.enabled, title = modTitle(mod) }) {
  const { ops } = useLibrary();
  return <button role="switch" aria-label={title} aria-checked={!!checked} disabled={ops.busy}
    className="amr-toggle" onClick={() => ops.toggle(mod, !checked, keys)} />;
}

function Cover({ mod }) {
  const [url, setUrl] = React.useState(mod.previewUrl);
  const ref = React.useRef(null);
  React.useEffect(() => {
    if (mod.previewUrl) { setUrl(mod.previewUrl); return; }
    let active = true;
    const io = new IntersectionObserver(([entry]) => {
      if (!entry.isIntersecting) return;
      io.disconnect();
      window.api.arknightsPreviewPrioritize({ ...ownerOf(mod), compact: true }).then(result => {
        if (active && result?.url) setUrl(result.url);
      }).catch(() => {});
    }, { scrollMargin: "180px 0px" });
    io.observe(ref.current);
    return () => { active = false; io.disconnect(); };
  }, [mod.characterName, mod.modName, mod.name, mod.previewUrl]);
  return <span className="amr-cover" ref={ref}>{url ? <img src={url} decoding="async" alt="" /> : <Icon name="image" size={20} />}</span>;
}

function ModRow({ mod, scope }) {
  const { openMod, ops } = useLibrary();
  const [more, setMore] = React.useState(false);
  const groups = scope && modBundles(mod).filter(group => scope.has(group.bundle || group.key));
  return <div className="amr-row amr-paper">
    <button className="amr-grow" onClick={() => openMod(mod)} onContextMenu={e => { e.preventDefault(); setMore(true); }}>
      <Cover mod={mod} />
      <span className="amr-copy"><strong>{modTitle(mod)}</strong><small>{date(mod)}</small></span>
    </button>
    <Switch mod={mod} keys={groups?.length ? groups.map(g => g.key) : null} checked={groups?.length ? groups.some(g => g.enabled) : mod.enabled} />
    {more && <Menu onClose={() => setMore(false)}>
      <button onClick={() => openMod(mod)}>{label("open")}</button>
      <button onClick={() => ops.rename(mod)}>{label("rename")}</button>
      <button onClick={() => window.api.openModFolder(mod.characterName, ownerOf(mod).modName)}>{label("folder")}</button>
      <button className="danger" onClick={() => removeMod(mod, ops)}>{label("remove")}</button>
    </Menu>}
  </div>;
}

async function removeMod(mod, ops) {
  if (!await ops.ask(label("removeQuestion", { name: modTitle(mod) }))) return;
  return ops.run(() => window.api.deleteMod(mod.characterName, ownerOf(mod).modName));
}

function Versions({ part, scope, title }) {
  const { ops, openMod } = useLibrary();
  const quality = useQuality(scope.characterName);
  const comparison = useComparison(part, scope);
  const retained = React.useMemo(() => new Map(), []);
  const ids = part.versions.map(item => item.id).sort().join("\n");
  const cards = React.useMemo(() => partCards(part), [ids, part.key]);
  const filter = React.useMemo(() => scope.preview(part), [scope, part.key]);
  return <>
    <Header title={part.title} sub={[title, part.owner].filter(Boolean).join(" · ")} />
    <div className="amr-scroll amr-versions">
      {!scope.audio && <div className="ak-overlay-quality">
        {quality.operator && <QualitySwitch state={quality} />}
        <QualitySwitch state={quality} part={part} />
      </div>}
      {quality.error && <p role="alert" className="amr-warning">{quality.error}</p>}
      {part.picture && part.versions.length > 0 && <p className="amr-status">{label("albumSwitch")}</p>}
      {part.conflict && <p className="amr-warning">{t("arknights.parts.conflictHint", { count: part.active.length })}</p>}
      {cards.map(id => <PartCard key={id || ""} part={part} version={part.versions.find(v => v.id === id)}
        {...comparison} enhanced={quality.enabled(part.key)}
        retained={retained} filter={filter} scope={scope} busy={ops.busy} compact onOpenMod={openMod} onUse={chosen => ops.choose(part, chosen)} />)}
    </div>
  </>;
}

function PartRow({ part, scope, open }) {
  const lead = part.effective;
  return <button className="amr-row" data-part={part.key} onClick={() => open(part.rowId || part.key)}>
    <PartThumb source={lead ? modSource(lead.mod) : scope.original(part)} part={part.key} kind={part.kind} prefer={scope.prefer?.(part)} />
    <span className="amr-copy"><strong>{part.title}</strong>
      <small className={lead ? "amr-blue" : ""}>{partSummary(part)}</small>
    </span>
    {part.conflict && <em className="warning">{partsLabel("conflict")}</em>}
    {!!part.versions.length && <small>{t("arknights.parts.versions", { count: part.versions.length + 1 })}</small>}
    <Icon name="chevron-right" size={17} />
  </button>;
}

function Current({ model, scope, title, show }) {
  const [chosen, choose] = React.useState("");
  const [category, setCategory] = React.useState("");
  const sections = model.sections.filter(s => s.parts.length);
  const voice = scope.listing?.index?.items.some(item => item.kind === "audio" && !item.bundleObject);
  const section = category === "voice" ? null : sections.find(s => s.id === category) || sections[0];
  const part = section?.parts.find(p => (p.rowId || p.key) === chosen) || section?.parts[0];
  const lead = part?.effective;
  const source = part && (lead ? modSource(lead.mod) : scope.original(part));
  return <>
    <Header title={title} sub={gameLabel()} />
    <div className="amr-scroll">
      <Chips entries={[...sections.map(s => [s.id, s.title]), ...(voice ? [["voice", groupTitle("voice")]] : [])]}
        value={section?.id || category} onChange={setCategory} />
      {voice && category === "voice" && <div className="amr-paper amr-player">
        <ArknightsInlinePreview source={scope.original()} listing={scope.listing} title={title}
          includeItem={item => item.kind === "audio" && !item.bundleObject} cover={<p>{partsLabel("unreadable")}</p>} />
      </div>}
      {part && <div className="amr-paper amr-player">
        <Chips entries={section.parts.map(p => [p.rowId || p.key, p.title])} value={part.rowId || part.key} onChange={choose} />
        <ArknightsInlinePreview key={(part.rowId || part.key) + lead?.id} source={source} listing={lead ? undefined : scope.listing}
          title={part.title} cover={<p>{partsLabel("unreadable")}</p>} {...scope.preview(part)} />
        <button className="amr-row" onClick={() => show(part.rowId || part.key)}>{partSummary(part)}<Icon name="chevron-right" /></button>
      </div>}
    </div>
  </>;
}

function useOperator(name) {
  const { readOperator, view } = useLibrary();
  const [result, setResult] = React.useState(null);
  React.useEffect(() => {
    if (!name) return;
    let live = true;
    readOperator(name).then(value => { if (live) setResult(value); });
    return () => { live = false; };
  }, [name, readOperator]);
  const names = view.storyIndex?.names;
  return React.useMemo(() => result && names ? { ...result, mods: result.mods.map(mod => withResourceNames(mod, names)) } : result, [result, names]);
}

export function OperatorPage({ route }) {
  const { data, view } = useLibrary();
  const op = data.operators.find(item => item.name === route.id);
  const result = useOperator(route.id);
  const source = React.useMemo(() => ({ kind: "game", characterName: route.id, partsOnly: true }), [route.id]);
  const { index, error } = usePreview(source);
  const mods = React.useMemo(() => [...(result?.mods || []).map(mod => ({ ...mod, characterName: route.id })),
    ...portraitsElsewhere(view.storyIndex, route.id)], [result, route.id, view.storyIndex]);
  const model = React.useMemo(() => operatorParts({ index, mods, sections: result?.sections, characterName: route.id }), [index, mods, result, route.id]);
  const scope = React.useMemo(() => ({ characterName: route.id, original: () => source, listing: { index, error }, preview: part => ({ partKey: part.key }) }), [source, index, error, route.id]);
  return <Detail route={route} model={model} scope={scope} mods={mods} op={op} title={op?.title || route.id} loading={!result || (!index && !error)} error={result?.error || error} />;
}

// An album has one PC switch but many browsable pictures. Keep the two
// identities separate: only the bundle key ever goes to use-part.
function storyRows(story, index, conflicts) {
  const model = storyParts({ story, index, operators: new Map(Object.entries(index.operators)), conflicts });
  const groups = new Map(["cg", "background", "story"].map(kind => [kind, []]));
  for (const part of model.parts) {
    const images = Object.entries(index.albums?.[part.key] || {}).filter(([, ids]) => ids.includes(story.id));
    if (!images.length) { groups.get(part.kind).push(part); continue; }
    for (const [picture] of images) {
      const kind = picture.startsWith("bg_") ? "background" : part.kind;
      const title = picture.replace(/^avg_(\d+)_(\d+)/, "CG $1-$2").replace(/^avg_ep(\d+)/, "CG $1");
      const versions = part.versions.filter(v => !v.group.pictures || v.group.pictures.includes(picture));
      const row = { ...part, kind, picture, title, versions, note: "", rowId: part.key + "/" + picture, owner: groupTitle(kind) };
      settle(row);
      groups.get(kind).push(row);
    }
  }
  const sections = [...groups].filter(([, parts]) => parts.length).map(([id, parts]) => ({ id, title: groupTitle(id), parts }));
  return { ...model, sections, parts: sections.flatMap(s => s.parts) };
}

export function StoryPage({ route }) {
  const { data, view } = useLibrary();
  const index = view.storyIndex;
  const story = data.story.find(item => item.id === route.id);
  const model = React.useMemo(() => story && storyRows(story, index, view.conflicts),
    [story, index, view.conflicts]);
  const scope = React.useMemo(() => ({
    original: part => ({ kind: "bundle", bundle: part.key }),
    prefer: part => part.picture ? { id: part.picture, test: item => textureName(item.name) === part.picture } : storyPicture(index, story, part),
    preview: part => {
      const album = previewFilter([part.key]);
      if (part.picture) return { includeItem: item => textureName(item.name) === part.picture && album(item) };
      return { includeItem: previewFilter([part.key], route.id, index.albums),
        fullAlbum: index.albums?.[part.key] && route.id !== "unassigned" ? album : null };
    },
  }), [story, index, route.id]);
  return story ? <Detail route={route} model={model} scope={scope} mods={story.mods} title={story.title} /> : <Missing />;
}

function Detail({ route, title, op, mods, model, scope, loading, error }) {
  const { ops, parts, setParts, go, pop, toggleFavorite } = useLibrary();
  const [filter, setFilter] = React.useState("all");
  const selected = model.parts.find(p => (p.rowId || p.key) === route.part);
  const show = part => go({ ...route, part, fromGame: route.part === "game" });
  const restore = async section => {
    if (!await ops.ask(label("resetQuestion", { name: section.title }))) return;
    const changes = new Map();
    for (const part of section.parts) for (const version of part.active) {
      if (!changes.has(version.id)) changes.set(version.id, { mod: version.mod, keys: [] });
      changes.get(version.id).keys.push(version.group.key);
    }
    for (const { mod, keys } of changes.values()) if (!await ops.toggle(mod, false, [...new Set(keys)])) break;
  };
  const hide = async () => {
    if (!await ops.ask(label("hideQuestion", { name: title }))) return;
    if (await ops.run(() => window.api.setCharacterHidden(op.name, true, "arknights"))) pop();
  };
  const kind = mod => op ? mod.elsewhere ? "story" : contentGroups(mod)[0] :
    mod.subjects.some(s => s.category === "cg") ? "cg" : "story";
  const kinds = new Set(parts ? model.parts.map(groupOf) : mods.map(kind));
  const groups = parts ? model.sections.map(section => ({ ...section, kind: groupOf(section.parts[0]) })) :
    [...Map.groupBy(mods, kind)].map(([id, rows]) => ({ id, title: groupTitle(id), kind: id, mods: rows }));
  const key = kinds.has(filter) || (filter === "conflict" && model.conflicts) ? filter : "all";
  const whole = parts ? model.whole : [];
  const renderMod = mod => <ModRow key={idOf(mod)} mod={mod} scope={op ? null : new Set(mod.subjects.map(s => s.key))} />;
  return <>
    <div className="amr-page" hidden={!!selected || route.part === "game"}>
      <Header title={title} sub={!op && label("count", { count: mods.length })} actions={op && <>
        <Action icon="eye-off" title={label("hide")} onClick={hide} />
        <Action icon="heart" title={label("favorite")} active={op.favorite} onClick={() => toggleFavorite(op.name)} />
      </>}>
        <Chips entries={["all", ...kinds, ...(parts && model.conflicts ? ["conflict"] : [])].map(id =>
          [id, id === "conflict" ? label("conflict") : groupTitle(id)])} value={key} onChange={setFilter}>
          <button className="amr-mode" onClick={() => { setParts(!parts); setFilter("all"); }}>⇄ {parts ? t("arknights.views.parts") : label("whole")}</button>
        </Chips>
      </Header>
      <div className="amr-scroll" key={key + parts}>
        {op && <div className="amr-row amr-paper amr-bio">
          <Portrait op={op} /><span className="amr-copy"><strong>{op.en || op.name}</strong><small>
            {op.rarity && <em className="warning">{"★".repeat(op.rarity)}</em>}
            {op.profession && <em>{label(op.profession)}</em>}<em>{label("count", { count: mods.length })}</em>
          </small></span>
        </div>}
        <button className="amr-row amr-paper" onClick={() => show("game")} disabled={!model.parts.length}>
          <span className="amr-copy"><strong>{gameLabel()}</strong><small>{label(op ? "gameOperator" : "gameStory")}</small></span>
          <Icon name="chevron-right" size={20} />
        </button>
        {error && <p className="amr-warning">{error}</p>}
        {loading && !groups.length && !whole.length && <p className="amr-status">{t("common.status.loading")}</p>}
        {groups.map(section => {
          if (key !== "all" && key !== "conflict" && key !== section.kind) return null;
          const rows = key === "conflict" ? section.parts.filter(p => p.conflict) : section.parts;
          if (!rows?.length && !section.mods) return null;
          return <section key={section.id}>
            <h2>{section.title}{section.mods && " (" + section.mods.length + ")"}
              {rows && <button disabled={ops.busy || !rows.some(p => p.active.length)} onClick={() => restore({ ...section, parts: rows })}>{label("useGame")}</button>}
            </h2>
            {rows ? <div className="amr-paper">{rows.map(part => <PartRow key={part.rowId || part.key} part={part} scope={scope} open={show} />)}</div> :
              section.mods.map(renderMod)}
          </section>;
        })}
        {key === "all" && whole.length > 0 && <><h2>{partsLabel("wholeMods")}</h2>{whole.map(renderMod)}</>}
      </div>
    </div>
    {selected && <Versions key={selected.rowId || selected.key} part={selected} title={title} scope={scope} />}
    {(route.part === "game" || route.fromGame) && <div className="amr-page" hidden={route.fromGame}>
      <Current model={model} scope={scope} title={title} show={show} />
    </div>}
  </>;
}

function Missing() {
  return <><Header title={label("empty")} /><p className="amr-empty">{t("characters.search.noMatches")}</p></>;
}

export function SubjectPage({ route }) {
  const { data, view } = useLibrary();
  const item = data[route.category].find(i => i.id === route.id);
  if (!item) return <Missing />;
  const { mods } = itemGroup(item);
  const model = bundleParts({ bundles: [item.key], mods, title: item.title, kind: item.kind, conflicts: view.conflicts, names: view.storyIndex?.names });
  const lead = model.parts[0].effective;
  const source = lead || item.key.startsWith("?") ? modSource(lead?.mod || mods[0]) : { kind: "bundle", bundle: item.key };
  return <>
    <Header title={item.title} sub={categoryName(item.kind)} />
    <div className="amr-scroll">
      <div className="amr-row amr-paper"><FileCover item={item} view={view} /><span className="amr-copy">
        <strong title={item.key}>{item.title}</strong><small>{itemSectionName(item.section)}</small></span></div>
      {view.storyIndex?.names?.members?.[item.key]?.length > 1 && <details className="amr-paper amr-row">
        <summary>{t("arknights.categories.sharedMembers")}</summary>{view.storyIndex.names.members[item.key].join("、")}
      </details>}
      <h2>{gameLabel()}</h2>
      <div className="amr-paper amr-player">
        <ArknightsInlinePreview key={JSON.stringify(source)} source={source} title={item.title}
          includeItem={previewFilter([item.key])} cover={<p>{partsLabel("unreadable")}</p>} />
      </div>
      <h2>{label("count", { count: mods.length })}</h2>
      {mods.map(mod => <ModRow key={idOf(mod)} mod={mod} scope={new Set([item.key])} />)}
    </div>
  </>;
}

export function ModPage({ route }) {
  const { view, data, ops, pop, openOperator, push } = useLibrary();
  const [gallery, setGallery] = React.useState(null);
  const [page, setPage] = React.useState(0);
  const operator = data.operators.find(op => op.name === route.characterName);
  const group = useOperator(operator && route.characterName);
  const indexed = view.mods?.find(m => idOf(m) === route.id);
  const live = group?.mods?.find(m => m.name === route.modName);
  const mod = live ? { ...live, characterName: route.characterName } : indexed || route.mod;
  const title = modTitle(mod);
  const source = modSource(mod);
  const parts = resourceParts(modBundles(mod), group?.sections || [], mod.conflicts);
  const links = storyRelations(view.storyIndex, mod.characterName, { ...mod, name: source.modName });
  const openGallery = async () => {
    if (gallery) return setGallery(null);
    const result = await window.api.getModDetails(mod.characterName, source.modName, false, "arknights");
    if (result.success) { setGallery(result.previewImages); setPage(Math.max(0, result.previewImages.findIndex(img => img.id === result.previewImageId))); }
  };
  return <>
    <Header title={title} sub={mod.characterName} actions={<>
      <Action icon="image" title={label("preview")} onClick={openGallery} />
      <Action icon="edit" title={label("rename")} onClick={() => ops.rename(mod)} />
      <Action icon="trash" danger title={label("remove")} onClick={async () => { if (await removeMod(mod, ops)) pop(); }} />
    </>} />
    <div className="amr-scroll">
      <div className="amr-paper amr-player">
        {gallery ? gallery.length ? <>
          <img className="amr-art" src={gallery[page].url} alt="" decoding="async" />
          <div className="amr-gallery">
            <Action icon="chevron-left" title={t("arknights.preview.previousImage")} disabled={!page} onClick={() => setPage(page - 1)} />
            {page + 1} / {gallery.length}
            <Action icon="star" title={label("selected")} onClick={async () => {
              if (await ops.run(() => window.api.selectModPreview(mod.characterName, source.modName, gallery[page].id, "arknights"))) setGallery(null);
            }} />
            <Action icon="chevron-right" title={t("arknights.preview.nextImage")} disabled={page === gallery.length - 1} onClick={() => setPage(page + 1)} />
          </div>
        </> : <p>{partsLabel("nothing")}</p> :
          <ArknightsInlinePreview source={source} title={title} cover={<Cover mod={mod} />} />}
      </div>
      <div className="amr-row amr-paper"><strong>{label("enable")}</strong>
        {mod.enabled && <em className="on">{label("on")}</em>}<Switch mod={mod} /></div>
      {!!parts.length && <><h2>{label("parts")}</h2><div className="amr-paper">
        {parts.map(part => {
          const name = [part.group, part.name || bundleName(part.key)].filter(Boolean).join(" · ");
          return <div className="amr-row" key={part.key}>
            <PartThumb source={source} part={part.key} kind={part.kind} still={!part.key.startsWith("audio/")} />
            <span className="amr-copy"><strong>{name}</strong><small className={part.enabled ? "amr-blue" : ""}>
              {part.enabled ? partsLabel("inUse") : label("allOff")}</small></span>
            <Switch mod={mod} checked={part.enabled} keys={[part.key]} title={name} />
          </div>;
        })}
      </div></>}
      {operator && <><h2>{label("owner")}</h2><button className="amr-row amr-paper" onClick={() => openOperator(operator.name)}>
        <Portrait op={operator} />{operator.name}<Icon name="chevron-right" size={17} /></button></>}
      {!!links.stories.length && <><h2>{label("related")}</h2>{links.stories.map(story =>
        <button key={story.id} className="amr-row amr-paper" onClick={() => push({ type: "story", id: story.id })}>{story.title}<Icon name="chevron-right" /></button>)}</>}
      <h2>{label("info")}</h2>
      <button className="amr-row amr-paper" onClick={() => window.api.openModFolder(mod.characterName, source.modName)}>{label("folder")}<Icon name="folder" /></button>
      <button className="amr-row amr-paper" onClick={() => window.overlayApi.openManagerView(mod.characterName, source.modName)}>{label("showManager")}<Icon name="external" /></button>
    </div>
  </>;
}
