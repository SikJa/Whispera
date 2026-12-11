//! Remember the last editable control per external window. COM objects stay on
//! one MTA thread; only numeric tokens cross into the dictation worker.
#[cfg(target_os = "macos")]
#[path = "macos/paste_focus.rs"]
mod platform;
#[cfg(target_os = "macos")]
pub use platform::*;

#[cfg(target_os = "windows")]
mod platform {
    use std::{
        collections::{HashMap, VecDeque},
        sync::{mpsc, OnceLock},
        time::{Duration, Instant},
    };
    use windows::Win32::{
        Foundation::HWND,
        System::Com::{
            CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
        },
        UI::{
            Accessibility::{
                CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationValuePattern,
                UIA_DocumentControlTypeId as UIA_DOCUMENT_CONTROL_TYPE_ID,
                UIA_EditControlTypeId as UIA_EDIT_CONTROL_TYPE_ID, UIA_ValuePatternId,
            },
            WindowsAndMessaging::{
                GetAncestor, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo,
                GetWindowThreadProcessId, IsChild, IsWindow, GA_ROOTOWNER, GUITHREADINFO,
            },
        },
    };

    #[derive(Clone, Copy)]
    pub struct Tracked {
        pub focus: isize,
        pub token: u64,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum FieldMatch { Same, Different, Unknown }

    enum Request {
        Capture(isize, u32, mpsc::Sender<Option<Tracked>>),
        Focus(u64, bool, Instant, mpsc::Sender<FieldMatch>),
    }
    struct Field {
        hwnd: isize,
        pid: u32,
        focus: isize,
        element: IUIAutomationElement,
    }
    static TRACKER: OnceLock<mpsc::SyncSender<Request>> = OnceLock::new();

    pub fn start() {
        TRACKER.get_or_init(|| {
            let (sender, receiver) = mpsc::sync_channel(8);
            let _ = std::thread::Builder::new()
                .name("whispera-input-focus".into())
                .spawn(move || unsafe {
                    if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                        return;
                    }
                    let Ok(automation): Result<IUIAutomation, _> =
                        CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
                    else {
                        return;
                    };
                    let mut recent = HashMap::<isize, Field>::new();
                    let mut order = VecDeque::new();
                    let mut pending = HashMap::<u64, Field>::new();
                    let mut tokens = VecDeque::new();
                    let mut next_token = 0u64;
                    let mut last_seen: Option<(isize, isize)> = None;
                    let mut idle_ticks = 0u32;
                    loop {
                        let poll = if idle_ticks >= 4 {
                            Duration::from_millis(1000)
                        } else {
                            Duration::from_millis(250)
                        };
                        let request = match receiver.recv_timeout(poll) {
                            Ok(request) => Some(request),
                            Err(mpsc::RecvTimeoutError::Timeout) => None,
                            Err(mpsc::RecvTimeoutError::Disconnected) => return,
                        };
                        if request.is_some() {
                            idle_ticks = 0;
                        }
                        // Focus checks must not wait behind another scan of the foreground field.
                        if !matches!(&request, Some(Request::Focus(..))) {
                            let force = if let Some(Request::Capture(hwnd, ..)) = &request {
                                // A capture must only return the result of the current UIA query.
                                recent.remove(hwnd);
                                order.retain(|old| old != hwnd);
                                true
                            } else {
                                false
                            };
                            if remember(&automation, &mut recent, &mut order, &mut last_seen, force)
                            {
                                idle_ticks = 0;
                            } else {
                                idle_ticks = idle_ticks.saturating_add(1);
                            }
                        }
                        match request {
                            Some(Request::Capture(hwnd, pid, reply)) => {
                                let tracked = recent
                                    .get(&hwnd)
                                    .filter(|field| field.pid == pid && GetForegroundWindow() == HWND(hwnd as _))
                                    .map(|field| {
                                        next_token = next_token.wrapping_add(1);
                                        pending.insert(
                                            next_token,
                                            Field {
                                                hwnd,
                                                pid,
                                                focus: field.focus,
                                                element: field.element.clone(),
                                            },
                                        );
                                        tokens.push_back(next_token);
                                        while tokens.len() > 16 {
                                            if let Some(old) = tokens.pop_front() {
                                                pending.remove(&old);
                                            }
                                        }
                                        Tracked {
                                            focus: field.focus,
                                            token: next_token,
                                        }
                                    });
                                let _ = reply.send(tracked);
                            }
                            Some(Request::Focus(token, restore, deadline, reply)) => {
                                let ready = pending.get(&token).map_or(FieldMatch::Unknown, |field| {
                                    let hwnd = HWND(field.hwnd as _);
                                    let mut pid = 0;
                                    GetWindowThreadProcessId(hwnd, Some(&mut pid));
                                    let mut focus_pid = 0;
                                    GetWindowThreadProcessId(
                                        HWND(field.focus as _),
                                        Some(&mut focus_pid),
                                    );
                                    if pid != field.pid
                                        || !IsWindow(Some(hwnd)).as_bool()
                                        || GetForegroundWindow() != hwnd
                                        || (restore
                                            && !belongs_to_window_with_focus_pid(
                                                &automation,
                                                &field.element,
                                                hwnd,
                                                focus_pid,
                                            ))
                                    {
                                        return FieldMatch::Unknown;
                                    }
                                    if restore {
                                        if Instant::now() >= deadline
                                            || GetForegroundWindow() != hwnd
                                            || field.element.SetFocus().is_err()
                                        {
                                        return FieldMatch::Unknown;
                                        }
                                    }
                                    field_match(&automation, &field.element)
                                });
                                let _ = reply.send(ready);
                            }
                            None => {}
                        }
                    }
                });
            sender
        });
    }

