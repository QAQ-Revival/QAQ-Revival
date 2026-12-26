//! Continue an Aurora launch through the publisher's Start button. The launcher still handles login and updates.

use std::time::{Duration, Instant};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
        Graphics::Gdi::ScreenToClient,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::{
            Accessibility::{
                CUIAutomation8, IUIAutomation2, IUIAutomationElement, IUIAutomationInvokePattern,
                TreeScope_Descendants, UIA_AutomationIdPropertyId, UIA_ButtonControlTypeId, UIA_InvokePatternId,
                UIA_NamePropertyId, UIA_TextControlTypeId,
            },
            Input::KeyboardAndMouse::IsWindowEnabled,
            WindowsAndMessaging::{
                EnumWindows, GetClientRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW,
                WM_LBUTTONDOWN, WM_LBUTTONUP,
            },
        },
    },
    core::BOOL,
};

use crate::{
    games::{
        definitions::{NEVERNESS, SILVER_PALACE},
        neverness,
        running_programs::{RunningProgram, running_programs},
        silver_palace,
    },
    prelude::*,
    system::windows::Apartment,
};

const LIMIT: Duration = Duration::from_secs(30);

pub(super) fn request(game: &'static str, root: &Path, cancel: CancelToken) {
    let (launchers, clients): (&[&str], &'static [&str]) = match game {
        SILVER_PALACE => (
            &silver_palace::paths::LAUNCHER_PROCESSES,
            &[silver_palace::paths::EXECUTABLE, silver_palace::paths::PROCESS],
        ),
        NEVERNESS => (&neverness::paths::LAUNCHER_PROCESSES, &[neverness::paths::PROCESS]),
        _ => return,
    };
    let Some(folder) = launcher_folder(game, root) else { return };
    let names: Vec<_> = launchers.iter().chain(clients).copied().collect();
    task::detach("pak-quick-start", move || {
        // NTE hands off from the first launcher process to the one that owns the window.
        let current = || Ok(launcher_pids(&running_programs(&names)?, clients, &folder));
        if let Err(error) = wait_for_start(game == SILVER_PALACE, &cancel, current) {
            warn!("[Pak] {game}: leaving Start to the player: {error:#}");
        }
    });
}

// Only launcher and client names are queried. Stop as soon as either client executable appears.
fn launcher_pids(programs: &[RunningProgram], clients: &[&str], folder: &Path) -> Option<Vec<u32>> {
    if programs.iter().any(|p| clients.iter().any(|name| name.eq_ignore_ascii_case(&p.name))) {
        return None;
    }
    Some(
        programs
            .iter()
            .filter(|p| p.file.as_ref().is_some_and(|file| paths::is_inside(file, folder)))
            .map(|p| p.pid)
            .collect(),
    )
}

fn launcher_folder(game: &str, root: &Path) -> Option<PathBuf> {
    if game == NEVERNESS {
        return Some(root.to_path_buf());
    }
    // Silver Palace keeps its versioned launcher beside the game or one level above Game/.
    let parent = root.parent()?;
    let folder = if parent.file_name()?.eq_ignore_ascii_case("Game") { parent.parent()? } else { parent };
    folder.join("Launcher.exe").is_file().then(|| folder.to_path_buf())
}

fn usable(hwnd: HWND, pids: &[u32]) -> bool {
    let mut pid = 0;
    // SAFETY: the output is live for the call. Closed windows fail these checks.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        pids.contains(&pid)
            && IsWindowVisible(hwnd).as_bool()
            && !IsIconic(hwnd).as_bool()
            && IsWindowEnabled(hwnd).as_bool()
    }
}

fn windows_of(pids: &[u32]) -> Vec<HWND> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: EnumWindows calls this synchronously with the pair below.
        let (pids, windows) = unsafe { &mut *(data.0 as *mut (&[u32], Vec<HWND>)) };
        if usable(hwnd, pids) {
            windows.push(hwnd);
        }
        true.into()
    }
    let mut data = (pids, Vec::new());
    // SAFETY: the pair stays on this stack for the whole enumeration.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut data as isize)) };
    data.1
}

fn wait_for_start(silver: bool, cancel: &CancelToken, current: impl Fn() -> Result<Option<Vec<u32>>>) -> Result<()> {
    let deadline = Instant::now() + LIMIT;
    let _com = Apartment::enter();
    // SAFETY: the worker owns these COM interfaces and releases them before leaving the apartment.
    let ui: IUIAutomation2 = unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)? };
    unsafe {
        ui.SetConnectionTimeout(1000)?;
        ui.SetTransactionTimeout(1000)?;
    }
    let mut missing = 0;
    while Instant::now() < deadline && !cancel.is_canceled() {
        let Some(pids) = current()? else { return Ok(()) };
        // Allow a short gap during handoff. Do not pick up another launch later.
        missing = if pids.is_empty() { missing + 1 } else { 0 };
        if missing >= 4 {
            return Ok(());
        }
        for hwnd in windows_of(&pids) {
            // Splash windows can disappear while Windows is enumerating their controls.
            let Ok(Some(element)) = find_start(&ui, hwnd, silver) else { continue };
            let Some(live) = current()? else { return Ok(()) };
            if usable(hwnd, &live) && ready(&element, silver)? && !cancel.is_canceled() && Instant::now() < deadline {
                press(hwnd, &element)?;
                info!("[Pak] Requested Start in the official launcher");
                return Ok(());
            }
        }
        if !cancel.sleep(Duration::from_millis(500)) {
            return Ok(());
        }
    }
    if !cancel.is_canceled() {
        info!("[Pak] No available Start button in the official launcher");
    }
    Ok(())
}

