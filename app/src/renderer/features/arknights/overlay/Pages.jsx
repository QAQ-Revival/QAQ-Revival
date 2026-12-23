import React from "react";
import { t } from "../../../../shared/i18n/index.mjs";
import { Icon } from "../../../components/Icon.jsx";
import { itemGroup, itemSectionName } from "../../characters/model/arknightsItems.js";
import { ArknightsInlinePreview, usePreview } from "../ArknightsModPreview.jsx";
import { PartCard, PartThumb } from "../ArknightsParts.jsx";
import { QualitySwitch, useQuality, useComparison } from "../ArknightsQuality.jsx";
import { useVersionMenu } from "../ArknightsVersionMenu.jsx";
import { withResourceNames } from "../listed.js";
import { BundleQuestion, useStoryImpact, useVersionSwitch } from "../ArknightsStoryRelations.jsx";
import { portraitsElsewhere } from "../storyRelations.js";
import { bundleParts, operatorParts, partCards, partChanges, partRequest, partSummary, storyParts } from "../parts.js";
import { Action, Chips, Header, Portrait, categoryName, label, ownerOf, useLibrary } from "./Library.jsx";

const partsLabel = id => t("arknights.parts." + id);
const gameLabel = () => t("arknights.views.game");
const modSource = mod => ({ kind: "mod", ...ownerOf(mod) });
const groupOf = part => ["story", "cg", "background", "voice", "other"].includes(part.kind) ? part.kind :
  /^char_\d+_[a-z0-9]+$/.test(part.skin) ? "original" : "skins";
const groupTitle = id => ["original", "skins", "all"].includes(id) ? label(id) :
  ["story", "cg", "background"].includes(id) ? partsLabel("sections." + id) : t("arknights.library.types." + id);

export function useOperations(refresh, index) {
  const [busy, setBusy] = React.useState(false);
  const [error, setError] = React.useState("");
  const [question, setQuestion] = React.useState(null);
  const impact = useStoryImpact(index);
  const switching = useVersionSwitch();
  function ask(title, items = []) {
    return new Promise(resolve => setQuestion({ title, items, onAnswer: ok => { setQuestion(null); resolve(ok); } }));
  }
  async function run(work, changes = []) {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      if (changes.length && !(await impact.confirm(changes))) return;
      const result = await work();
      if (result?.cancelled) return;
      if (!result?.success) throw Error(result?.error || t("mods.errors.read"));
      if (result.reloadError) setError(t("arknights.reloadToggleFailed", { error: result.reloadError }));
      refresh();
      return true;
    } catch (e) { setError(e.message); refresh(); }
    finally { setBusy(false); }
  }
  const choose = (part, chosen) => run(() => switching.run(window.api.arknightsUsePart, partRequest(part, chosen)), partChanges(part, chosen));
  // Every listed part goes back to the game in one step.
  const release = parts => run(() => window.api.arknightsUseVersions({
    release: parts.flatMap(part => part.versions.filter(v => v.enabled).map(v => v.owner))
  }), parts.flatMap(part => partChanges(part, null)));
  const dialogs = <>
    {impact.dialog}
    {switching.dialog}
    {question && <BundleQuestion {...question} action={t("common.actions.confirm")} />}
    {error && <button className="amr-error" role="alert" onClick={() => setError("")}>{error}</button>}
  </>;
  return { busy, ask, run, choose, release, dialogs, fail: setError };
}

function CurrentPreview({ part, scope }) {
  const revisions = part.versions.filter(version => version.enabled).map(version => version.id);
  return <ArknightsInlinePreview key={JSON.stringify([part.key, ...revisions])}
    source={{ ...scope.original(part), effective: true }} eager={false}
    title={part.title} cover={<p>{partsLabel("unreadable")}</p>} {...scope.preview(part)} />;
}

