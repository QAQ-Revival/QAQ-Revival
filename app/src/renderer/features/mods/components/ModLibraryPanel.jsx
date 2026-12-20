import { t } from "../../../../shared/i18n/index.mjs";
import React from "react";
import { Icon } from "../../../components/Icon.jsx";
import { LoaderFilter } from "../../../components/LoaderFilter.jsx";
import { isMarkedModEntry } from "../model/markedMods.js";
import {
  CharacterSectionNavigator,
  SectionCover,
} from "./CharacterSectionNavigator.jsx";
import {
  LocalCollectionGalleryDropdown,
} from "./LocalCollectionVariants.jsx";
import { collectModTags, getModTypeLabels } from "../../../lib/modPresentation.js";
import { ArknightsContentHeading, ArknightsContentTabs } from "../../arknights/ArknightsContent.jsx";
import { contentSummary, previewOnly, conversionHint } from "../../arknights/modLibrary.js";
import { bundleSummary } from "../../arknights/ArknightsBundles.jsx";

function ModContentTypes({ mod, sections }) {
  if (!mod.arknightsScope) return null;
  const labels = getModTypeLabels(mod);
  const bundles = mod.arknightsScope.bundles || [];
  return labels.length > 0 ? (
    <div className="mod-content-types" aria-label={t("mods.types.label")}>
      {sections && <span className="ak-row-scope">{contentSummary(mod, sections)}</span>}
      {bundles.length > 1 && <span className="ak-row-scope">{bundleSummary(bundles)}</span>}
      {labels.map((label) => (
        <span className="mod-type-badge" key={label}>
          {label}
        </span>
      ))}
      {(previewOnly(mod) || mod.arknightsScope.importIssue) && <span className="ak-preview-only" title={mod.arknightsScope.importIssue || conversionHint(mod)}>
        {t(previewOnly(mod) ? "arknights.library.previewOnly" : "arknights.library.partial")}
      </span>}
    </div>
  ) : null;
}

// As tall as the row and as wide as the picture; a Mod without one leaves the space to its name.
function ModThumb({ mod, characterName }) {
  const [failedUrl, setFailedUrl] = React.useState(null);
  if (mod.deferredCover) return <DeferredCover mod={mod} characterName={characterName} />;
  if (!mod.previewUrl || failedUrl === mod.previewUrl) return null;
  return (
    <img
      className="mod-row-thumb"
      src={mod.previewUrl}
      alt=""
      loading="lazy"
      draggable={false}
      onError={() => setFailedUrl(mod.previewUrl)}
    />
  );
}

let coverObserver;
const coverRows = new WeakMap();
function DeferredCover({ mod, characterName, gallery }) {
  const ref = React.useRef(null);
  const [image, setImage] = React.useState(null);
  React.useEffect(() => {
    const node = ref.current;
    let revision = 0;
    const update = ({ detail }) => {
      if (detail.characterName === characterName && detail.modName === mod.name) {
        revision++;
        setImage(detail.previewUrl);
      }
    };
    coverObserver ||= new IntersectionObserver(entries => {
      for (const entry of entries) coverRows.get(entry.target)?.(entry.isIntersecting);
    }, { rootMargin: "160px 0px" });
    coverRows.set(node, visible => {
      const request = ++revision;
      if (!visible) {
        window.removeEventListener("arknights-cover-changed", update);
        setImage(null);
        return;
      }
      window.addEventListener("arknights-cover-changed", update);
      window.api.arknightsPreviewPrioritize({ characterName, modName: mod.name }).then(result => {
        if (request === revision) setImage(result?.url || null);
      }).catch(() => {});
    });
    coverObserver.observe(node);
    return () => {
      revision++;
      window.removeEventListener("arknights-cover-changed", update);
      coverObserver.unobserve(node);
      coverRows.delete(node);
    };
  }, [characterName, mod.name]);
  return <span ref={ref} className={gallery ? "deferred-gallery-cover" : "deferred-row-cover"}>
    {image ? <img className={gallery ? undefined : "mod-row-thumb"} src={image} draggable={false} alt="" /> :
      gallery && <div className="mod-gallery-card-placeholder"><Icon name="image" size={24} /></div>}
  </span>;
}

