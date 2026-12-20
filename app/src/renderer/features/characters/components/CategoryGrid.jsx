import React from "react";
import { t } from "../../../../shared/i18n/index.mjs";
import { Icon } from "../../../components/Icon.jsx";

// Read the resolved auto-fill tracks so every card style keeps its own
// minimum width, gutters and zoom level. Only mount the three overview rows.
export function CategoryGrid({ className, headingClass, title, count, onViewAll, children, virtualRow = 0 }) {
  const grid = React.useRef(null);
  const [columns, setColumns] = React.useState(1);
  const overview = !!onViewAll;
  const paged = !overview && virtualRow > 0 && count > 80;
  React.useLayoutEffect(() => {
    if (!overview && !paged) return;
    const element = grid.current;
    const measure = () => {
      const tracks = getComputedStyle(element).gridTemplateColumns;
      setColumns(tracks && tracks !== "none" ? tracks.split(" ").length : 1);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, [overview, paged]);
  const pageSize = columns * 12;
  return <>
    {title && <h2 className={headingClass}>
      {title} <span>{count}</span>
      {overview && <button type="button" className="category-view-all" onClick={onViewAll}
        aria-label={t("characters.categories.viewCategory", { title })}>
        {t("characters.categories.viewAll")}<Icon name="chevron-right" size={14} />
      </button>}
    </h2>}
    <div ref={grid} className={className}>
      {paged ? Array.from({ length: Math.ceil(count / pageSize) }, (_, page) => {
        const start = page * pageSize, end = Math.min(count, start + pageSize);
        const rows = Math.ceil((end - start) / columns);
        return <GridPage key={page} height={rows * virtualRow + (rows - 1) * (virtualRow === 36 ? 1 : 14)}>
          {() => children(end, start)}
        </GridPage>;
      }) : children(overview ? columns * 3 : Infinity, 0)}
    </div>
  </>;
}

// Fixed-height chunks share the parent's columns. Scrolling off screen can
// release the covers without changing the extent of the scroll container.
function GridPage({ height, children }) {
  const ref = React.useRef(null);
  const [nearby, setNearby] = React.useState(false);
  React.useEffect(() => {
    const observer = new IntersectionObserver(([entry]) => setNearby(entry.isIntersecting), { scrollMargin: "650px 0px" });
    observer.observe(ref.current);
    return () => observer.disconnect();
  }, []);
  return <div className="ak-grid-page" ref={ref} style={{ height }}>{nearby && children()}</div>;
}
