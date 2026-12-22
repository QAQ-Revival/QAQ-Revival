import React from "react";
import { t } from "../../../../shared/i18n/index.mjs";
import { ArknightsToolsDialog } from "../../arknights/ArknightsTools.jsx";
import { LISTED } from "../../arknights/listed.js";
import { useModGallery } from "../../mods/hooks/useModGallery.js";
import { listedKindOf, useSubjectFilter } from "../hooks/useArknightsCategories.js";
import { itemKey } from "../model/arknightsItems.js";

const StoryParts = React.lazy(() => import("../../arknights/ArknightsParts.jsx").then(module => ({ default: module.ArknightsStoryParts })));
const BundleParts = React.lazy(() => import("../../arknights/ArknightsParts.jsx").then(module => ({ default: module.ArknightsBundleParts })));
const noCharacters = [];

// A story, or one thing of the game such as a name card, a theme or a piece of music: its parts,
// each with its versions and the game's own.
export default function ArknightsResourceView({ categories, characters = noCharacters }) {
  const view = useSubjectFilter(categories, characters, "");
  const gallery = useModGallery({});
  const [mode, setMode] = React.useState("parts");
  const [focus, setFocus] = React.useState(categories.focusPart || "");
  const [tools, setTools] = React.useState(null);
  React.useEffect(() => { if (categories.focusPart) { setFocus(categories.focusPart); setMode("parts"); } }, [categories.focusPart]);
  const only = itemKey(view.resourceId);
  const listed = only ? listedKindOf(only, view.category) || "other" : "";
  const views = LISTED[listed]?.audio ? ["parts"] : ["parts", "game"];
  const title = view.story?.title || view.item?.title || t("arknights.categories." + view.category);
  const members = view.storyIndex?.names?.members?.[only];
  const titlebar = <div className="mod-view-titlebar">
    <h1 className="mod-view-title" title={title}>{title}</h1>
    {members?.length > 1 && <span className="mod-view-count" title={members.join("、")}>{t("arknights.categories.sharedMembers")}</span>}
    <span className="mod-view-count">{t("arknights.parts.versions", { count: view.modCount })}</span>
    {views.length > 1 && <div className="mod-view-titlebar-actions">
      <div className="segmented ak-view-switch" role="group" aria-label={t("arknights.views.label")}>
        {views.map(id => <button type="button" key={id} data-ak-view={id} aria-pressed={mode === id}
          title={t("arknights.views.hints." + (id === "game" ? "listedGame" : listed ? "listedParts" : "storyParts"))}
          onClick={() => { setMode(id); setFocus(""); }}>{t("arknights.views." + id)}</button>)}
      </div>
    </div>}
  </div>;
  // A tile of what the game shows opens its part among the versions.
  const page = { view, titlebar, gallery, mode, onFocus: key => { setFocus(key); setMode("parts"); }, onTools: setTools };
  return <div className={`mod-view-container ak-workspace${gallery.isResizingGallery ? " resizing-gallery" : ""}`}
    ref={gallery.galleryContainerRef} data-library={view.category}>
    {tools && <ArknightsToolsDialog key={tools.characterName + "/" + tools.name} characterName={tools.characterName} mod={tools}
      onClose={() => setTools(null)} onCreated={() => view.refresh()} />}
    <React.Suspense fallback={<section className="mod-library-panel">{titlebar}</section>}>
      {listed ? <BundleParts {...page} id={listed} only={only} focus={focus || only} /> : view.story ? <StoryParts {...page} focus={focus} /> :
        <section className="mod-library-panel">{titlebar}<div role="status" className="empty-state">
          {view.error || t(view.missingStory ? "arknights.stories.missing" : "common.status.loading")}</div></section>}
    </React.Suspense>
  </div>;
}
