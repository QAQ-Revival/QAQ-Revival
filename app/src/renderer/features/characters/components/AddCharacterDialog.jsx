import { t } from "../../../../shared/i18n/index.mjs";
import React from "react";
import { placeLabel } from "./LibrarySections.jsx";
export function AddCharacterDialog({
  folders,
  newType,
  setNewType,
  showAddModal,
  renderManagementModal,
  inputRef,
  newCharName,
  setNewCharName,
  handleKeyDown,
  handleAddCharacter,
  setShowAddModal,
}) {
  return (
    showAddModal &&
    renderManagementModal(
      <React.Fragment>
        <div className="dialog-title">
          {t(folders ? "characters.categories.add" : "characters.actions.add")}
        </div>
        <input
          ref={inputRef}
          type="text"
          placeholder={t(folders ? "characters.categories.name" : "characters.create.namePlaceholder")}
          value={newCharName}
          onChange={(e) => setNewCharName(e.target.value)}
          onKeyDown={handleKeyDown}
          className="input dialog-body"
        />
        {folders?.places.length > 0 && <label className="library-group-type">
          {t("characters.categories.choose")}
          <select className="select" value={newType} onChange={event => setNewType(event.target.value)}>
            {folders.places.map(place => <option key={place} value={place}>{placeLabel(place)}</option>)}
          </select>
        </label>}
        <div className="dialog-actions">
          <button
            onClick={() => {
              setShowAddModal(false);
              setNewCharName("");
            }}
            className="btn"
          >
            {t("common.actions.cancel")}
          </button>
          <button onClick={handleAddCharacter} className="btn btn-primary">
            {t("characters.create.confirm")}
          </button>
        </div>
      </React.Fragment>,
      () => {
        setShowAddModal(false);
        setNewCharName("");
      },
    )
  );
}
