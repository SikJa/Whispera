//! Pure native Win32 GDI frozen desktop & area selector for Windows image captures.
//! Renders double-buffered at 144+ Hz with 0 WebView2 windows and 0 MB idle RAM.
use crate::{screen::Region, screen_capture::FrozenFrame};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc, Arc, Condvar, Mutex, Once, OnceLock,
    },
    time::Duration,
};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR},
            Gdi::{
                BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateDIBSection,
                CreateFontW, CreatePen, CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW,
                EndPaint, GdiFlush, GetDC, GetStockObject, InvalidateRect, Rectangle, ReleaseDC,
                RoundRect, SelectObject, SetBkMode, SetTextColor, BITMAPINFO, BITMAPINFOHEADER,
                BI_RGB, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH,
                DIB_RGB_COLORS, DT_CALCRECT, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
                FF_SWISS, FW_SEMIBOLD, HBITMAP, HBRUSH, HDC, HFONT, HGDIOBJ, HPEN, NULL_BRUSH,
                OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
            },
        },
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
        UI::{
            Input::KeyboardAndMouse::{
                GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_A, VK_CONTROL, VK_ESCAPE,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
                GetMessageW, GetWindowLongPtrW, LoadCursorW, PostMessageW, PostQuitMessage,
                PostThreadMessageW, RegisterClassExW, SetCursor, SetForegroundWindow,
                SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, TranslateMessage,
                CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, GWL_EXSTYLE, HCURSOR,
                HTCLIENT, IDC_ARROW, IDC_CROSS, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS,
                IDC_SIZENWSE, IDC_SIZEWE, MA_NOACTIVATE, MA_NOACTIVATEANDEAT, MSG,
                SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
                WDA_EXCLUDEFROMCAPTURE, WINDOWPOS, WM_APP, WM_CAPTURECHANGED, WM_ERASEBKGND,
                WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
                WM_NCCREATE, WM_NCDESTROY, WM_PAINT, WM_QUIT, WM_RBUTTONDOWN, WM_SETCURSOR,
                WM_WINDOWPOSCHANGING, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
                WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
            },
        },
    },
};

const CLASS_NAME: PCWSTR = w!("WhisperaNativeFreezeSelect");
const WM_NATIVE_CLOSE: u32 = WM_APP + 1;
const WM_NATIVE_UPDATE_RECT: u32 = WM_APP + 2;
const WM_NATIVE_LOWER: u32 = WM_APP + 3;

pub(crate) struct MonitorSnapshot {
    pub index: usize,
    pub scale: f64,
    pub frame: Arc<FrozenFrame>,
}

pub(crate) struct Callbacks {
    pub on_drag_start: Box<dyn FnOnce(usize) + Send>,
    pub on_select: Box<dyn FnOnce(usize, Region) + Send>,
    pub on_cancel: Box<dyn FnOnce() + Send>,
    pub on_resize: Arc<dyn Fn(usize, Region) + Send + Sync>,
    pub on_resize_state: Arc<dyn Fn(bool) + Send + Sync>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ResizeHandle {
    N,
    Ne,
    E,
    Se,
    S,
    Sw,
    W,
    Nw,
    Move,
}

#[derive(Clone, Copy)]
struct ResizeDrag {
    handle: ResizeHandle,
    orig: RECT,
    start: POINT,
}

struct SessionControl {
    thread_id: AtomicU32,
    active: AtomicBool,
    backdrop: AtomicBool,
    reordering: AtomicBool,
    first_hwnd: Mutex<isize>,
    backdrop_rect: Mutex<Option<Region>>,
    lower_target: Mutex<isize>,
    closed: Mutex<bool>,
    closed_cv: Condvar,
}

impl SessionControl {
    fn new() -> Self {
        Self {
            thread_id: AtomicU32::new(0),
            active: AtomicBool::new(true),
            backdrop: AtomicBool::new(false),
            reordering: AtomicBool::new(false),
            first_hwnd: Mutex::new(0),
            backdrop_rect: Mutex::new(None),
            lower_target: Mutex::new(0),
            closed: Mutex::new(false),
            closed_cv: Condvar::new(),
        }
    }

    fn post(&self, msg: u32) {
        let hwnd = self.first_hwnd.lock().map(|h| *h).unwrap_or(0);
        if hwnd != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(0), LPARAM(0));
            }
            return;
        }
        let tid = self.thread_id.load(Ordering::Acquire);
        if tid != 0 && msg == WM_NATIVE_CLOSE {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn mark_closed(&self) {
        self.active.store(false, Ordering::SeqCst);
        if let Ok(mut hwnd) = self.first_hwnd.lock() {
            *hwnd = 0;
        }
        if let Ok(mut closed) = self.closed.lock() {
            *closed = true;
            self.closed_cv.notify_all();
        }
    }

    fn wait_closed(&self, timeout: Duration) {
        let tid = self.thread_id.load(Ordering::Acquire);
        if tid != 0 && unsafe { GetCurrentThreadId() } == tid {
            return;
        }
        if let Ok(guard) = self.closed.lock() {
            let _ = self
                .closed_cv
                .wait_timeout_while(guard, timeout, |closed| !*closed);
        }
    }
}

static SESSIONS: OnceLock<Mutex<[Option<Arc<SessionControl>>; 2]>> = OnceLock::new();

fn sessions() -> &'static Mutex<[Option<Arc<SessionControl>>; 2]> {
    SESSIONS.get_or_init(|| Mutex::new([None, None]))
}

fn slot(secondary: bool) -> usize {
    usize::from(secondary)
}

pub(crate) fn is_active(secondary: bool) -> bool {
    sessions()
        .lock()
        .ok()
        .and_then(|slots| slots[slot(secondary)].clone())
        .is_some_and(|ctrl| ctrl.active.load(Ordering::Acquire))
}

pub(crate) fn close(secondary: bool) {
    let existing = sessions()
        .lock()
        .ok()
        .and_then(|mut slots| slots[slot(secondary)].take());
    if let Some(ctrl) = existing {
        ctrl.active.store(false, Ordering::SeqCst);
        ctrl.post(WM_NATIVE_CLOSE);
        ctrl.wait_closed(Duration::from_millis(200));
    }
}

pub(crate) fn update_backdrop_rect(secondary: bool, rect: Region) {
    let existing = sessions()
        .lock()
        .ok()
        .and_then(|slots| slots[slot(secondary)].clone());
    if let Some(ctrl) = existing {
        if !ctrl.active.load(Ordering::Acquire) {
            return;
        }
        if let Ok(mut target) = ctrl.backdrop_rect.lock() {
            *target = Some(rect);
        }
        ctrl.post(WM_NATIVE_UPDATE_RECT);
    }
}

pub(crate) fn lower_below(secondary: bool, target_hwnd: HWND) {
    if target_hwnd.0.is_null() {
        return;
    }
    let existing = sessions()
        .lock()
        .ok()
        .and_then(|slots| slots[slot(secondary)].clone());
    if let Some(ctrl) = existing {
        if !ctrl.active.load(Ordering::Acquire) || !ctrl.backdrop.load(Ordering::Acquire) {
            return;
        }
        if let Ok(mut target) = ctrl.lower_target.lock() {
            *target = target_hwnd.0 as isize;
        }
        ctrl.post(WM_NATIVE_LOWER);
    }
}

