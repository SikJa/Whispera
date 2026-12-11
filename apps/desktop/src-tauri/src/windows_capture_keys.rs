//! Optional capture shortcut routing. No key remapping, keyboard log or polling.
#[cfg(target_os = "windows")]
use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    mpsc, OnceLock,
};
use tauri::Manager;
#[cfg(target_os = "windows")]
use windows::Win32::{
    Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM},
    System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetTickCount64},
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT, VK_SNAPSHOT,
        },
        WindowsAndMessaging::{
            CallNextHookEx, GetMessageW, SetWindowsHookExW, UnhookWindowsHookEx, KBDLLHOOKSTRUCT,
            MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
        },
    },
};

const SETTING: &str = "windows_capture_shortcuts";
#[cfg(target_os = "windows")]
static ENABLED: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "windows")]
static HELD: AtomicU32 = AtomicU32::new(0);
/// Monotonic 64-bit Windows uptime of the last accepted Print Screen, plus one.
#[cfg(target_os = "windows")]
static LAST_PRINT: AtomicU64 = AtomicU64::new(0);
#[cfg(target_os = "windows")]
static LAST_PRINT_DOWN: AtomicU64 = AtomicU64::new(0);
/// Print Screen presses closer than this to the previous one are swallowed: a fast
/// double tap opens one selection, not two in a row.
#[cfg(target_os = "windows")]
const PRINT_DEBOUNCE_MS: u64 = 150;
#[cfg(target_os = "windows")]
const LOST_RELEASE_TIMEOUT_MS: u64 = 5_000;
#[cfg(target_os = "windows")]
static SENDER: OnceLock<mpsc::SyncSender<HookEvent>> = OnceLock::new();
#[cfg(target_os = "windows")]
static PRESS_SEQUENCE: AtomicU64 = AtomicU64::new(0);
#[cfg(target_os = "windows")]
static DROPPED_DIAGNOSTICS: AtomicU32 = AtomicU32::new(0);
#[cfg(target_os = "windows")]
static STARTED: OnceLock<Result<(), String>> = OnceLock::new();
#[cfg(target_os = "windows")]
#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Whispera,
    Block,
    Windows,
}

#[cfg(target_os = "windows")]
fn classify(vk: u32, ctrl: bool, alt: bool, shift: bool, win: bool) -> Option<Action> {
    if vk == 0x2c {
        return Some(if ctrl || alt || shift || win {
            Action::Block
        } else {
            Action::Whispera
        });
    }
    if vk == 0x53 && win && shift && !ctrl && !alt {
        return Some(Action::Block);
    }
    if vk == 0x7b && ctrl && alt && shift && !win {
        return Some(Action::Windows);
    }
    None
}
#[cfg(target_os = "windows")]
#[derive(Clone, Copy)]
enum HookEvent {
    Print { id: u64, clock: u64, event_delay: u32, gap: Option<u64>, edge: &'static str, outcome: &'static str },
    Windows,
}

#[cfg(target_os = "windows")]
fn print_edge(key_up: bool, held: bool, physically_down: bool, down_age: u64) -> Option<&'static str> {
    let still_held = held && down_age < LOST_RELEASE_TIMEOUT_MS;
    match (key_up, still_held, physically_down) {
        (true, true, _) | (false, true, true) => None,
        (true, false, _) => Some("soltado sin bajada"),
        (false, true, false) => Some("bajada recuperada"),
        (false, false, _) => Some("bajada"),
    }
}

