import React from "react";

// Whether the settings page around a component is showing. Outside a page it always is.
export const PageShown = React.createContext(true);

// What the last action on a page had to say. Settings pages stay mounted once visited,
// so it is cleared whenever the page is left or shown again: a result is never there on the next visit.
export function usePageResult(initial = "") {
  const shown = React.useContext(PageShown);
  const [value, setValue] = React.useState(initial);
  React.useEffect(() => setValue(initial), [shown]);
  return [value, setValue];
}
