import React from "react";
import { t } from "../../shared/i18n/index.mjs";
import { PageShown, usePageResult } from "./usePageResult.js";

function resultOf(value) {
  if (!value?.success) throw Error(value?.error || t("common.errors.operationFailed"));
  return value;
}

// What a loader's settings page shows, read again whenever it may have changed: the page is opened, a loader or a
// path was switched elsewhere, or the user comes back to the window (often from the game). `read` must be stable.
export function useLoaderStatus(read) {
  const shown = React.useContext(PageShown);
  const [data, setData] = React.useState(null);
  const [loadError, setLoadError] = React.useState("");
  const [busy, setBusy] = React.useState(false);
  const [notice, setNotice] = usePageResult();
  const [failure, setFailure] = usePageResult();
  const latest = React.useRef(0);
  const refresh = React.useCallback(async () => {
    const id = ++latest.current;
    try {
      const value = resultOf(await read());
      if (latest.current !== id) return;
      setData(value);
      setLoadError("");
    } catch (error) {
      if (latest.current === id) setLoadError(error.message);
    }
  }, [read]);
  React.useEffect(() => {
    if (!shown) return;
    refresh();
    const off = window.api.onGamesChanged?.(refresh);
    window.addEventListener("focus", refresh);
    return () => {
      latest.current += 1;
      off?.();
      window.removeEventListener("focus", refresh);
    };
  }, [shown, refresh]);
  // Runs an action, or only reads again without one, and says how it went.
  async function run(action, done) {
    setBusy(true);
    setFailure("");
    setNotice("");
    try {
      if (action) {
        const result = await action();
        if (result?.canceled) return;
        resultOf(result);
        setNotice(done || "");
      }
      await refresh();
    } catch (error) {
      setFailure(error.message);
    } finally {
      setBusy(false);
    }
  }
  return { data, busy, notice, error: failure || loadError, run };
}
