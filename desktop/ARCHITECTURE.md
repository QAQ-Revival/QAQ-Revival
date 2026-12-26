# Mira desktop

The manager in Rust: `crates/core` does the work, the `ui-*` crates draw it with GPUI, `crates/app` is the program. It has replaced the Electron manager in `../app`, which is only maintained on the branch `electron`. Both read and write the same files.

## Crates

| Crate | Holds |
| --- | --- |
| `qaqr-core` | Games, Mods, loaders, downloads, settings. No GPUI. Synchronous. |
| `qaqr-ui` | Design tokens, glass, controls, images, dialogs. See `DESIGN.md`. |
| `qaqr-ui-*` | One area of pages each: library, arknights, downloads, settings, overlay, … |
| `qaqr-site-browser` | The WebView2 window for signing in to GameBanana, started with `--helper site-browser`. |
| `qaqr` | Windows, navigation, tray, helper modes, start and exit. |

`vendor/` has GPUI itself with a backdrop blur and a hook for Direct3D painting; see `vendor/README.md`.

## Core

Modules mirror `../app/src/main`: `mods/loaders.cjs` is `mods/loaders.rs`. `core/` became `support/`. The handlers of `ipcMain` became `api/`, one file per file of `../app/src/shared/ipc`, one function per declared method: `window.api.getModDetails(...)` is `api::mods::get_mod_details(...)`. Pages call only `api`.

- **Blocking.** Functions read, write and wait on the calling thread. A view runs them with `task::attempt(|| ...).await`, which also turns a panic into an error; `task::run` is for work that cannot fail. No async in core.
- **Types.** Every request and answer is a struct with named fields, `#[derive(Clone, Debug, Serialize, Deserialize)]` and `#[serde(rename_all = "camelCase")]`, so what is written to disk keeps the names the JavaScript used. Never hand `serde_json::Value` to a page. A file other software or the old manager also reads keeps its exact format, and fields we do not know survive.
- **Errors.** `Result<T>` instead of `{ success: false, error }`. The message is for the user, from `t!`. `coded(code, message)` when the caller must tell cases apart, `task::CancelToken` and `is_canceled` for work the user stopped.
- **Events.** `webContents.send` became a `pub static NAME: Topic<T>` beside the code that emits it; `api` re-exports it.
- **State.** JavaScript ran on one thread. State that lived in module variables is a `static` with a `Mutex` or `RwLock`, and a sequence that must not interleave holds a lock for its whole length. Never hold a lock while asking the user, waiting for the network or emitting an event.
- **Configuration.** `config::read` and `config::update`. Never write the file any other way.
- **Operation log.** An `api` call that can fail goes through `operation_log::run(channel, input, || ..)`: changes are always recorded, reading calls only when they fail. `observe` also keeps the identifying fields of the result, `choose` is for dialogs. Never pass a password or key as input.
- **Dialogs.** Electron's `dialog` is `support::dialogs`.
- **Texts.** `t!("same.key", name = value)`. The base translations in `../app/src/shared/i18n/locales` are shared with Electron. Leave those files unchanged. New desktop keys live in `locales/zh-CN/desktop.json`. The settings pages and overlay override existing keys by their full paths in `locales/zh-CN/settings.json`.
- **Processes.** Start them through `system::launch`; no console window may flash.
- **Paths.** `paths::*`, and `comparable`, `same`, `is_inside` to compare. File names are not always valid UTF-8 in archives, but Windows paths are kept as `PathBuf`; a path stored in JSON is text.
- `native/character-index` and the Electron branch’s C# helpers (key helper, tray host) are part of this program now: the index is a module, the helper is the same executable started with `--helper <name>`. The scripts `press_*.ps1`, `press_*.py` are not used any more. Loaders and tools that run by themselves (`ArknightsTools.exe`, `EFMRLoader.exe`, `texconv.exe`, `UnRAR.exe`, `7za.exe`, the MEGA worker, the Steam bridge) stay separate programs, called as before.

## Porting rules

1. The JavaScript is the specification. Read the whole file before writing its counterpart, then its tests in `../tests`. Carry over every behaviour, including the odd ones with a comment explaining them; leave out only what existed for Electron or Node (window lookup, IPC checks, worker plumbing, compile cache).
2. Write Rust, not translated JavaScript: enums for string states, iterators, `Option`, early returns with `?`, small modules. No `unwrap` on anything that can fail at run time.
3. Same cost or better. A step that reads only what changed must still read only what changed. Large directory walks list each folder once; hashing and decoding use several threads.
4. `todo!()` marks what is not written yet. Nothing with `todo!()` is finished.
5. Port the tests that pin down rules a reader could get wrong (formats, matching, migration, ordering). Skip tests of Electron, of source text and of trivia. A few good tests per module are enough.
6. Tests and trial runs never touch real data: set `QAQR_USER_DATA` and `QAQR_DATA_DIR` to temporary folders. `D:\QAQ-Revival`, `%APPDATA%\QAQ-Revival` and game folders are read-only. Never start or stop the installed manager or a game.
7. Comments state facts a reader needs and cannot see. No history, no "ported from" remarks, no names of people.