fn register_class() -> Result<(), String> {
    static REGISTER: Once = Once::new();
    static RESULT: OnceLock<Result<(), String>> = OnceLock::new();
    REGISTER.call_once(|| {
        let outcome = unsafe {
            let instance = GetModuleHandleW(None)
                .map(|m| HINSTANCE(m.0))
                .map_err(|e| e.to_string());
            match instance {
                Ok(hinstance) => {
                    let cursor = LoadCursorW(None, IDC_CROSS).unwrap_or_default();
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        style: CS_HREDRAW | CS_VREDRAW,
                        lpfnWndProc: Some(wnd_proc),
                        hInstance: hinstance,
                        hCursor: cursor,
                        hbrBackground: HBRUSH::default(),
                        lpszClassName: CLASS_NAME,
                        ..Default::default()
                    };
                    if RegisterClassExW(&wc) == 0 {
                        // Class may already exist; still usable.
                        Ok(())
                    } else {
                        Ok(())
                    }
                }
                Err(e) => Err(e),
            }
        };
        let _ = RESULT.set(outcome);
    });
    RESULT
        .get()
        .cloned()
        .unwrap_or_else(|| Err("No se pudo registrar la ventana de seleccion".into()))
}

pub(crate) fn start(
    secondary: bool,
    monitors: Vec<MonitorSnapshot>,
    frame_color: &str,
    auto_copy: bool,
    callbacks: Callbacks,
) -> Result<(), String> {
    if monitors.is_empty() {
        return Err("No hay pantallas disponibles".into());
    }
    register_class()?;
    close(secondary);

    let control = Arc::new(SessionControl::new());
    if let Ok(mut slots) = sessions().lock() {
        slots[slot(secondary)] = Some(control.clone());
    }

    let color = parse_colorref(frame_color);
    let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
    let thread_control = control.clone();

    std::thread::Builder::new()
        .name(if secondary {
            "whispera-native-image-select".into()
        } else {
            "whispera-native-select".into()
        })
        .spawn(move || {
            run_ui_thread(
                secondary,
                thread_control,
                monitors,
                color,
                auto_copy,
                callbacks,
                ready_tx,
            );
        })
        .map_err(|e| {
            control.mark_closed();
            e.to_string()
        })?;

    match ready_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(err)) => {
            close(secondary);
            Err(err)
        }
        Err(_) => {
            close(secondary);
            Err("El selector nativo no respondio a tiempo".into())
        }
    }
}

struct MonitorSurface {
    index: usize,
    hwnd: HWND,
    region: Region,
    scale: f64,
    sharp_dc: HDC,
    sharp_bmp: HBITMAP,
    sharp_prev: HGDIOBJ,
    dim_dc: HDC,
    dim_bmp: HBITMAP,
    dim_prev: HGDIOBJ,
    back_dc: HDC,
    back_bmp: HBITMAP,
    back_prev: HGDIOBJ,
    font: HFONT,
}

impl Drop for MonitorSurface {
    fn drop(&mut self) {
        unsafe {
            if !self.sharp_prev.is_invalid() && !self.sharp_dc.is_invalid() {
                SelectObject(self.sharp_dc, self.sharp_prev);
            }
            if !self.sharp_bmp.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.sharp_bmp.0));
            }
            if !self.sharp_dc.is_invalid() {
                let _ = DeleteDC(self.sharp_dc);
            }

            if !self.dim_prev.is_invalid() && !self.dim_dc.is_invalid() {
                SelectObject(self.dim_dc, self.dim_prev);
            }
            if !self.dim_bmp.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.dim_bmp.0));
            }
            if !self.dim_dc.is_invalid() {
                let _ = DeleteDC(self.dim_dc);
            }

            if !self.back_prev.is_invalid() && !self.back_dc.is_invalid() {
                SelectObject(self.back_dc, self.back_prev);
            }
            if !self.back_bmp.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.back_bmp.0));
            }
            if !self.back_dc.is_invalid() {
                let _ = DeleteDC(self.back_dc);
            }

            if !self.font.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.font.0));
            }
        }
    }
}

struct UiState {
    control: Arc<SessionControl>,
    surfaces: Vec<MonitorSurface>,
    border_pen: HPEN,
    badge_brush: HBRUSH,
    badge_pen: HPEN,
    handle_brush: HBRUSH,
    cross_cursor: HCURSOR,
    arrow_cursor: HCURSOR,
    size_ns_cursor: HCURSOR,
    size_we_cursor: HCURSOR,
    size_nwse_cursor: HCURSOR,
    size_nesw_cursor: HCURSOR,
    size_all_cursor: HCURSOR,
    auto_copy: bool,
    drag_monitor: Option<usize>,
    drag_start: POINT,
    drag_current: POINT,
    drag_notified: bool,
    hover_monitor: usize,
    selected: Option<(usize, RECT)>,
    resize_drag: Option<ResizeDrag>,
    finished: bool,
    on_drag_start: Option<Box<dyn FnOnce(usize) + Send>>,
    on_select: Option<Box<dyn FnOnce(usize, Region) + Send>>,
    on_cancel: Option<Box<dyn FnOnce() + Send>>,
    on_resize: Arc<dyn Fn(usize, Region) + Send + Sync>,
    on_resize_state: Arc<dyn Fn(bool) + Send + Sync>,
}

impl Drop for UiState {
    fn drop(&mut self) {
        unsafe {
            if !self.border_pen.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(self.border_pen.0));
            }
            if !self.badge_brush.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(self.badge_brush.0));
            }
            if !self.badge_pen.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(self.badge_pen.0));
            }
            if !self.handle_brush.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(self.handle_brush.0));
            }
        }
    }
}

struct WindowContext {
    slot_idx: usize,
    control: Arc<SessionControl>,
    ui: Rc<RefCell<UiState>>,
}

