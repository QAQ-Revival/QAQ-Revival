import { t } from "../../../shared/i18n/index.mjs";
import { getCharacterUsageStorageKey } from "../../lib/batchImportPlan.js";
import { useModGallery, DEFAULT_DETAIL_WIDTH } from "./hooks/useModGallery.js";
import { useModPreview } from "./hooks/useModPreview.js";
import { ModPreviewNavigation } from "./components/ModPreviewNavigation.jsx";
import { useModOrdering } from "./hooks/useModOrdering.js";
import { useModFocus } from "./hooks/useModFocus.js";
import { useModContextActions } from "./hooks/useModContextActions.js";
import { useAppearanceActions } from "./hooks/useAppearanceActions.js";
import { useModEditing } from "./hooks/useModEditing.js";
import { useMarkedMods } from "./hooks/useMarkedMods.js";
import { useModNaming } from "./hooks/useModNaming.js";
import { useModTags } from "./hooks/useModTags.js";
import { useModImport } from "./hooks/useModImport.js";
import { TagManagerDialog } from "./components/TagManagerDialog.jsx";
import { AiNameProgress } from "./components/AiNameProgress.jsx";
import { AiNameDialog } from "./components/AiNameDialog.jsx";
import { AiTagDialog } from "./components/AiTagDialog.jsx";
import { IniRollbackDialog } from "./components/IniRollbackDialog.jsx";
import { ModContextMenu } from "./components/ModContextMenu.jsx";
import { ArknightsLibraryNotice, ArknightsToolsDialog } from "../arknights/ArknightsTools.jsx";
import { ArknightsResourceEntries, OPERATOR_VIEWS, readOperatorView, saveOperatorView } from "../arknights/ArknightsResourceEntries.jsx";
import { ArknightsStoryContext, useStoryImpact } from "../arknights/ArknightsStoryRelations.jsx";
import { withResourceNames } from "../arknights/listed.js";
import { affectedStories, portraitsElsewhere } from "../arknights/storyRelations.js";
import { allContent, contentMenu, groupContent, matchesContent, previewOnly, conversionHint } from "../arknights/modLibrary.js";
import { RenameModDialog } from "./components/RenameModDialog.jsx";
import { MarkedModsToolbar } from "./components/MarkedModsToolbar.jsx";
import { MarkPasswordDialog } from "./components/MarkPasswordDialog.jsx";
import { ModDetailsPanel } from "./components/ModDetailsPanel.jsx";
import { ModLibraryPanel } from "./components/ModLibraryPanel.jsx";
import { DirectImportDialog } from "./components/DirectImportDialog.jsx";
import React from "react";
import { Icon } from "../../components/Icon.jsx";
import ReactDOM from "react-dom";
import { useCoalescedRefresh } from "../../hooks/useCoalescedRefresh.js";
import { crossLoaderConflicts, displacedBy, exclusiveModeOf, exclusivePreferences, isPrimaryLoaderMod } from "./model/modOverlap.js";
import { getModViewStateStorageKey, getModViewPreferenceStorageKey, getAppearanceSectionStorageKey, readModViewState, readModViewPreferences, DEFAULT_PREVIEW_ASPECT_RATIO, getModAppearanceSectionId, getAppearanceImportTargetName, previewAspectRatioCache, aiSuggestionCache, callAppearanceSectionApi } from "./model/modHelpers.js";
import { BASE_SECTION_ID, getSectionId, getSectionName } from "./model/appearanceSections.js";
import { buildLocalCollectionView } from "./model/localCollections.js";
import { collectionSelectionKey, readCollectionSelections } from "../../lib/collectionSelection.js";
import { countMods, loaderCounts, matchesLoader, shownMods } from "../../lib/modLoaders.js";
const ArknightsParts = React.lazy(() => import("../arknights/ArknightsParts.jsx"));
const ArknightsGameResources = React.lazy(() => import("../arknights/ArknightsModPreview.jsx").then(module => ({ default: module.ArknightsPreviewPane })));
function ModView({
  characterName,
  initialCounts,
  activeGameId,
  arknightsStories,
  loaderFilter: { loaders, filter: loaderFilter, setFilter: setLoaderFilter },
  managerTarget,
  onBack,
  devMode,
  onOpenPublishMod,
  onRequestMoveMod,
  dropTargetRef,
  onCharacterModsChanged
}) {
  const isWuwa = activeGameId === "wuthering-waves";
  const characterUsageStorageKey = getCharacterUsageStorageKey(activeGameId);
  const modViewStateStorageKey = getModViewStateStorageKey(activeGameId, characterName);
  const modViewPreferenceStorageKey = getModViewPreferenceStorageKey(activeGameId, characterName);
  const appearanceSectionStorageKey = getAppearanceSectionStorageKey(activeGameId, characterName);
  const initialViewState = React.useMemo(() => readModViewState(modViewStateStorageKey), [modViewStateStorageKey]);
  const initialViewPreferences = React.useMemo(() => readModViewPreferences(modViewPreferenceStorageKey), [modViewPreferenceStorageKey]);
  const [loadedMods, setMods] = React.useState([]);
  const gameNames = activeGameId === "arknights" && arknightsStories?.names;
  const mods = React.useMemo(() => gameNames ? loadedMods.map(mod => withResourceNames(mod, gameNames)) : loadedMods,
    [loadedMods, gameNames]);
  const [modsLoadError, setModsLoadError] = React.useState("");
  const [modsLoading, setModsLoading] = React.useState(true);
  const modsLoadedRef = React.useRef(false);
  const loadMods = useCoalescedRefresh(readMods);
  const [appearanceSections, setAppearanceSections] = React.useState([]);
  const [activeAppearanceSectionId, setActiveAppearanceSectionId] = React.useState(() => {
    try {
      return localStorage.getItem(appearanceSectionStorageKey) || BASE_SECTION_ID;
    } catch {
      return BASE_SECTION_ID;
    }
  });
  const activeAppearanceSectionIdRef = React.useRef(activeAppearanceSectionId);
  const [appearanceSectionBusy, setAppearanceSectionBusy] = React.useState(false);
  const [characterAliases, setCharacterAliases] = React.useState([]);
  const [selectedMod, setSelectedMod] = React.useState(null);
  const [renameModTarget, setRenameModTarget] = React.useState(null);
  const [arknightsMod, setArknightsMod] = React.useState(null);
  const selectedModRef = React.useRef(null);
  const [localCollectionsEnabled, setLocalCollectionsEnabled] = React.useState(() => initialViewPreferences.localCollectionsEnabled);
  const [selectedLocalCollectionVariants, setSelectedLocalCollectionVariants] = React.useState(() => readCollectionSelections(activeGameId, characterName));
  const [openLocalCollectionGalleryMenu, setOpenLocalCollectionGalleryMenu] = React.useState(null);
  const [focusPulseModName, setFocusPulseModName] = React.useState(null);
  const [showScrollTop, setShowScrollTop] = React.useState(false);
  const [detailCollapsed, setDetailCollapsed] = React.useState(false);
  const galleryAnchorRef = React.useRef(null);
  const [previewImage, setPreviewImage] = React.useState(null);
  const [previewImageAspectRatio, setPreviewImageAspectRatio] = React.useState(DEFAULT_PREVIEW_ASPECT_RATIO);
  const [imageKey, setImageKey] = React.useState(Date.now());
  const [toast, setToast] = React.useState(null);
  const modPreview = useModPreview({ activeGameId, characterName, selectedMod, selectedModRef, setMods, setPreviewImage, loadModDetails, setToast });
  const modPreviewRef = React.useRef(modPreview);
  modPreviewRef.current = modPreview;
  // What the page shows: in "all", Mods of a loader that is off are dormant. Changes still go to `mods`.
  const viewMods = React.useMemo(() => shownMods(mods, loaders, loaderFilter), [mods, loaders, loaderFilter]);
  const isArknights = activeGameId === "arknights";
  const storyImpact = useStoryImpact(arknightsStories);
  // An operator's page opens by part. A folder that is no operator has only whole Mods to show,
  // and a Mod the page is asked to reveal is shown in the list of Mods without changing the choice.
  const [arknightsView, setArknightsView] = React.useState(readOperatorView);
  React.useEffect(() => { setArknightsView(readOperatorView()); }, [characterName]);
  const arknightsViews = React.useMemo(() => {
    if (!isArknights) return [];
    const operator = Object.values(arknightsStories?.operators || {}).includes(characterName);
    const split = mods.some(mod => mod.arknightsScope?.bundles?.some(part => part.kind && part.kind !== "bundle"));
    return operator ? OPERATOR_VIEWS : split ? ["parts", "whole"] : ["whole"];
  }, [isArknights, arknightsStories?.operators, characterName, mods]);
  const operatorView = arknightsViews.includes(arknightsView) ? arknightsView : "whole";
  const chooseOperatorView = view => { saveOperatorView(view); setArknightsView(view); };
  const checkingDisplacement = React.useRef(false);
  // A toast can outlive the Mod and selection snapshots from the original click.
  const undoRef = React.useRef(undoDisplaced);
  undoRef.current = undoDisplaced;
  const [choice, setChoice] = React.useState(allContent);
  const autoImport = React.useRef(BASE_SECTION_ID);
  const menu = React.useMemo(() => isArknights ? contentMenu(viewMods, appearanceSections, choice) : null,
    [isArknights, viewMods, appearanceSections, choice]);
  const listKey = menu?.key || activeAppearanceSectionId;
  const {
    modSearchQuery,
    setModSearchQuery,
    selectedTagFilters,
    toggleTagFilter,
    clearTagFilters,
    sortMethod,
    setSortMethod,
    sortedMods,
    prioritizeEnabledMods,
    draggedMod,
    dragOverMod,
    setDragOverMod,
    handleModDragStart,
    handleModDragEnd,
    handleModDrop
  } = useModOrdering({
    characterName,
    mods: viewMods,
    activeAppearanceSectionId: listKey,
    contentFilter: menu?.matches,
    loaderFilter,
    setMods,
    setToast
  });
  // A Mod the page is asked to show, or that has just arrived, is never left hidden by the loader filter.
  function revealMod(mod) {
    if (!matchesLoader(mod, loaderFilter)) setLoaderFilter("");
    if (isArknights) setArknightsView("whole");
  }
  const loaderModCounts = React.useMemo(() => {
    const counts = countMods(mods);
    return { ...counts, ...loaderCounts(counts, "", loaders) };
  }, [mods, loaders]);
  const {
    fixRunning,
    reloadingMod,
    handleReloadMod,
    modContextMenu,
    setModContextMenu,
    iniRollbackBackups,
    iniRollbackConfirm,
    setIniRollbackConfirm,
    isDx12PakMod,
    openModSourceFolder,
    openModContextMenu,
    loadModIniBackups,
    requestRollbackModIni,
    confirmRollbackModIni,
    handleRequestMoveMod,
    handleFixMod
  } = useModContextActions({
    characterName,
    setToast,
    onRequestMoveMod,
    activeGameId
  });
  const {
    isEditingNotes,
    setIsEditingNotes,
    notesDraft,
    setNotesDraft,
    notesSaving,
    editingAliasSection,
    setEditingAliasSection,
    aliasDraft,
    setAliasDraft,
    aliasSaving,
    handleSaveModNotes,
    handleSaveHotkeyAlias,
  } = useModEditing({
    selectedMod,
    setToast,
    setSelectedMod,
    setMods,
    characterName,
    loadModDetails
  });
  const {
    markModeUnlocked,
    setMarkModeUnlocked,
    showMarkPasswordModal,
    setShowMarkPasswordModal,
    markPasswordInput,
    setMarkPasswordInput,
    markPasswordError,
    setMarkPasswordError,
    markedMods,
    markDestFolder,
    markMoveRecord,
    markMoving,
    showMarkToolbar,
    setShowMarkToolbar,
    handleMarkMod,
    handleMarkPasswordSubmit,
    handleSelectDestFolder,
    handleMoveMarkedMods,
    handleRestoreMarkedMods,
    handleClearAllMarks
  } = useMarkedMods({
    devMode,
    activeGameId,
    characterName,
    setToast,
    loadMods
  });
  const {
    modTags,
    setModTags,
    tagInput,
    setTagInput,
    serverTags,
    tagSaving,
    showTagSuggestions,
    setShowTagSuggestions,
    aiTagLoading,
    aiTagSuggestions,
    setAiTagSuggestions,
    showAiTagModal,
    setShowAiTagModal,
    aiTagStage,
    aiTagElapsedSeconds,
    setAiTagElapsedSeconds,
    aiTagEmptyReason,
    showTagManagerModal,
    setShowTagManagerModal,
    tagManagerAdminKey,
    setTagManagerAdminKey,
    newTagName,
    setNewTagName,
    newTagColor,
    setNewTagColor,
    tagManagerLoading,
    editingTagId,
    setEditingTagId,
    editingTagName,
    setEditingTagName,
    editingTagColor,
    setEditingTagColor,
    saveModTags,
    addTagFromInput,
    handleAiSuggestTags,
    applyAiSuggestions,
    applyAiTags,
    reloadServerTags,
    handleCreateTag,
    handleUpdateTag,
    handleDeleteTag
  } = useModTags({
    devMode,
    selectedMod,
    activeGameId,
    setToast,
    characterName,
    mods
  });
  const [hotkeyGroups, setHotkeyGroups] = React.useState([]);
  const detailRequestRef = React.useRef(0);
  const [isRefreshingHotkeys, setIsRefreshingHotkeys] = React.useState(false);
  React.useEffect(() => {
    selectedModRef.current = selectedMod;
  }, [selectedMod]);
  const [showDeleteModal, setShowDeleteModal] = React.useState(false);
  const [modToDelete, setModToDelete] = React.useState(null);
  const appearanceSectionsWithStats = React.useMemo(() => {
    const source = Array.isArray(appearanceSections) ? appearanceSections : [];
    const definitions = source.length > 0 ? source.map(section => ({
      ...section,
      id: getSectionId(section),
      sectionId: getSectionId(section)
    })) : [{
      id: BASE_SECTION_ID,
      sectionId: BASE_SECTION_ID,
      kind: "base",
      nameZh: t("mods.sections.originalCharacter"),
      nameEn: "Default"
    }];
    if (!definitions.some(section => getSectionId(section) === BASE_SECTION_ID)) {
      definitions.unshift({
        id: BASE_SECTION_ID,
        sectionId: BASE_SECTION_ID,
        kind: "base",
        nameZh: t("mods.sections.originalCharacter"),
        nameEn: "Default"
      });
    }
    // What the sections show follows the loader filter; totalCount is what they hold.
    const stats = new Map(definitions.map(section => [getSectionId(section), {
      modCount: 0,
      enabledCount: 0,
      totalCount: 0
    }]));
    viewMods.forEach(mod => {
      const requestedId = getModAppearanceSectionId(mod);
      const sectionId = stats.has(requestedId) ? requestedId : BASE_SECTION_ID;
      const current = stats.get(sectionId);
      current.totalCount += 1;
      if (!matchesLoader(mod, loaderFilter)) return;
      current.modCount += 1;
      if (mod.enabled) current.enabledCount += 1;
      stats.set(sectionId, current);
    });
    return definitions.map(section => ({
      ...section,
      ...stats.get(getSectionId(section))
    }));
  }, [appearanceSections, loaderFilter, viewMods]);
  const activeAppearanceSection = React.useMemo(() => appearanceSectionsWithStats.find(section => getSectionId(section) === activeAppearanceSectionId) || appearanceSectionsWithStats[0], [activeAppearanceSectionId, appearanceSectionsWithStats]);
  const {
    newModFile,
    setNewModFile,
    newModName,
    setNewModName,
    openDirectImportReview,
    directImportReview,
    setDirectImportReview,
    updateDirectImportScanItem,
    setDirectImportPlanScanMode,
    setDirectImportPreviewItemSelected,
    updateDirectClassifyItem,
    setDirectClassifyInstallMode,
    handleStartDirectImportDecrypt,
    handleStartDirectImportInstall,
    handleAddMod,
    directImportTargetSectionName,
    directImportHasManagedInstall
  } = useModImport({
    setToast,
    characterName,
    activeAppearanceSectionIdRef: isArknights ? autoImport : activeAppearanceSectionIdRef,
    activeGameId,
    recordCharacterUsage,
    loadMods,
    appearanceSectionsWithStats,
    activeAppearanceSection: isArknights ? appearanceSectionsWithStats.find(section => getSectionId(section) === BASE_SECTION_ID) : activeAppearanceSection
  });
  React.useImperativeHandle(dropTargetRef, () => ({
    review: items => openDirectImportReview(items, { appearanceSectionId: isArknights ? BASE_SECTION_ID : activeAppearanceSectionId }),
    async setPreview(imagePath) {
      if (!selectedMod || detailCollapsed) return;
      try {
        const result = await window.api.setModPreview(characterName, selectedMod.name, imagePath);
        if (!result?.success) throw Error(result?.error || t("common.errors.unknown"));
        if (selectedModRef.current?.path !== selectedMod.path) return;
        setImageKey(Date.now());
        if (result.previewUrl) setPreviewImage(result.previewUrl);
        else loadModDetails(selectedMod.name);
        setToast({ type: "success", message: t("mods.preview.updated") });
      } catch (error) {
        setToast({ type: "error", message: t("mods.preview.saveFailed", { error: error.message }) });
      }
    }
  }));
  const activeAppearanceSectionName = isArknights ? characterName : getSectionName(activeAppearanceSection);
  // Loaders that run side by side, each with enabled Mods for the same appearance section of this character.
  const loaderConflicts = React.useMemo(() => crossLoaderConflicts(mods, loaders).map(conflict => ({
    ...conflict,
    sectionName: getSectionName(appearanceSectionsWithStats.find(section => getSectionId(section) === conflict.sectionId) || { sectionId: conflict.sectionId })
  })), [mods, loaders, appearanceSectionsWithStats]);
  const activeAppearanceImportTargetName = isArknights ? characterName : getAppearanceImportTargetName(activeAppearanceSection);
  const activeAppearanceEmptyHint = isArknights || getSectionId(activeAppearanceSection) === BASE_SECTION_ID ? t("mods.sections.detectOnDropHint") : t("mods.sections.currentSectionDropHint");
  const activeAppearanceHasMods = isArknights ? viewMods.length > 0 : Number(activeAppearanceSection?.totalCount || 0) > 0;
  const appearanceFiltersActive = Boolean(modSearchQuery.trim()) || selectedTagFilters.size > 0 || !!loaderFilter;
  const localCollectionView = React.useMemo(() => buildLocalCollectionView(sortedMods, characterName, selectedLocalCollectionVariants, characterAliases), [sortedMods, characterName, selectedLocalCollectionVariants, characterAliases]);
  const ordered = localCollectionsEnabled ? localCollectionView.displayMods : sortedMods;
  const grouped = React.useMemo(() => menu ? groupContent(ordered, menu.type) : null, [ordered, menu?.type]);
  const displayMods = grouped?.mods || ordered;
  const appearanceFilterHasNoMatches = displayMods.length === 0 && activeAppearanceHasMods && appearanceFiltersActive;
  const selectedLocalCollection = selectedMod?.path ? localCollectionView.collectionByPath.get(selectedMod.path) || null : null;
  const conflictMap = React.useMemo(() => Object.fromEntries(mods.filter(mod => mod.conflicts?.length).map(mod => [mod.name, mod.conflicts.map(conflict => ({ hash: conflict.hash, otherMods: conflict.mods.filter(name => name !== mod.name) }))])), [mods]);
  const [confirmingConflicts, setConfirmingConflicts] = React.useState(false);
  // Toggles waiting in the main-process queue, by Mod name (true enables).
  // Requests sent from this window stay in localToggles until their own reply
  // arrives, so a switch never flashes back between the queue event and it.
  const [serverToggleQueue, setServerToggleQueue] = React.useState({ version: -1, items: {} });
  const [localToggles, setLocalToggles] = React.useState({});
  const localTogglesRef = React.useRef({});
  const toggleRequestsRef = React.useRef(new Map());
  // The details panel follows finished toggles before the next full refresh re-selects the Mod.
  const liveSelectedMod = React.useMemo(() => selectedMod && (viewMods.find(mod => mod.name === selectedMod.name) || selectedMod), [viewMods, selectedMod]);
  const queuedToggles = React.useMemo(() => ({ ...serverToggleQueue.items, ...localToggles }), [serverToggleQueue, localToggles]);
  const [showConflictDetail, setShowConflictDetail] = React.useState(null);
  const [exclusiveMode, setExclusiveMode] = React.useState(() => exclusiveModeOf(initialViewPreferences));
  React.useEffect(() => {
    const prefs = readModViewPreferences(modViewPreferenceStorageKey);
    setLocalCollectionsEnabled(prefs.localCollectionsEnabled);
    setExclusiveMode(exclusiveModeOf(prefs));
    setOpenLocalCollectionGalleryMenu(null);
    setSelectedLocalCollectionVariants(readCollectionSelections(activeGameId, characterName));
  }, [modViewPreferenceStorageKey]);
  React.useEffect(() => {
    function syncWindowSelection(event) {
      if (event.key === appearanceSectionStorageKey && appearanceSections.some(section => getSectionId(section) === event.newValue)) {
        setActiveAppearanceSectionId(event.newValue);
        if (isArknights) setChoice({ type: "all", detail: event.newValue });
      }
      if (event.key === modViewPreferenceStorageKey) setExclusiveMode(exclusiveModeOf(readModViewPreferences(event.key)));
      if (event.key === collectionSelectionKey(activeGameId, characterName)) {
        const next = readCollectionSelections(activeGameId, characterName);
        setSelectedLocalCollectionVariants(next);
        const name = next[selectedLocalCollection?.identity];
        const variant = mods.find(mod => mod.name === name);
        if (variant) setSelectedMod(variant);
      }
    }
    window.addEventListener("storage", syncWindowSelection);
    return () => window.removeEventListener("storage", syncWindowSelection);
  }, [appearanceSectionStorageKey, modViewPreferenceStorageKey, appearanceSections, activeGameId, characterName, selectedLocalCollection?.identity, mods]);
  const [batchMode, setBatchMode] = React.useState(false);
  const [selectedMods, setSelectedMods] = React.useState(new Set());
  const {
    viewMode,
    setGalleryDetailWidth,
    isResizingGallery,
    setIsResizingGallery,
    galleryContainerRef,
    maxDetailWidth,
    minDetailWidth,
    visibleDetailWidth,
    toggleViewMode
  } = useModGallery({
    setBatchMode,
    setSelectedMods
  });
  React.useEffect(() => {
    if (!openLocalCollectionGalleryMenu) return void 0;
    function handleDocClick(event) {
      if (event?.target?.closest?.(".local-collection-gallery-menu")) return;
      setOpenLocalCollectionGalleryMenu(null);
    }
    function handleKey(event) {
      if (event.key === "Escape") setOpenLocalCollectionGalleryMenu(null);
    }
    document.addEventListener("mousedown", handleDocClick);
    document.addEventListener("keydown", handleKey);
    return () => {
      document.removeEventListener("mousedown", handleDocClick);
      document.removeEventListener("keydown", handleKey);
    };
  }, [openLocalCollectionGalleryMenu]);
  React.useEffect(() => {
    setOpenLocalCollectionGalleryMenu(null);
  }, [characterName, viewMode, localCollectionsEnabled]);
  function toggleLocalCollectionsEnabled() {
    setLocalCollectionsEnabled(prev => {
      const next = !prev;
      persistModViewPreferences({
        localCollectionsEnabled: next
      });
      if (!next) {
        setOpenLocalCollectionGalleryMenu(null);
      }
      return next;
    });
  }
  const [showImageLightbox, setShowImageLightbox] = React.useState(false);
  const [pakToggleProgress, setPakToggleProgress] = React.useState(null);
  const pakToggleProgressTimerRef = React.useRef(null);
  const [devInfoBusy, setDevInfoBusy] = React.useState(false);
  const modsListRef = React.useRef(null);
  const scrollRafRef = React.useRef(null);
  const handledManagerTargetRef = React.useRef(null);
  const pendingFocusRef = React.useRef(null);
  const enabledFocusCursorRef = React.useRef(-1);
  const focusPulseTimerRef = React.useRef(null);
  const modViewUnmountedRef = React.useRef(false);
  const characterNameRef = React.useRef(characterName);
  const scrollRestoredRef = React.useRef(false);
  const selectedModPathRef = React.useRef(null);
  React.useRef(0);
  const [modsLoadVersion, setModsLoadVersion] = React.useState(0);
  const {
    selectLocalCollectionVariant,
    focusNextEnabledMod,
    captureGalleryAnchor
  } = useModFocus({
    activeGameId,
    modsListRef,
    setFocusPulseModName,
    focusPulseTimerRef,
    setOpenLocalCollectionGalleryMenu,
    setSelectedLocalCollectionVariants,
    viewMode,
    selectedMod,
    setSelectedMod,
    setDetailCollapsed,
    displayMods,
    enabledFocusCursorRef,
    setToast,
    pendingFocusRef,
    characterName,
    modsLoadVersion,
    sortMethod,
    galleryAnchorRef,
    detailCollapsed,
    managerTarget,
    mods,
    handledManagerTargetRef,
    revealMod: mod => {
      revealMod(mod);
      if (activeGameId !== "arknights") return;
      setModSearchQuery("");
      clearTagFilters();
      setDetailCollapsed(false);
      setBatchMode(false);
      setSelectedMods(new Set());
      if (!menu.matches(mod)) {
        setChoice(allContent);
        return false;
      }
    },
    activeAppearanceSectionId: listKey
  });
  const {
    selectAppearanceSection,
    handleSaveCustomAppearanceSection,
    handleDeleteCustomAppearanceSection,
    handleAssignSelectedModAppearanceSection
  } = useAppearanceActions({
    activeAppearanceSectionIdRef,
    setActiveAppearanceSectionId,
    appearanceSectionStorageKey,
    setAppearanceSectionBusy,
    characterName,
    loadMods,
    setToast,
    selectedMod,
    appearanceSectionsWithStats,
    pendingFocusRef,
    modsLoadVersion
  });
  const {
    isRenamingMod,
    setIsRenamingMod,
    renameModDraft,
    setRenameModDraft,
    renameModSaving,
    aiNameLoading,
    aiNameResult,
    setAiNameResult,
    showAiNameModal,
    aiNameTaskTarget,
    aiNameTaskResult,
    aiNameTaskError,
    aiNameModalMinimized,
    aiNameStage,
    aiNameElapsedSeconds,
    minimizeAiNameModal,
    expandAiNameModal,
    closeAiNameTask,
    handleAiSuggestName,
    handleSaveModRename,
    handleRenameMod,
    applyAiName
  } = useModNaming({
    mods,
    setSelectedMod,
    selectedMod,
    characterName,
    activeGameId,
    serverTags,
    reloadServerTags,
    setToast,
    selectedModPathRef,
    pendingFocusRef,
    modsListRef,
    modsLoadVersion,
    loadMods
  });
  modViewUnmountedRef.current = false;
  characterNameRef.current = characterName;
  selectedModPathRef.current = selectedMod?.path || null;
  activeAppearanceSectionIdRef.current = activeAppearanceSectionId;
  React.useEffect(() => {
    if (!modsLoadedRef.current) return;
    const validSection = appearanceSectionsWithStats.some(section => getSectionId(section) === activeAppearanceSectionId);
    if (!validSection) {
      setActiveAppearanceSectionId(BASE_SECTION_ID);
      return;
    }
    try {
      localStorage.setItem(appearanceSectionStorageKey, activeAppearanceSectionId);
    } catch {}
  }, [activeAppearanceSectionId, appearanceSectionStorageKey, appearanceSectionsWithStats]);
  React.useEffect(() => {
    const sectionMods = mods.filter(mod => (menu ? menu.matches(mod) : getModAppearanceSectionId(mod) === activeAppearanceSectionId) && matchesLoader(mod, loaderFilter));
    setSelectedMod(current => {
      if (current && (menu ? menu.matches(current) : getModAppearanceSectionId(current) === activeAppearanceSectionId) && matchesLoader(current, loaderFilter)) {
        return sectionMods.find(mod => mod.path === current.path || mod.name === current.name) || sectionMods[0] || null;
      }
      return (menu && sectionMods.find(mod => mod.enabled)) || sectionMods[0] || null;
    });
    setDetailCollapsed(false);
    setOpenLocalCollectionGalleryMenu(null);
    setBatchMode(false);
    setSelectedMods(new Set());
    enabledFocusCursorRef.current = -1;
    if (modsListRef.current) modsListRef.current.scrollTop = 0;
  }, [listKey, loaderFilter]);
  function persistModViewState(nextPartialState = {}) {
    try {
      const currentState = readModViewState(modViewStateStorageKey);
      sessionStorage.setItem(modViewStateStorageKey, JSON.stringify({
        ...currentState,
        ...nextPartialState
      }));
    } catch {}
  }
  function persistModViewPreferences(nextPartialPreferences = {}) {
    try {
      const currentPreferences = readModViewPreferences(modViewPreferenceStorageKey);
      localStorage.setItem(modViewPreferenceStorageKey, JSON.stringify({
        ...currentPreferences,
        ...nextPartialPreferences
      }));
    } catch {}
  }
  function recordCharacterUsage(increment = 1) {
    if (!increment) return;
    try {
      const raw = localStorage.getItem(characterUsageStorageKey);
      const parsed = raw ? JSON.parse(raw) : {};
      parsed[characterName] = Number(parsed[characterName] || 0) + increment;
      localStorage.setItem(characterUsageStorageKey, JSON.stringify(parsed));
    } catch {}
  }
  React.useEffect(() => window.api.onModToggleQueue?.(data => {
    if (data.gameId !== activeGameId || data.characterName !== characterName) return;
    acceptToggleQueue(data);
    if (data.applied?.length) setMods(prev => patchModStates(prev, data.applied.map(item => [item.modName, { enabled: item.enabled, pendingEnabled: false }])));
  }), [characterName, activeGameId]);
  React.useEffect(() => {
    setServerToggleQueue({ version: -1, items: {} });
    localTogglesRef.current = {};
    setLocalToggles({});
    loadMods({
      syncCharacterCache: true,
      conflictDelay: 650
    });
    const cleanup = window.api.onModsChanged?.(data => {
      if (data.gameId && data.gameId !== activeGameId) return;
      if (data.reason === "mod-preview-changed" && data.characterName === characterName) {
        modPreviewRef.current.onPreviewChanged(data);
        return;
      }
      if (data.characterName === characterName || data.characterName === "__all__") {
        loadMods({
          syncCharacterCache: true,
          conflictDelay: 900
        });
      }
    });
    return () => {
      if (cleanup) cleanup();
    };
  }, [characterName]);
  React.useEffect(() => window.api.onHotkeysChanged?.(data => {
    const selected = selectedModRef.current;
    if (data.gameId !== activeGameId || !selected) return;
    if (data.characterName !== "__all__" && data.characterName !== characterName) return;
    if (data.modName && data.modName !== selected.name) return;
    loadModDetails(selected.name);
  }), [characterName, activeGameId]);
  React.useEffect(() => {
    enabledFocusCursorRef.current = -1;
  }, [characterName, sortMethod, modSearchQuery, selectedTagFilters]);
  React.useLayoutEffect(() => {
    if (displayMods.length > 0 && modsListRef.current && !scrollRestoredRef.current) {
      scrollRestoredRef.current = true;
      modsListRef.current.scrollTop = initialViewState.scrollTop || 0;
    }
  }, [initialViewState.scrollTop, displayMods]);
  React.useEffect(() => {
    persistModViewState({
      selectedModName: selectedMod?.name || null
    });
  }, [modViewStateStorageKey, selectedMod?.name]);
  React.useEffect(() => {
    if (!selectedLocalCollection?.identity || !selectedMod?.name) return;
    setSelectedLocalCollectionVariants(prev => prev[selectedLocalCollection.identity] === selectedMod.name ? prev : {
      ...prev,
      [selectedLocalCollection.identity]: selectedMod.name
    });
  }, [selectedLocalCollection?.identity, selectedMod?.name, activeGameId, characterName]);
  React.useEffect(() => {
    return () => {
      modViewUnmountedRef.current = true;
      clearTimeout(focusPulseTimerRef.current);
    };
  }, []);
  React.useEffect(() => {
    const cleanup = window.api.onNevernessPakToggleProgress?.(progress => {
      if (!progress || progress.characterName !== characterName) return;
      clearTimeout(pakToggleProgressTimerRef.current);
      setPakToggleProgress(progress);
      if (progress.status === "done" || progress.status === "error") {
        pakToggleProgressTimerRef.current = setTimeout(() => setPakToggleProgress(null), 1100);
      }
    });
    return () => {
      if (cleanup) cleanup();
      clearTimeout(pakToggleProgressTimerRef.current);
    };
  }, [characterName]);
  React.useEffect(() => {
    if (!aiTagLoading) return void 0;
    const startedAt = Date.now();
    setAiTagElapsedSeconds(0);
    const timer = setInterval(() => {
      setAiTagElapsedSeconds(Math.floor((Date.now() - startedAt) / 1e3));
    }, 1e3);
    return () => clearInterval(timer);
  }, [aiTagLoading]);
  React.useEffect(() => {
    if (!selectedMod) return;
    const handlePaste = e => {
      const active = document.activeElement;
      if (active && (active.tagName === "INPUT" || active.tagName === "TEXTAREA" || active.isContentEditable)) {
        return;
      }
      const items = e.clipboardData?.items;
      if (!items) return;
      for (const item of items) {
        if (item.type && item.type.startsWith("image/")) {
          const blob = item.getAsFile();
          if (!blob) continue;
          e.preventDefault();
          const reader = new FileReader();
          reader.onload = async () => {
            try {
              const dataUrl = reader.result;
              const result = await window.api.setModPreviewFromData(characterName, selectedMod.name, dataUrl);
              if (result?.success) {
                previewAspectRatioCache.delete(selectedMod.path || selectedMod.name);
                setImageKey(Date.now());
                if (result.previewUrl) setPreviewImage(result.previewUrl);else loadModDetails(selectedMod.name);
                setToast({
                  type: "success",
                  message: t("mods.preview.pasted")
                });
              } else {
                setToast({
                  type: "error",
                  message: t("mods.preview.pasteFailed", {
                    error: result?.error || t("common.errors.unknown")
                  })
                });
              }
            } catch (err) {
              setToast({
                type: "error",
                message: t("mods.preview.pasteException", {
                  message: err?.message || String(err)
                })
              });
            }
          };
          reader.readAsDataURL(blob);
          return;
        }
      }
      setToast({
        type: "info",
        message: t("mods.preview.clipboardNoImage")
      });
    };
    window.addEventListener("paste", handlePaste);
    return () => window.removeEventListener("paste", handlePaste);
  }, [selectedMod, characterName]);
  React.useEffect(() => {
    setIsRenamingMod(false);
    setRenameModDraft("");
    setIsEditingNotes(false);
    setNotesDraft("");
    setEditingAliasSection(null);
    setAliasDraft("");
  }, [selectedMod?.path]);
  React.useEffect(() => {
    if (selectedMod) {
      setPreviewImage(selectedMod.previewUrl || null);
      const cachedAspectRatio = previewAspectRatioCache.get(selectedMod.path || selectedMod.name);
      if (cachedAspectRatio) setPreviewImageAspectRatio(cachedAspectRatio);
      loadModDetails(selectedMod.name);
      const cached = aiSuggestionCache.get(selectedMod.path);
      if (cached) {
        setAiNameResult(cached);
      } else if (devMode) {
        setAiNameResult(null);
        window.api.devLoadAiSuggestCache({
          modPath: selectedMod.path
        }).then(r => {
          if (r?.result && r.result.groups) {
            aiSuggestionCache.set(selectedMod.path, r.result);
            setAiNameResult(r.result);
          }
        }).catch(() => {});
      } else {
        setAiNameResult(null);
      }
    } else {
      setPreviewImage(null);
      setPreviewImageAspectRatio(DEFAULT_PREVIEW_ASPECT_RATIO);
      detailRequestRef.current++;
      setHotkeyGroups([]);
      setIsRefreshingHotkeys(false);
      setAiNameResult(null);
    }
  }, [selectedMod]);
  React.useEffect(() => {
    if (toast) {
      // A toast with an action stays long enough to reach it.
      const timer = setTimeout(() => setToast(null), toast.action ? 8e3 : 3e3);
      return () => clearTimeout(timer);
    }
  }, [toast]);
  async function readMods({
    syncCharacterCache = false
  } = {}, isCurrent) {
    setModsLoading(true);
    try {
      const result = await window.api.getMods(characterName);
      if (!isCurrent()) return;
      if (!result?.success) throw new Error(result?.error || t("mods.errors.read"));
      setModsLoadError("");
      if (result.toggleQueue) acceptToggleQueue(result.toggleQueue);
      const nextMods = Array.isArray(result.mods) ? result.mods : [];
      let nextSections = Array.isArray(result.sections) ? result.sections : [];
      if (nextSections.length === 0 && window.api?.getCharacterSections) {
        try {
          const sectionResult = await callAppearanceSectionApi("list", {
            characterName
          });
          nextSections = Array.isArray(sectionResult?.sections) ? sectionResult.sections : Array.isArray(sectionResult) ? sectionResult : [];
        } catch (_) {}
      }
      if (!isCurrent()) return;
      const availableSectionIds = new Set(nextSections.map(getSectionId));
      const requestedSectionId = activeAppearanceSectionIdRef.current || BASE_SECTION_ID;
      let targetSectionId = availableSectionIds.size === 0 || availableSectionIds.has(requestedSectionId) ? requestedSectionId : BASE_SECTION_ID;
      // Open a populated section on entry; later refreshes preserve a section
      // the user deliberately selected, including an empty import target.
      if (!isArknights && !modsLoadedRef.current && nextMods.length > 0 && !nextMods.some(mod => getModAppearanceSectionId(mod) === targetSectionId)) {
        const populatedSection = nextSections.find(section => nextMods.some(mod => getModAppearanceSectionId(mod) === getSectionId(section)));
        if (populatedSection) targetSectionId = getSectionId(populatedSection);
      }
      const knownNames = new Set(mods.map(mod => mod.name));
      const hidden = nextMods.find(mod => !matchesLoader(mod, loaderFilter) && (mod.name === pendingFocusRef.current?.modName || modsLoadedRef.current && !knownNames.has(mod.name)));
      if (hidden) revealMod(hidden);
      const visibleLoader = hidden ? "" : loaderFilter;
      const arriving = menu && nextMods.find(mod => mod.name === pendingFocusRef.current?.modName || (modsLoadedRef.current && !knownNames.has(mod.name)));
      const nextFilter = menu && arriving && !menu.matches(arriving) ? allContent : menu;
      if (nextFilter === allContent) setChoice(allContent);
      modsLoadedRef.current = true;
      if (targetSectionId !== activeAppearanceSectionIdRef.current) {
        activeAppearanceSectionIdRef.current = targetSectionId;
        setActiveAppearanceSectionId(targetSectionId);
      }
      setAppearanceSections(nextSections);
      setMods(nextMods);
      setCharacterAliases(Array.isArray(result.characterAliases) ? result.characterAliases : []);
      if (syncCharacterCache) {
        onCharacterModsChanged?.({
          characterName,
          mods: nextMods
        });
      }
      setModsLoadVersion(prev => prev + 1);
      setSelectedMod(prev => {
        const sectionMods = nextMods.filter(mod => (nextFilter ? matchesContent(mod, nextFilter) : getModAppearanceSectionId(mod) === targetSectionId) && matchesLoader(mod, visibleLoader));
        if (sectionMods.length === 0) return null;
        const preferredName = pendingFocusRef.current?.modName || prev?.name || initialViewState.selectedModName;
        const restoredMod = preferredName ? sectionMods.find(mod => mod.name === preferredName) : null;
        const stillExists = sectionMods.find(mod => mod.name === prev?.name);
        const visible = nextFilter ? groupContent(sectionMods, nextFilter.type).mods : sectionMods;
        const selected = restoredMod || stillExists || (nextFilter && visible.find(mod => mod.enabled)) || visible[0];
        if (!prev && !pendingFocusRef.current?.modName) {
          const selections = readCollectionSelections(activeGameId, characterName);
          const collection = buildLocalCollectionView(sectionMods, characterName, selections, result.characterAliases || []).collectionByPath.get(selected.path);
          return sectionMods.find(mod => mod.name === selections[collection?.identity]) || selected;
        }
        return selected;
      });
    } catch (error) {
      if (!isCurrent()) return;
      setModsLoadError(error?.message || String(error));
      setCharacterAliases([]);
      pendingFocusRef.current = null;
    } finally {
      if (isCurrent()) setModsLoading(false);
    }
  }
  function toggleBatchSelect(modName) {
    setSelectedMods(prev => {
      const next = new Set(prev);
      if (next.has(modName)) next.delete(modName);else next.add(modName);
      return next;
    });
  }
  function selectAllMods() {
    setSelectedMods(new Set(displayMods.map(m => m.name)));
  }
  function deselectAllMods() {
    setSelectedMods(new Set());
  }
  function acceptToggleQueue(state) {
    setServerToggleQueue(prev => state.version < prev.version ? prev : { version: state.version, items: Object.fromEntries((state.items || []).map(item => [item.modName, item.enable])) });
  }
  function patchModStates(list, patches) {
    const byName = new Map(patches);
    return list.map(mod => byName.has(mod.name) ? { ...mod, ...byName.get(mod.name) } : mod);
  }
  function setLocalToggle(modName, enable) {
    const next = { ...localTogglesRef.current };
    if (enable === undefined) delete next[modName]; else next[modName] = enable;
    localTogglesRef.current = next;
    setLocalToggles(next);
  }
  function queuedToggleFor(modName) {
    return localTogglesRef.current[modName] ?? serverToggleQueue.items[modName];
  }
  // Queues one Mod without waiting for it; the main process batches requests
  // and refreshes every window once the batch is done.
  function requestToggle(modName, enable, options) {
    const requestCharacter = characterName;
    setLocalToggle(modName, enable);
    const request = window.api.toggleMod(requestCharacter, modName, enable, options).catch(error => ({ success: false, error: error?.message || String(error) })).then(result => {
      if (characterNameRef.current === requestCharacter) {
        if (toggleRequestsRef.current.get(modName) === request) {
          toggleRequestsRef.current.delete(modName);
          setLocalToggle(modName, undefined);
        }
        if (result.pending) setMods(prev => patchModStates(prev, [[modName, { pendingEnabled: true }]]));
        else if (result.cancelledPending) setMods(prev => patchModStates(prev, [[modName, { pendingEnabled: false }]]));
        else if (result.success) setMods(prev => patchModStates(prev, [[modName, { enabled: enable, pendingEnabled: false }]]));
        if (result.displaced?.length) setMods(prev => patchModStates(prev, result.displaced.map(name => [name, { enabled: false, pendingEnabled: false }])));
      }
      return result;
    });
    toggleRequestsRef.current.set(modName, request);
    return request;
  }
  function showQueuedToast(enable) {
    setToast({ type: "info", message: t(enable ? "mods.queue.enabling" : "mods.queue.disabling") });
  }
  async function confirmStoryChanges(names, enable, opposite = [], displaceFor) {
    const change = (modName, value) => ({ characterName, modName, enable: value, mod: mods.find(item => item.name === modName) });
    // In part mode only the loader knows which other Mods actually conflict.
    // Avoid a second conflict read when none could affect a shared story unit.
    if (displaceFor && arknightsStories) {
      if (checkingDisplacement.current) return false;
      const candidates = mods.filter(mod => mod.enabled && mod.name !== displaceFor)
        .map(mod => ({ characterName, modName: mod.name, mod, enable: false }));
      if (candidates.length && (!arknightsStories.ready || affectedStories(arknightsStories, candidates).length)) {
        checkingDisplacement.current = true;
        try {
          const result = await window.api.refreshCharacters({ arknightsSubjects: true, characterName, displaceFor });
          if (modViewUnmountedRef.current || characterNameRef.current !== characterName || queuedToggleFor(displaceFor) !== undefined) return false;
          if (!result?.success || !Array.isArray(result.displaced)) throw Error(result?.error || t("mods.errors.read"));
          opposite = result.displaced;
        } catch (error) {
          setToast({ type: "error", message: error.message });
          return false;
        } finally {
          checkingDisplacement.current = false;
        }
      }
    }
    return storyImpact.confirm([...names.map(name => change(name, enable)), ...opposite.map(name => change(name, !enable))]);
  }
  async function batchToggle(enable) {
    const targets = [...selectedMods].filter(modName => {
      const mod = viewMods.find(item => item.name === modName);
      return mod && !mod.dormant && !(enable && isArknights && previewOnly(mod)) && !(enable ? mod.enabled : !mod.enabled && !mod.pendingEnabled) && queuedToggleFor(modName) === undefined;
    });
    if (isArknights && !(await confirmStoryChanges(targets, enable))) return;
    setSelectedMods(new Set());
    const results = await Promise.all(targets.map(modName => requestToggle(modName, enable)));
    const count = results.filter(result => result.success && !result.cancelledPending).length;
    const failed = results.find(result => !result.success && !result.pending);
    recordCharacterUsage(count);
    if (failed) setToast({ type: "error", message: failed.error });
    else if (results.some(result => result.pending)) setToast({ type: "warning", message: t("mods.conflicts.confirmToast") });
    else if (count) setToast({ type: "success", message: t("mods.status.batchToggled", { status: enable ? t("common.actions.enable") : t("common.actions.disable"), count }) });
  }
  async function batchDelete() {
    if (!confirm(t("mods.delete.confirmSelected", {
      size: selectedMods.size
    }))) return;
    let count = 0;
    for (const modName of selectedMods) {
      try {
        await window.api.deleteMod(characterName, modName);
        count++;
      } catch (e) {
        console.error(`Failed to delete ${modName}:`, e);
      }
    }
    setToast({
      type: "success",
      message: t("mods.delete.selectedRecycled", {
        count
      })
    });
    setSelectedMods(new Set());
    setSelectedMod(null);
    await loadMods({
      syncCharacterCache: count > 0,
      conflictDelay: 900
    });
  }
  async function loadModDetails(name, refresh = false) {
    const requestId = ++detailRequestRef.current;
    const previewRevision = modPreview.revision.current;
    const isCurrent = () => requestId === detailRequestRef.current && !modViewUnmountedRef.current && characterNameRef.current === characterName && selectedModRef.current?.name === name;
    setIsRefreshingHotkeys(refresh);
    setEditingAliasSection(null);
    try {
      const result = await window.api.getModDetails(characterName, name, refresh, activeGameId);
      if (!isCurrent()) return;
      if (result.success) {
        modPreview.acceptDetails(result, previewRevision);
        setHotkeyGroups((Array.isArray(result.hotkeyGroups) ? result.hotkeyGroups : [{
          name,
          hotkeys: result.hotkeys || []
        }]).filter(group => group.hotkeys?.length));
        if (refresh) setToast({
          type: "success",
          message: t("mods.hotkeys.refreshed")
        });
      } else {
        setHotkeyGroups([]);
        setToast({
          type: "error",
          message: result.error || t("mods.errors.readDetails")
        });
      }
    } catch (error) {
      if (!isCurrent()) return;
      setHotkeyGroups([]);
      console.error("Failed to load mod details:", error);
      setToast({
        type: "error",
        message: error.message || t("mods.errors.readDetails")
      });
    } finally {
      if (isCurrent()) {
        setIsRefreshingHotkeys(false);
      }
    }
  }
  function selectContent(next) {
    setChoice(next);
    // The overlay still browses appearances. Only a real appearance choice
    // is shared with it, never a content type or a language.
    if (next.detail && appearanceSections.some(section => getSectionId(section) === next.detail)) selectAppearanceSection(next.detail);
  }
  async function handleToggle(modName, currentStatus, e) {
    if (e) e.stopPropagation();
    // Its own switch would change nothing that shows here, or that the next launch loads.
    const target = mods.find(mod => mod.name === modName);
    if (isArknights && target && previewOnly(target)) return setToast({ type: "info", message: conversionHint(target) });
    const dormant = viewMods.find(mod => mod.name === modName && mod.dormant);
    if (dormant) return setToast({ type: "info", message: t("mods.loaders.dormantHint", { loader: dormant.loaderLabel }) });
    const queued = queuedToggleFor(modName);
    if (queued !== undefined) return showQueuedToast(queued);
    const newState = !(currentStatus || target?.pendingEnabled);
    const displace = exclusiveMode === "part" && newState && isPrimaryLoaderMod(target, loaders);
    if (isArknights && !target?.pendingEnabled) {
      // Ask before queuing even the first automatic switch-off.
      const others = newState ? displacedBy(mods, target, exclusiveMode, loaders)
        .filter(mod => queuedToggleFor(mod.name) === undefined).map(mod => mod.name) : [];
      if (!(await confirmStoryChanges([modName], newState, others, displace && modName))) return;
    }
    pendingFocusRef.current = {
      characterName,
      modName,
      scrollTop: modsListRef.current?.scrollTop || 0,
      targetLoadVersion: modsLoadVersion + 1
    };
    // Single-select: the Mods switched off on the way (here, or by the main process in "part" mode) can be switched
    // back with one click on the toast.
    const displaced = [];
    if (exclusiveMode === "character" && newState) {
      for (const m of mods) {
        if (m.name === modName) continue;
        const queuedOther = queuedToggleFor(m.name);
        if (queuedOther === undefined && m.enabled) {
          requestToggle(m.name, false);
          displaced.push(m.name);
        }
        // A Mod still waiting to be enabled is switched off once it is done.
        else if (queuedOther === true) toggleRequestsRef.current.get(m.name)?.then(result => result.success && characterNameRef.current === characterName && requestToggle(m.name, false));
      }
    } else if (exclusiveMode === "part" && newState) {
      for (const m of displacedBy(mods, target, "part", loaders)) {
        if (queuedToggleFor(m.name) !== undefined) continue;
        requestToggle(m.name, false);
        displaced.push(m.name);
      }
    }
    const result = await requestToggle(modName, newState, displace ? { displace: true } : undefined);
    if (result.busy) {
      pendingFocusRef.current = null;
      return showQueuedToast(result.enable);
    }
    if (result.pending) {
      pendingFocusRef.current = null;
      setToast({ type: "warning", message: t("mods.conflicts.confirmToast") });
      return;
    }
    if (result.success) {
      recordCharacterUsage(1);
      const switchedOff = [...displaced, ...(result.displaced || [])];
      if (switchedOff.length) setToast({
        type: "info",
        message: t("mods.library.exclusiveDisplaced", { modName, count: switchedOff.length }),
        action: { label: t("mods.library.exclusiveUndo"), run: () => undoRef.current(modName, switchedOff) }
      });
      if (result.persistRestored) {
        setToast({
          type: "success",
          message: t("mods.status.accessoriesRestored", {
            modName
          })
        });
      }
      if (activeGameId === "arknights" && (result.autoReloaded || result.reloadError)) {
        setToast({ type: result.reloadError ? "error" : "success", message: result.reloadError ? t("arknights.reloadToggleFailed", { error: result.reloadError }) : t("arknights.reloaded", result) });
      }
    } else {
      pendingFocusRef.current = null;
      setToast({
        type: "error",
        message: t("common.errors.operationWithReason", {
          error: result.error
        })
      });
    }
  }
  // Puts back what a single-select click changed: the Mod it enabled goes off, the Mods it switched off come back.
  async function undoDisplaced(modName, names) {
    if (characterNameRef.current !== characterName) return;
    if (isArknights && !(await confirmStoryChanges(names, true, [modName]))) return;
    setToast(null);
    requestToggle(modName, false);
    for (const name of names) requestToggle(name, true);
  }
  // Keeps one loader's Mods of a cross-loader conflict and switches off the others' through the usual toggle path.
  function keepLoaderMods(conflict, loaderId) {
    for (const loader of conflict.loaders) {
      if (loader.id === loaderId) continue;
      for (const name of loader.mods) if (queuedToggleFor(name) === undefined) requestToggle(name, false);
    }
  }
  async function confirmConflictSelection() {
    if (confirmingConflicts) return;
    setConfirmingConflicts(true);
    try {
      const result = await window.api.confirmModConflicts(characterName);
      setToast({ type: result.success && !result.reloadError ? "success" : "error", message: result.reloadError ? t("arknights.reloadToggleFailed", { error: result.reloadError }) : result.success ? t("mods.conflicts.confirmed") : result.error || t("mods.errors.read") });
      await loadMods({ syncCharacterCache: result.success });
    } finally { setConfirmingConflicts(false); }
  }
  async function handlePinMod(modName, nextPinned, e) {
    if (e) e.stopPropagation();
    pendingFocusRef.current = {
      characterName,
      modName,
      scrollTop: nextPinned ? 0 : modsListRef.current?.scrollTop || 0,
      targetLoadVersion: modsLoadVersion + 1,
      forceTop: nextPinned
    };
    const result = await window.api.pinMod(characterName, modName, nextPinned);
    if (result.success) {
      await loadMods();
      setToast({
        type: "success",
        message: nextPinned ? t("mods.pin.added", {
          modName
        }) : t("mods.pin.removed", {
          modName
        })
      });
    } else {
      pendingFocusRef.current = null;
      setToast({
        type: "error",
        message: t("mods.pin.failed", {
          error: result.error
        })
      });
    }
  }
  function toggleExclusiveMode(next) {
    setExclusiveMode(next);
    persistModViewPreferences(exclusivePreferences(next));
    if (next !== "off") setToast({
      type: "success",
      message: t(next === "part" ? "mods.library.partSelectEnabled" : "mods.library.singleSelectEnabled")
    });
  }
  async function handleCopyDevModInfo() {
    if (!selectedMod?.path) {
      setToast({
        type: "error",
        message: t("mods.details.selectionRequired")
      });
      return;
    }
    setDevInfoBusy(true);
    try {
      const result = await window.api.devCopyModInfo(selectedMod.path, {
        modName: selectedMod.name,
        characterName,
        gameId: activeGameId
      });
      if (!result?.success) throw new Error(result?.error || t("common.errors.copyFailed"));
      const previewText = result.hasPreview ? t("mods.metadata.coverCopied") : t("mods.metadata.noCover");
      setToast({
        type: "success",
        message: t("mods.metadata.copiedSummary", {
          sourceModName: result.sourceModName || selectedMod.name,
          tagCount: result.tagCount || 0,
          previewText
        })
      });
    } catch (e) {
      setToast({
        type: "error",
        message: t("mods.metadata.copyFailed", {
          message: e?.message || String(e)
        })
      });
    } finally {
      setDevInfoBusy(false);
    }
  }
  async function handleImportDevModInfo() {
    if (!selectedMod?.path) {
      setToast({
        type: "error",
        message: t("mods.metadata.targetRequired")
      });
      return;
    }
    const targetMod = selectedMod;
    setDevInfoBusy(true);
    try {
      const result = await window.api.devImportModInfo(targetMod.path);
      if (!result?.success) throw new Error(result?.error || t("common.errors.importFailed"));
      const importedTags = (result.tags || []).map(t => typeof t === "string" ? t : t?.name || "").filter(Boolean);
      const patch = {
        tags: importedTags,
        ...(result.previewUrl ? {
          previewUrl: result.previewUrl
        } : {})
      };
      setMods(prev => prev.map(mod => mod.path === targetMod.path || mod.name === targetMod.name ? {
        ...mod,
        ...patch
      } : mod));
      setSelectedMod(prev => prev && (prev.path === targetMod.path || prev.name === targetMod.name) ? {
        ...prev,
        ...patch
      } : prev);
      previewAspectRatioCache.delete(targetMod.path || targetMod.name);
      const currentSelected = selectedModRef.current;
      if (currentSelected?.path === targetMod.path || currentSelected?.name === targetMod.name) {
        setModTags(importedTags);
        setImageKey(Date.now());
        if (result.previewUrl) setPreviewImage(result.previewUrl);else await loadModDetails(targetMod.name, false);
      }
      setToast({
        type: "success",
        message: t("mods.metadata.importedSummary", {
          sourceModName: result.sourceModName || t("mods.metadata.modCopied"),
          tagCount: result.tagCount || 0,
          status: result.copiedImage ? t("mods.metadata.withCover") : ""
        })
      });
    } catch (e) {
      setToast({
        type: "error",
        message: t("mods.metadata.importFailed", {
          message: e?.message || String(e)
        })
      });
    } finally {
      setDevInfoBusy(false);
    }
  }
  function clearAiSuggestions() {
    if (selectedMod?.path) aiSuggestionCache.delete(selectedMod.path);
    setAiNameResult(null);
  }
  async function handleDeleteMod() {
    if (!modToDelete) return;
    const result = await window.api.deleteMod(characterName, modToDelete);
    if (result.success) {
      setToast({
        type: "success",
        message: t("mods.delete.recycled")
      });
      await loadMods({
        syncCharacterCache: true,
        conflictDelay: 1200
      });
      if (selectedMod?.name === modToDelete) {
        setSelectedMod(null);
      }
    } else {
      setToast({
        type: "error",
        message: t("common.errors.deleteWithReason", {
          error: result.error
        })
      });
    }
    setShowDeleteModal(false);
    setModToDelete(null);
  }
  function confirmDelete(modName, e) {
    e.stopPropagation();
    setModToDelete(modName);
    setShowDeleteModal(true);
  }
  function handleGameModTools(mod, mode) {
    if (activeGameId !== "arknights") return handleFixMod(mod, mode);
    setModContextMenu(null);
    setArknightsMod(mod);
  }
  const operatorEntries = isArknights ? <ArknightsResourceEntries characterName={characterName} notify={setToast}
    view={operatorView} views={arknightsViews} onView={chooseOperatorView} /> : null;
  // By part, the operator's story portraits are listed with the Mods for them that are filed elsewhere.
  const portraitMods = React.useMemo(() => isArknights ? portraitsElsewhere(arknightsStories, characterName) : [], [isArknights, arknightsStories, characterName]);
  const partMods = React.useMemo(() => portraitMods.length ? [...mods, ...portraitMods] : mods, [mods, portraitMods]);
  const openWholeMod = mod => {
    // One that is filed elsewhere opens where it is.
    if (mod.elsewhere) {
      window.dispatchEvent(new CustomEvent("qaqm-open-manager-target", { detail: { gameId: "arknights", characterName: mod.characterName, modName: mod.modName } }));
      return;
    }
    setArknightsView("whole");
    setSelectedMod(mods.find(item => item.name === (mod.name || mod.modName)) || null);
    setDetailCollapsed(false);
  };
  const operatorTitle = <div className="mod-view-titlebar">
    <h1 className="mod-view-title"><span>{characterName}</span></h1>
    <span className="mod-view-count">
      <strong className={mods.some(mod => mod.enabled) ? "is-lit" : ""}>{mods.filter(mod => mod.enabled).length}</strong>
      {" / "}{mods.length}{" "}{t("common.status.enabled")}
    </span>
    <div className="mod-view-titlebar-actions">{operatorEntries}</div>
  </div>;
  const operatorPage = operatorView === "whole" ? null : <React.Suspense fallback={<section className="mod-list-panel mod-library-panel">{operatorTitle}</section>}>
    {operatorView === "parts" ? <ArknightsParts characterName={characterName} mods={partMods} sections={appearanceSections} titlebar={operatorTitle}
      gallery={{ setGalleryDetailWidth, setIsResizingGallery, minDetailWidth, maxDetailWidth, visibleDetailWidth }}
      onChanged={() => loadMods({ syncCharacterCache: true })} onOpenMod={openWholeMod} notify={setToast} /> :
      <section className="mod-list-panel mod-library-panel ak-game-view">
        {operatorTitle}
        <ArknightsGameResources key={characterName} source={{ kind: "game", characterName }} />
      </section>}
  </React.Suspense>;
  return <ArknightsStoryContext.Provider value={arknightsStories}>
    <div ref={galleryContainerRef} className={`mod-view-container page-transition-enter ${activeGameId === "arknights" ? "arknights-mod-view" : ""} view-mode-${viewMode}${isResizingGallery ? " resizing-gallery" : ""} `}>
      {storyImpact.dialog}
      {activeGameId === "arknights" && <ArknightsLibraryNotice />}
      {activeGameId === "arknights" && arknightsMod && <ArknightsToolsDialog key={`${characterName}:${arknightsMod.name}`} characterName={characterName} mod={arknightsMod} onClose={() => setArknightsMod(null)} onCreated={loadMods} />}
      <DirectImportDialog directImportReview={directImportReview} setDirectImportReview={setDirectImportReview} directImportHasManagedInstall={directImportHasManagedInstall} characterName={characterName} directImportTargetSectionName={directImportTargetSectionName} setDirectImportPlanScanMode={setDirectImportPlanScanMode} updateDirectImportScanItem={updateDirectImportScanItem} setDirectImportPreviewItemSelected={setDirectImportPreviewItemSelected} activeGameId={activeGameId} handleStartDirectImportDecrypt={handleStartDirectImportDecrypt} updateDirectClassifyItem={updateDirectClassifyItem} setDirectClassifyInstallMode={setDirectClassifyInstallMode} handleStartDirectImportInstall={handleStartDirectImportInstall} />
      {pakToggleProgress && <div className="mod-view-overlay">
          <div className="mod-view-panel">
            <div className="mod-view-row">
              <div className={`mod-view-pak-progress-icon ${pakToggleProgress.status === "done" ? "is-done" : ""}`}>
                {pakToggleProgress.status === "done" ? <Icon name="check" size={18} /> : <span className="spinner" aria-hidden={true} />}
              </div>
              <div className="mod-view-content">
                <div className="mod-view-heading">
                  {pakToggleProgress.phase === "prepare" ? t("mods.pak.organizing") : pakToggleProgress.enable ? t("mods.pak.enabling") : t("mods.pak.disabling")}
                </div>
                <div className="mod-view-truncated-text">
                  {pakToggleProgress.modName || "Pak Mod"}
                </div>
              </div>
            </div>
            <div className="mod-view-pak-progress-message">
              {pakToggleProgress.message || t("mods.status.movingDirectory")}
            </div>
            <div className="mod-view-pak-progress-track">
              <div style={{
            width: `${Math.min(100, Math.round(Number(pakToggleProgress.current || 0) / Math.max(1, Number(pakToggleProgress.total || 1)) * 100))}%`
          }} className="progress-fill mod-view-pak-progress-fill" />
            </div>
          </div>
        </div>}
      {operatorView !== "whole" ? operatorPage : <>
      <ModLibraryPanel initialCounts={initialCounts} arkMenu={menu && { ...menu, headings: grouped.headings, select: selectContent }} collectionByPath={localCollectionView.collectionByPath} mods={viewMods}queuedToggles={queuedToggles} confirmingConflicts={confirmingConflicts} confirmConflictSelection={confirmConflictSelection} loaderConflicts={loaderConflicts} keepLoaderMods={keepLoaderMods} viewMode={viewMode} characterName={characterName} loaders={loaders} loaderFilter={loaderFilter} setLoaderFilter={setLoaderFilter} loaderModCounts={loaderModCounts} activeAppearanceSectionName={activeAppearanceSectionName} exclusiveMode={exclusiveMode} toggleExclusiveMode={toggleExclusiveMode} localCollectionsEnabled={localCollectionsEnabled} toggleLocalCollectionsEnabled={toggleLocalCollectionsEnabled} toggleViewMode={toggleViewMode} appearanceSectionsWithStats={appearanceSectionsWithStats} activeAppearanceSectionId={activeAppearanceSectionId} appearanceSectionBusy={appearanceSectionBusy} selectAppearanceSection={selectAppearanceSection} handleSaveCustomAppearanceSection={handleSaveCustomAppearanceSection} handleDeleteCustomAppearanceSection={handleDeleteCustomAppearanceSection} modsLoadError={modsLoadError} modsLoading={modsLoading} loadMods={loadMods} modSearchQuery={modSearchQuery} setModSearchQuery={setModSearchQuery} sortMethod={sortMethod} setSortMethod={setSortMethod} prioritizeEnabledMods={prioritizeEnabledMods} focusNextEnabledMod={focusNextEnabledMod} sortedMods={sortedMods} displayMods={displayMods} selectedTagFilters={selectedTagFilters} toggleTagFilter={toggleTagFilter} clearTagFilters={clearTagFilters} batchMode={batchMode} selectedMods={selectedMods} selectAllMods={selectAllMods} deselectAllMods={deselectAllMods} batchToggle={batchToggle} batchDelete={batchDelete} modsListRef={modsListRef} scrollRafRef={scrollRafRef} persistModViewState={persistModViewState} setShowScrollTop={setShowScrollTop} activeAppearanceSection={activeAppearanceSection} appearanceFilterHasNoMatches={appearanceFilterHasNoMatches} activeAppearanceEmptyHint={activeAppearanceEmptyHint} openLocalCollectionGalleryMenu={openLocalCollectionGalleryMenu} selectedMod={selectedMod} detailCollapsed={detailCollapsed} focusPulseModName={focusPulseModName} captureGalleryAnchor={captureGalleryAnchor} setSelectedMod={setSelectedMod} setDetailCollapsed={setDetailCollapsed} openModContextMenu={openModContextMenu} setOpenLocalCollectionGalleryMenu={setOpenLocalCollectionGalleryMenu} selectLocalCollectionVariant={selectLocalCollectionVariant} markModeUnlocked={markModeUnlocked} markedMods={markedMods} activeGameId={activeGameId} handleMarkMod={handleMarkMod} handleToggle={handleToggle} newModFile={newModFile} newModName={newModName} setNewModName={setNewModName} handleAddMod={handleAddMod} setNewModFile={setNewModFile} activeAppearanceImportTargetName={activeAppearanceImportTargetName} draggedMod={draggedMod} dragOverMod={dragOverMod} toggleBatchSelect={toggleBatchSelect} handleModDragStart={handleModDragStart} handleModDragEnd={handleModDragEnd} setDragOverMod={setDragOverMod} handleModDrop={handleModDrop} conflictMap={conflictMap} setShowConflictDetail={setShowConflictDetail} showConflictDetail={showConflictDetail} titleActions={operatorEntries} />
      {selectedMod && <div className={`mod-gallery-splitter ${isResizingGallery ? "active" : ""} ${detailCollapsed ? "collapsed" : ""}`} aria-hidden={detailCollapsed} inert={detailCollapsed ? "" : void 0} onMouseDown={e => {
      if (e.target.closest(".mod-gallery-collapse-btn")) return;
      if (detailCollapsed) return;
      e.preventDefault();
      setIsResizingGallery(true);
    }} onDoubleClick={e => {
      if (e.target.closest(".mod-gallery-collapse-btn")) return;
      setGalleryDetailWidth(DEFAULT_DETAIL_WIDTH);
    }}>
          <button type="button" className="mod-gallery-collapse-btn" onClick={e => {
        e.stopPropagation();
        if (viewMode === "gallery") captureGalleryAnchor(selectedMod?.name);
        setDetailCollapsed(true);
      }} onMouseDown={e => e.stopPropagation()} title={t("mods.details.collapseHint")} aria-expanded={!detailCollapsed} aria-controls="mod-detail-panel" aria-label={t("mods.details.collapse")}>
            <Icon name="chevron-right" size={13} />
          </button>
          <div className="mod-gallery-splitter-handle" title={t("mods.details.resizeHint")} role="separator" tabIndex={detailCollapsed ? -1 : 0} aria-label={t("mods.details.resizeLabel")} aria-orientation="vertical" aria-controls="mod-detail-panel" aria-valuemin={Math.round(minDetailWidth)} aria-valuemax={Math.round(maxDetailWidth)} aria-valuenow={Math.round(visibleDetailWidth)} onKeyDown={event => {
        if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
        event.preventDefault();
        const width = event.key === "Home" ? minDetailWidth : event.key === "End" ? maxDetailWidth : visibleDetailWidth + (event.key === "ArrowLeft" ? 24 : -24);
        setGalleryDetailWidth(Math.min(maxDetailWidth, Math.max(minDetailWidth, width)));
      }}>
          </div>
        </div>}
      <ModDetailsPanel onBundlesChanged={() => loadMods({ syncCharacterCache: true })} viewMode={viewMode} selectedMod={liveSelectedMod} queuedToggles={queuedToggles} detailCollapsed={detailCollapsed} visibleDetailWidth={visibleDetailWidth} isRenamingMod={isRenamingMod} renameModDraft={renameModDraft} setRenameModDraft={setRenameModDraft} handleSaveModRename={handleSaveModRename} setIsRenamingMod={setIsRenamingMod} renameModSaving={renameModSaving} previewImage={previewImage} modPreview={modPreview} previewImageAspectRatio={previewImageAspectRatio} characterName={characterName} loadModDetails={loadModDetails} setToast={setToast} setShowImageLightbox={setShowImageLightbox} setPreviewImageAspectRatio={setPreviewImageAspectRatio} imageKey={imageKey} handleAssignSelectedModAppearanceSection={handleAssignSelectedModAppearanceSection} appearanceSectionBusy={appearanceSectionBusy} appearanceSectionsWithStats={appearanceSectionsWithStats} selectedLocalCollection={selectedLocalCollection} selectLocalCollectionVariant={selectLocalCollectionVariant} selectedTagFilters={selectedTagFilters} toggleTagFilter={toggleTagFilter} activeGameId={activeGameId} isEditingNotes={isEditingNotes} setNotesDraft={setNotesDraft} setIsEditingNotes={setIsEditingNotes} notesDraft={notesDraft} notesSaving={notesSaving} handleSaveModNotes={handleSaveModNotes} isRefreshingHotkeys={isRefreshingHotkeys} hotkeyGroups={hotkeyGroups} editingAliasSection={editingAliasSection} aliasDraft={aliasDraft} setAliasDraft={setAliasDraft} handleSaveHotkeyAlias={handleSaveHotkeyAlias} setEditingAliasSection={setEditingAliasSection} aliasSaving={aliasSaving} devMode={devMode} setShowTagManagerModal={setShowTagManagerModal} reloadServerTags={reloadServerTags} modTags={modTags} setModTags={setModTags} tagInput={tagInput} setTagInput={setTagInput} setShowTagSuggestions={setShowTagSuggestions} addTagFromInput={addTagFromInput} handleAiSuggestTags={handleAiSuggestTags} aiTagLoading={aiTagLoading} saveModTags={saveModTags} tagSaving={tagSaving} showTagSuggestions={showTagSuggestions} serverTags={serverTags} aiNameResult={aiNameResult} clearAiSuggestions={clearAiSuggestions} handleAiSuggestName={handleAiSuggestName} aiNameLoading={aiNameLoading} applyAiName={applyAiName} applyAiTags={applyAiTags} aiNameStage={aiNameStage} aiNameElapsedSeconds={aiNameElapsedSeconds} handlePinMod={handlePinMod} openModSourceFolder={openModSourceFolder} isDx12PakMod={isDx12PakMod} handleFixMod={handleGameModTools} fixRunning={fixRunning} confirmDelete={confirmDelete} handleToggle={handleToggle} onOpenPublishMod={onOpenPublishMod} handleCopyDevModInfo={handleCopyDevModInfo} devInfoBusy={devInfoBusy} handleImportDevModInfo={handleImportDevModInfo} />
      </>}
      {toast && ReactDOM.createPortal(<div className={`toast toast-${toast.type}`}>{toast.message}{toast.action && <button type="button" className="btn btn-sm" onClick={toast.action.run}>{toast.action.label}</button>}</div>, document.body)}
      {showDeleteModal && <div className="modal-backdrop">
          <div className="modal-content">
            <div className="dialog-title mod-view-delete-heading">
              {t("common.dialog.confirmDelete")}
            </div>
            <p className="dialog-desc">
              {t("mods.delete.confirmPrefix")}
              <strong>
                {'"'}
                {modToDelete}
                {'"'}
              </strong>
              {t("characters.delete.confirmSuffix")}
              <br />
              {t("mods.delete.recycleHint")}
            </p>
            <div className="dialog-actions">
              <button className="btn" onClick={() => setShowDeleteModal(false)}>
                {t("common.actions.cancel")}
              </button>
              <button className="btn btn-danger" onClick={handleDeleteMod}>
                {t("common.actions.recycle")}
              </button>
            </div>
          </div>
        </div>}
      {showScrollTop && ReactDOM.createPortal(<button onClick={() => modsListRef.current && modsListRef.current.scrollTo({
      top: 0,
      behavior: "smooth"
    })} title={t("common.actions.backToTop")} aria-label={t("common.actions.backToTop")} className="scroll-top-btn">
            <Icon name="arrow-up" size={16} />
          </button>, document.body)}
      <MarkPasswordDialog showMarkPasswordModal={showMarkPasswordModal} setShowMarkPasswordModal={setShowMarkPasswordModal} markPasswordInput={markPasswordInput} setMarkPasswordInput={setMarkPasswordInput} setMarkPasswordError={setMarkPasswordError} handleMarkPasswordSubmit={handleMarkPasswordSubmit} markPasswordError={markPasswordError} />
      <MarkedModsToolbar markModeUnlocked={markModeUnlocked} setShowMarkToolbar={setShowMarkToolbar} markedMods={markedMods} showMarkToolbar={showMarkToolbar} markDestFolder={markDestFolder} handleSelectDestFolder={handleSelectDestFolder} handleMoveMarkedMods={handleMoveMarkedMods} markMoving={markMoving} markMoveRecord={markMoveRecord} handleRestoreMarkedMods={handleRestoreMarkedMods} handleClearAllMarks={handleClearAllMarks} setMarkModeUnlocked={setMarkModeUnlocked} />
      <ModContextMenu modContextMenu={modContextMenu} setModContextMenu={setModContextMenu} handlePinMod={handlePinMod} handleRequestRenameMod={setRenameModTarget} openModSourceFolder={openModSourceFolder} isDx12PakMod={isDx12PakMod} handleRequestMoveMod={handleRequestMoveMod} handleFixMod={handleGameModTools} isArknights={activeGameId === "arknights"} reloadingMod={reloadingMod} handleReloadMod={handleReloadMod} fixRunning={fixRunning} loadModIniBackups={loadModIniBackups} iniRollbackBackups={iniRollbackBackups} requestRollbackModIni={requestRollbackModIni} characterName={characterName} setToast={setToast} confirmDelete={confirmDelete} />
      {renameModTarget && <RenameModDialog key={renameModTarget.path} mod={renameModTarget} saving={renameModSaving} onRename={handleRenameMod} onClose={() => setRenameModTarget(null)} />}
      <IniRollbackDialog iniRollbackConfirm={iniRollbackConfirm} setIniRollbackConfirm={setIniRollbackConfirm} confirmRollbackModIni={confirmRollbackModIni} />
      <AiTagDialog showAiTagModal={showAiTagModal} setShowAiTagModal={setShowAiTagModal} aiTagLoading={aiTagLoading} aiTagStage={aiTagStage} aiTagElapsedSeconds={aiTagElapsedSeconds} aiTagSuggestions={aiTagSuggestions} setAiTagSuggestions={setAiTagSuggestions} aiTagEmptyReason={aiTagEmptyReason} applyAiSuggestions={applyAiSuggestions} handleAiSuggestTags={handleAiSuggestTags} />
      <AiNameDialog showAiNameModal={showAiNameModal} aiNameModalMinimized={aiNameModalMinimized} aiNameLoading={aiNameLoading} minimizeAiNameModal={minimizeAiNameModal} closeAiNameTask={closeAiNameTask} aiNameTaskTarget={aiNameTaskTarget} selectedMod={selectedMod} aiNameStage={aiNameStage} aiNameElapsedSeconds={aiNameElapsedSeconds} aiNameTaskError={aiNameTaskError} aiNameTaskResult={aiNameTaskResult} aiNameResult={aiNameResult} applyAiName={applyAiName} applyAiTags={applyAiTags} modTags={modTags} handleAiSuggestName={handleAiSuggestName} />
      <AiNameProgress aiNameTaskTarget={aiNameTaskTarget} aiNameModalMinimized={aiNameModalMinimized} aiNameTaskError={aiNameTaskError} aiNameLoading={aiNameLoading} expandAiNameModal={expandAiNameModal} aiNameStage={aiNameStage} aiNameElapsedSeconds={aiNameElapsedSeconds} closeAiNameTask={closeAiNameTask} />
      {showImageLightbox && previewImage && ReactDOM.createPortal(<div onClick={() => setShowImageLightbox(false)} className="mod-view-preview-lightbox">
            <img src={previewImage} alt="Preview" onClick={e => e.stopPropagation()} className="mod-view-lightbox-image" />
            <ModPreviewNavigation count={modPreview.images.length} index={modPreview.index} onChange={modPreview.changePreview} />
            <button onClick={() => setShowImageLightbox(false)} aria-label={t("common.actions.close")} className="icon-btn mod-view-action">
              <Icon name="x" size={18} />
            </button>
          </div>, document.body)}
      <TagManagerDialog showTagManagerModal={showTagManagerModal} setShowTagManagerModal={setShowTagManagerModal} reloadServerTags={reloadServerTags} tagManagerLoading={tagManagerLoading} tagManagerAdminKey={tagManagerAdminKey} setTagManagerAdminKey={setTagManagerAdminKey} newTagName={newTagName} setNewTagName={setNewTagName} handleCreateTag={handleCreateTag} newTagColor={newTagColor} setNewTagColor={setNewTagColor} serverTags={serverTags} editingTagId={editingTagId} editingTagName={editingTagName} setEditingTagName={setEditingTagName} handleUpdateTag={handleUpdateTag} setEditingTagId={setEditingTagId} editingTagColor={editingTagColor} setEditingTagColor={setEditingTagColor} handleDeleteTag={handleDeleteTag} />
    </div>
  </ArknightsStoryContext.Provider>;
}
export { ModView as default };