    unsafe fn field_match(automation: &IUIAutomation, original: &IUIAutomationElement) -> FieldMatch {
        let Ok(current) = automation.GetFocusedElement() else { return FieldMatch::Unknown; };
        if automation.CompareElements(&current, original).is_ok_and(|same| same.as_bool()) {
            return FieldMatch::Same;
        }
        // A provider can recreate the same control. Treat incompatible live identities or
        // two distinct on-screen controls as evidence, not an object comparison by itself.
        let (old_id, new_id) = (original.CurrentAutomationId(), current.CurrentAutomationId());
        if let (Ok(old), Ok(new)) = (old_id, new_id) {
            if !old.is_empty() && !new.is_empty() && old != new { return FieldMatch::Different; }
        }
        if let (Ok(old), Ok(new)) = (original.CurrentNativeWindowHandle(), current.CurrentNativeWindowHandle()) {
            if !old.0.is_null() && !new.0.is_null() && old != new { return FieldMatch::Different; }
        }
        if let (Ok(old), Ok(new)) = (original.CurrentBoundingRectangle(), current.CurrentBoundingRectangle()) {
            let disjoint = old.right <= new.left || new.right <= old.left || old.bottom <= new.top || new.bottom <= old.top;
            if old.right > old.left && old.bottom > old.top && new.right > new.left && new.bottom > new.top
                && disjoint && original.CurrentIsOffscreen().is_ok_and(|offscreen| !offscreen.as_bool())
            { return FieldMatch::Different; }
        }
        FieldMatch::Unknown
    }

    unsafe fn hwnd_belongs_to(hwnd: HWND, focus: HWND, hwnd_pid: u32) -> bool {
        if !IsWindow(Some(focus)).as_bool() {
            return false;
        }
        if focus == hwnd || IsChild(hwnd, focus).as_bool() {
            return true;
        }
        let mut focus_pid = 0;
        GetWindowThreadProcessId(focus, Some(&mut focus_pid));
        hwnd_pid != 0 && focus_pid == hwnd_pid && GetAncestor(focus, GA_ROOTOWNER) == hwnd
    }