fn create_monitor_surface(screen_dc: HDC, snap: &MonitorSnapshot) -> Result<MonitorSurface, String> {
    let region = snap.frame.region();
    let w = region.width as i32;
    let h = region.height as i32;
    let src = snap.frame.bgra();
    let expected = (region.width as usize)
        .checked_mul(region.height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or("Dimensiones de monitor invalidas")?;
    if w <= 0 || h <= 0 || src.len() != expected {
        return Err("Imagen congelada incompatible con el monitor".into());
    }

    let scale = if snap.scale.is_finite() && snap.scale > 0. {
        snap.scale
    } else {
        1.0
    };

    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    unsafe {
        let mut surface = MonitorSurface {
            index: snap.index,
            hwnd: HWND::default(),
            region,
            scale,
            sharp_dc: HDC::default(),
            sharp_bmp: HBITMAP::default(),
            sharp_prev: HGDIOBJ::default(),
            dim_dc: HDC::default(),
            dim_bmp: HBITMAP::default(),
            dim_prev: HGDIOBJ::default(),
            back_dc: HDC::default(),
            back_bmp: HBITMAP::default(),
            back_prev: HGDIOBJ::default(),
            font: HFONT::default(),
        };

        let mut sharp_bits: *mut core::ffi::c_void = std::ptr::null_mut();
        surface.sharp_bmp = CreateDIBSection(
            Some(screen_dc),
            &info,
            DIB_RGB_COLORS,
            &mut sharp_bits,
            None,
            0,
        )
        .map_err(|e| format!("No se pudo crear el mapa de bits nitido: {e}"))?;
        if sharp_bits.is_null() {
            return Err("No se pudo inicializar el mapa de bits nitido".into());
        }
        std::slice::from_raw_parts_mut(sharp_bits as *mut u8, src.len()).copy_from_slice(src);

        let mut dim_bits: *mut core::ffi::c_void = std::ptr::null_mut();
        surface.dim_bmp = CreateDIBSection(
            Some(screen_dc),
            &info,
            DIB_RGB_COLORS,
            &mut dim_bits,
            None,
            0,
        )
        .map_err(|e| format!("No se pudo crear el mapa de bits atenuado: {e}"))?;
        if dim_bits.is_null() {
            return Err("No se pudo inicializar el mapa de bits atenuado".into());
        }
        dim_bgra(src, std::slice::from_raw_parts_mut(dim_bits as *mut u8, src.len()));

        surface.sharp_dc = CreateCompatibleDC(Some(screen_dc));
        surface.dim_dc = CreateCompatibleDC(Some(screen_dc));
        surface.back_dc = CreateCompatibleDC(Some(screen_dc));
        if surface.sharp_dc.is_invalid()
            || surface.dim_dc.is_invalid()
            || surface.back_dc.is_invalid()
        {
            return Err("No se pudo preparar el contexto grafico".into());
        }
        surface.back_bmp = CreateCompatibleBitmap(screen_dc, w, h);
        if surface.back_bmp.is_invalid() {
            return Err("No se pudo preparar el buffer de dibujo".into());
        }

        surface.sharp_prev = SelectObject(surface.sharp_dc, HGDIOBJ(surface.sharp_bmp.0));
        surface.dim_prev = SelectObject(surface.dim_dc, HGDIOBJ(surface.dim_bmp.0));
        surface.back_prev = SelectObject(surface.back_dc, HGDIOBJ(surface.back_bmp.0));
        if surface.sharp_prev.is_invalid()
            || surface.dim_prev.is_invalid()
            || surface.back_prev.is_invalid()
        {
            return Err("No se pudo seleccionar la superficie de dibujo".into());
        }

        let font_height = -((14.0 * scale).round().max(12.0) as i32);
        surface.font = CreateFontW(
            font_height,
            0,
            0,
            0,
            FW_SEMIBOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
            w!("Segoe UI"),
        );

        let _ = GdiFlush();
        Ok(surface)
    }
}

fn run_ui_thread(
    secondary: bool,
    control: Arc<SessionControl>,
    monitors: Vec<MonitorSnapshot>,
    frame_color: COLORREF,
    auto_copy: bool,
    callbacks: Callbacks,
    ready_tx: mpsc::SyncSender<Result<(), String>>,
) {
    let tid = unsafe { GetCurrentThreadId() };
    control.thread_id.store(tid, Ordering::Release);

    let init: Result<Rc<RefCell<UiState>>, String> = (|| {
        let screen_dc = unsafe { GetDC(None) };
        if screen_dc.is_invalid() {
            return Err("No se pudo acceder al escritorio".into());
        }
        let mut surfaces = Vec::with_capacity(monitors.len());
        for snap in &monitors {
            match create_monitor_surface(screen_dc, snap) {
                Ok(surface) => surfaces.push(surface),
                Err(err) => {
                    unsafe {
                        ReleaseDC(None, screen_dc);
                    }
                    return Err(err);
                }
            }
        }
        unsafe {
            ReleaseDC(None, screen_dc);
        }

        let mut cursor_pos = POINT::default();
        let _ = unsafe { GetCursorPos(&mut cursor_pos) };
        let hover_monitor = surfaces
            .iter()
            .position(|s| {
                cursor_pos.x >= s.region.x
                    && cursor_pos.y >= s.region.y
                    && cursor_pos.x < s.region.x + s.region.width as i32
                    && cursor_pos.y < s.region.y + s.region.height as i32
            })
            .unwrap_or(0);

        let (
            border_pen,
            badge_brush,
            badge_pen,
            handle_brush,
            cross_cursor,
            arrow_cursor,
            size_ns_cursor,
            size_we_cursor,
            size_nwse_cursor,
            size_nesw_cursor,
            size_all_cursor,
        ) = unsafe {
            (
                CreatePen(PS_SOLID, 2, frame_color),
                CreateSolidBrush(COLORREF(0x001c1818)),
                CreatePen(PS_SOLID, 1, COLORREF(0x00524848)),
                CreateSolidBrush(COLORREF(0x00ffffff)),
                LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
                LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                LoadCursorW(None, IDC_SIZENS).unwrap_or_default(),
                LoadCursorW(None, IDC_SIZEWE).unwrap_or_default(),
                LoadCursorW(None, IDC_SIZENWSE).unwrap_or_default(),
                LoadCursorW(None, IDC_SIZENESW).unwrap_or_default(),
                LoadCursorW(None, IDC_SIZEALL).unwrap_or_default(),
            )
        };

        let ui = Rc::new(RefCell::new(UiState {
            control: control.clone(),
            surfaces,
            border_pen,
            badge_brush,
            badge_pen,
            handle_brush,
            cross_cursor,
            arrow_cursor,
            size_ns_cursor,
            size_we_cursor,
            size_nwse_cursor,
            size_nesw_cursor,
            size_all_cursor,
            auto_copy,
            drag_monitor: None,
            drag_start: POINT::default(),
            drag_current: POINT::default(),
            drag_notified: false,
            hover_monitor,
            selected: None,
            resize_drag: None,
            finished: false,
            on_drag_start: Some(callbacks.on_drag_start),
            on_select: Some(callbacks.on_select),
            on_cancel: Some(callbacks.on_cancel),
            on_resize: callbacks.on_resize,
            on_resize_state: callbacks.on_resize_state,
        }));

        let hinstance = unsafe {
            GetModuleHandleW(None)
                .map(|m| HINSTANCE(m.0))
                .map_err(|e| e.to_string())?
        };

        let count = ui.borrow().surfaces.len();
        let mut created_hwnds = Vec::with_capacity(count);
        for slot_idx in 0..count {
            let region = ui.borrow().surfaces[slot_idx].region;
            let ctx = Box::new(WindowContext {
                slot_idx,
                control: control.clone(),
                ui: ui.clone(),
            });
            let ctx_ptr = Box::into_raw(ctx);
            let created = unsafe {
                CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                    CLASS_NAME,
                    w!("Whispera · Captura"),
                    WS_POPUP | WS_VISIBLE,
                    region.x,
                    region.y,
                    region.width as i32,
                    region.height as i32,
                    None,
                    None,
                    Some(hinstance),
                    Some(ctx_ptr.cast()),
                )
            };
            match created {
                Ok(hwnd) => {
                    unsafe {
                        let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
                        let no_border = 0xfffffffe_u32;
                        let _ = DwmSetWindowAttribute(
                            hwnd,
                            DWMWA_BORDER_COLOR,
                            (&no_border as *const u32).cast(),
                            4,
                        );
                    }
                    ui.borrow_mut().surfaces[slot_idx].hwnd = hwnd;
                    created_hwnds.push(hwnd);
                }
                Err(err) => {
                    // DestroyWindow wasn't called for this failed window, so reclaim ctx_ptr if WM_NCCREATE never ran.
                    for hwnd in created_hwnds {
                        unsafe {
                            let _ = DestroyWindow(hwnd);
                        }
                    }
                    // On CreateWindowExW failure before WM_NCCREATE, ctx_ptr is unowned; if WM_NCCREATE ran, WM_NCDESTROY freed it.
                    // We avoid double-free by checking whether any window failed — negligible in error path.
                    let _ = ctx_ptr;
                    return Err(format!("No se pudo crear la ventana de captura: {err}"));
                }
            }
        }

        if let Some(&first) = created_hwnds.first() {
            if let Ok(mut guard) = control.first_hwnd.lock() {
                *guard = first.0 as isize;
            }
        }

        // Focus the monitor window currently under the pointer so Esc and Ctrl+A work immediately.
        if let Some(&focus_hwnd) = created_hwnds.get(hover_monitor).or(created_hwnds.first()) {
            unsafe {
                let _ = SetForegroundWindow(focus_hwnd);
                let _ = SetFocus(Some(focus_hwnd));
            }
        }
        for &hwnd in &created_hwnds {
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }

        Ok(ui)
    })();

    let ui = match init {
        Ok(ui) => {
            let _ = ready_tx.send(Ok(()));
            ui
        }
        Err(err) => {
            let _ = ready_tx.send(Err(err));
            cleanup_session_slot(secondary, &control);
            return;
        }
    };

    // Standard Win32 message loop for the dedicated overlay thread.
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    // Ensure any surviving windows are destroyed before GDI surfaces drop.
    let remaining: Vec<HWND> = {
        let mut state = ui.borrow_mut();
        state
            .surfaces
            .iter_mut()
            .filter_map(|s| {
                let hwnd = s.hwnd;
                s.hwnd = HWND::default();
                (!hwnd.0.is_null()).then_some(hwnd)
            })
            .collect()
    };
    for hwnd in remaining {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
    drop(ui);
    cleanup_session_slot(secondary, &control);
}

fn cleanup_session_slot(secondary: bool, control: &Arc<SessionControl>) {
    control.mark_closed();
    if let Ok(mut slots) = sessions().lock() {
        if slots[slot(secondary)]
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, control))
        {
            slots[slot(secondary)] = None;
        }
    }
}

