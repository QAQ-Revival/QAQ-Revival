import { t } from "../../../../shared/i18n/index.mjs";
import React from "react";
import { Icon } from "../../../components/Icon.jsx";
import { LoaderFilter } from "../../../components/LoaderFilter.jsx";
import { ArknightsCategories, ArknightsFilters } from "./ArknightsCategories.jsx";
import { LibraryTabs } from "./LibrarySections.jsx";
export function CharacterToolbar({
  categories,
  folders,
  resourceSections,
  addGroup,
  visibleCharacters,
  characters,
  totalVisibleMods,
  totalVisibleSkins,
  handleBatchImportClick,
  loading,
  missingPath,
  handleIntegratedPackageImportClick,
  renderToolbarActions,
  isNeverness,
  nevernessMode,
  handleSwitchNevernessMode,
  dx12Busy,
  nevernessDx12Status,
  handleOpenDx12PakFolder,
  searchQuery,
  setSearchQuery,
  showAllCharacters,
  setShowAllCharacters,
  loaderFilter,
  activeLoader,
  sortMethod,
  setSortMethod,
  showReorderHint,
  pendingMoveMod,
  onCancelPendingMove,
}) {
  const browsing = categories?.browsing;
  const all = categories?.all;
  const operatorNames = all && new Set(visibleCharacters.map(character => character.name));
  const story = categories?.category === "story";
  const searchLabel = t(folders ? "characters.categories.search" : browsing ? "arknights.categories.search" : "characters.search.placeholder");
  const title = folders ? t(folders.id === "all" ? "navigation.charactersOverview" : `characters.categories.${folders.id}`)
    : all ? t("navigation.charactersOverview") : categories?.story?.title || (categories ? t(`arknights.categories.${categories.category}`) : t("characters.list.title"));
  return (
    <div className="page-header character-toolbar-shell">
      <div className="page-heading character-toolbar-head">
        {categories?.storyId && <button type="button" className="icon-btn" onClick={categories.back}
          aria-label={t("arknights.stories.back")} title={t("arknights.stories.back")} data-story-back="">
          <Icon name="chevron-left" size={20} />
        </button>}
        <h1 className="page-title">{title}</h1>
        <span className="page-subtitle character-toolbar-subtitle">
          {folders && folders.id !== "characters" ? t("characters.categories.summary", {
            count: visibleCharacters.length + resourceSections.reduce((n, section) => n + section.folders.length, 0),
            mods: totalVisibleMods + resourceSections.reduce((n, section) => n + section.count, 0),
          }) : all ? t("arknights.categories.allSummary", {
            count: visibleCharacters.length,
            mods: totalVisibleMods + [...(categories.packages?.values() || [])].filter(mod => !operatorNames.has(mod.characterName)).length,
          }) : story && !categories.storyId ? t("arknights.stories.summary", {
            count: categories.stories.length, mods: categories.modCount,
          }) : browsing ? t("arknights.categories.summary", {
            subjects: categories.subjects.length,
            mods: categories.modCount,
          }) : t("characters.list.summary", {
            visibleCharactersCount: visibleCharacters.length,
            charactersCount: characters.length,
            totalVisibleMods,
            totalVisibleSkins,
          })}
        </span>
      </div>
      <div className="page-actions">
        {renderToolbarActions()}
        {folders && <button type="button" className="btn btn-ghost" onClick={addGroup} disabled={loading || missingPath}>
          <Icon name="folder" size={15} />{t("characters.categories.add")}
        </button>}
        <span className="toolbar-divider" aria-hidden={true} />
        <div
          className="character-import-actions"
          role="group"
          aria-label={t("characters.import.title")}
        >
          <button
            type="button"
            className="btn elevated-action-btn"
            onClick={handleIntegratedPackageImportClick}
            disabled={loading || missingPath}
          >
            {t("characters.import.integratedTitle")}
          </button>
          <button
            type="button"
            className="btn btn-primary batch-import-trigger-btn"
            onClick={handleBatchImportClick}
            disabled={loading || missingPath}
          >
            <Icon name="plus" size={15} strokeWidth={2.2} />
            {t("characters.import.batchTitle")}
          </button>
        </div>
      </div>
      <div className="page-toolbar character-toolbar-controls">
        <ArknightsCategories view={categories} />
        <LibraryTabs view={folders} />
        <div className="search-field character-search-box">
          <Icon name="search" size={15} className="character-search-icon" />
          <input
            type="text"
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") setSearchQuery("");
            }}
            placeholder={searchLabel}
            aria-label={searchLabel}
            className="character-search-input"
          />
          {searchQuery && (
            <button
              type="button"
              className="icon-btn search-clear character-search-clear"
              onClick={() => setSearchQuery("")}
              title={t("common.actions.clearSearch")}
              aria-label={t("common.actions.clearSearch")}
            >
              <Icon name="x" size={14} />
            </button>
          )}
        </div>
        {browsing && !all && <ArknightsFilters view={categories} />}
        {isNeverness && (
          <div
            className={`character-sort-group ${nevernessMode === "dx12" ? "is-pak" : ""}`}
          >
            <span className="toolbar-label character-sort-label">
              {t("characters.mode.title")}
            </span>
            <div className="segmented">
              <button
                type="button"
                className={`character-sort-option ${nevernessMode !== "dx12" ? "active" : ""}`}
                onClick={() => handleSwitchNevernessMode("nemi")}
                disabled={dx12Busy}
                title={t("characters.mode.dx11Hint")}
              >
                {"NEMI"}
              </button>
              <button
                type="button"
                className={`character-sort-option ${nevernessMode === "dx12" ? "active" : ""}`}
                onClick={() => handleSwitchNevernessMode("dx12")}
                disabled={dx12Busy}
                title={t("characters.mode.pakHint", {
                  pakDirName: nevernessDx12Status?.paths?.pakDirName || "MOD",
                })}
              >
                {"Pak"}
              </button>
            </div>
            {nevernessMode === "dx12" && (
              <button
                type="button"
                className="btn btn-ghost btn-sm character-sort-option"
                onClick={handleOpenDx12PakFolder}
                disabled={dx12Busy}
                title={t("characters.mode.pakDirectoryHint", {
                  pakDirName: nevernessDx12Status?.paths?.pakDirName || "MOD",
                })}
              >
                <Icon name="folder" size={14} />
                {t("characters.mode.openPakDirectory", {
                  pakDirName: nevernessDx12Status?.paths?.pakDirName || "MOD",
                })}
              </button>
            )}
          </div>
        )}
        {(!browsing || all) && <div className="character-sort-group">
          <div className="segmented" role="group" aria-label={t("common.fields.display")}>
            <button
              type="button"
              className={`character-sort-option ${!showAllCharacters ? "active" : ""}`}
              onClick={() => setShowAllCharacters(false)}
              title={t("characters.filter.withContentHint")}
            >
              {t("characters.filter.withContent")}
            </button>
            <button
              type="button"
              className={`character-sort-option ${showAllCharacters ? "active" : ""}`}
              onClick={() => setShowAllCharacters(true)}
              title={t("characters.filter.allHint")}
            >
              {t(categories ? "arknights.categories.allOperators" : folders ? "characters.categories.showEmpty" : "characters.filter.all")}
            </button>
          </div>
        </div>}
        {!browsing && <div className="character-sort-group">
          <div className="segmented" role="group" aria-label={t("common.fields.sort")}>
            <button
              type="button"
              className={`character-sort-option ${sortMethod === "common" ? "active" : ""}`}
              onClick={() => setSortMethod("common")}
              title={t("characters.sort.usageHint")}
            >
              {t("characters.sort.usage")}
            </button>
            <button
              type="button"
              className={`character-sort-option ${sortMethod === "modCount" ? "active" : ""}`}
              onClick={() => setSortMethod("modCount")}
              title={t("characters.sort.modCountHint")}
            >
              {t("characters.sort.modCount")}
            </button>
            <button
              type="button"
              className={`character-sort-option ${sortMethod === "name" ? "active" : ""}`}
              onClick={() => setSortMethod("name")}
              title={t("characters.sort.nameHint")}
            >
              {t("common.fields.name")}
            </button>
          </div>
        </div>}
        {!pendingMoveMod && !browsing && (
          <LoaderFilter
            loaders={loaderFilter.loaders}
            value={activeLoader}
            onChange={loaderFilter.setFilter}
          />
        )}
      </div>
      {showReorderHint && !browsing && (
        <div className="notice character-toolbar-tip">
          <Icon name="info" size={14} />
          {t("characters.sort.dragHint")}
        </div>
      )}
      {pendingMoveMod && (
        <div className="notice notice-info character-toolbar-tip character-move-tip">
          <Icon name="info" size={14} />
          <span>
            {t("characters.move.chooseTarget", {
              modName: pendingMoveMod.modName,
            })}
          </span>
          <button
            type="button"
            className="btn btn-sm"
            onClick={onCancelPendingMove}
          >
            {t("characters.move.cancel")}
          </button>
        </div>
      )}
    </div>
  );
}