    unsafe fn is_application_frame_window(hwnd: HWND) -> bool {
        let mut buf = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut buf);
        len > 0
            && buf[..len as usize]
                .iter()
                .copied()
                .eq("ApplicationFrameWindow".encode_utf16())
    }

    unsafe fn remember(
        automation: &IUIAutomation,
        recent: &mut HashMap<isize, Field>,
        order: &mut VecDeque<isize>,
        last_seen: &mut Option<(isize, isize)>,
        force: bool,
    ) -> bool {
        let hwnd = GetForegroundWindow();
        let mut pid = 0;
        let thread = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if thread == 0 || pid == std::process::id() {
            let own = (hwnd.0 as isize, 0);
            if *last_seen != Some(own) {
                *last_seen = Some(own);
            }
            return false;
        }
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if GetGUIThreadInfo(thread, &mut info).is_err() || GetForegroundWindow() != hwnd {
            return false;
        }
        // UWP / WinUI3 / Store frames can host input in another thread or XAML island
        // and report hwndFocus == NULL; fall back to the top-level window handle.
        if info.hwndFocus.0.is_null() {
            info.hwndFocus = hwnd;
        }
        if !hwnd_belongs_to(hwnd, info.hwndFocus, pid) {
            return false;
        }
        // Skip cross-process UIA calls on idle ticks while the foreground window
        // and its focused HWND have not changed; Capture still forces a fresh read
        // for apps like browsers where multiple inputs share one HWND.
        let key = hwnd.0 as isize;
        let current = (key, info.hwndFocus.0 as isize);
        if !force && *last_seen == Some(current) {
            return false;
        }
        *last_seen = Some(current);
        let Ok(element) = automation.GetFocusedElement() else {
            if GetForegroundWindow() == hwnd {
                recent.remove(&key);
                order.retain(|&old| old != key);
            }
            return true;
        };
        let mut focus_pid = 0;
        GetWindowThreadProcessId(info.hwndFocus, Some(&mut focus_pid));
        // Do not remember generic document/body controls or buttons as text fields.
        // Also clear any previous field remembered for this window so a stale URL
        // bar or tab input is never reused after focus moves elsewhere.
        let editable = match element.CurrentControlType().ok() {
            Some(UIA_EDIT_CONTROL_TYPE_ID) => element
                .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .and_then(|pattern| pattern.CurrentIsReadOnly())
                .map_or(true, |read_only| !read_only.as_bool()),
            Some(UIA_DOCUMENT_CONTROL_TYPE_ID) => element
                .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .and_then(|pattern| pattern.CurrentIsReadOnly())
                .is_ok_and(|read_only| !read_only.as_bool()),
            _ => false,
        };
        if !editable
            || !element
                .CurrentIsEnabled()
                .map(|v| v.as_bool())
                .unwrap_or(false)
            || !element
                .CurrentIsKeyboardFocusable()
                .map(|v| v.as_bool())
                .unwrap_or(false)
            || !belongs_to_window_with_focus_pid(automation, &element, hwnd, focus_pid)
        {
            if GetForegroundWindow() == hwnd {
                recent.remove(&key);
                order.retain(|&old| old != key);
            }
            return true;
        }
        if GetForegroundWindow() != hwnd {
            return true;
        }
        recent.insert(
            key,
            Field {
                hwnd: key,
                pid,
                focus: info.hwndFocus.0 as isize,
                element,
            },
        );
        order.retain(|&old| old != key);
        order.push_back(key);
        while order.len() > 16 {
            if let Some(old) = order.pop_front() {
                recent.remove(&old);
            }
        }
        true
    }

    #[cfg_attr(not(test), allow(dead_code))]
    unsafe fn belongs_to_window(
        automation: &IUIAutomation,
        element: &IUIAutomationElement,
        hwnd: HWND,
    ) -> bool {
        belongs_to_window_with_focus_pid(automation, element, hwnd, 0)
    }

    unsafe fn belongs_to_window_with_focus_pid(
        automation: &IUIAutomation,
        element: &IUIAutomationElement,
        hwnd: HWND,
        focus_pid: u32,
    ) -> bool {
        let mut hwnd_pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut hwnd_pid));
        let allow_cross_pid = is_application_frame_window(hwnd);
        let Ok(walker) = automation.ControlViewWalker() else {
            return false;
        };
        let mut node = element.clone();
        for _ in 0..128 {
            if let Ok(native) = node.CurrentNativeWindowHandle() {
                if !native.0.is_null() {
                    return hwnd_belongs_to(hwnd, native, hwnd_pid);
                }
            }
            if !allow_cross_pid && hwnd_pid != 0 {
                if let Ok(node_pid) = node.CurrentProcessId() {
                    let npid = node_pid as u32;
                    if npid != 0 && npid != hwnd_pid && (focus_pid == 0 || npid != focus_pid) {
                        return false;
                    }
                }
            }
            let Ok(parent) = walker.GetParentElement(&node) else {
                return false;
            };
            node = parent;
        }
        false
    }

    pub fn capture(hwnd: isize, pid: u32) -> Option<Tracked> {
        start();
        let (reply, response) = mpsc::channel();
        TRACKER
            .get()?
            .try_send(Request::Capture(hwnd, pid, reply))
            .ok()?;
        response
            .recv_timeout(Duration::from_millis(400))
            .ok()
            .flatten()
    }
    pub fn check_focus(token: u64, restore: bool) -> FieldMatch {
        let (reply, response) = mpsc::channel();
        let deadline = Instant::now() + Duration::from_millis(400);
        if TRACKER.get().is_some_and(|tracker| tracker.try_send(Request::Focus(token, restore, deadline, reply)).is_ok()) {
            response.recv_timeout(deadline.saturating_duration_since(Instant::now())).unwrap_or(FieldMatch::Unknown)
        } else {
            FieldMatch::Unknown
        }
    }

    pub fn focus(token: u64, restore: bool) -> bool {
        check_focus(token, restore) == FieldMatch::Same
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn windows_accessibility_identifies_text_fields_instead_of_their_host_window() {
            std::thread::spawn(|| unsafe {
                use windows::{
                    core::w,
                    Win32::UI::WindowsAndMessaging::{
                        CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_CHILD, WS_POPUP,
                    },
                };
                CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
                let automation: IUIAutomation =
                    CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
                let parent = CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    w!("STATIC"),
                    w!("Whispera focus fixture"),
                    WS_POPUP,
                    0,
                    0,
                    10,
                    10,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap();
                let edit = CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    w!("EDIT"),
                    w!(""),
                    WS_CHILD,
                    0,
                    0,
                    10,
                    10,
                    Some(parent),
                    None,
                    None,
                    None,
                )
                .unwrap();
                let field = automation.ElementFromHandle(edit).unwrap();
                let host = automation.ElementFromHandle(parent).unwrap();
                assert_eq!(field.CurrentControlType().unwrap(), UIA_EDIT_CONTROL_TYPE_ID);
                assert!(!automation.CompareElements(&host, &field).unwrap().as_bool());
                assert!(automation
                    .CompareElements(&field, &field.clone())
                    .unwrap()
                    .as_bool());
                assert!(belongs_to_window(&automation, &field, parent));
                let other = CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    w!("STATIC"),
                    w!("Other paste fixture"),
                    WS_POPUP,
                    0,
                    0,
                    10,
                    10,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap();
                assert!(!belongs_to_window(&automation, &field, other));
                DestroyWindow(other).unwrap();
                DestroyWindow(edit).unwrap();
                DestroyWindow(parent).unwrap();
            })
            .join()
            .unwrap();
        }
    }
}
#[cfg(target_os = "windows")]
pub use platform::*;
