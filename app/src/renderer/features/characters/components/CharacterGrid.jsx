import { getLanguage, t } from "../../../../shared/i18n/index.mjs";
import React from "react";
import { Icon } from "../../../components/Icon.jsx";
import { CategoryGrid } from "./CategoryGrid.jsx";
import { shelfLabel } from "./LibrarySections.jsx";
import { ALL, CHARACTERS, placeOf } from "../model/libraryCategories.js";
import {
  coverInitials,
  getCharacterSkinCount,
  dataTransferIncludesCoverImage,
} from "../model/characterHelpers.js";
export function CharacterGrid({ folders, visibleCharacters, ...props }) {
  // Partition only after the same filters, pinning and ordering for every folder.
  if (folders?.id === ALL && visibleCharacters.length) {
    return folders.tabs.map(id => [id, visibleCharacters.filter(row => row.tab === id)]).filter(([, rows]) => rows.length).map(([id, rows]) => (
      <section key={id} className="library-section" data-resource-category={id}>
        <FolderGrid {...props} labelOf={folders.labelOf} visibleCharacters={rows} hideAdd
          overviewTitle={shelfLabel(id)} onViewAll={() => folders.select(id)} />
      </section>
    ));
  }
  const group = !!folders && folders.id !== CHARACTERS;
  const kinds = folders ? folders.kinds(folders.id) : [];
  // Every kind has its place, also while nothing is in it. A search only shows what it found.
  if (kinds.length && (visibleCharacters.length || !props.searching)) {
    return kinds.map(place => [place, visibleCharacters.filter(row => placeOf(row) === place)])
      .filter(([, rows]) => rows.length || !props.searching)
      .map(([place, rows]) => (
        <section key={place} className="library-section" data-library-kind={place}>
          <FolderGrid {...props} labelOf={folders.labelOf} group visibleCharacters={rows} title={shelfLabel(place)}
            setShowAddModal={() => props.setShowAddModal(place)} />
        </section>
      ));
  }
  return <FolderGrid {...props} labelOf={folders?.labelOf} visibleCharacters={visibleCharacters} group={group}
    emptyTab={group && !props.searching ? shelfLabel(folders.id) : null} />;
}