function Versions({ part, scope, title, members }) {
  const { ops, refresh } = useLibrary();
  const [showCurrent, setShowCurrent] = React.useState(false);
  const menu = useVersionMenu({ notify: ({ type, message }) => { if (type === "error") ops.fail(message); }, onChanged: refresh });
  const quality = useQuality(scope.characterName);
  const comparison = useComparison(part, scope);
  const retained = React.useMemo(() => new Map(), []);
  const ids = part.versions.map(item => item.id).sort().join("\n");
  const cards = React.useMemo(() => partCards(part), [ids, part.key]);
  const filter = React.useMemo(() => scope.preview(part), [scope, part.key]);
  return <>
    {menu.element}
    <Header title={part.title} sub={[title, part.owner].filter(Boolean).join(" · ")} />
    <div className="amr-scroll amr-versions">
      {!scope.audio && !part.blocked && <div className="ak-overlay-quality">
        {quality.operator && <QualitySwitch state={quality} />}
        <QualitySwitch state={quality} part={part} />
      </div>}
      {members?.length > 1 && <details className="amr-paper amr-row">
        <summary>{t("arknights.categories.sharedMembers")}</summary>{members.join("、")}
      </details>}
      {!part.blocked && part.versions.filter(version => version.enabled).length > 1 &&
        <details className="amr-paper amr-player" open={showCurrent} onToggle={event => setShowCurrent(event.currentTarget.open)}>
          <summary>{gameLabel()}</summary>
          {showCurrent && <CurrentPreview part={part} scope={scope} />}
        </details>}
      {quality.error && <p role="alert" className="amr-warning">{quality.error}</p>}
      {cards.map(id => <PartCard key={id || ""} part={part} version={part.versions.find(v => v.id === id)}
        {...comparison} enhanced={quality.enabled(part.key)}
        retained={retained} filter={filter} scope={scope} busy={ops.busy} menu={menu} onUse={chosen => ops.choose(part, chosen)} />)}
    </div>
  </>;
}

function PartRow({ part, scope, open }) {
  const lead = part.effective;
  return <button className="amr-row" data-part={part.key} onClick={() => open(part.key)}>
    <PartThumb source={lead ? modSource(lead.owner) : part.blocked ? modSource(part.versions[0].owner) : scope.original(part)} part={part.key} kind={part.kind} still={!scope.audio && !part.blocked} />
    <span className="amr-copy"><strong>{part.title}</strong>
      <small className={lead ? "amr-blue" : ""}>{partSummary(part)}</small>
    </span>
    {!!part.versions.length && <small>{t("arknights.parts.versions", { count: part.versions.length })}</small>}
    <Icon name="chevron-right" size={17} />
  </button>;
}

function Current({ model, scope, title, show }) {
  const [chosen, choose] = React.useState("");
  const [category, setCategory] = React.useState("");
  const sections = model.sections.map(s => ({ ...s, parts: s.parts.filter(part => !part.blocked) })).filter(s => s.parts.length);
  const voice = scope.listing?.index?.items.some(item => item.kind === "audio" && !item.bundleObject);
  const section = category === "voice" ? null : sections.find(s => s.id === category) || sections[0];
  const part = section?.parts.find(p => p.key === chosen) || section?.parts[0];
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
        <Chips entries={section.parts.map(p => [p.key, p.title])} value={part.key} onChange={choose} />
        <CurrentPreview part={part} scope={scope} />
        <button className="amr-row" onClick={() => show(part.key)}>{partSummary(part)}<Icon name="chevron-right" /></button>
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
  const originalParts = op?.originalParts;
  const loading = !result || (!index && !error && !originalParts?.length);
  const model = React.useMemo(() => operatorParts({ index, originalParts, mods: loading ? [] : mods, sections: result?.sections, characterName: route.id }),
    [index, originalParts, loading, mods, result, route.id]);
  const scope = React.useMemo(() => ({ characterName: route.id, original: () => source, listing: { index, error }, preview: part => ({ partKey: part.key }) }), [source, index, error, route.id]);
  return <Detail route={route} model={model} scope={scope} count={mods.length} op={op} title={op?.title || route.id} loading={loading} error={result?.error || error} />;
}

export function StoryPage({ route }) {
  const { data, view } = useLibrary();
  const index = view.storyIndex;
  const story = data.story.find(item => item.id === route.id);
  const model = React.useMemo(() => story && storyParts({ story, index, operators: new Map(Object.entries(index.operators)) }), [story, index]);
  const scope = React.useMemo(() => ({ original: part => ({ kind: "bundle", bundle: part.bundle }), preview: part => ({ partKey: part.key }) }), []);
  return story ? <Detail route={route} model={model} scope={scope} count={story.mods.length} title={story.title} /> : <Missing />;
}