function ImportDropZone({
  className,
  newModFile,
  newModName,
  setNewModName,
  handleAddMod,
  setNewModFile,
  children,
}) {
  const [isDragging, setIsDragging] = React.useState(false);
  return (
    <div
      className={`drop-zone mod-import-zone ${isDragging ? "active" : ""} ${className}`}
      onDragOver={(e) => {
        if (!e.dataTransfer.types.includes("Files")) return;
        e.preventDefault();
        setIsDragging(true);
      }}
      onDragLeave={() => setIsDragging(false)}
      onDrop={() => setIsDragging(false)}
    >
      {newModFile ? (
        <div className="mod-import-pending">
          <div className="mod-import-pending-name">
            <Icon name="box" size={15} />
            {newModFile.name}
          </div>
          <input
            type="text"
            placeholder={t("mods.library.namePlaceholder")}
            value={newModName}
            onChange={(e) => setNewModName(e.target.value)}
            className="input"
          />
          <div className="mod-import-pending-actions">
            <button onClick={() => setNewModFile(null)} className="btn">
              {t("common.actions.cancel")}
            </button>
            <button onClick={handleAddMod} className="btn btn-primary">
              {t("mods.library.saveMod")}
            </button>
          </div>
        </div>
      ) : (
        children
      )}
    </div>
  );
}