function FolderGrid({
  group,
  hideAdd,
  title,
  overviewTitle,
  onViewAll,
  emptyTab,
  labelOf = name => name,
  setShowAddModal,
  visibleCharacters,
  emptyLoader,
  pinnedCharacters,
  draggingOver,
  dragOverChar,
  draggedChar,
  canDragReorder,
  onSelectCharacter,
  openCharacterContextMenu,
  handleDragStart,
  handleDragEnd,
  handleDragOverReorder,
  setDraggingOver,
  setDragOverChar,
  handleDropReorder,
  handleDropCover,
  characterCovers,
  setCharacterCovers,
  renamingChar,
  renameInputRef,
  renameValue,
  setRenameValue,
  handleRename,
  setRenamingChar,
}) {
  // Event handlers close over the current selection, but changing one
  // card should not rebuild the contents of every other card in the grid.
  const actions = React.useRef(null);
  React.useLayoutEffect(() => {
    actions.current = { onSelectCharacter, openCharacterContextMenu, handleRename,
      handleDragStart, handleDragEnd, handleDragOverReorder, handleDropReorder, handleDropCover };
  });
  return (
    <CategoryGrid className="character-grid" headingClass="library-heading"
      title={title || (visibleCharacters.length ? overviewTitle : null)} count={visibleCharacters.length} onViewAll={onViewAll}>
      {limit => <>
      {visibleCharacters.slice(0, limit).map(char =>
        <CharacterCard key={char.name} charName={char.name} label={labelOf(char.name)} cover={characterCovers[char.name]} language={getLanguage()}
          isPinned={pinnedCharacters.has(char.name)} skinCount={getCharacterSkinCount(char)}
          modCount={char.partCount ?? char.modCount ?? 0} enabledCount={char.enabledPartCount ?? char.enabledCount ?? 0}
          draggingOver={draggingOver === char.name} dragOverChar={dragOverChar === char.name}
          draggedChar={!!draggedChar} draggingSelf={draggedChar === char.name} canDragReorder={canDragReorder}
          setDraggingOver={setDraggingOver} setDragOverChar={setDragOverChar} setCharacterCovers={setCharacterCovers}
          renaming={renamingChar === char.name} renameValue={renamingChar === char.name ? renameValue : ""}
          renameInputRef={renameInputRef} setRenameValue={setRenameValue} setRenamingChar={setRenamingChar}
          actions={actions} />)}
      {!hideAdd && visibleCharacters.length < limit && <div
        className="character-card add-card form-pop-enter"
        onClick={() => setShowAddModal(true)}
        onKeyDown={(event) => {
          if (event.key === "Enter" || event.key === " ") {
            event.preventDefault();
            setShowAddModal(true);
          }
        }}
        role="button"
        tabIndex={0}
        aria-label={t(group ? "characters.categories.add" : "characters.actions.addCategory")}
      >
        <Icon name="plus" size={22} className="character-grid-icon" />
        <div className="character-grid-heading">
          {t(group ? "characters.categories.add" : "characters.actions.add")}
        </div>
      </div>}
      {visibleCharacters.length === 0 && !title && (
        <div className="character-empty-state empty-state form-pop-enter">
          <div className="empty-face" aria-hidden={true}>
            {"QAQ"}
          </div>
          <div className="empty-title character-empty-title">
            {emptyLoader
              ? t("characters.filter.noLoaderMods", { loader: emptyLoader.label })
              : emptyTab ? t("characters.categories.emptyTitle", { title: emptyTab })
              : t("characters.search.noMatches")}
          </div>
          <div className="empty-text character-empty-text">
            {emptyLoader
              ? t("characters.filter.noLoaderModsHint", { loader: emptyLoader.label })
              : emptyTab ? t("characters.categories.emptyHint")
              : t("characters.search.suggestion")}
          </div>
        </div>
      )}
      </>}
    </CategoryGrid>
  );
}

