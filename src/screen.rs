use std::cell::Cell;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::channel;
use std::thread;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
    MonitorFromPoint, MonitorFromWindow,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::settings;
use crate::volume::process_path;

pub const FRONT_CHANGED: u32 = WM_APP + 1;
pub const FRONT_MOVED: u32 = WM_APP + 2;

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub enum Presence {
    Normal,
    Tucked,
    Strip,
    Hidden,
}

const BROWSERS: [&str; 12] = [
    "chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "browser", "arc", "zen", "librewolf",
    "thorium", "chromium",
];

const EDGE_STRIP: i32 = 8;

static LISTENER: AtomicIsize = AtomicIsize::new(0);

pub struct FrontWatcher {
    moves: Option<HWINEVENTHOOK>,
}

impl FrontWatcher {
    pub fn start(listener: HWND) -> Self {
        LISTENER.store(listener.0 as isize, Ordering::Relaxed);
        hook(EVENT_SYSTEM_FOREGROUND, 0);
        let mut watcher = Self { moves: None };
        watcher.follow_front();
        watcher
    }

    pub fn follow_front(&mut self) {
        let mut process = 0;
        unsafe {
            if let Some(moves) = self.moves.take() {
                let _ = UnhookWinEvent(moves);
            }
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut process));
        }
        if process != 0 {
            self.moves = Some(hook(EVENT_OBJECT_LOCATIONCHANGE, process));
        }
    }
}

fn hook(event: u32, process: u32) -> HWINEVENTHOOK {
    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    unsafe { SetWinEventHook(event, event, None, Some(on_event), process, 0, flags) }
}

unsafe extern "system" fn on_event(
    _: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    object: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let message = if event == EVENT_SYSTEM_FOREGROUND {
        FRONT_CHANGED
    } else if object == OBJID_WINDOW.0 && window == unsafe { GetForegroundWindow() } {
        FRONT_MOVED
    } else {
        return;
    };
    let listener = HWND(LISTENER.load(Ordering::Relaxed) as _);
    let _ = unsafe { PostMessageW(Some(listener), message, WPARAM(0), LPARAM(0)) };
}

// Games hide the pointer while you play, so a pinned island stays anyway.
pub fn wanted_presence(is_pinned: bool) -> Presence {
    if !front_is_fullscreen() {
        return if front_is_maximized_browser() { Presence::Tucked } else { Presence::Normal };
    }
    let exclusive = unsafe { SHQueryUserNotificationState() } == Ok(QUNS_RUNNING_D3D_FULL_SCREEN);
    over_fullscreen(exclusive, pointer_is_showing(), is_pinned)
}

fn over_fullscreen(exclusive: bool, has_pointer: bool, is_pinned: bool) -> Presence {
    if exclusive || !has_pointer && !is_pinned { Presence::Hidden } else { Presence::Strip }
}

pub fn pointer_is_showing() -> bool {
    let mut info = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
    unsafe { GetCursorInfo(&mut info) }.is_ok() && info.flags == CURSOR_SHOWING
}

pub fn pointer() -> POINT {
    let mut point = POINT { x: -1, y: -1 };
    let _ = unsafe { GetCursorPos(&mut point) };
    point
}

pub fn clicked_since_last_check() -> bool {
    [VK_LBUTTON, VK_RBUTTON]
        .map(|button| unsafe { GetAsyncKeyState(button.0 as i32) } != 0)
        .contains(&true)
}

pub fn is_button_held() -> bool {
    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 }
}

pub fn let_clicks_through(window: HWND, enabled: bool) {
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
        let flag = WS_EX_TRANSPARENT.0 as isize;
        let wanted = if enabled { style | flag } else { style & !flag };
        if wanted != style {
            SetWindowLongPtrW(window, GWL_EXSTYLE, wanted);
        }
    }
}

fn on_primary_monitor(window: HWND) -> bool {
    unsafe {
        !window.is_invalid()
            && MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST)
                == MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY)
    }
}

pub fn program_path(window: HWND) -> String {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process_path(process)
}

fn front_is_maximized_browser() -> bool {
    unsafe {
        let front = GetForegroundWindow();
        let window = GetWindow(front, GW_OWNER).unwrap_or(front);
        on_primary_monitor(window) && IsZoomed(window).as_bool() && is_browser(&program_path(window))
    }
}