export function ModLibraryPanel({
  arkMenu,
  initialCounts,
  mods,
  collectionByPath,
  confirmingConflicts,
  confirmConflictSelection,
  loaderConflicts = [],
  keepLoaderMods,
  viewMode,
  characterName,
  loaders,
  loaderFilter,
  setLoaderFilter,
  loaderModCounts,
  activeAppearanceSectionName,
  exclusiveMode,
  toggleExclusiveMode,
  localCollectionsEnabled,
  toggleLocalCollectionsEnabled,
  toggleViewMode,
  appearanceSectionsWithStats,
  activeAppearanceSectionId,
  appearanceSectionBusy,
  selectAppearanceSection,
  handleSaveCustomAppearanceSection,
  handleDeleteCustomAppearanceSection,
  modsLoadError,
  modsLoading,
  loadMods,
  modSearchQuery,
  setModSearchQuery,
  sortMethod,
  setSortMethod,
  prioritizeEnabledMods,
  focusNextEnabledMod,
  sortedMods,
  displayMods,
  selectedTagFilters,
  toggleTagFilter,
  clearTagFilters,
  batchMode,
  selectedMods,
  selectAllMods,
  deselectAllMods,
  batchToggle,
  batchDelete,
  modsListRef,
  scrollRafRef,
  persistModViewState,
  setShowScrollTop,
  activeAppearanceSection,
  appearanceFilterHasNoMatches,
  activeAppearanceEmptyHint,
  openLocalCollectionGalleryMenu,
  selectedMod,
  detailCollapsed,
  focusPulseModName,
  captureGalleryAnchor,
  setSelectedMod,
  setDetailCollapsed,
  openModContextMenu,
  setOpenLocalCollectionGalleryMenu,
  selectLocalCollectionVariant,
  markModeUnlocked,
  markedMods,
  titleActions,
  activeGameId,
  handleMarkMod,
  handleToggle,
  queuedToggles = {},
  newModFile,
  newModName,
  setNewModName,
  handleAddMod,
  setNewModFile,
  activeAppearanceImportTargetName,
  draggedMod,
  dragOverMod,
  toggleBatchSelect,
  handleModDragStart,
  handleModDragEnd,
  setDragOverMod,
  handleModDrop,
  conflictMap,
  setShowConflictDetail,
  showConflictDetail,
}) {
  const availableTags = collectModTags(mods);
  const pendingMods = mods.filter((mod) => mod.pendingEnabled);
  const knownCounts = modsLoading && !mods.length ? initialCounts : null;
  const enabledTotal = knownCounts?.enabledCount ?? displayMods.filter((mod) => mod.enabled).length;
  const queuedLabel = (enable) => t(enable ? "mods.queue.enabling" : "mods.queue.disabling");
  const isMarked = (mod) =>
    isMarkedModEntry(markedMods, mod, characterName, activeGameId);
  function renderVersionMenu(mod, inline = false) {
    const collection = mod._localCollection || collectionByPath.get(mod.path);
    if (!collection) return null;
    return (
      <LocalCollectionGalleryDropdown
        collection={collection}
        currentPath={mod.path}
        inline={inline}
        isOpen={openLocalCollectionGalleryMenu === mod.path}
        onToggle={(_identity, forceOpen = false) =>
          setOpenLocalCollectionGalleryMenu((current) =>
            forceOpen || current !== mod.path ? mod.path : null,
          )
        }
        onClose={() => setOpenLocalCollectionGalleryMenu(null)}
        onSelect={selectLocalCollectionVariant}
      />
    );
  }
  function handleListScroll(event) {
    const scrollTop = event.target.scrollTop;
    if (scrollRafRef.current) return;
    scrollRafRef.current = requestAnimationFrame(() => {
      scrollRafRef.current = null;
      persistModViewState({ scrollTop });
      setShowScrollTop(scrollTop > 300);
    });
  }
  function handleListKeys(event) {
    if (event.target.closest("input, textarea, select, button, summary")) return;
    if (event.key === " " && selectedMod) {
      event.preventDefault();
      handleToggle(selectedMod.name, selectedMod.enabled, event);
      return;
    }
    if (!["ArrowDown", "ArrowUp"].includes(event.key) || !displayMods.length)
      return;
    event.preventDefault();
    const index = displayMods.findIndex((mod) => mod.path === selectedMod?.path);
    const next =
      event.key === "ArrowDown"
        ? Math.min(displayMods.length - 1, index + 1)
        : Math.max(0, index - 1);
    const mod = displayMods[next];
    setSelectedMod(mod);
    setDetailCollapsed(false);
    modsListRef.current
      ?.querySelector(`[data-mod-name="${CSS.escape(mod.name)}"]`)
      ?.scrollIntoView({ block: "nearest" });
  }
  const emptyState = displayMods.length === 0 && !modsLoading && !modsLoadError && (
    <div className="appearance-section-empty-state empty-state">
      {!arkMenu && <SectionCover
        section={activeAppearanceSection}
        className="appearance-section-empty-cover"
        decorative={true}
      />}
      <div className="empty-title">
        {appearanceFilterHasNoMatches
          ? t("mods.library.noMatchingMods")
          : arkMenu ? t("arknights.categories.empty") : t("mods.library.emptySection", {
              activeAppearanceSectionName,
            })}
      </div>
      <div className="empty-text">
        {appearanceFilterHasNoMatches
          ? t("mods.library.clearFiltersHint")
          : arkMenu ? t("arknights.library.drop") : activeAppearanceEmptyHint}
      </div>
      {appearanceFilterHasNoMatches && (
        <button
          type="button"
          className="btn appearance-section-empty-clear"
          onClick={() => {
            setModSearchQuery("");
            clearTagFilters();
            setLoaderFilter("");
          }}
        >
          {t("mods.library.clearFilters")}
        </button>
      )}
    </div>
  );
  const dropZoneProps = {
    newModFile,
    newModName,
    setNewModName,
    handleAddMod,
    setNewModFile,
  };
  return (
    <div
      className={`${viewMode === "gallery" ? "mod-gallery-panel" : "mod-list-panel"} mod-library-panel`}
      aria-busy={modsLoading}
    >
      <div className="mod-view-titlebar">
        <h1 className="mod-view-title">
          <span>{characterName}</span>
        </h1>
        {loaders.length > 0 ? (
          <LoaderFilter
            loaders={loaders}
            value={loaderFilter}
            onChange={setLoaderFilter}
            counts={loaderModCounts}
          />
        ) : (
          <span className="mod-view-count" title={t("mods.library.enabledCount", { filterCount: enabledTotal })}>
            <strong className={enabledTotal > 0 ? "is-lit" : ""}>{enabledTotal}</strong>
            {" / "}
            {knownCounts?.modCount ?? displayMods.length}
            {" "}
            {t("common.status.enabled")}
          </span>
        )}
        <div className="mod-view-titlebar-actions">
          {titleActions}
          <details className="mod-tag-filter mod-exclusive-mode">
            <summary
              className={`chip sort-option ${exclusiveMode !== "off" ? "active" : ""}`}
              title={t("mods.library.singleSelectHint")}
            >
              {exclusiveMode === "part" ? t("mods.library.partSelect") : t("mods.library.singleSelect")}
            </summary>
            <div className="mod-tag-filter-menu" role="radiogroup" aria-label={t("mods.library.singleSelect")}>
              {[
                ["off", "mods.library.exclusiveOff"],
                ["character", "mods.library.exclusiveCharacter"],
                ["part", "mods.library.exclusivePart"],
              ].map(([mode, label]) => (
                <label key={mode} title={mode === "part" ? t("mods.library.exclusivePartHint") : undefined}>
                  <input
                    type="radio"
                    name="mod-exclusive-mode"
                    checked={exclusiveMode === mode}
                    onChange={(event) => {
                      event.currentTarget.closest("details").open = false;
                      toggleExclusiveMode(mode);
                    }}
                  />
                  <span>{t(label)}</span>
                </label>
              ))}
            </div>
          </details>
          <button
            className={`chip sort-option local-collection-toggle ${localCollectionsEnabled ? "active" : ""}`}
            onClick={toggleLocalCollectionsEnabled}
            title={
              localCollectionsEnabled
                ? t("mods.library.disableCollections")
                : t("mods.library.collectionHint")
            }
            aria-pressed={localCollectionsEnabled}
          >
            {t("market.collections.title")}
          </button>
          <button
            className={`view-mode-toggle ${viewMode === "gallery" ? "is-gallery" : "is-list"}`}
            onClick={toggleViewMode}
            title={
              viewMode === "gallery"
                ? t("mods.library.listView")
                : t("mods.library.galleryHint")
            }
            aria-label={
              viewMode === "gallery"
                ? t("mods.library.switchToList")
                : t("mods.library.switchToGallery")
            }
          >
            <span className={viewMode === "list" ? "is-current" : ""}>
              <Icon name="list" size={15} />
            </span>
            <span className={viewMode === "gallery" ? "is-current" : ""}>
              <Icon name="grid" size={15} />
            </span>
          </button>
        </div>
      </div>
      {arkMenu ? <ArknightsContentTabs menu={arkMenu} /> : <CharacterSectionNavigator
        characterName={characterName}
        sections={appearanceSectionsWithStats}
        activeSectionId={activeAppearanceSectionId}
        busy={appearanceSectionBusy}
        onSelect={selectAppearanceSection}
        onSaveCustomSection={handleSaveCustomAppearanceSection}
        onDeleteCustomSection={handleDeleteCustomAppearanceSection}
      />}
      <div className="mod-sort-bar">
        <div className="search-field mod-search-field">
          <Icon name="search" size={15} />
          <input
            type="text"
            placeholder={t("mods.library.searchPlaceholder")}
            aria-label={t("mods.library.searchLabel")}
            value={modSearchQuery}
            onChange={(e) => setModSearchQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") setModSearchQuery("");
            }}
            className="mod-search-input"
          />
          {modSearchQuery && (
            <button
              onClick={() => setModSearchQuery("")}
              aria-label={t("common.actions.clearSearch")}
              className="icon-btn search-clear"
            >
              <Icon name="x" size={14} />
            </button>
          )}
          <button
            type="button"
            className="icon-btn mod-prioritize-enabled-btn"
            onClick={prioritizeEnabledMods}
            disabled={modsLoading || sortedMods.length === 0}
            aria-label={t("mods.library.prioritizeEnabled")}
            title={t("mods.library.prioritizeEnabledHint")}
          >
            <Icon name="arrow-up" size={15} />
          </button>
        </div>
        <details className="mod-tag-filter">
          <summary
            className={`chip ${selectedTagFilters.size > 0 ? "active" : ""}`}
            aria-label={t("mods.library.selectTags")}
          >
            <Icon name="tag" size={13} />
            {t("mods.library.selectTags")}
            {selectedTagFilters.size > 0
              ? " (" + selectedTagFilters.size + ")"
              : ""}
          </summary>
          <div className="mod-tag-filter-menu">
            {availableTags.length === 0 && (
              <span className="mod-tag-filter-empty">
                {t("mods.library.noTags")}
              </span>
            )}
            {availableTags.map(([key, name]) => (
              <label key={key}>
                <input
                  type="checkbox"
                  checked={selectedTagFilters.has(key)}
                  onChange={() => toggleTagFilter(key)}
                />
                <span>{name}</span>
              </label>
            ))}
            {selectedTagFilters.size > 0 && (
              <button type="button" className="link-btn" onClick={clearTagFilters}>
                {t("common.actions.clear")}
              </button>
            )}
          </div>
        </details>
        <div
          className="segmented mod-sort-options"
          role="group"
          aria-label={t("mods.library.sortLabel")}
        >
          <button
            className={`sort-option ${sortMethod === "name" ? "active" : ""}`}
            onClick={() => setSortMethod("name")}
          >
            {t("common.fields.name")}
          </button>
          <button
            className={`sort-option ${sortMethod === "enabled" ? "active" : ""}`}
            onClick={() => setSortMethod("enabled")}
          >
            {t("common.fields.status")}
          </button>
          <button
            className={`sort-option ${sortMethod === "time" ? "active" : ""}`}
            onClick={() => setSortMethod("time")}
            title={t("mods.library.sortTimeHint")}
          >
            {t("mods.library.sortTime")}
          </button>
          <button
            className={`sort-option ${sortMethod === "custom" ? "active" : ""}`}
            onClick={() => setSortMethod("custom")}
            title={t("mods.library.sortCustomHint")}
          >
            {t("mods.library.sortCustom")}
          </button>
        </div>
        <button
          className="icon-btn mod-focus-enabled-btn"
          onClick={focusNextEnabledMod}
          disabled={!sortedMods.some((mod) => mod.enabled)}
          aria-label={t("mods.library.locateEnabled")}
          title={
            sortedMods.some((mod) => mod.enabled)
              ? t("mods.library.locateEnabledHint", {
                  filterCount: enabledTotal,
                })
              : t("mods.library.noEnabledMods")
          }
        >
          <Icon name="zap" size={16} />
        </button>
      </div>
      {modsLoading && (
        <div className="appearance-section-loading" role="status">
          <span className="spinner" aria-hidden="true" />
          {t("common.status.loading")}
        </div>
      )}
      {!modsLoading && modsLoadError && (
        <div className="notice notice-danger appearance-section-load-error" role="alert">
          <Icon name="alert" size={14} />
          <span>
            {t("mods.library.loadFailed", {
              modsLoadError,
            })}
          </span>
          <button type="button" className="btn btn-sm" onClick={() => loadMods()}>
            {t("common.actions.retry")}
          </button>
        </div>
      )}
      {selectedTagFilters.size > 0 && (
        <div className="mod-active-filters">
          <span className="toolbar-label">
            {t("mods.library.tagFilterHeading")}
          </span>
          {Array.from(selectedTagFilters).map((tagKey) => (
            <button
              type="button"
              className="chip active"
              key={`filter-chip-${tagKey}`}
              onClick={() => toggleTagFilter(tagKey)}
              title={t("mods.library.removeTagFilter", {
                tagKey,
              })}
            >
              {"#"}
              {tagKey}
              <Icon name="x" size={12} />
            </button>
          ))}
          <button
            onClick={clearTagFilters}
            title={t("mods.library.clearTagFilters")}
            className="link-btn"
          >
            {t("common.actions.clear")}
          </button>
          <span className="mod-active-filters-count">
            {t("mods.library.matchedCountPrefix")}
            <strong>{displayMods.length}</strong>
            {t("mods.library.modCountSuffix")}
          </span>
        </div>
      )}
      {pendingMods.length > 0 && (
        <div className="notice notice-warning mod-conflict-confirm" role="status">
          <Icon name="alert" size={14} />
          <span>{t("mods.conflicts.pendingCount", { count: pendingMods.length })}</span>
          <span className="mod-conflict-confirm-hint">
            {t("mods.conflicts.pendingHint")}
          </span>
          <button
            type="button"
            className="btn btn-sm"
            disabled={confirmingConflicts}
            onClick={confirmConflictSelection}
          >
            {confirmingConflicts
              ? t("common.status.loading")
              : t("mods.conflicts.confirmTogether")}
          </button>
        </div>
      )}
      {loaderConflicts.map((conflict) => (
        <div
          key={conflict.sectionId}
          className="notice notice-warning mod-conflict-confirm mod-loader-conflict"
          role="status"
        >
          <Icon name="alert" size={14} />
          <span>
            {t("mods.loaderConflicts.title", { section: conflict.sectionName })}
          </span>
          <span className="mod-conflict-confirm-hint">
            {conflict.loaders
              .map((loader) => t("mods.loaderConflicts.loaderMods", {
                loader: loader.label,
                mods: loader.mods.join(t("common.listSeparator")),
              }))
              .join(t("mods.loaderConflicts.separator"))}
          </span>
          {conflict.loaders.map((loader) => (
            <button
              key={loader.id}
              type="button"
              className="btn btn-sm"
              onClick={() => keepLoaderMods(conflict, loader.id)}
              title={t("mods.loaderConflicts.keepHint", { loader: loader.label })}
            >
              {t("mods.loaderConflicts.keep", { loader: loader.label })}
            </button>
          ))}
        </div>
      ))}
      {batchMode && (
        <div className="mod-batch-toolbar">
          <span className="mod-batch-summary">
            {t("mods.library.selectedCountPrefix")}
            <strong>{selectedMods.size}</strong>
            {t("common.count.itemsSuffix")}
          </span>
          <button onClick={selectAllMods} className="btn btn-sm btn-ghost">
            {t("common.actions.selectAll")}
          </button>
          <button onClick={deselectAllMods} className="btn btn-sm btn-ghost">
            {t("common.actions.clearSelection")}
          </button>
          <span className="mod-batch-spacer" />
          <button
            onClick={() => batchToggle(true)}
            disabled={selectedMods.size === 0}
            className="btn btn-sm"
          >
            {t("mods.library.enableSelected")}
          </button>
          <button
            onClick={() => batchToggle(false)}
            disabled={selectedMods.size === 0}
            className="btn btn-sm"
          >
            {t("mods.library.disableSelected")}
          </button>
          <button
            onClick={batchDelete}
            disabled={selectedMods.size === 0}
            className="btn btn-sm btn-danger"
          >
            {t("mods.library.deleteSelected")}
          </button>
        </div>
      )}
      {viewMode === "gallery" ? (
        <div
          ref={modsListRef}
          className="mod-gallery-grid-wrap"
          onScroll={handleListScroll}
        >
          {emptyState}
          <div className="mod-gallery-grid">
            {displayMods.map((mod) => {
              const queued = queuedToggles[mod.name];
              const lit = queued ?? (mod.enabled || mod.pendingEnabled);
              return (
                <React.Fragment key={mod.path}>
                {arkMenu && <ArknightsContentHeading heading={arkMenu.headings.get(mod.path)} />}
                <div
                  data-mod-name={mod.name}
                  className={`mod-gallery-card ${lit ? "is-lit" : "is-off"} ${mod._localCollection ? "local-collection-card" : ""} ${openLocalCollectionGalleryMenu === mod.path ? "local-collection-menu-open" : ""} ${selectedMod?.path === mod.path && !detailCollapsed ? "selected" : ""} ${focusPulseModName === mod.name ? "mod-focus-pulse" : ""}`}
                  onClick={(event) => {
                    if (
                      event.target.closest(".local-collection-gallery-dropdown")
                    )
                      return;
                    if (detailCollapsed || !selectedMod)
                      captureGalleryAnchor(mod.name);
                    setSelectedMod(mod);
                    setDetailCollapsed(false);
                  }}
                  onContextMenu={(e) => openModContextMenu(e, mod)}
                  key={mod.path}
                >
                  <div className="mod-gallery-card-image">
                    {mod.deferredCover ? <DeferredCover mod={mod} characterName={characterName} gallery /> : mod.previewUrl ? (
                      <img
                        src={mod.previewUrl}
                        alt={mod.name}
                        loading="lazy"
                        draggable={false}
                        onError={(e) => {
                          e.currentTarget.style.display = "none";
                        }}
                      />
                    ) : (
                      <div className="mod-gallery-card-placeholder">
                        <Icon name="image" size={24} />
                      </div>
                    )}
                    {mod.pinned && (
                      <div
                        className="mod-gallery-card-pin"
                        title={t("mods.status.pinned")}
                      >
                        <Icon name="pin" size={12} />
                      </div>
                    )}
                    {mod._localCollection && (
                      <div className="local-collection-badge">
                        {t("mods.collections.groupCount", {
                          variantsCount: mod._localCollection.variants.length,
                        })}
                      </div>
                    )}
                    {renderVersionMenu(mod)}
                    {markModeUnlocked ? (
                      <button
                        className={`mod-gallery-card-mark ${isMarked(mod) ? "active" : ""}`}
                        onClick={(e) => handleMarkMod(mod, e)}
                        title={
                          isMarked(mod)
                            ? t("mods.marked.unmark")
                            : t("mods.marked.markThisMod")
                        }
                      >
                        <Icon name="bookmark" size={13} />
                      </button>
                    ) : (
                      isMarked(mod) && (
                        <div
                          className="mod-gallery-card-mark active"
                          title={t("mods.marked.marked")}
                        >
                          <Icon name="bookmark" size={13} />
                        </div>
                      )
                    )}
                  </div>
                  <div className="mod-gallery-card-footer">
                    <div className="mod-gallery-card-info">
                      <div
                        className="mod-gallery-card-name"
                        title={
                          mod.notes
                            ? `${mod.name}
(${mod.notes})`
                            : mod.name
                        }
                      >
                        {!mod.arknightsScope &&
                          getModTypeLabels(mod).length > 0 && (
                            <span className="mod-type-badge">
                              {getModTypeLabels(mod).join(" · ")}
                            </span>
                          )}
                        {mod.displayName || mod.name}
                        {mod.hasConflict && lit && (
                          <span
                            className="mod-conflict-icon"
                            title={t("mods.conflicts.confirmToast")}
                          >
                            <Icon name="alert" size={13} />
                          </span>
                        )}
                      </div>
                    </div>
                    <button
                      type="button"
                      role="switch"
                      aria-checked={!!lit}
                      disabled={previewOnly(mod) || undefined}
                      aria-disabled={queued !== undefined || mod.dormant || previewOnly(mod) || undefined}
                      aria-label={`${queued !== undefined ? queuedLabel(queued) : mod.enabled ? t("common.actions.disable") : t("common.actions.enable")} ${mod.name}`}
                      className={`toggle-switch-refined ${lit ? "active" : ""} ${mod.pendingEnabled && queued === undefined ? "pending" : ""} ${queued !== undefined ? "queued" : ""} ${mod.dormant ? "dormant" : ""} mod-gallery-card-toggle`}
                      onClick={(e) => handleToggle(mod.name, mod.enabled, e)}
                      title={
                        queued !== undefined
                          ? queuedLabel(queued)
                          : mod.dormant
                            ? t("mods.loaders.dormantHint", { loader: mod.loaderLabel })
                            : mod.enabled
                              ? t("mods.library.disableHint")
                              : t("mods.library.enableHint")
                      }
                    />
                    <ModContentTypes mod={mod} sections={appearanceSectionsWithStats} />
                  </div>
                </div>
                </React.Fragment>
              );
            })}
          </div>
          <ImportDropZone className="mod-gallery-import" {...dropZoneProps}>
            <div className="mod-import-hint">
              <Icon name="plus" size={15} />
              <span>
                {arkMenu ? t("arknights.library.drop") : t("mods.library.dropIntoSection", {
                  activeAppearanceImportTargetName,
                })}
              </span>
            </div>
          </ImportDropZone>
        </div>
      ) : (
        <div
          ref={modsListRef}
          className="mods-list"
          tabIndex={0}
          onScroll={handleListScroll}
          onKeyDown={handleListKeys}
        >
          {emptyState}
          {displayMods.map((mod) => {
            const queued = queuedToggles[mod.name];
            const lit = queued ?? (mod.enabled || mod.pendingEnabled);
            return (
              <React.Fragment key={mod.path}>
              {arkMenu && <ArknightsContentHeading heading={arkMenu.headings.get(mod.path)} />}
              <div
                data-mod-name={mod.name}
                className={`mod-row ${lit ? "is-lit" : ""} ${mod._localCollection ? "local-collection-row" : ""} ${selectedMod?.path === mod.path ? "selected" : ""} ${!mod.enabled ? "disabled" : ""} ${draggedMod?.name === mod.name ? "dragging" : ""} ${dragOverMod?.name === mod.name ? "drag-target" : ""} ${focusPulseModName === mod.name ? "mod-focus-pulse" : ""}`}
                draggable={!batchMode}
                onClick={() => {
                  if (batchMode) return toggleBatchSelect(mod.name);
                  setSelectedMod(mod);
                  setDetailCollapsed(false);
                }}
                onContextMenu={(e) => !batchMode && openModContextMenu(e, mod)}
                onDragStart={(e) => !batchMode && handleModDragStart(e, mod)}
                onDragEnd={handleModDragEnd}
                onDragOver={(e) => {
                  if (!draggedMod) return;
                  e.preventDefault();
                  e.dataTransfer.dropEffect = "move";
                  if (draggedMod.name !== mod.name) {
                    setDragOverMod(mod);
                  }
                }}
                onDragLeave={(e) => {
                  if (!e.currentTarget.contains(e.relatedTarget)) {
                    setDragOverMod(null);
                  }
                }}
                onDrop={(e) => draggedMod && handleModDrop(e, mod)}
                key={mod.path}
              >
                {batchMode ? (
                  <input
                    type="checkbox"
                    className="mod-row-check"
                    checked={selectedMods.has(mod.name)}
                    onClick={(e) => e.stopPropagation()}
                    onChange={() => toggleBatchSelect(mod.name)}
                    aria-label={mod.name}
                  />
                ) : (
                  <button
                    className={`toggle-switch-refined ${lit ? "active" : ""} ${mod.pendingEnabled && queued === undefined ? "pending" : ""} ${queued !== undefined ? "queued" : ""} ${mod.dormant ? "dormant" : ""} mod-toggle-wrap`}
                    type="button"
                    role="switch"
                    aria-checked={!!lit}
                    disabled={previewOnly(mod) || undefined}
                      aria-disabled={queued !== undefined || mod.dormant || previewOnly(mod) || undefined}
                    title={
                      queued !== undefined
                        ? queuedLabel(queued)
                        : mod.dormant
                          ? t("mods.loaders.dormantHint", { loader: mod.loaderLabel })
                          : undefined
                    }
                    aria-label={`${queued !== undefined ? queuedLabel(queued) : mod.pendingEnabled ? t("mods.conflicts.cancelPending") : mod.enabled ? t("common.actions.disable") : t("common.actions.enable")} ${mod.name}`}
                    onClick={(e) => handleToggle(mod.name, mod.enabled, e)}
                  />
                )}
                {mod.loaderLabel && (
                  <span className="mod-type-badge mod-row-loader">{mod.loaderLabel}</span>
                )}
                <div className="mod-row-info mod-mod-info" title={mod.originalName}>
                  <div className="mod-row-name">
                    <span className="mod-row-name-text">{mod.displayName || mod.name}</span>
                    {mod.pinned && (
                      <span title={t("mods.status.pinned")} className="mod-pin-icon">
                        <Icon name="pin" size={12} />
                      </span>
                    )}
                    {isMarked(mod) && (
                      <span title={t("mods.marked.marked")} className="mod-marked-icon">
                        <Icon name="bookmark" size={12} />
                      </span>
                    )}
                    {conflictMap[mod.name] && lit && (
                      <button
                        type="button"
                        title={t("mods.conflicts.hashConflictHint", {
                          map: conflictMap[mod.name]
                            .map((c) => c.otherMods.join(", "))
                            .join(", "),
                        })}
                        aria-label={t("mods.conflicts.confirmToast")}
                        onClick={(e) => {
                          e.stopPropagation();
                          setShowConflictDetail(
                            showConflictDetail === mod.name ? null : mod.name,
                          );
                        }}
                        className="mod-conflict-icon"
                      >
                        <Icon name="alert" size={13} />
                      </button>
                    )}
                  </div>
                  {showConflictDetail === mod.name && conflictMap[mod.name] && (
                    <div className="mod-conflict-detail">
                      {conflictMap[mod.name].map((c, i) => (
                        <div key={i}>
                          {"Hash "}
                          <code className="mod-conflict-hash">
                            {c.hash.substring(0, 8)}
                            {"..."}
                          </code>
                          {t("mods.conflicts.conflictPrefix")}
                          {c.otherMods.join(", ")}
                        </div>
                      ))}
                    </div>
                  )}
                  {mod.notes ? (
                    <div title={mod.notes} className="mod-note-line">
                      {mod.notes}
                    </div>
                  ) : (
                    mod.originalName?.replace(/^DISABLED_/i, "") !== mod.name && (
                      <div className="mod-original-name">{mod.originalName}</div>
                    )
                  )}
                  <ModContentTypes mod={mod} sections={appearanceSectionsWithStats} />
                </div>
                {renderVersionMenu(mod, true)}
                {markModeUnlocked && (
                  <button
                    onClick={(e) => handleMarkMod(mod, e)}
                    title={
                      isMarked(mod)
                        ? t("mods.marked.unmark")
                        : t("mods.marked.markThisMod")
                    }
                    className={`icon-btn icon-btn-sm mod-mark-toggle ${isMarked(mod) ? "is-active" : ""}`}
                  >
                    <Icon name="bookmark" size={14} />
                  </button>
                )}
                <ModThumb mod={mod} characterName={characterName} />
                {!batchMode && (
                  <button
                    type="button"
                    className="icon-btn icon-btn-sm mod-row-more"
                    aria-label={t("common.actions.more")}
                    title={t("common.actions.more")}
                    onClick={(e) => {
                      e.stopPropagation();
                      openModContextMenu(e, mod);
                    }}
                  >
                    <Icon name="more" size={16} strokeWidth={2.4} />
                  </button>
                )}
                {dragOverMod?.name === mod.name && (
                  <div className="mod-drop-overlay">
                    {t("characters.grid.dropHere")}
                  </div>
                )}
              </div>
              </React.Fragment>
            );
          })}
          <ImportDropZone className="" {...dropZoneProps}>
            <div className="mod-import-hint">
              <Icon name="plus" size={15} />
              <div>
                <strong>{t("mods.library.dropFolderHint")}</strong>
                <span>
                  {arkMenu ? t("arknights.library.drop") : t("mods.library.supportedTypesHint", {
                    activeAppearanceImportTargetName,
                  })}
                </span>
              </div>
            </div>
          </ImportDropZone>
        </div>
      )}
    </div>
  );
}
