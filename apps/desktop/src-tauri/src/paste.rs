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
                BringWindowToTop, GetAncestor, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo,
                GetWindowThreadProcessId, IsChild, IsIconic, IsWindow, SendMessageTimeoutW,
                SetForegroundWindow, ShowWindow, GA_ROOTOWNER, GUITHREADINFO, SMTO_ABORTIFHUNG,
                SMTO_NORMAL, SW_RESTORE, WM_NULL,
            },
        },
    };
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    /// Total time to bring the original window/field back before giving up (as before: 10 × 140 ms).
    const RESTORE_BUDGET: std::time::Duration = std::time::Duration::from_millis(1400);
    /// While inside this window, insist on the exact original field (as before: 5 attempts).
    const EXACT_FIELD_WINDOW: std::time::Duration = std::time::Duration::from_millis(700);

    fn compatible_field(evidence: crate::paste_focus::FieldMatch, same_native_focus: bool, stayed_in_front: bool, native_edit: bool) -> bool {
        match evidence {
            crate::paste_focus::FieldMatch::Same => true,
            crate::paste_focus::FieldMatch::Different => false,
            crate::paste_focus::FieldMatch::Unknown => same_native_focus && (stayed_in_front || native_edit),
        }
    }
    /// Waits until the target window's thread has processed its pending messages (the
    /// activation included) instead of sleeping a fixed 60 ms, then leaves a short margin for
    /// the cross-process focus hand-off of browsers/Electron before Ctrl+V is queued.
    unsafe fn settle(hwnd: HWND) {
        let mut result = 0usize;
        let _ = SendMessageTimeoutW(
            hwnd,
            WM_NULL,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_NORMAL,
            100,
            Some(&mut result),
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    #[derive(Clone, Copy)]
    #[cfg_attr(test, derive(Debug, PartialEq))]
    pub struct Target {
        hwnd: isize,
        focus: isize,
        pid: u32,
        field: Option<u64>,
    }
    #[cfg(test)]
    impl Target {
        pub(crate) fn fixture(field: u64) -> Self {
            Self { hwnd: 1, focus: 1, pid: 1, field: Some(field) }
        }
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
    // A renderer HWND can host many unrelated fields. Accept a native HWND as
    // the exact target only when that HWND identifies a text control itself.
    unsafe fn native_edit_control(hwnd: HWND, focus: HWND) -> bool {
        if hwnd == focus || !field_belongs_to(hwnd, focus) {
            return false;
        }
        let mut class = [0u16; 96];
        let len = GetClassNameW(focus, &mut class) as usize;
        let class = String::from_utf16_lossy(&class[..len]).to_ascii_lowercase();
        class == "edit" || class.starts_with("richedit") || class.starts_with("windowsforms10.edit.")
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
            let restore_started = std::time::Instant::now();
            let mut attempt = 0u32;
            // Readiness retries (`continue`) re-check without re-activating, as before;
            // only a window that lost the front is activated again.
            let mut reactivate = false;
            let mut verify_native_focus = false;
            while attempt == 0 || restore_started.elapsed() < RESTORE_BUDGET {
                if reactivate {
                    reactivate = false;
                    stayed_in_front = false;
                    std::thread::sleep(std::time::Duration::from_millis(40));
                    activate_window(hwnd, thread, focus, target.field.is_some());
                    if let Some(field) = target.field {
                        let _ = crate::paste_focus::focus(field, true);
                    }
                }
                attempt += 1;
                if GetForegroundWindow() == hwnd {
                    // Allow the app to process activation before submitting input.
                    if !(stayed_in_front && attempt == 1) {
                        settle(hwnd);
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
                        if expected.is_none() && !stayed_in_front {
                            // Clipboard panel paste retains its window-level fallback.
                            let exact = restore_started.elapsed() < EXACT_FIELD_WINDOW;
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
                            // Read the clipboard before the final focus check, since a busy
                            // clipboard may stall this call. A renderer's HWND is not a field ID.
                            let sequence = clipboard_win::seq_num();
                            verify_clipboard(expected)?;
                            use crate::paste_focus::FieldMatch;
                            let evidence = target.field.map_or(FieldMatch::Unknown, |field| {
                                crate::paste_focus::check_focus(field, false)
                            });
                            verify_native_focus = evidence == FieldMatch::Unknown;
                            let compatible = compatible_field(evidence, info.hwndFocus == focus, stayed_in_front,
                                !stayed_in_front && verify_native_focus && native_edit_control(hwnd, focus));
                            if !compatible {
                                if attempt == 1 {
                                    crate::trace::mark(if evidence == FieldMatch::Different { "UIA: campo distinto" } else { "foco nativo distinto o perdido" });
                                }
                                stayed_in_front = false;
                                if let Some(field) = target.field {
                                    if GetForegroundWindow() == hwnd {
                                        let _ = crate::paste_focus::focus(field, true);
                                    }
                                } else if native_edit_control(hwnd, focus) {
                                    activate_window(hwnd, thread, focus, false);
                                } else {
                                    break;
                                }
                                continue;
                            }
                            if sequence != clipboard_win::seq_num() {
                                return Err("El portapapeles cambio antes del pegado. La transcripcion sigue en el historial.".into());
                            }
                        }
                        if GetForegroundWindow() == hwnd && !modifiers_down() {
                            if expected.is_some() && verify_native_focus {
                                // Check the actual focused HWND again after clipboard I/O.
                                if GetGUIThreadInfo(thread, &mut info).is_err()
                                    || (info.hwndFocus != focus && !(info.hwndFocus.0.is_null() && focus == hwnd))
                                {
                                    continue;
                                }
                                crate::trace::mark("foco nativo compatible");
                            }
                            crate::trace::mark(if stayed_in_front && attempt == 1 {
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
                reactivate = true;
            }
            Err(
            "No se pudo verificar o restaurar el campo original. El texto sigue copiado."
                .into(),
        )
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn opaque_uia_identity_is_accepted_only_for_compatible_native_focus() {
            use crate::paste_focus::FieldMatch::{Different, Same, Unknown};
            assert!(compatible_field(Unknown, true, true, false));
            assert!(compatible_field(Unknown, true, false, true));
            assert!(!compatible_field(Unknown, false, true, false));
            assert!(!compatible_field(Different, true, true, true));
            assert!(compatible_field(Same, false, false, false));
        }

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