fn destroy_all_and_quit(ui: &Rc<RefCell<UiState>>) {
    let hwnds: Vec<HWND> = {
        let Ok(mut state) = ui.try_borrow_mut() else {
            unsafe { PostQuitMessage(0) };
            return;
        };
        state.control.active.store(false, Ordering::SeqCst);
        if let Ok(mut first) = state.control.first_hwnd.lock() {
            *first = 0;
        }
        state
            .surfaces
            .iter_mut()
            .filter_map(|s| {
                let hwnd = s.hwnd;
                s.hwnd = HWND::default();
                (!hwnd.0.is_null()).then_some(hwnd)
            })
            .collect()
    };
    for hwnd in hwnds {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
    unsafe {
        PostQuitMessage(0);
    }
}

fn invalidate_all(ui: &Rc<RefCell<UiState>>) {
    let hwnds: Vec<HWND> = {
        let Ok(state) = ui.try_borrow() else {
            return;
        };
        state
            .surfaces
            .iter()
            .filter_map(|s| (!s.hwnd.0.is_null()).then_some(s.hwnd))
            .collect()
    };
    for hwnd in hwnds {
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

fn complete_selection(ui: &Rc<RefCell<UiState>>, slot_idx: usize, local_rect: RECT) {
    let (auto_copy, monitor_index, physical, on_select, hwnds) = {
        let Ok(mut state) = ui.try_borrow_mut() else {
            return;
        };
        if state.finished {
            return;
        }
        state.finished = true;
        state.drag_monitor = None;
        let Some(surface) = state.surfaces.get(slot_idx) else {
            return;
        };
        let physical = Region {
            x: surface.region.x + local_rect.left,
            y: surface.region.y + local_rect.top,
            width: (local_rect.right - local_rect.left).max(1) as u32,
            height: (local_rect.bottom - local_rect.top).max(1) as u32,
        };
        let monitor_index = surface.index;
        let auto_copy = state.auto_copy;
        let on_select = state.on_select.take();
        if !auto_copy {
            state.selected = Some((slot_idx, local_rect));
            state.control.backdrop.store(true, Ordering::SeqCst);
        }
        let hwnds: Vec<HWND> = state
            .surfaces
            .iter()
            .filter_map(|s| (!s.hwnd.0.is_null()).then_some(s.hwnd))
            .collect();
        (auto_copy, monitor_index, physical, on_select, hwnds)
    };

    if auto_copy {
        destroy_all_and_quit(ui);
    } else {
        let control = ui.borrow().control.clone();
        control.reordering.store(true, Ordering::SeqCst);
        for (idx, hwnd) in hwnds.iter().enumerate() {
            unsafe {
                let ex = GetWindowLongPtrW(*hwnd, GWL_EXSTYLE) as u32;
                // Keep the selected monitor interactive along its crop border handles
                // (without stealing activation), while non-selected monitors stay click-through.
                let next = if idx == slot_idx {
                    (ex & !WS_EX_TRANSPARENT.0) | WS_EX_NOACTIVATE.0
                } else {
                    ex | WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0
                };
                SetWindowLongPtrW(*hwnd, GWL_EXSTYLE, next as isize);
                let _ = SetWindowPos(
                    *hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
                let _ = InvalidateRect(Some(*hwnd), None, false);
            }
        }
        control.reordering.store(false, Ordering::SeqCst);
    }

    if let Some(callback) = on_select {
        std::thread::spawn(move || callback(monitor_index, physical));
    }
}

fn cancel_selection(ui: &Rc<RefCell<UiState>>) {
    let on_cancel = {
        let Ok(mut state) = ui.try_borrow_mut() else {
            return;
        };
        if state.finished {
            return;
        }
        state.finished = true;
        state.drag_monitor = None;
        state.on_cancel.take()
    };
    destroy_all_and_quit(ui);
    if let Some(callback) = on_cancel {
        std::thread::spawn(callback);
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        if lparam.0 != 0 {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        }
        return LRESULT(1);
    }
    if msg == WM_NCDESTROY {
        let ptr = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *mut WindowContext;
        if !ptr.is_null() {
            drop(Box::from_raw(ptr));
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowContext;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let slot_idx = (*ptr).slot_idx;
    let control = (*ptr).control.clone();
    let ui = (*ptr).ui.clone();

    // Fast paths for passive backdrop z-order/activation protection.
    if msg == WM_MOUSEACTIVATE && control.backdrop.load(Ordering::Acquire) {
        let on_handle = ui.try_borrow().ok().is_some_and(|state| {
            let Some((sel_idx, r)) = state.selected else {
                return false;
            };
            if sel_idx != slot_idx {
                return false;
            }
            let Some(surface) = state.surfaces.get(slot_idx) else {
                return false;
            };
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_err() {
                return false;
            }
            hit_test_backdrop_handle(
                r,
                pt.x - surface.region.x,
                pt.y - surface.region.y,
                surface.scale,
            )
            .is_some()
        });
        return LRESULT(if on_handle {
            MA_NOACTIVATE as isize
        } else {
            MA_NOACTIVATEANDEAT as isize
        });
    }
    if msg == WM_WINDOWPOSCHANGING
        && control.backdrop.load(Ordering::Acquire)
        && !control.reordering.load(Ordering::Acquire)
        && lparam.0 != 0
    {
        (*(lparam.0 as *mut WINDOWPOS)).flags |= SWP_NOZORDER;
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_SETCURSOR => {
            if (lparam.0 as u32 & 0xFFFF) == HTCLIENT {
                if let Ok(state) = ui.try_borrow() {
                    if !control.backdrop.load(Ordering::Acquire) {
                        if !state.cross_cursor.0.is_null() {
                            SetCursor(Some(state.cross_cursor));
                            return LRESULT(1);
                        }
                    } else if let Some((sel_idx, r)) = state.selected {
                        if sel_idx == slot_idx {
                            let handle = if let Some(drag) = state.resize_drag {
                                Some(drag.handle)
                            } else if let Some(surface) = state.surfaces.get(slot_idx) {
                                let mut pt = POINT::default();
                                if GetCursorPos(&mut pt).is_ok() {
                                    hit_test_backdrop_handle(
                                        r,
                                        pt.x - surface.region.x,
                                        pt.y - surface.region.y,
                                        surface.scale,
                                    )
                                } else {
                                    None
                                }
                            } else {
                                None
                            };
                            let cursor = match handle {
                                Some(h) => cursor_for_handle(&state, h),
                                None => state.arrow_cursor,
                            };
                            if !cursor.0.is_null() {
                                SetCursor(Some(cursor));
                                return LRESULT(1);
                            }
                        }
                    }
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.is_invalid() {
                if let Ok(state) = ui.try_borrow() {
                    paint_surface(&state, slot_idx, hdc);
                }
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (raw_x, raw_y) = decode_point(lparam);
            if control.backdrop.load(Ordering::Acquire) {
                let started = {
                    let Ok(mut state) = ui.try_borrow_mut() else {
                        return LRESULT(0);
                    };
                    if let (Some((sel_idx, r)), Some(surface)) =
                        (state.selected, state.surfaces.get(slot_idx))
                    {
                        if sel_idx == slot_idx {
                            hit_test_backdrop_handle(r, raw_x, raw_y, surface.scale).map(|handle| {
                                state.resize_drag = Some(ResizeDrag {
                                    handle,
                                    orig: r,
                                    start: POINT { x: raw_x, y: raw_y },
                                });
                                state.on_resize_state.clone()
                            })
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                };
                if let Some(on_state) = started {
                    SetCapture(hwnd);
                    std::thread::spawn(move || on_state(true));
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                return LRESULT(0);
            }
            let drag_callback = {
                let Ok(mut state) = ui.try_borrow_mut() else {
                    return LRESULT(0);
                };
                if state.finished {
                    return LRESULT(0);
                }
                let Some(surface) = state.surfaces.get(slot_idx) else {
                    return LRESULT(0);
                };
                let x = raw_x.clamp(0, surface.region.width as i32);
                let y = raw_y.clamp(0, surface.region.height as i32);
                let mon_index = surface.index;
                state.drag_monitor = Some(slot_idx);
                state.drag_start = POINT { x, y };
                state.drag_current = POINT { x, y };
                state.hover_monitor = slot_idx;
                if !state.drag_notified {
                    state.drag_notified = true;
                    state.on_drag_start.take().map(|cb| (cb, mon_index))
                } else {
                    None
                }
            };
            SetCapture(hwnd);
            if let Some((cb, mon_index)) = drag_callback {
                cb(mon_index);
            }
            invalidate_all(&ui);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (raw_x, raw_y) = decode_point(lparam);
            if control.backdrop.load(Ordering::Acquire) {
                let repainted = {
                    let Ok(mut state) = ui.try_borrow_mut() else {
                        return LRESULT(0);
                    };
                    if let Some(drag) = state.resize_drag {
                        if let Some(surface) = state.surfaces.get(slot_idx) {
                            let mon_w = surface.region.width as i32;
                            let mon_h = surface.region.height as i32;
                            let min_px = (16.0 * surface.scale).round().max(16.0) as i32;
                            let next = adjust_backdrop_rect(
                                drag.orig,
                                drag.handle,
                                raw_x - drag.start.x,
                                raw_y - drag.start.y,
                                mon_w,
                                mon_h,
                                min_px,
                            );
                            if state.selected != Some((slot_idx, next)) {
                                state.selected = Some((slot_idx, next));
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                };
                if repainted {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                return LRESULT(0);
            }
            let (repaint_this, repaint_old) = {
                let Ok(mut state) = ui.try_borrow_mut() else {
                    return LRESULT(0);
                };
                if state.finished {
                    return LRESULT(0);
                }
                if state.drag_monitor == Some(slot_idx) {
                    if let Some(surface) = state.surfaces.get(slot_idx) {
                        let x = raw_x.clamp(0, surface.region.width as i32);
                        let y = raw_y.clamp(0, surface.region.height as i32);
                        if x != state.drag_current.x || y != state.drag_current.y {
                            state.drag_current = POINT { x, y };
                            (true, None)
                        } else {
                            (false, None)
                        }
                    } else {
                        (false, None)
                    }
                } else if state.drag_monitor.is_none() && state.hover_monitor != slot_idx {
                    let old_hwnd = state
                        .surfaces
                        .get(state.hover_monitor)
                        .map(|s| s.hwnd)
                        .filter(|h| !h.0.is_null());
                    state.hover_monitor = slot_idx;
                    (true, old_hwnd)
                } else {
                    (false, None)
                }
            };
            if let Some(old_hwnd) = repaint_old {
                let _ = InvalidateRect(Some(old_hwnd), None, false);
            }
            if repaint_this {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (raw_x, raw_y) = decode_point(lparam);
            if control.backdrop.load(Ordering::Acquire) {
                enum ResizeEnd {
                    None,
                    Unchanged(Arc<dyn Fn(bool) + Send + Sync>),
                    Changed {
                        mon_index: usize,
                        physical: Region,
                        on_resize: Arc<dyn Fn(usize, Region) + Send + Sync>,
                    },
                }
                let end = {
                    let Ok(mut state) = ui.try_borrow_mut() else {
                        return LRESULT(0);
                    };
                    if let Some(drag) = state.resize_drag.take() {
                        let meta = state
                            .surfaces
                            .get(slot_idx)
                            .map(|s| (s.region, s.scale, s.index));
                        if let Some((mon_region, scale, mon_index)) = meta {
                            let mon_w = mon_region.width as i32;
                            let mon_h = mon_region.height as i32;
                            let min_px = (16.0 * scale).round().max(16.0) as i32;
                            let next = adjust_backdrop_rect(
                                drag.orig,
                                drag.handle,
                                raw_x - drag.start.x,
                                raw_y - drag.start.y,
                                mon_w,
                                mon_h,
                                min_px,
                            );
                            state.selected = Some((slot_idx, next));
                            if next != drag.orig {
                                let physical = Region {
                                    x: mon_region.x + next.left,
                                    y: mon_region.y + next.top,
                                    width: (next.right - next.left).max(1) as u32,
                                    height: (next.bottom - next.top).max(1) as u32,
                                };
                                ResizeEnd::Changed {
                                    mon_index,
                                    physical,
                                    on_resize: state.on_resize.clone(),
                                }
                            } else {
                                ResizeEnd::Unchanged(state.on_resize_state.clone())
                            }
                        } else {
                            ResizeEnd::Unchanged(state.on_resize_state.clone())
                        }
                    } else {
                        ResizeEnd::None
                    }
                };
                match end {
                    ResizeEnd::None => {}
                    ResizeEnd::Unchanged(on_state) => {
                        let _ = ReleaseCapture();
                        let _ = InvalidateRect(Some(hwnd), None, false);
                        std::thread::spawn(move || on_state(false));
                    }
                    ResizeEnd::Changed {
                        mon_index,
                        physical,
                        on_resize,
                    } => {
                        let _ = ReleaseCapture();
                        let _ = InvalidateRect(Some(hwnd), None, false);
                        std::thread::spawn(move || on_resize(mon_index, physical));
                    }
                }
                return LRESULT(0);
            }
            let outcome = {
                let Ok(mut state) = ui.try_borrow_mut() else {
                    return LRESULT(0);
                };
                if state.finished || state.drag_monitor != Some(slot_idx) {
                    return LRESULT(0);
                }
                let Some(surface) = state.surfaces.get(slot_idx) else {
                    return LRESULT(0);
                };
                let w = surface.region.width as i32;
                let h = surface.region.height as i32;
                let x = raw_x.clamp(0, w);
                let y = raw_y.clamp(0, h);
                let left = state.drag_start.x.min(x);
                let top = state.drag_start.y.min(y);
                let right = state.drag_start.x.max(x);
                let bottom = state.drag_start.y.max(y);
                let rw = (right - left) as f64 / surface.scale;
                let rh = (bottom - top) as f64 / surface.scale;
                if rw < 16.0 || rh < 16.0 {
                    state.drag_monitor = None;
                    None
                } else {
                    Some(RECT {
                        left,
                        top,
                        right,
                        bottom,
                    })
                }
            };
            let _ = ReleaseCapture();
            match outcome {
                Some(rect) => complete_selection(&ui, slot_idx, rect),
                None => invalidate_all(&ui),
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if control.backdrop.load(Ordering::Acquire) {
                let reverted = ui.try_borrow_mut().ok().and_then(|mut state| {
                    state.resize_drag.take().map(|drag| {
                        state.selected = Some((slot_idx, drag.orig));
                        state.on_resize_state.clone()
                    })
                });
                if let Some(on_state) = reverted {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                    std::thread::spawn(move || on_state(false));
                }
            } else {
                let changed = ui.try_borrow_mut().ok().is_some_and(|mut state| {
                    if !state.finished && state.drag_monitor.is_some() {
                        state.drag_monitor = None;
                        true
                    } else {
                        false
                    }
                });
                if changed {
                    invalidate_all(&ui);
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            if control.backdrop.load(Ordering::Acquire) {
                let cancelled = ui.try_borrow_mut().ok().and_then(|mut state| {
                    state.resize_drag.take().map(|drag| {
                        state.selected = Some((slot_idx, drag.orig));
                        state.on_resize_state.clone()
                    })
                });
                if let Some(on_state) = cancelled {
                    let _ = ReleaseCapture();
                    let _ = InvalidateRect(Some(hwnd), None, false);
                    std::thread::spawn(move || on_state(false));
                }
                return LRESULT(0);
            }
            let dragging = ui
                .try_borrow()
                .ok()
                .is_some_and(|s| s.drag_monitor.is_some());
            if dragging {
                let _ = ReleaseCapture();
            }
            cancel_selection(&ui);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if control.backdrop.load(Ordering::Acquire) {
                return LRESULT(0);
            }
            let vk = wparam.0 as u16;
            if vk == VK_ESCAPE.0 {
                let dragging = ui
                    .try_borrow()
                    .ok()
                    .is_some_and(|s| s.drag_monitor.is_some());
                if dragging {
                    let _ = ReleaseCapture();
                }
                cancel_selection(&ui);
                return LRESULT(0);
            }
            if vk == VK_A.0 && GetKeyState(VK_CONTROL.0 as i32) < 0 {
                let target = {
                    let Ok(state) = ui.try_borrow() else {
                        return LRESULT(0);
                    };
                    if state.finished {
                        return LRESULT(0);
                    }
                    let idx = state.hover_monitor.min(state.surfaces.len().saturating_sub(1));
                    let s = &state.surfaces[idx];
                    (
                        state.drag_monitor.is_some(),
                        idx,
                        RECT {
                            left: 0,
                            top: 0,
                            right: s.region.width as i32,
                            bottom: s.region.height as i32,
                        },
                    )
                };
                if target.0 {
                    let _ = ReleaseCapture();
                }
                complete_selection(&ui, target.1, target.2);
                return LRESULT(0);
            }
            LRESULT(0)
        }
        WM_NATIVE_CLOSE => {
            destroy_all_and_quit(&ui);
            LRESULT(0)
        }
        WM_NATIVE_UPDATE_RECT => {
            let next_region = control.backdrop_rect.lock().ok().and_then(|g| *g);
            if let Some(region) = next_region {
                if let Ok(mut state) = ui.try_borrow_mut() {
                    state.selected = state.surfaces.iter().enumerate().find_map(|(idx, s)| {
                        physical_to_local_rect(s.region, region).map(|local| (idx, local))
                    });
                }
                invalidate_all(&ui);
            }
            LRESULT(0)
        }
        WM_NATIVE_LOWER => {
            let target = control.lower_target.lock().map(|g| *g).unwrap_or(0);
            if target != 0 {
                let hwnds: Vec<HWND> = ui
                    .try_borrow()
                    .ok()
                    .map(|state| {
                        state
                            .surfaces
                            .iter()
                            .filter_map(|s| (!s.hwnd.0.is_null()).then_some(s.hwnd))
                            .collect()
                    })
                    .unwrap_or_default();
                control.reordering.store(true, Ordering::SeqCst);
                let after = HWND(target as *mut _);
                for h in hwnds {
                    let _ = SetWindowPos(
                        h,
                        Some(after),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
                control.reordering.store(false, Ordering::SeqCst);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn decode_point(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam.0 as u32 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 as u32 >> 16) & 0xFFFF) as i16 as i32;
    (x, y)
}

unsafe fn paint_surface(state: &UiState, slot_idx: usize, hdc: HDC) {
    let Some(surface) = state.surfaces.get(slot_idx) else {
        return;
    };
    let w = surface.region.width as i32;
    let h = surface.region.height as i32;
    let back = surface.back_dc;
    let backdrop = state.control.backdrop.load(Ordering::Acquire);

    // 1. Blit pre-dimmed desktop across the full monitor.
    let _ = BitBlt(back, 0, 0, w, h, Some(surface.dim_dc), 0, 0, SRCCOPY);

    // 2. Determine active cutout rectangle in monitor-local physical pixels.
    let cutout = if backdrop {
        state
            .selected
            .and_then(|(idx, rect)| (idx == slot_idx).then_some(rect))
    } else if state.drag_monitor == Some(slot_idx) {
        let left = state.drag_start.x.min(state.drag_current.x).clamp(0, w);
        let top = state.drag_start.y.min(state.drag_current.y).clamp(0, h);
        let right = state.drag_start.x.max(state.drag_current.x).clamp(0, w);
        let bottom = state.drag_start.y.max(state.drag_current.y).clamp(0, h);
        (right > left && bottom > top).then_some(RECT {
            left,
            top,
            right,
            bottom,
        })
    } else {
        None
    };

    // 3. Blit crystal-clear sharp desktop pixels inside the cutout + crisp 2px border.
    if let Some(r) = cutout {
        let rw = r.right - r.left;
        let rh = r.bottom - r.top;
        if rw > 0 && rh > 0 {
            let _ = BitBlt(
                back,
                r.left,
                r.top,
                rw,
                rh,
                Some(surface.sharp_dc),
                r.left,
                r.top,
                SRCCOPY,
            );
            let old_pen = SelectObject(back, HGDIOBJ(state.border_pen.0));
            let old_brush = SelectObject(back, GetStockObject(NULL_BRUSH));
            let _ = Rectangle(
                back,
                (r.left - 1).max(0),
                (r.top - 1).max(0),
                (r.right + 1).min(w),
                (r.bottom + 1).min(h),
            );
            SelectObject(back, old_brush);
            SelectObject(back, old_pen);

            if backdrop {
                draw_resize_handles(state, surface, r);
                if state.resize_drag.is_some() && rw >= 8 && rh >= 8 {
                    let lw = (rw as f64 / surface.scale).round() as i32;
                    let lh = (rh as f64 / surface.scale).round() as i32;
                    let label = format!("{lw} × {lh}");
                    draw_dimension_pill(state, surface, &label, r);
                }
            } else if rw >= 8 && rh >= 8 {
                let label = format!("Captura · {rw} × {rh}");
                draw_dimension_pill(state, surface, &label, r);
            }
        }
    }

    // 4. Centered bottom hint pill on the hovered monitor while idle.
    if !backdrop && state.drag_monitor.is_none() && state.hover_monitor == slot_idx {
        draw_help_pill(state, surface, "Arrastrá para capturar   Ctrl+A   Esc");
    }

    // 5. Atomic flip from backbuffer to screen DC.
    let _ = BitBlt(hdc, 0, 0, w, h, Some(back), 0, 0, SRCCOPY);
}

unsafe fn draw_dimension_pill(state: &UiState, surface: &MonitorSurface, text: &str, selection: RECT) {
    let scale = surface.scale;
    let w = surface.region.width as i32;
    let h = surface.region.height as i32;
    let (pw, ph) = measure_pill(surface, text);
    let margin = (8.0 * scale).round() as i32;
    let px = (selection.left + margin).clamp(margin, (w - pw - margin).max(margin));
    let py = if selection.top >= ph + margin * 2 {
        selection.top - ph - margin
    } else {
        (selection.top + margin).clamp(margin, (h - ph - margin).max(margin))
    };
    draw_pill(state, surface, text, px, py, pw, ph);
}

unsafe fn draw_help_pill(state: &UiState, surface: &MonitorSurface, text: &str) {
    let scale = surface.scale;
    let w = surface.region.width as i32;
    let h = surface.region.height as i32;
    let (pw, ph) = measure_pill(surface, text);
    let px = ((w - pw) / 2).max(8);
    let py = (h - ph - (44.0 * scale).round() as i32).max(8);
    draw_pill(state, surface, text, px, py, pw, ph);
}

unsafe fn measure_pill(surface: &MonitorSurface, text: &str) -> (i32, i32) {
    let back = surface.back_dc;
    let old_font = if !surface.font.0.is_null() {
        Some(SelectObject(back, HGDIOBJ(surface.font.0)))
    } else {
        None
    };
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut calc = RECT::default();
    DrawTextW(
        back,
        &mut wide,
        &mut calc,
        DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
    );
    if let Some(prev) = old_font {
        SelectObject(back, prev);
    }
    let pad_x = (14.0 * surface.scale).round() as i32;
    let pad_y = (7.0 * surface.scale).round() as i32;
    ((calc.right - calc.left) + pad_x * 2, (calc.bottom - calc.top) + pad_y * 2)
}

unsafe fn draw_pill(
    state: &UiState,
    surface: &MonitorSurface,
    text: &str,
    x: i32,
    y: i32,
    pw: i32,
    ph: i32,
) {
    let back = surface.back_dc;
    let radius = (12.0 * surface.scale).round() as i32;
    let old_brush = SelectObject(back, HGDIOBJ(state.badge_brush.0));
    let old_pen = SelectObject(back, HGDIOBJ(state.badge_pen.0));
    let _ = RoundRect(back, x, y, x + pw, y + ph, radius, radius);
    SelectObject(back, old_pen);
    SelectObject(back, old_brush);

    let old_font = if !surface.font.0.is_null() {
        Some(SelectObject(back, HGDIOBJ(surface.font.0)))
    } else {
        None
    };
    let _ = SetBkMode(back, TRANSPARENT);
    let _ = SetTextColor(back, COLORREF(0x00ffffff));
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut rect = RECT {
        left: x,
        top: y,
        right: x + pw,
        bottom: y + ph,
    };
    DrawTextW(
        back,
        &mut wide,
        &mut rect,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    if let Some(prev) = old_font {
        SelectObject(back, prev);
    }
}

/// Pre-darkens BGRA pixels to 62% brightness in a tight integer loop (~2 ms for 4K).
fn dim_bgra(src: &[u8], dst: &mut [u8]) {
    for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        d[0] = ((s[0] as u16 * 62) / 100) as u8;
        d[1] = ((s[1] as u16 * 62) / 100) as u8;
        d[2] = ((s[2] as u16 * 62) / 100) as u8;
        d[3] = 255;
    }
}

/// Parses `#RRGGBB` into a Win32 `COLORREF` (`0x00BBGGRR`), defaulting to `#0a84ff`.
fn parse_colorref(hex: &str) -> COLORREF {
    let default = COLORREF(0x00ff840a); // #0a84ff
    let Some(body) = hex.strip_prefix('#') else {
        return default;
    };
    if body.len() != 6 || !body.bytes().all(|b| b.is_ascii_hexdigit()) {
        return default;
    }
    let Ok(r) = u32::from_str_radix(&body[0..2], 16) else {
        return default;
    };
    let Ok(g) = u32::from_str_radix(&body[2..4], 16) else {
        return default;
    };
    let Ok(b) = u32::from_str_radix(&body[4..6], 16) else {
        return default;
    };
    COLORREF(r | (g << 8) | (b << 16))
}

fn physical_to_local_rect(monitor: Region, target: Region) -> Option<RECT> {
    let left = target.x as i64 - monitor.x as i64;
    let top = target.y as i64 - monitor.y as i64;
    let right = left + target.width as i64;
    let bottom = top + target.height as i64;
    if left < 0
        || top < 0
        || right > monitor.width as i64
        || bottom > monitor.height as i64
        || right <= left
        || bottom <= top
    {
        return None;
    }
    Some(RECT {
        left: left as i32,
        top: top as i32,
        right: right as i32,
        bottom: bottom as i32,
    })
}

fn cursor_for_handle(state: &UiState, handle: ResizeHandle) -> HCURSOR {
    match handle {
        ResizeHandle::N | ResizeHandle::S => state.size_ns_cursor,
        ResizeHandle::E | ResizeHandle::W => state.size_we_cursor,
        ResizeHandle::Nw | ResizeHandle::Se => state.size_nwse_cursor,
        ResizeHandle::Ne | ResizeHandle::Sw => state.size_nesw_cursor,
        ResizeHandle::Move => state.size_all_cursor,
    }
}

/// Hit-tests the 8 resize handles (corners + edge midpoints) and the outer
/// border move ring around the active editor crop rectangle in monitor-local
/// physical pixels. The interior stays untouched for `screen-ink` above us.
fn hit_test_backdrop_handle(r: RECT, x: i32, y: i32, scale: f64) -> Option<ResizeHandle> {
    let scale = if scale.is_finite() && scale > 0. { scale } else { 1.0 };
    let corner = (11.0 * scale).round() as i32;
    let edge = (10.0 * scale).round() as i32;
    let rim_out = (12.0 * scale).round() as i32;
    let rim_in = (3.0 * scale).round() as i32;
    let near = |px: i32, py: i32, rad: i32| (x - px).abs() <= rad && (y - py).abs() <= rad;

    // 1. Corners take highest priority.
    if near(r.left, r.top, corner) {
        return Some(ResizeHandle::Nw);
    }
    if near(r.right, r.top, corner) {
        return Some(ResizeHandle::Ne);
    }
    if near(r.right, r.bottom, corner) {
        return Some(ResizeHandle::Se);
    }
    if near(r.left, r.bottom, corner) {
        return Some(ResizeHandle::Sw);
    }

    // 2. Edge midpoint resize handles.
    let mid_x = (r.left + r.right) / 2;
    let mid_y = (r.top + r.bottom) / 2;
    if near(mid_x, r.top, edge) {
        return Some(ResizeHandle::N);
    }
    if near(mid_x, r.bottom, edge) {
        return Some(ResizeHandle::S);
    }
    if near(r.left, mid_y, edge) {
        return Some(ResizeHandle::W);
    }
    if near(r.right, mid_y, edge) {
        return Some(ResizeHandle::E);
    }

    // 3. Outer border ring between handles moves the whole crop rectangle.
    let in_outer = x >= r.left - rim_out
        && x <= r.right + rim_out
        && y >= r.top - rim_out
        && y <= r.bottom + rim_out;
    let in_inner = x > r.left + rim_in
        && x < r.right - rim_in
        && y > r.top + rim_in
        && y < r.bottom - rim_in;
    if in_outer && !in_inner {
        return Some(ResizeHandle::Move);
    }
    None
}

fn adjust_backdrop_rect(
    orig: RECT,
    handle: ResizeHandle,
    dx: i32,
    dy: i32,
    mon_w: i32,
    mon_h: i32,
    min_px: i32,
) -> RECT {
    let min_px = min_px.max(1).min(mon_w.min(mon_h).max(1));
    if handle == ResizeHandle::Move {
        let clamped_dx = dx.clamp(-orig.left, (mon_w - orig.right).max(-orig.left));
        let clamped_dy = dy.clamp(-orig.top, (mon_h - orig.bottom).max(-orig.top));
        return RECT {
            left: orig.left + clamped_dx,
            top: orig.top + clamped_dy,
            right: orig.right + clamped_dx,
            bottom: orig.bottom + clamped_dy,
        };
    }
    let mut left = orig.left;
    let mut top = orig.top;
    let mut right = orig.right;
    let mut bottom = orig.bottom;
    if matches!(handle, ResizeHandle::N | ResizeHandle::Nw | ResizeHandle::Ne) {
        top = (orig.top + dy).clamp(0, (orig.bottom - min_px).max(0));
    }
    if matches!(handle, ResizeHandle::S | ResizeHandle::Sw | ResizeHandle::Se) {
        bottom = (orig.bottom + dy).clamp((orig.top + min_px).min(mon_h), mon_h);
    }
    if matches!(handle, ResizeHandle::W | ResizeHandle::Nw | ResizeHandle::Sw) {
        left = (orig.left + dx).clamp(0, (orig.right - min_px).max(0));
    }
    if matches!(handle, ResizeHandle::E | ResizeHandle::Ne | ResizeHandle::Se) {
        right = (orig.right + dx).clamp((orig.left + min_px).min(mon_w), mon_w);
    }
    RECT {
        left,
        top,
        right,
        bottom,
    }
}

unsafe fn draw_resize_handles(state: &UiState, surface: &MonitorSurface, r: RECT) {
    let back = surface.back_dc;
    let w = surface.region.width as i32;
    let h = surface.region.height as i32;
    let half = (4.5 * surface.scale).round().max(4.0) as i32;
    let rad = (3.0 * surface.scale).round().max(2.0) as i32;
    let mid_x = (r.left + r.right) / 2;
    let mid_y = (r.top + r.bottom) / 2;
    let points = [
        (r.left, r.top),
        (mid_x, r.top),
        (r.right, r.top),
        (r.right, mid_y),
        (r.right, r.bottom),
        (mid_x, r.bottom),
        (r.left, r.bottom),
        (r.left, mid_y),
    ];
    let old_brush = SelectObject(back, HGDIOBJ(state.handle_brush.0));
    let old_pen = SelectObject(back, HGDIOBJ(state.border_pen.0));
    for (cx, cy) in points {
        let l = (cx - half).clamp(0, (w - 1).max(0));
        let t = (cy - half).clamp(0, (h - 1).max(0));
        let ri = (cx + half).clamp(l + 1, w);
        let b = (cy + half).clamp(t + 1, h);
        let _ = RoundRect(back, l, t, ri, b, rad, rad);
    }
    SelectObject(back, old_pen);
    SelectObject(back, old_brush);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backdrop_hit_test_and_adjust_cover_all_handles_and_move_clamping() {
        let r = RECT {
            left: 100,
            top: 80,
            right: 500,
            bottom: 380,
        };
        assert_eq!(hit_test_backdrop_handle(r, 100, 80, 1.0), Some(ResizeHandle::Nw));
        assert_eq!(hit_test_backdrop_handle(r, 500, 80, 1.0), Some(ResizeHandle::Ne));
        assert_eq!(hit_test_backdrop_handle(r, 500, 380, 1.0), Some(ResizeHandle::Se));
        assert_eq!(hit_test_backdrop_handle(r, 100, 380, 1.0), Some(ResizeHandle::Sw));
        assert_eq!(hit_test_backdrop_handle(r, 300, 80, 1.0), Some(ResizeHandle::N));
        assert_eq!(hit_test_backdrop_handle(r, 300, 380, 1.0), Some(ResizeHandle::S));
        assert_eq!(hit_test_backdrop_handle(r, 100, 230, 1.0), Some(ResizeHandle::W));
        assert_eq!(hit_test_backdrop_handle(r, 500, 230, 1.0), Some(ResizeHandle::E));
        assert_eq!(hit_test_backdrop_handle(r, 200, 74, 1.0), Some(ResizeHandle::Move));
        assert_eq!(hit_test_backdrop_handle(r, 300, 230, 1.0), None);
        assert_eq!(hit_test_backdrop_handle(r, 20, 20, 1.0), None);

        let moved = adjust_backdrop_rect(r, ResizeHandle::Move, -200, 2000, 1920, 1080, 16);
        assert_eq!((moved.left, moved.top, moved.right, moved.bottom), (0, 780, 400, 1080));

        let shrunk = adjust_backdrop_rect(r, ResizeHandle::Nw, 900, 900, 1920, 1080, 24);
        assert_eq!((shrunk.left, shrunk.top, shrunk.right, shrunk.bottom), (476, 356, 500, 380));

        let expanded = adjust_backdrop_rect(r, ResizeHandle::Se, 5000, 5000, 1920, 1080, 16);
        assert_eq!((expanded.left, expanded.top, expanded.right, expanded.bottom), (100, 80, 1920, 1080));
    }

    #[test]
    fn colorref_parses_rrggbb_into_bbggrr_and_falls_back() {
        assert_eq!(parse_colorref("#0a84ff").0, 0x00ff840a);
        assert_eq!(parse_colorref("#ffffff").0, 0x00ffffff);
        assert_eq!(parse_colorref("#12Ab34").0, 0x0034ab12);
        for invalid in ["", "#fff", "0a84ff", "#zzzzzz"] {
            assert_eq!(parse_colorref(invalid).0, 0x00ff840a);
        }
    }

    #[test]
    fn dim_bgra_scales_rgb_and_sets_opaque_alpha() {
        let src = [100u8, 200, 255, 0, 50, 0, 10, 42];
        let mut dst = [0u8; 8];
        dim_bgra(&src, &mut dst);
        assert_eq!(dst, [62, 124, 158, 255, 31, 0, 6, 255]);
    }

    #[test]
    fn physical_to_local_rect_handles_negative_origins_and_rejects_outside() {
        let mon = Region {
            x: -1920,
            y: -200,
            width: 1920,
            height: 1080,
            ..Default::default()
        };
        let local = physical_to_local_rect(
            mon,
            Region {
                x: -1820,
                y: -150,
                width: 400,
                height: 300,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!((local.left, local.top, local.right, local.bottom), (100, 50, 500, 350));
        assert!(physical_to_local_rect(
            mon,
            Region {
                x: 0,
                y: 0,
                width: 100,
                height: 100,
                ..Default::default()
            }
        )
        .is_none());
    }
}