fn start_label(label: &str, id: &str) -> bool {
    // Qt may qualify the object's name with the names of its ancestors.
    let leaf = id.rsplit('.').next().unwrap_or_default();
    let state = leaf.strip_prefix("GameStatusButton_Main_Text_Label_");
    if state.is_some_and(|state| !matches!(state, "StartGame" | "StartGameHover")) {
        return false;
    }
    let label: String = label.split_whitespace().collect();
    let game_button = state.is_some() || id.split('.').any(|part| part == "GameStatusButton");
    match label.to_ascii_lowercase().as_str() {
        "开始游戏"
        | "開始遊戲"
        | "启动游戏"
        | "啟動遊戲"
        | "进入游戏"
        | "進入遊戲"
        | "startgame"
        | "launchgame"
        | "gamestart"
        | "ゲーム開始"
        | "ゲームスタート"
        | "게임시작" => true,
        // Standalone Play buttons can also belong to videos.
        "开始" | "開始" | "启动" | "啟動" | "play" | "start" | "launch" => game_button,
        "" => state.is_some(),
        _ => false,
    }
}

fn find_start(ui: &IUIAutomation2, hwnd: HWND, silver: bool) -> Result<Option<IUIAutomationElement>> {
    // SAFETY: all interfaces stay on the calling thread. Cache the labels in one cross-process request.
    unsafe {
        let root = ui.ElementFromHandle(hwnd)?;
        let cache = ui.CreateCacheRequest()?;
        cache.AddProperty(UIA_NamePropertyId)?;
        cache.AddProperty(UIA_AutomationIdPropertyId)?;
        let elements = root.FindAllBuildCache(TreeScope_Descendants, &ui.CreateTrueCondition()?, &cache)?;
        for index in 0..elements.Length()? {
            let element = elements.GetElement(index)?;
            if start_label(&element.CachedName()?.to_string(), &element.CachedAutomationId()?.to_string())
                && ready(&element, silver)?
            {
                return Ok(Some(element));
            }
        }
        Ok(None)
    }
}

fn ready(element: &IUIAutomationElement, silver: bool) -> Result<bool> {
    // SAFETY: read the live values again since Start and Update share a control.
    unsafe {
        let kind = element.CurrentControlType()?;
        let allowed = kind == UIA_ButtonControlTypeId
            || silver && kind == UIA_TextControlTypeId && element.CurrentClassName()?.to_string().ends_with("Label");
        Ok(allowed
            && element.CurrentIsEnabled()?.as_bool()
            && !element.CurrentIsOffscreen()?.as_bool()
            && start_label(&element.CurrentName()?.to_string(), &element.CurrentAutomationId()?.to_string()))
    }
}

fn press(hwnd: HWND, element: &IUIAutomationElement) -> Result<()> {
    // SAFETY: use only the target window. Silver Palace paints Start as a Qt label inside GameStatusButton,
    // so there is no Invoke action. Its bounds identify the target without moving the user's mouse.
    unsafe {
        if element.CurrentControlType()? == UIA_ButtonControlTypeId {
            let action: IUIAutomationInvokePattern = element.GetCurrentPatternAs(UIA_InvokePatternId)?;
            action.Invoke()?;
        } else {
            let r = element.CurrentBoundingRectangle()?;
            let mut point = POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 };
            let mut client = RECT::default();
            GetClientRect(hwnd, &mut client)?;
            ensure!(
                r.right > r.left
                    && r.bottom > r.top
                    && ScreenToClient(hwnd, &mut point).as_bool()
                    && (0..client.right).contains(&point.x)
                    && (0..client.bottom).contains(&point.y),
                "Invalid Start bounds"
            );
            let position = LPARAM((point.x | (point.y << 16)) as isize);
            PostMessageW(Some(hwnd), WM_LBUTTONDOWN, WPARAM(1), position)?;
            PostMessageW(Some(hwnd), WM_LBUTTONUP, WPARAM(0), position)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_start_is_actionable_even_when_the_same_widget_changes_state() {
        let id = "Main.GameStatusButton.GameStatusButton_Main_Text_Label_";
        assert!(start_label("开 始 游 戏", &format!("{id}StartGame")));
        assert!(start_label("Play", &format!("{id}StartGameHover")));
        assert!(start_label("START GAME", ""));
        assert!(!start_label("启动游戏", &format!("{id}UpdateGame")));
        assert!(!start_label("更新游戏", &format!("{id}StartGame")));
        for other in ["Play", "重新启动游戏", "下载游戏", "启动游戏后关闭", "登录", "同意", ""] {
            assert!(!start_label(other, ""));
        }
    }

    #[test]
    fn launcher_handoff_stays_in_this_installation_and_stops_at_the_client() {
        let folder = Path::new("D:/NTE");
        let process = |pid, file: &str| RunningProgram {
            pid,
            name: file.rsplit('/').next().unwrap().into(),
            file: Some(file.into()),
        };
        let scan = |programs: &[RunningProgram]| launcher_pids(programs, &["HTGame.exe"], folder);
        assert_eq!(scan(&[process(1, "D:/NTE/NTELauncher.exe")]), Some(vec![1]));
        let launcher = process(2, "D:/NTE/NTEGame.exe");
        assert_eq!(scan(&[launcher.clone(), process(3, "D:/NTE2/NTEGame.exe")]), Some(vec![2]));
        assert_eq!(scan(&[launcher, process(4, "D:/NTE/Client/htgame.exe")]), None);
    }
}