// Windows can leave the island under a normal window while still calling it topmost, for one after Photos closes.
pub fn stay_on_top(island: HWND) {
    unsafe {
        let above = |window: &HWND| GetWindow(*window, GW_HWNDPREV).ok();
        let is_buried = std::iter::successors(above(&island), above).any(|window| {
            IsWindowVisible(window).as_bool() && GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0
        });
        if is_buried {
            let _ = SetWindowPos(island, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

pub fn bring_up(is_it: impl Fn(&str) -> bool) -> bool {
    unsafe {
        let below = |window: &HWND| GetWindow(*window, GW_HWNDNEXT).ok();
        let found = std::iter::successors(GetTopWindow(None).ok(), below).find(|window| {
            IsWindowVisible(*window).as_bool()
                && GetWindow(*window, GW_OWNER).is_err()
                && GetWindowTextLengthW(*window) > 0
                && is_it(&program_path(*window).to_lowercase())
        });
        let Some(window) = found else {
            return false;
        };
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }
        SetForegroundWindow(window).as_bool()
    }
}

fn is_desktop(window: HWND) -> bool {
    let mut name = [0; 64];
    let length = unsafe { GetClassNameW(window, &mut name) } as usize;
    matches!(String::from_utf16_lossy(&name[..length]).as_str(), "Progman" | "WorkerW")
        || is_desktop_app(&program_path(window))
}

pub fn only_wallpaper_behind(island: HWND, area: RECT) -> bool {
    let below = |window: &HWND| unsafe { GetWindow(*window, GW_HWNDNEXT) }.ok();
    let behind = std::iter::successors(below(&island), below).find(|window| is_seen_in(*window, area));
    behind.is_none_or(is_desktop)
}

thread_local! {
    static WHEEL: Cell<(HWND, RECT)> = Cell::default();
    static MIDDLE_HELD: Cell<bool> = const { Cell::new(false) };
}

pub struct WheelCatcher {
    thread: u32,
}

impl WheelCatcher {
    pub fn start(island: HWND, area: RECT) -> Option<Self> {
        let (island, (ready, started)) = (island.0 as isize, channel());
        thread::spawn(move || unsafe {
            WHEEL.set((HWND(island as _), area));
            let mut message = MSG::default();
            let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
            let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0);
            let _ = ready.send(hook.is_ok().then(|| GetCurrentThreadId()));
            if let Ok(hook) = hook {
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {}
                let _ = UnhookWindowsHookEx(hook);
            }
        });
        started.recv().ok().flatten().map(|thread| Self { thread })
    }
}

impl Drop for WheelCatcher {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

unsafe extern "system" fn on_mouse(code: i32, message: WPARAM, details: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let mouse = unsafe { *(details.0 as *const MSLLHOOKSTRUCT) };
        let (island, area) = WHEEL.get();
        let caught = match message.0 as u32 {
            WM_MOUSEWHEEL if holds(area, mouse.pt) => Some((WM_MOUSEWHEEL, (mouse.mouseData & 0xFFFF_0000) as usize)),
            // The browser would close the tab under it.
            WM_MBUTTONDOWN if holds(area, mouse.pt) => {
                MIDDLE_HELD.set(true);
                return LRESULT(1);
            }
            WM_MBUTTONUP if MIDDLE_HELD.replace(false) => Some((WM_MBUTTONUP, 0)),
            _ => None,
        };
        if let Some((message, turned)) = caught {
            let _ = unsafe { PostMessageW(Some(island), message, WPARAM(turned), LPARAM(0)) };
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, message, details) }
}

fn holds(area: RECT, point: POINT) -> bool {
    (area.left..area.right).contains(&point.x) && point.y < area.bottom
}

fn is_seen_in(window: HWND, area: RECT) -> bool {
    let (mut place, mut cloaked) = (RECT::default(), 0u32);
    unsafe {
        let passes_clicks = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0;
        if passes_clicks || !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
            return false;
        }
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        cloaked == 0 && GetWindowRect(window, &mut place).is_ok() && overlaps(place, area)
    }
}

fn overlaps(window: RECT, area: RECT) -> bool {
    let wide = window.right.min(area.right) - window.left.max(area.left);
    let tall = window.bottom.min(area.bottom) - window.top.max(area.top);
    wide > EDGE_STRIP && tall > EDGE_STRIP
}

fn is_desktop_app(path: &str) -> bool {
    is_program(path, &settings::now().desktop_app)
}

fn is_program(path: &str, name: &str) -> bool {
    path.rsplit('\\').next().is_some_and(|program| !name.is_empty() && program.to_lowercase() == name)
}

fn is_browser(path: &str) -> bool {
    let path = path.to_lowercase();
    let name = path.rsplit('\\').next().unwrap_or_default();
    BROWSERS.contains(&name.trim_end_matches(".exe"))
}

pub fn front_is_fullscreen() -> bool {
    unsafe {
        let window = GetForegroundWindow();
        if !on_primary_monitor(window) {
            return false;
        }
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        let has_title_bar = GetWindowLongPtrW(window, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
        if has_title_bar && IsZoomed(window).as_bool() {
            return false;
        }
        let mut area = RECT::default();
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetWindowRect(window, &mut area).is_ok()
            && GetMonitorInfoW(monitor, &mut info).as_bool()
            && covers(area, info.rcMonitor)
            && !is_desktop(window)
    }
}

fn covers(window: RECT, monitor: RECT) -> bool {
    window.left <= monitor.left
        && window.top <= monitor.top
        && window.right >= monitor.right
        && window.bottom >= monitor.bottom
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_middle_click_on_the_island_never_reaches_the_browser() {
        WHEEL.set((HWND::default(), RECT { left: 10, top: 0, right: 20, bottom: 20 }));
        let send = |message: u32, x: i32| {
            let mouse = MSLLHOOKSTRUCT { pt: POINT { x, y: 5 }, ..Default::default() };
            unsafe { on_mouse(HC_ACTION as i32, WPARAM(message as usize), LPARAM(&raw const mouse as isize)) }.0 == 1
        };
        assert!(send(WM_MBUTTONDOWN, 15) && send(WM_MBUTTONUP, 15));
        assert!(!send(WM_MBUTTONDOWN, 5) && !send(WM_MBUTTONUP, 15));
        assert!(!send(WM_LBUTTONDOWN, 15));
    }

    #[test]
    fn a_pinned_island_stays_without_a_pointer_but_never_in_exclusive_fullscreen() {
        assert!(over_fullscreen(false, false, true) == Presence::Strip);
        assert!(over_fullscreen(false, false, false) == Presence::Hidden);
        assert!(over_fullscreen(true, true, true) == Presence::Hidden);
    }

    #[test]
    fn knows_browsers_by_program_name() {
        assert!(is_browser("C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe"));
        assert!(is_browser("C:\\Program Files\\CocCoc\\Browser\\Application\\browser.exe"));
        assert!(!is_browser("C:\\chrome\\notepad.exe"));
        assert!(!is_browser(""));
    }

    #[test]
    fn only_scrolls_over_the_island_are_caught() {
        let area = RECT { left: 770, top: 0, right: 1150, bottom: 186 };
        assert!(holds(area, POINT { x: 960, y: -1 }) && holds(area, POINT { x: 770, y: 185 }));
        assert!(!holds(area, POINT { x: 960, y: 186 }) && !holds(area, POINT { x: 700, y: 20 }));
    }

    #[test]
    fn knows_the_desktop_app() {
        assert!(is_program("C:\\Tools\\Desk.exe", "desk.exe"));
        assert!(!is_program("C:\\Games\\game.exe", "desk.exe") && !is_program("", ""));
    }

    #[test]
    fn thin_edge_windows_do_not_count_as_behind() {
        let area = RECT { left: 770, top: 0, right: 1150, bottom: 186 };
        assert!(overlaps(RECT { left: 0, top: 0, right: 1920, bottom: 1080 }, area));
        assert!(!overlaps(RECT { left: 15, top: 0, right: 1920, bottom: 4 }, area));
        assert!(!overlaps(RECT { left: 0, top: 400, right: 1920, bottom: 900 }, area));
    }

    #[test]
    fn only_a_window_over_the_whole_monitor_covers_it() {
        let monitor = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        assert!(covers(monitor, monitor));
        assert!(covers(RECT { left: -1, top: -1, right: 1921, bottom: 1081 }, monitor));
        assert!(!covers(RECT { left: -8, top: -8, right: 1928, bottom: 1048 }, monitor));
        assert!(!covers(RECT { left: 0, top: 0, right: 1280, bottom: 720 }, monitor));
    }
}
