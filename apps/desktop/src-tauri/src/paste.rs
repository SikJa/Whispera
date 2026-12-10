#[cfg(target_os = "macos")]
#[path = "macos/paste.rs"]
mod platform;
#[cfg(target_os = "macos")]
pub use platform::*;

#[cfg(target_os = "windows")]
mod platform {
    use windows::Win32::{
        Foundation::HWND,
        System::Threading::{AttachThreadInput, GetCurrentThreadId},
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, SendInput, SetFocus, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
                KEYEVENTF_KEYUP, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT, VK_V,
            },
            WindowsAndMessaging::{
                BringWindowToTop, GetAncestor, GetForegroundWindow, GetGUIThreadInfo,
                GetWindowThreadProcessId, IsChild, IsIconic, IsWindow, SetForegroundWindow,
                ShowWindow, GA_ROOTOWNER, GUITHREADINFO, SW_RESTORE,
            },
        },
    };
    #[derive(Clone, Copy)]
    pub struct Target {
        hwnd: isize,
        focus: isize,
        pid: u32,
        field: Option<u64>,
    }
    pub fn prefers_video_path(target: Target) -> bool {
        use windows::{core::PWSTR, Win32::{Foundation::CloseHandle, System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION}}};
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(HWND(target.hwnd as _), Some(&mut pid));
            if pid != target.pid { return false; }
            let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false; };
            let mut buffer = [0u16; 32768];
            let mut size = buffer.len() as u32;
            let result = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut size);
            let _ = CloseHandle(process);
            result.is_ok() && super::path_only_video_app(&String::from_utf16_lossy(&buffer[..size as usize]))
        }
    }
    // WebView/Electron child controls can belong to a renderer process. Window
    // ancestry proves a child control belongs to our target, and same-PID root
    // ownership also accepts owned dialogs/popups of the same window.
    unsafe fn field_belongs_to(hwnd: HWND, focus: HWND) -> bool {
        if !IsWindow(Some(focus)).as_bool() {
            return false;
        }
        if focus == hwnd || IsChild(hwnd, focus).as_bool() {
            return true;
        }
        let mut hwnd_pid = 0;
        let mut focus_pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut hwnd_pid));
        GetWindowThreadProcessId(focus, Some(&mut focus_pid));
        hwnd_pid != 0 && hwnd_pid == focus_pid && GetAncestor(focus, GA_ROOTOWNER) == hwnd
    }
    fn modifiers_down() -> bool {
        unsafe {
            [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
                .iter()
                .any(|key| GetAsyncKeyState(key.0 as i32) < 0)
        }
    }
    fn wait_modifiers_released(deadline: std::time::Instant) -> Result<(), String> {
        while modifiers_down() {
            if std::time::Instant::now() >= deadline {
                return Err(
                    "Solta las teclas del atajo para pegar. El texto sigue copiado.".into(),
                );
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        Ok(())
    }
    fn verify_clipboard(expected: &str) -> Result<(), String> {
        for retry in 0..10 {
            match clipboard_win::get_clipboard::<String, _>(clipboard_win::formats::Unicode) {
                Ok(value) if value == expected => return Ok(()),
                Ok(_) => {
                    return Err(
                        "El portapapeles cambio antes del pegado. La transcripcion sigue en el historial."
                            .into(),
                    );
                }
                Err(_) if retry < 9 => {
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
                Err(_) => {
                    return Err(
                        "No se pudo verificar el portapapeles antes de pegar. El texto sigue copiado."
                            .into(),
                    );
                }
            }
        }
        unreachable!()
    }
    unsafe fn activate_window(hwnd: HWND, thread: u32, focus: HWND, has_uia_field: bool) {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let current = GetCurrentThreadId();
        let foreground_thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let focus_thread = GetWindowThreadProcessId(focus, None);
        let mut attached = Vec::with_capacity(3);
        for id in [foreground_thread, thread, focus_thread] {
            if id != 0
                && id != current
                && !attached.contains(&id)
                && AttachThreadInput(current, id, true).as_bool()
            {
                attached.push(id);
            }
        }
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if !has_uia_field && field_belongs_to(hwnd, focus) {
            let _ = SetFocus(Some(focus));
        }
        for id in attached.into_iter().rev() {
            let _ = AttachThreadInput(current, id, false);
        }
    }
    pub fn capture() -> Option<Target> {
        unsafe {
            let hwnd = GetForegroundWindow();
            let mut pid = 0;
            let thread = GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if thread == 0 || pid == std::process::id() {
                return None;
            }
            let tracked = crate::paste_focus::capture(hwnd.0 as isize, pid);
            let mut info = GUITHREADINFO {
                cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            GetGUIThreadInfo(thread, &mut info).ok()?;
            if let Some(field) = tracked {
                info.hwndFocus = HWND(field.focus as _);
            }
            // Store/UWP frames host their input in another process and report no
            // focused control; the top-level window is then the paste target.
            if info.hwndFocus.0.is_null() {
                info.hwndFocus = hwnd;
            }
            if !field_belongs_to(hwnd, info.hwndFocus) {
                return None;
            }
            Some(Target {
                hwnd: hwnd.0 as isize,
                focus: info.hwndFocus.0 as isize,
                pid,
                field: tracked.map(|field| field.token),
            })
        }
    }
    pub fn restore_and_paste(target: Target) -> Result<(), String> {
        // Clipboard panel paste always restores target activation/field after hiding the panel
        // so hiding our window never races Ctrl+V against the target app's WM_ACTIVATE.
        restore_and_paste_checked(target, None, false)
    }
    pub fn restore_and_paste_text(target: Target, expected: &str) -> Result<(), String> {
        restore_and_paste_checked(target, Some(expected), true)
    }
    fn restore_and_paste_checked(
        target: Target,
        expected: Option<&str>,
        allow_in_place: bool,
    ) -> Result<(), String> {
        unsafe {
            let hwnd = HWND(target.hwnd as _);
            let mut pid = 0;
            let thread = GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if !IsWindow(Some(hwnd)).as_bool() || pid != target.pid {
                return Err(
                    "El destino original ya no existe. Texto conservado en el portapapeles.".into(),
                );
            }
            // The stop shortcut is handled on key-down. Do not turn Ctrl+V into
            // Alt+Ctrl+V (or release a physical key on the user's behalf).
            let mod_deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            wait_modifiers_released(mod_deadline)?;
            let focus = HWND(target.focus as _);
            // A dictation destination that never left the front has no activation to wait for:
            // skip AttachThreadInput / SetForegroundWindow / SetFocus / UIA SetFocus
            // so we never disrupt caret or selection in the active editor.
            let mut stayed_in_front =
                allow_in_place && GetForegroundWindow() == hwnd && !IsIconic(hwnd).as_bool();
            if !stayed_in_front {
                activate_window(hwnd, thread, focus, target.field.is_some());
                if let Some(field) = target.field {
                    let _ = crate::paste_focus::focus(field, true);
                }
            }
            for attempt in 0..10 {
                if GetForegroundWindow() == hwnd {
                    // Allow the app to process activation before submitting input.
                    if !(stayed_in_front && attempt == 0) {
                        std::thread::sleep(std::time::Duration::from_millis(60));
                    }
                    wait_modifiers_released(mod_deadline)?;
                    if GetForegroundWindow() == hwnd {
                        let mut info = GUITHREADINFO {
                            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                            ..Default::default()
                        };
                        if GetGUIThreadInfo(thread, &mut info).is_err() {
                            continue;
                        }
                        if info.hwndFocus.0.is_null() {
                            info.hwndFocus = hwnd;
                        }
                        if !field_belongs_to(hwnd, info.hwndFocus) {
                            // Activation of a renderer can lag behind the top-level
                            // window. Retry readiness, never the actual Ctrl+V.
                            continue;
                        }
                        if !stayed_in_front {
                            // First try the exact original field. If it cannot be restored
                            // (another browser tab, a re-rendered editor), paste into the
                            // field that is focused now, but only inside the same window.
                            let exact = attempt < 5;
                            if exact
                                && target.field.is_none()
                                && info.hwndFocus != focus
                                && field_belongs_to(hwnd, focus)
                            {
                                continue;
                            }
                            if let Some(field) = target.field {
                                // The pre-loop restore can run before activation completes;
                                // restore again now that this window is in front.
                                if !crate::paste_focus::focus(field, false)
                                    && !crate::paste_focus::focus(field, true)
                                    && exact
                                {
                                    continue;
                                }
                            }
                        }
                        wait_modifiers_released(mod_deadline)?;
                        if let Some(expected) = expected {
                            verify_clipboard(expected)?;
                        }
                        wait_modifiers_released(mod_deadline)?;
                        if GetForegroundWindow() == hwnd {
                            crate::trace::mark(if stayed_in_front && attempt == 0 {
                                "foco intacto"
                            } else {
                                "foco restaurado"
                            });
                            // Submit once only. Retrying Ctrl+V could duplicate already inserted text.
                            let keys = [
                                (VK_CONTROL, false),
                                (VK_V, false),
                                (VK_V, true),
                                (VK_CONTROL, true),
                            ];
                            let inputs: Vec<INPUT> = keys
                                .into_iter()
                                .map(|(vk, up)| INPUT {
                                    r#type: INPUT_KEYBOARD,
                                    Anonymous: INPUT_0 {
                                        ki: KEYBDINPUT {
                                            wVk: vk,
                                            dwFlags: if up {
                                                KEYEVENTF_KEYUP
                                            } else {
                                                Default::default()
                                            },
                                            ..Default::default()
                                        },
                                    },
                                })
                                .collect();
                            if SendInput(&inputs, std::mem::size_of::<INPUT>() as i32)
                                != inputs.len() as u32
                            {
                                return Err("Windows bloqueo el pegado. Puede haber distintos permisos entre las apps; el texto sigue copiado.".into());
                            }
                            return Ok(());
                        }
                    }
                }
                stayed_in_front = false;
                std::thread::sleep(std::time::Duration::from_millis(80));
                activate_window(hwnd, thread, focus, target.field.is_some());
                if let Some(field) = target.field {
                    let _ = crate::paste_focus::focus(field, true);
                }
            }
            Err(
            "No se pudo volver al campo original. El texto sigue copiado; no se pego en otra ventana."
                .into(),
        )
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn native_field_validation_rejects_another_window_and_destroyed_controls() {
            use windows::{
                core::w,
                Win32::UI::WindowsAndMessaging::{
                    CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_CHILD, WS_POPUP,
                },
            };
            unsafe {
                let create = |parent: Option<HWND>| {
                    CreateWindowExW(
                        WINDOW_EX_STYLE::default(),
                        w!("STATIC"),
                        w!("Whispera paste fixture"),
                        if parent.is_some() { WS_CHILD } else { WS_POPUP },
                        0,
                        0,
                        10,
                        10,
                        parent,
                        None,
                        None,
                        None,
                    )
                    .unwrap()
                };
                let first = create(None);
                let second = create(None);
                let field = create(Some(first));
                assert!(field_belongs_to(first, first));
                assert!(field_belongs_to(first, field));
                assert!(!field_belongs_to(second, field));
                DestroyWindow(field).unwrap();
                assert!(!field_belongs_to(first, field));
                DestroyWindow(first).unwrap();
                DestroyWindow(second).unwrap();
            }
        }
    }
}
#[cfg(target_os = "windows")]
pub use platform::*;

// Do not infer file support from a window title or alter pastes in other IDEs.
fn path_only_video_app(executable: &str) -> bool {
    executable.rsplit(['/', '\\']).next().is_some_and(|name| name.eq_ignore_ascii_case("antigravity.exe"))
}
#[cfg(target_os = "macos")]
pub fn prefers_video_path(_target: Target) -> bool { false }

#[cfg(test)]
mod video_path_tests {
    #[test]
    fn matches_only_known_executable() {
        assert!(super::path_only_video_app(r"C:\Apps\Antigravity\Antigravity.exe"));
        assert!(!super::path_only_video_app(r"C:\Antigravity\Codex.exe"));
        assert!(!super::path_only_video_app("Code.exe"));
    }
}