#[cfg(target_os = "windows")]
fn queue_event(event: HookEvent) {
    if !SENDER.get().is_some_and(|sender| sender.try_send(event).is_ok()) {
        DROPPED_DIAGNOSTICS.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(target_os = "windows")]
fn print_diagnostic(clock: u64, native_tick: u32, edge: &'static str, outcome: &'static str, gap: Option<u64>) {
    let id = PRESS_SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1;
    queue_event(HookEvent::Print { id, clock, edge, outcome, gap, event_delay: (clock as u32).wrapping_sub(native_tick) });
}
#[cfg(target_os = "windows")]
fn bit(vk: u32) -> u32 {
    match vk {
        0x2c => 1,
        0x53 => 2,
        0x7b => 4,
        _ => 0,
    }
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code != 0 {
        return CallNextHookEx(None, code, wp, lp);
    }
    let key = &*(lp.0 as *const KBDLLHOOKSTRUCT);
    // Leave synthetic input from accessibility tools alone.
    if key.flags.0 & 0x10 != 0 {
        return CallNextHookEx(None, code, wp, lp);
    }
    let mask = bit(key.vkCode);
    let message = wp.0 as u32;
    if key.vkCode == u32::from(VK_SNAPSHOT.0) {
        let up = [WM_KEYUP, WM_SYSKEYUP].contains(&message);
        let is_down = [WM_KEYDOWN, WM_SYSKEYDOWN].contains(&message);
        if !up && !is_down { return CallNextHookEx(None, code, wp, lp); }
        let held = if up { HELD.fetch_and(!mask, Ordering::Relaxed) } else { HELD.load(Ordering::Relaxed) } & mask != 0;
        if !ENABLED.load(Ordering::Relaxed) {
            return if up && held { LRESULT(1) } else { CallNextHookEx(None, code, wp, lp) };
        }
        let clock = GetTickCount64();
        let down_age = clock.saturating_sub(LAST_PRINT_DOWN.load(Ordering::Relaxed));
        // WH_KEYBOARD_LL runs before the asynchronous state changes for this edge.
        let prior_down = !up && held && GetAsyncKeyState(VK_SNAPSHOT.0.into()) < 0;
        let Some(edge) = print_edge(up, held, prior_down, down_age) else { return LRESULT(1); };
        let gap = LAST_PRINT.load(Ordering::Relaxed).checked_sub(1).map(|last| clock.saturating_sub(last));
        if crate::shortcuts::CHOOSING.load(Ordering::Relaxed) {
            print_diagnostic(clock, key.time, edge, "asignando atajo", gap);
            return CallNextHookEx(None, code, wp, lp);
        }
        let modified = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN].into_iter()
            .any(|vk| GetAsyncKeyState(vk.0.into()) < 0);
        if is_down {
            LAST_PRINT_DOWN.store(clock, Ordering::Relaxed);
            HELD.fetch_or(mask, Ordering::Relaxed);
        }
        if modified {
            print_diagnostic(clock, key.time, edge, "con modificador", gap);
        } else if gap.is_some_and(|gap| gap < PRINT_DEBOUNCE_MS) {
            print_diagnostic(clock, key.time, edge, "debounce", gap);
        } else {
            LAST_PRINT.store(clock.saturating_add(1), Ordering::Relaxed);
            print_diagnostic(clock, key.time, edge, "encolada", gap);
        }
        return LRESULT(1);
    }
    if mask != 0
        && [WM_KEYUP, WM_SYSKEYUP].contains(&message)
        && HELD.fetch_and(!mask, Ordering::SeqCst) & mask != 0
    {
        return LRESULT(1);
    }
    if !ENABLED.load(Ordering::SeqCst)
        || mask == 0
        || ![WM_KEYDOWN, WM_SYSKEYDOWN].contains(&message)
    {
        return CallNextHookEx(None, code, wp, lp);
    }
    let down = |vk| GetAsyncKeyState(vk) < 0;
    let action = classify(
        key.vkCode,
        down(VK_CONTROL.0 as i32),
        down(VK_MENU.0 as i32),
        down(VK_SHIFT.0 as i32),
        down(VK_LWIN.0 as i32) || down(VK_RWIN.0 as i32),
    );
    if let Some(action) = action {
        // A plain static: a low-level hook that blocks (a lock, or memory paged out on a
        // loaded PC) past Windows' timeout is skipped and the key press is lost.
        if crate::shortcuts::CHOOSING.load(Ordering::SeqCst) {
            return CallNextHookEx(None, code, wp, lp);
        }
        if HELD.fetch_or(mask, Ordering::SeqCst) & mask == 0 && action == Action::Windows {
            queue_event(HookEvent::Windows);
        }
        return LRESULT(1);
    }
    CallNextHookEx(None, code, wp, lp)
}

