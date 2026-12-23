import React from "react";
import { createPortal } from "react-dom";
import { t } from "../../../shared/i18n/index.mjs";
import { Icon } from "../../components/Icon.jsx";
import { affectedStories, storyRelations } from "./storyRelations.js";

export const ArknightsStoryContext = React.createContext(null);
const limit = 3;

export function ArknightsStoryRelations({ mod, characterName }) {
  const index = React.useContext(ArknightsStoryContext);
  const [expanded, setExpanded] = React.useState(false);
  const links = React.useMemo(() => index && storyRelations(index, characterName, mod), [index, characterName, mod]);
  if (!links || (!links.stories.length && !links.operators.length)) return null;
  const { stories, operators } = links;
  const folded = stories.length > limit && !expanded;
  return <section className="ak-story-relations">
    {!!operators.length && <div className="ak-story-operators">
      <span>{t("arknights.storyRelations.operators")}</span>
      {operators.map(id => <button type="button" key={id} className="chip" data-ak-operator={id}
        onClick={() => index.openOperator(id)}>{index.operators[id]}<Icon name="chevron-right" size={12} /></button>)}
    </div>}
    {!!stories.length && <>
      <div className="mod-detail-section-head">{t("arknights.storyRelations.title", { count: stories.length })}</div>
      <div className={`ak-story-links${folded ? " is-folded" : ""}`}>
        {(folded ? stories.slice(0, limit) : stories).map(story => (
          <button type="button" key={story.id} data-ak-story-link={story.id} onClick={() => index.open(story.id)}>
            <span>{story.title}</span><Icon name="chevron-right" size={14} />
          </button>
        ))}
      </div>
      {stories.length > limit && <button type="button" className="link-btn ak-story-expand"
        aria-expanded={expanded} onClick={() => setExpanded(value => !value)}>
        {expanded ? t("arknights.storyRelations.collapse") : t("arknights.storyRelations.expand", { count: stories.length })}
        <Icon name={expanded ? "chevron-up" : "chevron-down"} size={14} />
      </button>}
    </>}
  </section>;
}

// The resource picker can already be a modal dialog. Use the same top layer
// for confirmation so Escape dismisses only the question in front.
export function BundleQuestion({ title, description, items, action, onAnswer }) {
  const ref = React.useRef(null);
  React.useLayoutEffect(() => {
    const node = ref.current;
    node.showModal();
    return () => node.close();
  }, []);
  return createPortal(<dialog ref={ref} className={`modal-content ak-bundle-question${description ? " ak-story-impact" : ""}`} aria-label={title}
    onKeyDown={event => event.stopPropagation()}
    onCancel={event => { event.preventDefault(); onAnswer(false); }}
    onClick={event => event.stopPropagation()}>
    <h2 className="dialog-title">{title}</h2>
    {description && <p className="dialog-desc">{description}</p>}
    {items.length > 0 && <ul className="dialog-body">{items.map((item, i) => <li key={i}>{item}</li>)}</ul>}
    <div className="dialog-actions">
      <button type="button" className="btn" onClick={() => onAnswer(false)}>{t("common.actions.cancel")}</button>
      <button type="button" className="btn btn-primary" onClick={() => onAnswer(true)}>{action}</button>
    </div>
  </dialog>, document.body);
}

// The main process resolves the targets on disk. Only the same plan can be
// applied when the user accepts the dialog, even if a second window is open.
export function useVersionSwitch() {
  const [question, setQuestion] = React.useState(null);
  const answer = React.useRef(null);
  React.useEffect(() => () => answer.current?.(false), []);
  async function run(send, request) {
    const result = await send(request);
    if (!result?.approval || !result.conflicts?.length) return result;
    const accepted = await new Promise(resolve => {
      answer.current = resolve;
      setQuestion(result.conflicts);
    });
    if (!accepted) return { cancelled: true };
    return send({ ...request, approval: result.approval });
  }
  const dialog = question && <BundleQuestion title={t("arknights.parts.conflictTitle")}
    description={t("arknights.parts.conflictHint")}
    items={question.map(({ characterName, modName, enabled }) =>
      t(enabled ? "arknights.parts.willDisable" : "arknights.parts.willSkip", { name: characterName + " · " + modName }))}
    action={t("arknights.parts.confirmSwitch")}
    onAnswer={ok => { answer.current?.(ok); answer.current = null; setQuestion(null); }} />;
  return { run, dialog };
}

// Ask once before issuing any IPC in an operation, including a multi-Mod batch.
export function useStoryImpact(storyIndex) {
  const context = React.useContext(ArknightsStoryContext);
  const index = storyIndex || context;
  const [pending, setPending] = React.useState(null);
  const answer = React.useRef(null);
  React.useEffect(() => () => answer.current?.(false), []);
  function finish(ok) {
    answer.current?.(ok);
    answer.current = null;
    setPending(null);
  }
  function confirm(changes) {
    if (!index || !changes.length) return true;
    if (answer.current) return false;
    if (index.ready === false && changes.every(({ keys, bundles, mod }) => {
      const paths = keys || (bundles || mod?.arknightsScope?.bundles)?.map(unit => unit.bundle || unit.key);
      return paths && !paths.some(path => path.startsWith("avg/"));
    })) return true;
    const stories = index.ready === false ? null : affectedStories(index, changes);
    if (stories?.length === 0) return true;
    return new Promise(resolve => {
      answer.current = resolve;
      setPending({ changes, stories });
    });
  }
  React.useEffect(() => {
    if (!pending || pending.stories || !index?.ready) return;
    const stories = affectedStories(index, pending.changes);
    if (stories.length) setPending({ ...pending, stories });
    else finish(true);
  }, [index, pending]);
  const stories = pending?.stories;
  const mixed = pending?.changes.some(change => change.enable !== pending.changes[0].enable);
  const dialog = stories && <BundleQuestion
    title={t("arknights.storyRelations.shared", { count: stories.length })}
    description={t("arknights.storyRelations.impact")}
    items={stories.map(story => story.title)}
    action={t(mixed ? "common.actions.confirm" : pending.changes[0].enable ? "common.actions.enable" : "common.actions.disable")}
    onAnswer={finish} />;
  return { confirm, dialog };
}