const CharacterCard = React.memo(function CharacterCard({
  charName, label, cover, isPinned, skinCount, modCount, enabledCount, draggingOver, dragOverChar, draggedChar,
  draggingSelf, canDragReorder, setDraggingOver, setDragOverChar, setCharacterCovers,
  renaming, renameValue, renameInputRef, setRenameValue, setRenamingChar, actions
}) {
  return (
    <div
      className={`character-card form-pop-enter ${enabledCount > 0 ? "is-lit" : ""} ${draggingOver ? "dragging" : ""} ${dragOverChar ? "drag-target" : ""} ${draggingSelf ? "dragging-self" : ""}`}
      draggable={canDragReorder}
      onClick={() => actions.current.onSelectCharacter(charName)}
      onKeyDown={(event) => {
        if (
          event.target === event.currentTarget &&
          (event.key === "Enter" || event.key === " ")
        ) {
          event.preventDefault();
          actions.current.onSelectCharacter(charName);
        }
      }}
      role="group"
      aria-roledescription={t("characters.grid.openableCard")}
      tabIndex={0}
      aria-label={t("characters.grid.cardLabel", {
        charName: label,
        enabledCount,
        modCount: modCount,
        skinCount,
      })}
      onContextMenu={(e) => {
        e.preventDefault();
        e.stopPropagation();
        actions.current.openCharacterContextMenu(e, charName, isPinned);
      }}
      onDragStart={(e) => actions.current.handleDragStart(e, charName)}
      onDragEnd={event => actions.current.handleDragEnd(event)}
      onDragOver={(e) => {
        if (draggedChar && canDragReorder) {
          e.preventDefault();
          e.stopPropagation();
          actions.current.handleDragOverReorder(e, charName);
        } else if (dataTransferIncludesCoverImage(e.dataTransfer)) {
          e.preventDefault();
          e.stopPropagation();
          if (!draggingOver) {
            setDraggingOver(charName);
          }
        } else if (draggingOver) {
          setDraggingOver(null);
        }
      }}
      onDragLeave={(e) => {
        if (draggingOver) {
          e.preventDefault();
        }
        if (!e.currentTarget.contains(e.relatedTarget)) {
          setDraggingOver(null);
          setDragOverChar(null);
        }
      }}
      onDrop={(e) => {
        if (draggedChar) {
          actions.current.handleDropReorder(e, charName);
        } else if (dataTransferIncludesCoverImage(e.dataTransfer)) {
          actions.current.handleDropCover(charName, e);
        } else {
          setDraggingOver(null);
        }
      }}
    >
      <div className="card-image">
        {cover ? (
          <img
            src={cover}
            alt={charName}
            draggable={false}
            loading="lazy"
            decoding="async"
            referrerPolicy="no-referrer"
            onError={() =>
              setCharacterCovers((previous) => ({
                ...previous,
                [charName]: null,
              }))
            }
          />
        ) : (
          <div className="character-grid-avatar-initial">
            {coverInitials(charName)}
          </div>
        )}
        {isPinned && (
          <div
            className="character-pin-badge"
            title={t("mods.status.pinned")}
          >
            <Icon name="pin" size={12} />
          </div>
        )}
        {skinCount > 0 && (
          <div
            className="character-skin-count-badge"
            aria-label={t("characters.grid.officialSkinsCount", {
              skinCount,
            })}
            title={t("characters.grid.officialSkinsCount", { skinCount })}
          >
            <Icon name="shirt" size={12} />
            <strong>{skinCount}</strong>
          </div>
        )}
        <button
          type="button"
          className="character-more-btn"
          aria-label={t("characters.grid.moreActions", { charName })}
          title={t("common.actions.more")}
          onClick={(event) => {
            event.stopPropagation();
            actions.current.openCharacterContextMenu(event, charName, isPinned);
          }}
          onPointerDown={(event) => event.stopPropagation()}
          onDragStart={(event) => {
            event.preventDefault();
            event.stopPropagation();
          }}
        >
          <Icon name="more" size={16} strokeWidth={2.4} />
        </button>
      </div>
      <div className="card-bottom-section">
        <div className="card-name">
          {renaming ? (
            <input
              ref={renameInputRef}
              type="text"
              value={renameValue}
              onChange={(e) => setRenameValue(e.target.value)}
              onKeyDown={(e) => {
                e.stopPropagation();
                if (e.key === "Enter") actions.current.handleRename(charName);
                if (e.key === "Escape") setRenamingChar(null);
              }}
              onBlur={() => actions.current.handleRename(charName)}
              onClick={(e) => e.stopPropagation()}
              autoFocus={true}
              className="input character-grid-input-field"
            />
          ) : (
            <span
              title={charName}
              className={`character-grid-truncated-text${label.length > 10 ? " is-long" : ""}`}
            >
              {label.split(/(?<=[a-z])(?=[A-Z])/).map((word, i) =>
                <React.Fragment key={i}>{i > 0 && <wbr />}{word}</React.Fragment>)}
            </span>
          )}
        </div>
        {!renaming && (
          <div className="card-stats-badge">
            <span className={enabledCount > 0 ? "is-lit" : ""}>
              {enabledCount}
            </span>
            {"/"}
            {modCount}
          </div>
        )}
      </div>
      {draggingOver && !draggedChar && (
        <div className="drop-overlay">
          {t("characters.cover.dropHint")}
        </div>
      )}
      {dragOverChar && (
        <div className="drop-overlay reorder-overlay">
          {t("characters.grid.dropHere")}
        </div>
      )}
    </div>
  );
});
