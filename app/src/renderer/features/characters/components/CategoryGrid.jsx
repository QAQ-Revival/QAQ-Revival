import React from "react";
import { t } from "../../../../shared/i18n/index.mjs";
import { Icon } from "../../../components/Icon.jsx";

// Read the resolved auto-fill tracks so every card style keeps its own
// minimum width, gutters and zoom level. Only mount the two visible rows.
export function CategoryGrid({ className, headingClass, title, count, onViewAll, children }) {
  const grid = React.useRef(null);
  const [columns, setColumns] = React.useState(1);
  const overview = !!onViewAll;
  React.useLayoutEffect(() => {
    if (!overview) return;
    const element = grid.current;
    const measure = () => {
      const tracks = getComputedStyle(element).gridTemplateColumns;
      if (tracks && tracks !== "none") setColumns(tracks.split(" ").length);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, [overview]);
  return <>
    {title && <h2 className={headingClass}>
      {title} <span>{count}</span>
      {overview && <button type="button" className="category-view-all" onClick={onViewAll}
        aria-label={t("characters.categories.viewCategory", { title })}>
        {t("characters.categories.viewAll")}<Icon name="chevron-right" size={14} />
      </button>}
    </h2>}
    <div ref={grid} className={className}>
      {children(overview ? columns * 2 : Infinity)}
    </div>
  </>;
}