function Detail({ route, title, op, count, model, scope, loading, error }) {
  const { ops, go, pop, toggleFavorite } = useLibrary();
  const [filter, setFilter] = React.useState("all");
  const selected = model.parts.find(p => p.key === route.part);
  const show = part => go({ ...route, part, fromGame: route.part === "game" });
  const restore = async section => {
    if (await ops.ask(label("resetQuestion", { name: section.title }))) await ops.release(section.parts.filter(part => part.effective));
  };
  const hide = async () => {
    if (!await ops.ask(label("hideQuestion", { name: title }))) return;
    if (await ops.run(() => window.api.setCharacterHidden(op.name, true, "arknights"))) pop();
  };
  const kinds = new Set(model.parts.map(groupOf));
  const key = kinds.has(filter) ? filter : "all";
  return <>
    <div className="amr-page" hidden={!!selected || route.part === "game"}>
      <Header title={title} sub={!op && label("count", { count })} actions={op && <>
        <Action icon="eye-off" title={label("hide")} onClick={hide} />
        <Action icon="heart" title={label("favorite")} active={op.favorite} onClick={() => toggleFavorite(op.name)} />
      </>}>
        <Chips entries={["all", ...kinds].map(id => [id, groupTitle(id)])} value={key} onChange={setFilter} />
      </Header>
      <div className="amr-scroll" key={key}>
        {op && <div className="amr-row amr-paper amr-bio">
          <Portrait op={op} /><span className="amr-copy"><strong>{op.en || op.name}</strong><small>
            {op.rarity && <em className="warning">{"★".repeat(op.rarity)}</em>}
            {op.profession && <em>{label(op.profession)}</em>}<em>{label("count", { count })}</em>
          </small></span>
        </div>}
        <button className="amr-row amr-paper" onClick={() => show("game")} disabled={!model.parts.length}>
          <span className="amr-copy"><strong>{gameLabel()}</strong><small>{label(op ? "gameOperator" : "gameStory")}</small></span>
          <Icon name="chevron-right" size={20} />
        </button>
        {error && <p className="amr-warning">{error}</p>}
        {loading && !model.parts.length && <p className="amr-status">{t("common.status.loading")}</p>}
        {model.sections.filter(section => section.parts.length && (key === "all" || key === groupOf(section.parts[0]))).map(section => <section key={section.id}>
          <h2>{section.title}
            <button disabled={ops.busy || !section.parts.some(part => part.effective)} onClick={() => restore(section)}
              title={label("useGame")} aria-label={label("useGame")}><Icon name="restore" size={18} /></button>
          </h2>
          <div className="amr-paper">{section.parts.map(part => <PartRow key={part.key} part={part} scope={scope} open={show} />)}</div>
        </section>)}
      </div>
    </div>
    {selected && <Versions key={selected.key} part={selected} title={title} scope={scope} />}
    {(route.part === "game" || route.fromGame) && <div className="amr-page" hidden={route.fromGame}>
      <Current model={model} scope={scope} title={title} show={show} />
    </div>}
  </>;
}

function Missing() {
  return <><Header title={label("empty")} /><p className="amr-empty">{t("characters.search.noMatches")}</p></>;
}

// One thing of the game, such as a name card: it is one part, so its page is the list of versions.
export function SubjectPage({ route }) {
  const { data, view } = useLibrary();
  const item = data[route.category].find(i => i.id === route.id);
  const names = view.storyIndex?.names;
  const model = React.useMemo(() => item && bundleParts({ bundles: [item.key], mods: itemGroup(item).mods, title: categoryName(item.kind), kind: item.kind, names }), [item, names]);
  const scope = React.useMemo(() => ({ original: part => ({ kind: "bundle", bundle: part.key }), preview: part => ({ partKey: part.key }), audio: item?.kind === "audio" }), [item?.kind]);
  if (!item) return <Missing />;
  const [part] = model.parts;
  return <Versions key={part.key} part={{ ...part, title: item.title, owner: itemSectionName(item.section) }}
    title={categoryName(item.kind)} scope={scope} members={names?.members?.[item.key]} />;
}