#[cfg(target_os = "windows")]
fn ensure_hook(app: &tauri::AppHandle) -> Result<(), String> {
    STARTED
        .get_or_init(|| {
            let (sender, receiver) = mpsc::sync_channel(8);
            let _ = SENDER.set(sender);
            let worker_app = app.clone();
            std::thread::Builder::new()
                .name("whispera-capture-shortcuts".into())
                .spawn(move || {
                    unsafe {
                        use windows::Win32::System::Threading::{
                            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
                        };
                        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
                    }
                    while let Ok(event) = receiver.recv() {
                        let store = worker_app.state::<crate::storage::Store>();
                        match event {
                            HookEvent::Print { id, clock, event_delay, gap, edge, outcome } => {
                                let queue_ms = unsafe { GetTickCount64() }.saturating_sub(clock);
                                let gap = gap.map_or_else(|| "primera".into(), |ms| ms.to_string());
                                let lost = DROPPED_DIAGNOSTICS.swap(0, Ordering::Relaxed);
                                let _ = store.event(&format!("Impr Pant #{id}: hook {edge}, {outcome}; anterior {gap} ms; demoras hook {event_delay} ms, cola {queue_ms} ms; descartes de cola {lost}"));
                                if outcome == "encolada" && ENABLED.load(Ordering::Relaxed)
                                    && crate::screen::select_image_with_trace(&worker_app, Some(id)).is_err()
                                {
                                    let _ = store.event(&format!("Impr Pant #{id}: no se pudo abrir el selector"));
                                }
                            }
                            HookEvent::Windows if ENABLED.load(Ordering::Relaxed) => {
                                if let Err(error) = open_windows_capture() { let _ = store.event(&error); }
                            }
                            HookEvent::Windows => {}
                        }
                    }
                })
                .map_err(|e| e.to_string())?;
            let (ready, result) = mpsc::channel();
            std::thread::Builder::new()
                .name("whispera-capture-keyboard".into())
                .spawn(move || unsafe {
                    // Windows skips a low-level hook that answers late and the key goes
                    // elsewhere: on a busy PC this thread must run first. Its work per key
                    // is a few atomic operations, so a high priority costs nothing.
                    {
                        use windows::Win32::System::Threading::{
                            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
                        };
                        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
                    }
                    let module = GetModuleHandleW(None).map(|value| HINSTANCE(value.0));
                    let installed = module.and_then(|module| {
                        SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), Some(module), 0)
                    });
                    match installed {
                        Ok(handle) => {
                            let _ = ready.send(Ok(()));
                            let mut message = MSG::default();
                            while GetMessageW(&mut message, None, 0, 0).0 > 0 {}
                            let _ = UnhookWindowsHookEx(handle);
                        }
                        Err(error) => {
                            let _ = ready.send(Err(format!(
                                "Windows no permitio separar los atajos: {error}"
                            )));
                        }
                    }
                })
                .map_err(|e| e.to_string())?;
            result
                .recv_timeout(std::time::Duration::from_secs(2))
                .map_err(|e| e.to_string())?
        })
        .clone()
}
#[cfg(target_os = "windows")]
fn open_windows_capture() -> Result<(), String> {
    use windows::{
        core::w,
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    };
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            w!("ms-screenclip:"),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        return Err("Windows no pudo abrir su herramienta de captura".into());
    }
    Ok(())
}
#[cfg(target_os = "windows")]
pub fn start(app: &tauri::AppHandle) {
    if app
        .state::<crate::storage::Store>()
        .get::<bool>(SETTING)
        .unwrap_or(false)
    {
        match ensure_hook(app) {
            Ok(()) => {
                ENABLED.store(true, Ordering::SeqCst);
                let _ = app
                    .state::<crate::storage::Store>()
                    .event("Atajos de captura de Windows separados");
            }
            Err(error) => {
                let _ = app.state::<crate::storage::Store>().event(&error);
            }
        }
    }
}
#[cfg(target_os = "macos")]
pub fn start(app: &tauri::AppHandle) {
    if app
        .state::<crate::storage::Store>()
        .get::<bool>(SETTING)
        .unwrap_or(false)
    {
        let _ = app.state::<crate::storage::Store>().event("La separacion de atajos de Windows no se aplica en macOS; usa los atajos configurables de Whispera");
    }
}
#[tauri::command]
pub fn windows_capture_shortcuts(
    store: tauri::State<crate::storage::Store>,
) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    return store.get(SETTING);
    #[cfg(target_os = "macos")]
    {
        let _ = store;
        Ok(false)
    }
}
#[tauri::command]
pub fn save_windows_capture_shortcuts(enabled: bool, app: tauri::AppHandle) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    if enabled {
        ensure_hook(&app)?;
    }
    #[cfg(target_os = "macos")]
    if enabled {
        return Err("Esta opcion separa Impr Pant de la captura de Windows. En macOS configura los atajos de Whispera; Command+Shift+3/4/5 siguen perteneciendo al sistema".into());
    }
    app.state::<crate::storage::Store>()
        .put(SETTING, &enabled)?;
    #[cfg(target_os = "windows")]
    ENABLED.store(enabled, Ordering::SeqCst);
    Ok(())
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    #[test]
    fn native_hook_can_install_without_blocking_or_remapping_keys() {
        unsafe extern "system" fn pass(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
            CallNextHookEx(None, code, wp, lp)
        }
        std::thread::spawn(|| unsafe {
            let module = GetModuleHandleW(None).unwrap();
            let handle =
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(pass), Some(HINSTANCE(module.0)), 0)
                    .unwrap();
            UnhookWindowsHookEx(handle).unwrap();
        })
        .join()
        .unwrap();
    }
    #[test]
    fn print_screen_handles_release_only_and_recovers_from_a_lost_release() {
        assert!(print_edge(false, false, false, 0).is_some());
        assert!(print_edge(false, true, true, 220).is_none());
        assert!(print_edge(true, true, true, 220).is_none());
        assert!(print_edge(true, false, true, 0).is_some());
        assert!(print_edge(false, true, false, 300_000).is_some());
        assert!(print_edge(true, true, true, 600_000).is_some());
    }
    #[test]
    fn capture_routing_leaves_typing_and_other_windows_shortcuts_alone() {
        assert_eq!(
            classify(0x2c, false, false, false, false),
            Some(Action::Whispera)
        );
        assert_eq!(
            classify(0x2c, false, false, false, true),
            Some(Action::Block)
        );
        assert_eq!(
            classify(0x53, false, false, true, true),
            Some(Action::Block)
        );
        assert_eq!(classify(0x53, false, false, false, true), None);
        assert_eq!(classify(0x53, false, false, false, false), None);
        assert_eq!(
            classify(0x7b, true, true, true, false),
            Some(Action::Windows)
        );
        assert_eq!(classify(0x7b, false, false, false, false), None);
        assert_eq!(classify(0x5a, true, false, false, false), None);
    }
}
