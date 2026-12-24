"use strict";

// Follows one run of a game to know when its files can be taken out again.
// The game counts as over once it has been gone for `settle`: it restarts itself after an update or a relogin.
// Until it was seen, an open launcher keeps the run alive, since the player may still be about to press Start. The
// Mod loader does so all along, as it would load the Mods into the next start as well.
function createSession({ processes, gameProcess, launcherProcesses, loaderProcess, finish, onChange = () => {}, interval = 3000, settle = 30000, grace = 120000, now = Date.now, schedule = setTimeout, cancel = clearTimeout }) {
  let current = null;
  function stop() {
    if (current) {
      current.stopped = true;
      cancel(current.timer);
    }
    current = null;
  }
  function follow({ seen = false } = {}) {
    stop();
    const state = { stopped: false, seen, running: seen, started: now(), last: now(), timer: null };
    current = state;
    const poll = async () => {
      let names;
      try {
        names = await processes([gameProcess, ...launcherProcesses, loaderProcess()]);
      } catch {
        names = null;
      }
      if (state.stopped) return;
      // A failed listing says nothing about the game, so nothing is taken out on it.
      if (!names) state.last = now();
      else {
        const has = name => !!name && names.has(name.toLowerCase());
        const running = has(gameProcess);
        if (running) state.seen = true;
        if (running || has(loaderProcess()) || !state.seen && launcherProcesses.some(has)) state.last = now();
        if (running !== state.running) {
          state.running = running;
          onChange();
        }
        if (now() - state.last >= settle && (state.seen || now() - state.started >= grace)) {
          try {
            await finish();
            if (current === state) stop();
            onChange();
            return;
          } catch { /* A file may still be held for a moment. Tried again with the next look. */ }
        }
      }
      if (!state.stopped) arm();
    };
    const arm = () => {
      state.timer = schedule(poll, interval);
      state.timer?.unref?.();
    };
    arm();
  }
  return { follow, stop, active: () => !!current, running: () => !!current?.running };
}
module.exports = { createSession };