## The program

`crates/app` holds what is not a page. `main.rs` lets a helper process do its work and end, `start.rs` decides whether this process is the manager (one per profile, under its random name) and reads the configuration, `services.rs` starts and stops what runs beside the window, `window.rs` keeps the main window (place, closing, tray, zoom, the in-game window), `native.rs` talks to Windows about it, and `shell/` draws the rail, the bar and the stage with the pages.

- **An area that needs a call at start or exit** gets a `step` in `services.rs`. What the first list of games depends on belongs into `prepare`, before the window; everything else into `start`, on a worker.
- **Calls into Windows about our own window** go through `natively` in `window.rs`: Windows answers them with messages before they return, and GPUI cannot take those while the app is borrowed.
- **Trying a page:** `QAQR_OPEN` names it: `library[/<character>[/<Mod>]]`, `library/@<kind:id>`, `downloads[/<source>[/<item>]]`, `presets`, `gacha`, `game[/<section>]`, `settings[/<section>]`. While the driver runs (`GPUI_KIT_DRIVER`) there is no tray icon, no global hotkey and no in-game window, and the launch button starts nothing: made-up profiles name the real games of the PC. Leave other buttons that start or change a game alone.
- **The installed program** is built with the feature `installed`, which only makes it ask for administrator rights. Files dropped on such a window come through `WM_DROPFILES`, because Explorer may not use OLE with it, and become the same events in GPUI.

## Trying the program without touching the screen

A build with `--features driver` obeys commands on standard input when `GPUI_KIT_DRIVER=stdin` is set: `click 38 200`, `scroll 700 500 0 -160`, `type 文字`, `key escape`, `wait 500`, `screenshot out.png`. On Windows the window is visible and takes the real mouse, so start the program on a desktop of its own (`CreateDesktop`, `STARTUPINFO.lpDesktop`). The commands are listed in `website/docs/driver.md` of gpui-kit.

## EFMR preview resources

The 3D preview and cover generator read the selected scripts, their declared defaults and the manager's matching bridge declarations. They do not run the Mod or read the player's active outfit. The Direct3D renderer shades the preview and resolves its depth edges before either display or readback.

Some scripts draw native parts using only an index buffer hash and count. An installation can supply local references in `resources/preview3d/efmr/`. This directory is separate from loader data and is excluded from the portable package. Its optional `index.json` is an array of sets. The first set for which every entry in `requires` matches a texture override applies to the first model at LOD 0.

```json
[{
  "requires": ["1234abcd-300", "abcd1234-96"],
  "parts": {"1234abcd-300": "Face (local reference)"},
  "shadows": ["abcd1234-96"]
}]
```

Each key pairs a lowercase eight-digit IB hash with its decimal index count. Its folder can supply `index.ib` (u32 triangles), `position.buf` (three f32 values, Z up), `uv.buf` (two f32 values), a colour map (`diffuse.dds`, `diffuse.png`, `face.dds`, `iris.dds` or `hair.dds`) and optionally `normal.dds`. Only native draws take a replacement mesh. Re-exported components can take a missing colour map. The optional `shadows` list suppresses untextured hair and eyelid shadow geometry that would otherwise draw opaque. Use part names that identify approximate geometry. Keep local references out of source control and releases.

## Packaging and installing

`Mira.exe` is the main program in `Mira-<version>-win-x64-portable.rar`. `QAQ-Revival.exe` forwards existing shortcuts to it. The separate `QAQ-Revival-<version>-win-x64-portable.rar` carries the same manager under the old filename alone because earlier updaters reject `Mira.exe` at the root. Both packages retain the manifest identifiers, profiles and data paths. Clients that reject the GitHub repository redirect need one manual extraction of the Mira archive into the existing installation with the manager closed.

`tools/package.ps1` (PowerShell 7) builds the release program and lays out the portable folder with the loader packages, the licences and the manifest the updater checks. `-Assets` names a checkout with built helper programs and `local-components`. `tools/deploy.ps1` replaces the program files of an installation by such a folder and moves the old ones to a backup; data, downloads and `resources\fix` stay. `--data <folder>` runs any copy of the program on the data of another installation.
