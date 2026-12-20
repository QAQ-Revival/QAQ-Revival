import { t } from "../../../shared/i18n/index.mjs";
import React from "react";
import { horizontalStrip } from "../../lib/horizontalStrip.js";
import { Icon } from "../../components/Icon.jsx";
import { Image } from "./ModPostDialog.jsx";

const ADULT_KEY = "qaqr.gamebananaAdult";
const ADULT_MODES = ["hide", "blur", "show"];
// The most cautious setting is the default and the fallback for anything unreadable.
function readAdultMode() {
  try {
    const saved = localStorage.getItem(ADULT_KEY);
    return ADULT_MODES.includes(saved) ? saved : "hide";
  } catch {
    return "hide";
  }
}
function useAdultMode() {
  const [mode, setMode] = React.useState(readAdultMode);
  const update = React.useCallback((value) => {
    const next = ADULT_MODES.includes(value) ? value : "hide";
    setMode(next);
    try {
      localStorage.setItem(ADULT_KEY, next);
    } catch {
      /* Keep the session choice. */
    }
  }, []);
  return [mode, update];
}
function sortOptions(searching) {
  return searching
    ? [
        ["", t("downloads.gamebanana.orderBestMatch")],
        ["popularity", t("downloads.gamebanana.orderPopularity")],
        ["date", t("downloads.gamebanana.orderDate")],
        ["udate", t("downloads.gamebanana.orderUpdated")],
      ]
    : [
        ["", t("downloads.gamebanana.sortNewAndUpdated")],
        ["Generic_Newest", t("downloads.gamebanana.sortNewest")],
        ["Generic_LatestUpdated", t("downloads.gamebanana.sortLatestUpdated")],
        ["Generic_MostLiked", t("downloads.gamebanana.sortMostLiked")],
        ["Generic_MostViewed", t("downloads.gamebanana.sortMostViewed")],
        ["Generic_MostDownloaded", t("downloads.gamebanana.sortMostDownloaded")],
        ["Generic_MostCommented", t("downloads.gamebanana.sortMostCommented")],
        ["Generic_LatestComment", t("downloads.gamebanana.sortLatestComment")],
        ["Generic_Alphabetically", t("downloads.gamebanana.sortAlphabetically")],
        ["Generic_ReverseAlphabetically", t("downloads.gamebanana.sortReverseAlphabetically")],
        ["Generic_Oldest", t("downloads.gamebanana.sortOldest")],
      ];
}
function GameBananaControls({ searching, sort, onSort, adult, onAdult }) {
  return (
    <React.Fragment>
      <select
        className="select"
        aria-label={t("downloads.gamebanana.sort")}
        title={t("downloads.gamebanana.sort")}
        value={sort}
        onChange={(event) => onSort(event.target.value)}
      >
        {sortOptions(searching).map(([value, label]) => (
          <option key={value} value={value}>
            {label}
          </option>
        ))}
      </select>
      <select
        className="select"
        aria-label={t("downloads.gamebanana.adult")}
        title={t("downloads.gamebanana.adult")}
        value={adult}
        onChange={(event) => onAdult(event.target.value)}
      >
        <option value="hide">{t("downloads.gamebanana.adultHide")}</option>
        <option value="blur">{t("downloads.gamebanana.adultBlur")}</option>
        <option value="show">{t("downloads.gamebanana.adultShow")}</option>
      </select>
    </React.Fragment>
  );
}
function treeOptions(nodes, depth = 0) {
  return nodes.flatMap((node) => [
    [node.id, `${"\u3000".repeat(depth)}${t("downloads.gamebanana.categoryCount", { name: node.name, count: node.count })}`],
    ...treeOptions(node.children || [], depth + 1),
  ]);
}
// Category tree as a select, plus the character branch as avatar chips using the manager's own covers.
function CategoryFilter({ gameId, value, onChange }) {
  const [data, setData] = React.useState(null);
  React.useEffect(() => {
    let cancelled = false;
    setData(null);
    window.api
      .modSiteCategories({ source: "gamebanana", gameId })
      .then((result) => {
        if (!cancelled && result?.success) setData(result);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [gameId]);
  if (!data?.tree?.length) return null;
  const characters = data.characters;
  return (
    <div className="gb-filter">
      <select
        className="select"
        aria-label={t("downloads.gamebanana.category")}
        value={String(value || "")}
        onChange={(event) => onChange(Number(event.target.value) || 0)}
      >
        <option value="">{t("downloads.gamebanana.allCategories")}</option>
        {treeOptions(data.tree).map(([id, label]) => (
          <option key={id} value={String(id)}>
            {label}
          </option>
        ))}
      </select>
      {!!characters?.items?.length && (
        <div
          className="gb-character-strip"
          ref={horizontalStrip}
          role="group"
          aria-label={t("downloads.gamebanana.characters")}
        >
          <button
            type="button"
            className="gb-character"
            aria-pressed={value === characters.id}
            title={characters.name}
            onClick={() => onChange(value === characters.id ? 0 : characters.id)}
          >
            <span className="gb-character-avatar">
              <Icon name="users" size={16} />
            </span>
            <span className="gb-character-name">{t("downloads.gamebanana.allCharacters")}</span>
          </button>
          {characters.items.map((item) => (
            <button
              type="button"
              key={item.id}
              className="gb-character"
              aria-pressed={value === item.id}
              title={
                item.character && item.character.name !== item.name
                  ? `${item.character.name} · ${item.name} (${item.count})`
                  : `${item.name} (${item.count})`
              }
              onClick={() => onChange(value === item.id ? 0 : item.id)}
            >
              <span className="gb-character-avatar">
                {item.character?.avatar ? (
                  <img src={item.character.avatar} alt="" loading="lazy" />
                ) : (
                  <Image src={item.icon} alt="" mediaSource="gamebanana" gameId={gameId} />
                )}
              </span>
              <span className="gb-character-name">{item.character?.name || item.name}</span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
function ScanBadge({ scan }) {
  if (!scan) return null;
  const [tone, label] =
    scan.status === "clean"
      ? ["badge-success", t("downloads.gamebanana.scanClean")]
      : scan.status === "pending"
        ? ["badge-warning", t("downloads.gamebanana.scanPending")]
        : ["badge-danger", t("downloads.gamebanana.scanFlagged", { result: scan.result })];
  return (
    <span className={`badge ${tone} gb-scan`} title={scan.detail || label} data-scan={scan.status}>
      <Icon name="shield" size={12} />
      {label}
    </span>
  );
}
function shortDate(value) {
  return value ? new Date(value).toLocaleDateString("zh-CN") : "";
}
// Site text arrives as plain text; links are https only and open in the system browser.
function SiteText({ text, links }) {
  return (
    <React.Fragment>
      {text && <div className="gb-text selectable">{text}</div>}
      {links?.length > 0 && (
        <div className="gb-links">
          {links.map((link) => (
            <button
              type="button"
              key={link.url}
              className="link-btn detail-link"
              title={link.url}
              onClick={() => {
                if (/^https:\/\//i.test(link.url)) window.api.openExternalUrl(link.url);
              }}
            >
              <span>{link.label}</span>
              <Icon name="external" size={12} />
            </button>
          ))}
        </div>
      )}
    </React.Fragment>
  );
}
// Paged loading for one list (updates, comments or one comment's replies).
function usePaged(load, enabled) {
  const [state, setState] = React.useState({ items: [], page: 0, hasMore: true, loading: false, error: "" });
  const busy = React.useRef(false),
    loaded = React.useRef(0);
  const next = React.useCallback(async () => {
    if (busy.current) return;
    busy.current = true;
    setState((value) => ({ ...value, loading: true, error: "" }));
    try {
      const result = await load(loaded.current + 1);
      if (!result?.success) throw new Error(result?.error);
      loaded.current = result.page;
      setState((value) => ({
        items: [...value.items, ...result.items],
        page: result.page,
        hasMore: result.hasMore,
        loading: false,
        error: "",
      }));
    } catch (error) {
      setState((value) => ({ ...value, loading: false, error: error.message || t("downloads.gamebanana.loadSectionFailed") }));
    } finally {
      busy.current = false;
    }
  }, [load]);
  React.useEffect(() => {
    if (enabled && state.page === 0 && !state.error) next();
  }, [enabled, state.page, state.error, next]);
  return [state, next];
}
function PagedFooter({ state, onMore }) {
  if (state.loading)
    return (
      <p role="status" className="detail-loading">
        <span className="spinner" aria-hidden={true} />
      </p>
    );
  if (state.error)
    return (
      <button type="button" className="btn btn-sm" title={state.error} onClick={onMore}>
        {t("downloads.gamebanana.loadSectionFailed")}
      </button>
    );
  return state.hasMore && state.page > 0 ? (
    <button type="button" className="btn btn-sm" onClick={onMore}>
      {t("downloads.gamebanana.loadMore")}
    </button>
  ) : null;
}
function Comment({ comment, post }) {
  const [open, setOpen] = React.useState(false);
  const load = React.useCallback(
    (page) =>
      window.api.modSiteComments({ source: "gamebanana", gameId: post.gameId, id: post.id, postId: comment.id, page }),
    [post.gameId, post.id, comment.id],
  );
  const [replies, more] = usePaged(load, open);
  return (
    <li className="gb-comment">
      <div className="gb-comment-head">
        <strong>{comment.author}</strong>
        {comment.submitter && <span className="badge badge-accent">{t("downloads.gamebanana.submitter")}</span>}
        {comment.pinned && <span className="badge">{t("downloads.gamebanana.pinned")}</span>}
        <time>{shortDate(comment.published)}</time>
      </div>
      <SiteText text={comment.text} links={comment.links} />
      {comment.replies > 0 && (
        <button type="button" className="link-btn gb-replies-toggle" onClick={() => setOpen((value) => !value)}>
          {open ? t("downloads.gamebanana.hideReplies") : t("downloads.gamebanana.showReplies", { count: comment.replies })}
        </button>
      )}
      {open && (
        <div className="gb-replies">
          <ul className="gb-comments">
            {replies.items.map((reply) => (
              <Comment key={reply.id} comment={reply} post={post} />
            ))}
          </ul>
          <PagedFooter state={replies} onMore={more} />
        </div>
      )}
    </li>
  );
}
// Update notes and threaded comments of a GameBanana Mod, loaded when the dialog opens.
function GameBananaPostSections({ post }) {
  const loadUpdates = React.useCallback(
    (page) => window.api.modSiteUpdates({ source: "gamebanana", gameId: post.gameId, id: post.id, page }),
    [post.gameId, post.id],
  );
  const loadComments = React.useCallback(
    (page) => window.api.modSiteComments({ source: "gamebanana", gameId: post.gameId, id: post.id, page }),
    [post.gameId, post.id],
  );
  const [updates, moreUpdates] = usePaged(loadUpdates, !!post.gameId);
  const [comments, moreComments] = usePaged(loadComments, !!post.gameId);
  return (
    <React.Fragment>
      <section className="detail-section gb-updates">
        <h3>{t("downloads.gamebanana.updates")}</h3>
        {!updates.loading && !updates.error && updates.page > 0 && !updates.items.length && (
          <p className="gb-empty">{t("downloads.gamebanana.noUpdates")}</p>
        )}
        {updates.items.map((update) => (
          <article className="gb-update" key={update.id}>
            <div className="gb-comment-head">
              <strong>{update.title}</strong>
              {update.version && <span className="badge">{update.version}</span>}
              <time>{shortDate(update.published)}</time>
            </div>
            {update.changes.length > 0 && (
              <ul className="gb-changes">
                {update.changes.map((change, index) => (
                  <li key={index}>
                    {change.category && <span className="badge">{change.category}</span>}
                    <span>{change.text}</span>
                  </li>
                ))}
              </ul>
            )}
            <SiteText text={update.text} links={update.links} />
          </article>
        ))}
        <PagedFooter state={updates} onMore={moreUpdates} />
      </section>
      <section className="detail-section gb-comments-section">
        <h3>{t("downloads.gamebanana.comments")}</h3>
        {!comments.loading && !comments.error && comments.page > 0 && !comments.items.length && (
          <p className="gb-empty">{t("downloads.gamebanana.noComments")}</p>
        )}
        <ul className="gb-comments">
          {comments.items.map((comment) => (
            <Comment key={comment.id} comment={comment} post={post} />
          ))}
        </ul>
        <PagedFooter state={comments} onMore={moreComments} />
      </section>
    </React.Fragment>
  );
}
export { useAdultMode, GameBananaControls, CategoryFilter, ScanBadge, GameBananaPostSections };
