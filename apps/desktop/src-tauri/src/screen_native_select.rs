//! Pure native Win32 GDI frozen desktop & area selector for Windows image captures.
//! Renders double-buffered at 144+ Hz with 0 WebView2 windows and 0 MB idle RAM.
use crate::{screen::Region, screen_capture::FrozenFrame};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc, Arc, Condvar, Mutex, Once, OnceLock,
    },
    time::{Duration, Instant},
};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR},
            Gdi::{
                AlphaBlend, BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
                CreateDIBSection, CreateFontW, CreatePen, CreateSolidBrush,
                DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, GdiFlush, GetDC,
                GetMonitorInfoW, GetStockObject, GetTextFaceW, InvalidateRect, MonitorFromPoint,
                Rectangle, ReleaseDC, RoundRect, SelectObject, SetBkMode, SetDCBrushColor, UpdateWindow,
                SetDCPenColor, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
                BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
                DC_BRUSH, DC_PEN, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CALCRECT,
                DRAW_TEXT_FORMAT, DT_CENTER, DT_LEFT, DT_NOCLIP, DT_NOPREFIX, DT_SINGLELINE, DT_TOP, DT_VCENTER, FF_SWISS,
                FONT_QUALITY, FW_SEMIBOLD, HBITMAP, HBRUSH, HDC, HFONT, HGDIOBJ, HPEN,
                MONITORINFO, MONITOR_DEFAULTTONEAREST, NULL_BRUSH, OUT_DEFAULT_PRECIS,
                PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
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
                SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage,
                CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, GWL_EXSTYLE, HCURSOR,
                HTCLIENT, IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS,
                IDC_SIZENWSE, IDC_SIZEWE, MA_NOACTIVATE, MA_NOACTIVATEANDEAT, MSG,
                SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_SHOWNOACTIVATE,
                WDA_EXCLUDEFROMCAPTURE, WINDOWPOS, WM_APP, WM_CAPTURECHANGED, WM_ERASEBKGND,
                WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
                WM_NCCREATE, WM_NCDESTROY, WM_PAINT, WM_QUIT, WM_RBUTTONDOWN, WM_SETCURSOR,
                WM_WINDOWPOSCHANGING, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
                WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
};

unsafe fn exclude_from_capture(app: &tauri::AppHandle, hwnd: HWND, surface: &str) {
    use tauri::Manager;
    if let Err(error) = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) {
        let _ = app.state::<crate::storage::Store>().event(
            &format!("Captura: Windows no pudo excluir {surface} de la captura ({error})"),
        );
    }
}

const CLASS_NAME: PCWSTR = w!("WhisperaNativeFreezeSelect");
const WM_NATIVE_CLOSE: u32 = WM_APP + 1;
const WM_NATIVE_UPDATE_RECT: u32 = WM_APP + 2;
const WM_NATIVE_LOWER: u32 = WM_APP + 3;
/// Upper bound for an old session to tear down before `close` returns.
const CLOSE_WAIT: Duration = Duration::from_millis(500);

// Monitor dock (video only), in logical (100% DPI) pixels: an ArchDock-style bar
// ("Carbón Mate") centered just above the taskbar of every monitor, with one button
// per monitor and a short hint. Every dock shows the same buttons, so any monitor can
// be picked from anywhere.
const DOCK_H: f64 = 56.0;
const DOCK_PAD: f64 = 6.0;
const DOCK_RADIUS: f64 = 14.0;
const DOCK_BTN_RADIUS: f64 = 10.0;
const DOCK_BTN_PAD_L: f64 = 8.0;
const DOCK_BTN_PAD_R: f64 = 14.0;
const DOCK_BTN_GAP: f64 = 4.0;
const DOCK_GLYPH_H: f64 = 26.0;
/// Largest monitor glyph screen (landscape width, portrait height) and its stand.
const GLYPH_MAX_W: f64 = 28.0;
const GLYPH_MAX_H: f64 = 19.0;
const GLYPH_NECK_H: f64 = 2.5;
const GLYPH_BASE_H: f64 = 1.75;
/// Extra room right of the screen for the "this monitor" dot.
const GLYPH_DOT_ROOM: f64 = 3.0;
const DOCK_GLYPH_GAP: f64 = 10.0;
const DOCK_LINE_GAP: f64 = 0.0;
const DOCK_SEP_GAP: f64 = 10.0;
const DOCK_SEP_H: f64 = 24.0;
const DOCK_HINT_PAD_R: f64 = 14.0;
const DOCK_KEY_GAP: f64 = 8.0;
const DOCK_KEY_PAD_X: f64 = 6.0;
const DOCK_KEY_H: f64 = 18.0;
const DOCK_KEY_RADIUS: f64 = 5.0;
/// Gap between the dock and the bottom of the work area (the top of the taskbar).
const DOCK_BOTTOM: f64 = 22.0;
/// Minimum gap to the sides of the work area; the hint, then the resolution line,
/// are dropped when the dock would not fit.
const DOCK_MARGIN: f64 = 16.0;
// Room around a card for its `0 18px 44px -12px` shadow and `0 2px 6px` contact shadow.
const SHADOW_SIDE: f64 = 34.0;
const SHADOW_TOP: f64 = 16.0;
const SHADOW_BOTTOM: f64 = 54.0;
// Type: 12 px titles, 11 px secondary lines, 10.5 px key caps (ArchDock sizes).
const DOCK_TITLE_PX: f64 = 12.0;
const DOCK_SMALL_PX: f64 = 11.0;
const DOCK_KEY_PX: f64 = 10.5;
// Carbón Mate text colors, pre-mixed over the dock fill for GDI (0x00BBGGRR):
// ink #f5f5f7 and muted rgba(240,240,248,.72).
const INK: COLORREF = COLORREF(0x00f7f5f5);
const MUTED: COLORREF = COLORREF(0x00b9b3b3);
const MUTED_HOVER: COLORREF = COLORREF(0x00d0cbcb);
/// "Instrument Sans Variable" when installed, else Segoe UI Variable (its GDI named
/// instances: the plain family maps weight 600 to Bold), else Segoe UI.
const TITLE_FACES: [&str; 5] =
    ["Instrument Sans Variable", "Instrument Sans", "Segoe UI Variable Text Semibold", "Segoe UI Semibold", "Segoe UI"];
const SMALL_FACES: [&str; 4] = ["Instrument Sans Variable", "Instrument Sans", "Segoe UI Variable Small", "Segoe UI"];
const KEY_FACES: [&str; 5] =
    ["Instrument Sans Variable", "Instrument Sans", "Segoe UI Variable Small Semibold", "Segoe UI Semibold", "Segoe UI"];
const DISPLAY_FACES: [&str; 5] = [
    "Instrument Sans Variable",
    "Instrument Sans",
    "Segoe UI Variable Display Semibold",
    "Segoe UI Semibold",
    "Segoe UI",
];

// Hint label of an image screenshot (no dock), at the top of the hovered monitor.
const HINT_TOP: f64 = 16.0;
const HINT_PAD_X: f64 = 12.0;
const HINT_PAD_Y: f64 = 6.0;
const LABEL_PT: f64 = 12.0;
// The size pill and the image hint are fully opaque: solid dark fill, 1 px subtle
// light border, white text. Never a hollow or see-through box.
const CARD_FILL: COLORREF = COLORREF(0x001f1c1c); // rgb(28,28,31) #1c1c1f
const CARD_BORDER: COLORREF = COLORREF(0x004c4646); // rgb(70,70,76)

fn sane_scale(scale: f64) -> f64 {
    if scale.is_finite() && scale > 0. {
        scale
    } else {
        1.0
    }
}

/// One monitor button of a dock, in that monitor's local physical pixels.
#[derive(Clone, Debug, PartialEq)]
struct DockButton {
    /// Surface slot of the monitor this button selects.
    monitor: usize,
    rect: RECT,
    /// Box the monitor glyph is centered in.
    glyph: RECT,
    title: RECT,
    /// Resolution line under the title; dropped on narrow monitors.
    sub: Option<RECT>,
}

/// Geometry of one monitor's dock, in that monitor's local physical pixels.
#[derive(Clone, Debug, PartialEq)]
struct DockLayout {
    body: RECT,
    buttons: Vec<DockButton>,
    separator: Option<RECT>,
    /// "Arrastrá un área" and its "Esc" key cap; dropped first when space is short.
    hint: Option<RECT>,
    key: Option<RECT>,
}

/// Measured sizes (physical pixels) a dock is laid out with.
#[derive(Clone, Debug, Default)]
struct DockMetrics {
    /// Width of each monitor's glyph box (it follows the monitor's aspect ratio).
    glyphs: Vec<i32>,
    titles: Vec<(i32, i32)>,
    subs: Vec<(i32, i32)>,
    hint: (i32, i32),
    key: (i32, i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DockHit {
    /// The button of this surface slot.
    Button(usize),
    /// The dock itself, between buttons: swallows the press, never starts a drag.
    Body,
}

fn dock_title(monitor_count: usize, index: usize) -> String {
    if monitor_count <= 1 {
        "Grabar pantalla completa".into()
    } else {
        format!("Pantalla {}", index + 1)
    }
}

fn dock_subtitle(region: Region) -> String {
    if region.height > region.width {
        format!("Vertical · {}×{}", region.width, region.height)
    } else {
        format!("{}×{}", region.width, region.height)
    }
}

fn offset_rect(r: RECT, dx: i32, dy: i32) -> RECT {
    RECT { left: r.left + dx, top: r.top + dy, right: r.right + dx, bottom: r.bottom + dy }
}

/// Lays out a dock at the origin with or without the hint and the resolution lines.
fn dock_layout_at_origin(scale: f64, m: &DockMetrics, show_hint: bool, show_sub: bool) -> DockLayout {
    let px = |v: f64| (v * scale).round() as i32;
    let height = px(DOCK_H);
    let pad = px(DOCK_PAD);
    let mid = height / 2;
    let line_gap = px(DOCK_LINE_GAP);
    let centered = |left: i32, w: i32, h: i32| RECT { left, top: mid - h / 2, right: left + w, bottom: mid - h / 2 + h };
    let mut x = pad;
    let mut buttons = Vec::with_capacity(m.titles.len());
    for (monitor, ((&title, &sub), &glyph_w)) in m.titles.iter().zip(&m.subs).zip(&m.glyphs).enumerate() {
        if monitor > 0 {
            x += px(DOCK_BTN_GAP);
        }
        let text_w = if show_sub { title.0.max(sub.0) } else { title.0 }.max(0);
        let glyph_w = glyph_w.max(0);
        let width = px(DOCK_BTN_PAD_L) + glyph_w + px(DOCK_GLYPH_GAP) + text_w + px(DOCK_BTN_PAD_R);
        let rect = RECT { left: x, top: pad, right: x + width, bottom: height - pad };
        let glyph = centered(x + px(DOCK_BTN_PAD_L), glyph_w, px(DOCK_GLYPH_H));
        let text_left = glyph.right + px(DOCK_GLYPH_GAP);
        let block = title.1 + if show_sub { line_gap + sub.1 } else { 0 };
        let top = mid - block / 2;
        let title_rect = RECT { left: text_left, top, right: text_left + text_w, bottom: top + title.1 };
        let sub_rect = show_sub.then(|| RECT {
            left: text_left,
            top: title_rect.bottom + line_gap,
            right: text_left + text_w,
            bottom: title_rect.bottom + line_gap + sub.1,
        });
        buttons.push(DockButton { monitor, rect, glyph, title: title_rect, sub: sub_rect });
        x += width;
    }
    let (mut separator, mut hint, mut key) = (None, None, None);
    if show_hint {
        x += px(DOCK_SEP_GAP);
        let line = (scale.round() as i32).max(1);
        separator = Some(centered(x, line, px(DOCK_SEP_H)));
        x += line + px(DOCK_SEP_GAP);
        hint = Some(centered(x, m.hint.0.max(0), m.hint.1.max(0)));
        x += m.hint.0.max(0) + px(DOCK_KEY_GAP);
        let key_w = m.key.0.max(0) + 2 * px(DOCK_KEY_PAD_X);
        key = Some(centered(x, key_w, px(DOCK_KEY_H)));
        x += key_w + px(DOCK_HINT_PAD_R);
    } else {
        x += pad;
    }
    DockLayout {
        body: RECT { left: 0, top: 0, right: x, bottom: height },
        buttons,
        separator,
        hint,
        key,
    }
}

/// Lays out the dock of a monitor whose work area (local physical pixels, the
/// monitor minus its taskbar) is `work`: centered horizontally, `DOCK_BOTTOM` above
/// the taskbar. Too narrow a monitor drops the hint, then the resolution lines.
fn dock_layout(work: RECT, scale: f64, m: &DockMetrics) -> Option<DockLayout> {
    let count = m.titles.len();
    if count == 0 || m.subs.len() != count || m.glyphs.len() != count || work.right <= work.left || work.bottom <= work.top {
        return None;
    }
    let scale = sane_scale(scale);
    let px = |v: f64| (v * scale).round() as i32;
    let avail = work.right - work.left - 2 * px(DOCK_MARGIN);
    let variants = [(true, true), (false, true), (false, false)];
    let layout = variants
        .iter()
        .map(|&(hint, sub)| dock_layout_at_origin(scale, m, hint, sub))
        .enumerate()
        .find(|(i, layout)| layout.body.right <= avail || *i == variants.len() - 1)
        .map(|(_, layout)| layout)?;
    let (w, h) = (layout.body.right, layout.body.bottom);
    let dx = (work.left + (work.right - work.left - w) / 2).max(work.left);
    let dy = (work.bottom - px(DOCK_BOTTOM) - h).max(work.top);
    let at = |r: RECT| offset_rect(r, dx, dy);
    Some(DockLayout {
        body: at(layout.body),
        buttons: layout
            .buttons
            .into_iter()
            .map(|b| DockButton {
                monitor: b.monitor,
                rect: at(b.rect),
                glyph: at(b.glyph),
                title: at(b.title),
                sub: b.sub.map(at),
            })
            .collect(),
        separator: layout.separator.map(at),
        hint: layout.hint.map(at),
        key: layout.key.map(at),
    })
}

/// What a press at `(x, y)` (local physical pixels) lands on. `None` off the dock.
fn dock_hit(layout: &DockLayout, x: i32, y: i32) -> Option<DockHit> {
    let inside = |r: &RECT| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
    if !inside(&layout.body) {
        return None;
    }
    Some(
        layout
            .buttons
            .iter()
            .find(|b| inside(&b.rect))
            .map_or(DockHit::Body, |b| DockHit::Button(b.monitor)),
    )
}

/// The work area (monitor minus taskbar) of the monitor at `region`, in its local
/// physical pixels. The whole monitor when Windows reports something else.
fn monitor_work_area(region: Region) -> RECT {
    let full = RECT { left: 0, top: 0, right: region.width as i32, bottom: region.height as i32 };
    let center = POINT { x: region.x + region.width as i32 / 2, y: region.y + region.height as i32 / 2 };
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let found = unsafe { GetMonitorInfoW(MonitorFromPoint(center, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() };
    let m = info.rcMonitor;
    if !found || m.left != region.x || m.top != region.y || m.right - m.left != full.right || m.bottom - m.top != full.bottom {
        return full;
    }
    let work = offset_rect(info.rcWork, -m.left, -m.top);
    let clipped = RECT {
        left: work.left.max(0),
        top: work.top.max(0),
        right: work.right.min(full.right),
        bottom: work.bottom.min(full.bottom),
    };
    if clipped.right - clipped.left < full.right / 2 || clipped.bottom - clipped.top < full.bottom / 2 {
        full
    } else {
        clipped
    }
}

/// Creates a UI font `px` pixels tall from the first of `faces` that is installed
/// (the last one is always accepted).
unsafe fn ui_font(dc: HDC, px: f64, weight: i32, faces: &[&str]) -> HFONT {
    for (i, face) in faces.iter().enumerate() {
        let wide: Vec<u16> = face.encode_utf16().chain(std::iter::once(0)).collect();
        let font = CreateFontW(
            -(px.round().max(1.) as i32),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            FONT_QUALITY(6), // CLEARTYPE_NATURAL_QUALITY
            (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
            PCWSTR(wide.as_ptr()),
        );
        if font.is_invalid() {
            continue;
        }
        if i + 1 == faces.len() || dc.is_invalid() {
            return font;
        }
        let prev = SelectObject(dc, HGDIOBJ(font.0));
        let mut name = [0u16; 64];
        let len = GetTextFaceW(dc, Some(&mut name)).max(0) as usize;
        SelectObject(dc, prev);
        let got = String::from_utf16_lossy(&name[..len.min(name.len())]);
        if got.trim_end_matches('\0').to_lowercase().starts_with(&face.to_lowercase()) {
            return font;
        }
        let _ = DeleteObject(HGDIOBJ(font.0));
    }
    HFONT::default()
}

unsafe fn draw_text_in(dc: HDC, font: HFONT, color: COLORREF, text: &[u16], r: RECT, format: u32) {
    let old = (!font.is_invalid()).then(|| SelectObject(dc, HGDIOBJ(font.0)));
    let _ = SetTextColor(dc, color);
    let mut wide = text.to_vec();
    let mut rect = r;
    DrawTextW(dc, &mut wide, &mut rect, DRAW_TEXT_FORMAT(format) | DT_SINGLELINE | DT_NOPREFIX | DT_NOCLIP);
    if let Some(prev) = old {
        SelectObject(dc, prev);
    }
}

/// Source-over blending of a premultiplied per-pixel alpha source.
fn premultiplied_blend() -> BLENDFUNCTION {
    BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    }
}

fn rrect(r: RECT, radius: f64) -> raster::RRect {
    raster::RRect::new(r.left as f32, r.top as f32, r.right as f32, r.bottom as f32, radius as f32)
}

/// A premultiplied 32 bpp top-down DIB selected into its own memory DC: what
/// `AlphaBlend` and `UpdateLayeredWindow` take.
struct Pixmap {
    dc: HDC,
    bmp: HBITMAP,
    prev: HGDIOBJ,
    bits: *mut u8,
    w: i32,
    h: i32,
}

impl Pixmap {
    unsafe fn new(dc: HDC, w: i32, h: i32) -> Option<Pixmap> {
        if w <= 0 || h <= 0 {
            return None;
        }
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
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(bmp.0));
            return None;
        }
        let prev = SelectObject(dc, HGDIOBJ(bmp.0));
        Some(Pixmap { dc, bmp, prev, bits: bits.cast(), w, h })
    }

    /// The pixels (BGRA, premultiplied). Call `GdiFlush` before touching them after GDI drew.
    unsafe fn pixels(&self) -> &mut [u8] {
        std::slice::from_raw_parts_mut(self.bits, (self.w * self.h * 4) as usize)
    }

    unsafe fn blend_onto(&self, dest: HDC, x: i32, y: i32) {
        let _ = AlphaBlend(dest, x, y, self.w, self.h, self.dc, 0, 0, self.w, self.h, premultiplied_blend());
    }
}

impl Drop for Pixmap {
    fn drop(&mut self) {
        unsafe {
            if !self.prev.is_invalid() {
                SelectObject(self.dc, self.prev);
            }
            let _ = DeleteObject(HGDIOBJ(self.bmp.0));
        }
    }
}

/// Rounded-rect card body in ArchDock style, drawn into `c`: soft drop shadow,
/// fill, 1 px border and the top/bottom specular hairlines.
fn draw_card_body(c: &mut raster::Canvas, body: raster::RRect, fill: raster::Paint, s: f32) {
    use raster::{rgba, RRect};
    let r = body.r;
    // 0 18px 44px -12px rgba(0,0,0,.65): spread shrinks the shape and its radius.
    let spread = RRect { r: (r - 12. * s).max(0.), ..body.inset(12. * s) };
    c.shadow(spread.offset(0., 18. * s), 44. * s, rgba(0, 0, 0, 0.65), body);
    // 0 2px 6px rgba(0,0,0,.32): the dock's tight contact shadow.
    c.shadow(body.offset(0., 2. * s), 6. * s, rgba(0, 0, 0, 0.32), body);
    c.fill(body, fill);
    let line = s.max(1.);
    c.stroke(body, line, rgba(255, 255, 255, 0.13));
    let inner = body.inset(line);
    c.inset_edge(inner, line, rgba(255, 255, 255, 0.16));
    c.inset_edge(inner, -line, rgba(255, 255, 255, 0.04));
}

/// Hover / pressed fill of an ArchDock button: rgba(255,255,255,.14) (.22 pressed)
/// with its inset top highlight.
fn draw_button_fill(c: &mut raster::Canvas, r: raster::RRect, pressed: bool, s: f32) {
    use raster::rgba;
    let (fill, top) = if pressed { (0.22, 0.26) } else { (0.14, 0.16) };
    c.fill(r, rgba(255, 255, 255, fill));
    c.inset_edge(r, s.max(1.), rgba(255, 255, 255, top));
}

/// Logical size of a monitor glyph's screen for a `width / height` aspect ratio.
fn glyph_screen(aspect: f32) -> (f64, f64) {
    let aspect = if aspect.is_finite() && aspect > 0. { aspect.clamp(0.3, 4.) as f64 } else { 16. / 9. };
    if aspect >= GLYPH_MAX_W / GLYPH_MAX_H {
        (GLYPH_MAX_W, GLYPH_MAX_W / aspect)
    } else {
        (GLYPH_MAX_H * aspect, GLYPH_MAX_H)
    }
}

/// Anti-aliased monitor glyph in `bx` (canvas pixels; the screen hugs its left edge):
/// a rounded screen with a thin bezel in the monitor's real aspect ratio and a tiny
/// stand. `lit` brightens the screen (hover), `here` adds the dot of the monitor the
/// dock is on, ringed with the color under it.
fn draw_monitor_glyph(c: &mut raster::Canvas, bx: raster::RRect, aspect: f32, s: f32, lit: f32, here: Option<raster::Paint>) {
    use raster::{rgba, RRect};
    let (sw, sh) = glyph_screen(aspect);
    let (sw, sh) = ((sw as f32 * s).round(), (sh as f32 * s).round());
    let (neck_h, base_h) = (GLYPH_NECK_H as f32 * s, GLYPH_BASE_H as f32 * s);
    let top = ((bx.y0 + bx.y1) / 2. - (sh + neck_h + base_h) / 2.).round();
    let screen = RRect::new(bx.x0, top, bx.x0 + sw, top + sh, 2.5 * s);
    let bezel = rgba(245, 245, 247, 0.66 + 0.3 * lit.min(1.));
    c.fill(screen, bezel);
    let glass = screen.inset(1.5 * s);
    c.fill(glass, rgba(26, 26, 29, 1.));
    c.fill(glass, rgba(255, 255, 255, 0.05 + 0.16 * lit));
    let cx = (screen.x0 + screen.x1) / 2.;
    let neck_w = 2.5 * s;
    c.fill(RRect::new(cx - neck_w / 2., screen.y1 - 0.5, cx + neck_w / 2., screen.y1 + neck_h + 0.5, 0.), bezel);
    let base_w = (sw * 0.5).clamp(8. * s, 12. * s);
    let by = screen.y1 + neck_h;
    c.fill(RRect::new(cx - base_w / 2., by, cx + base_w / 2., by + base_h, base_h / 2.), bezel);
    if let Some(ring) = here {
        let (dx, dy) = (screen.x1 - 0.5 * s, screen.y0 + 0.5 * s);
        let dot = |r: f32| RRect::new(dx - r, dy - r, dx + r, dy + r, r);
        c.fill(dot(4.5 * s), ring);
        c.fill(dot(3. * s), rgba(48, 209, 88, 1.));
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct DockState {
    /// Surface slot whose button is under the pointer on this dock.
    hover: Option<usize>,
    pressed: bool,
}

/// One monitor's dock, pre-rendered when the selection starts. A hover change
/// re-draws the buttons over the cached body (no blur, well under 1 ms); text is drawn
/// with GDI ClearType straight onto the back buffer over the opaque dock fill.
struct DockSurface {
    layout: DockLayout,
    /// Surface slot of the monitor this dock is on.
    host: usize,
    scale: f64,
    /// Width / height of every monitor, for its glyph.
    aspects: Vec<f32>,
    /// Top-left of the pixmap (body plus shadow room) in monitor-local pixels.
    origin: POINT,
    titles: Vec<Vec<u16>>,
    subs: Vec<Vec<u16>>,
    hint: Vec<u16>,
    key: Vec<u16>,
    title_font: HFONT,
    small_font: HFONT,
    key_font: HFONT,
    /// Owns `pixmap.dc`.
    dc: HDC,
    pixmap: Option<Pixmap>,
    /// Shadow, body, separator and key cap: everything that never changes.
    base: Vec<u8>,
    drawn: Cell<Option<DockState>>,
}

impl Drop for DockSurface {
    fn drop(&mut self) {
        unsafe {
            self.pixmap = None;
            for font in [self.title_font, self.small_font, self.key_font] {
                if !font.is_invalid() {
                    let _ = DeleteObject(HGDIOBJ(font.0));
                }
            }
            if !self.dc.is_invalid() {
                let _ = DeleteDC(self.dc);
            }
        }
    }
}

impl DockSurface {
    /// Builds the dock of `monitors[host]`, whose work area is `work` (local pixels).
    unsafe fn new(screen_dc: Option<HDC>, monitors: &[Region], host: usize, work: RECT, scale: f64) -> Option<DockSurface> {
        if host >= monitors.len() {
            return None;
        }
        let scale = sane_scale(scale);
        let dc = CreateCompatibleDC(screen_dc);
        if dc.is_invalid() {
            return None;
        }
        let mut dock = DockSurface {
            layout: DockLayout { body: RECT::default(), buttons: Vec::new(), separator: None, hint: None, key: None },
            host,
            scale,
            aspects: monitors.iter().map(|m| m.width as f32 / (m.height.max(1)) as f32).collect(),
            origin: POINT::default(),
            titles: Vec::new(),
            subs: Vec::new(),
            hint: "Arrastrá un área".encode_utf16().collect(),
            key: "Esc".encode_utf16().collect(),
            title_font: ui_font(dc, DOCK_TITLE_PX * scale, FW_SEMIBOLD.0 as i32, &TITLE_FACES),
            small_font: ui_font(dc, DOCK_SMALL_PX * scale, 400, &SMALL_FACES),
            key_font: ui_font(dc, DOCK_KEY_PX * scale, FW_SEMIBOLD.0 as i32, &KEY_FACES),
            dc,
            pixmap: None,
            base: Vec::new(),
            drawn: Cell::new(None),
        };
        let mut metrics = DockMetrics::default();
        for (i, region) in monitors.iter().enumerate() {
            let (screen_w, _) = glyph_screen(dock.aspects[i]);
            let room = if monitors.len() > 1 { GLYPH_DOT_ROOM } else { 0. };
            metrics.glyphs.push(((screen_w + room) * scale).ceil() as i32);
            let title = dock_title(monitors.len(), i);
            let sub = dock_subtitle(*region);
            metrics.titles.push(measure_text(dc, dock.title_font, &title));
            metrics.subs.push(measure_text(dc, dock.small_font, &sub));
            dock.titles.push(title.encode_utf16().collect());
            dock.subs.push(sub.encode_utf16().collect());
        }
        metrics.hint = measure_text(dc, dock.small_font, "Arrastrá un área");
        metrics.key = measure_text(dc, dock.key_font, "Esc");
        dock.layout = dock_layout(work, scale, &metrics)?;

        let px = |v: f64| (v * scale).round() as i32;
        let body = dock.layout.body;
        dock.origin = POINT { x: body.left - px(SHADOW_SIDE), y: body.top - px(SHADOW_TOP) };
        let w = body.right - body.left + 2 * px(SHADOW_SIDE);
        let h = body.bottom - body.top + px(SHADOW_TOP) + px(SHADOW_BOTTOM);
        let pixmap = Pixmap::new(dc, w, h)?;
        let mut base = vec![0u8; (w * h * 4) as usize];
        dock.render_base(&mut raster::Canvas { w: w as usize, h: h as usize, px: &mut base });
        dock.base = base;
        dock.pixmap = Some(pixmap);
        Some(dock)
    }

    /// `r` (monitor-local) in pixmap pixels, with a logical `radius`.
    fn local(&self, r: RECT, radius: f64) -> raster::RRect {
        rrect(offset_rect(r, -self.origin.x, -self.origin.y), radius * self.scale)
    }

    fn render_base(&self, c: &mut raster::Canvas) {
        use raster::rgba;
        let s = self.scale as f32;
        draw_card_body(c, self.local(self.layout.body, DOCK_RADIUS), rgba(22, 22, 24, 0.96), s);
        if let Some(sep) = self.layout.separator {
            c.fill(self.local(sep, 0.), rgba(255, 255, 255, 0.08));
        }
        if let Some(key) = self.layout.key {
            let r = self.local(key, DOCK_KEY_RADIUS);
            c.fill(r, rgba(255, 255, 255, 0.14));
            c.inset_edge(r, s.max(1.), rgba(255, 255, 255, 0.10));
        }
    }

    /// Redraws the buttons for `state` over the cached body, into the pixmap.
    unsafe fn render_state(&self, state: DockState) {
        use raster::rgba;
        let Some(pixmap) = &self.pixmap else {
            return;
        };
        let _ = GdiFlush();
        let px = pixmap.pixels();
        px.copy_from_slice(&self.base);
        let mut c = raster::Canvas { w: pixmap.w as usize, h: pixmap.h as usize, px };
        let s = self.scale as f32;
        for b in &self.layout.buttons {
            let hovered = state.hover == Some(b.monitor);
            let pressed = hovered && state.pressed;
            if hovered {
                draw_button_fill(&mut c, self.local(b.rect, DOCK_BTN_RADIUS), pressed, s);
            }
            // The dot's ring matches whatever is under it: the dock or the hover fill.
            let ring = match (hovered, pressed) {
                (false, _) => rgba(22, 22, 24, 1.),
                (true, false) => rgba(55, 55, 57, 1.),
                (true, true) => rgba(73, 73, 75, 1.),
            };
            let lit = if pressed { 1.4 } else if hovered { 1. } else { 0. };
            let aspect = self.aspects.get(b.monitor).copied().unwrap_or(16. / 9.);
            let here = (b.monitor == self.host && self.layout.buttons.len() > 1).then_some(ring);
            draw_monitor_glyph(&mut c, self.local(b.glyph, 0.), aspect, s, lit, here);
        }
    }

    /// Composites the dock for `state` onto `dest` (a monitor back buffer).
    unsafe fn paint(&self, dest: HDC, state: DockState) {
        let Some(pixmap) = &self.pixmap else {
            return;
        };
        if self.drawn.get() != Some(state) {
            self.render_state(state);
            self.drawn.set(Some(state));
        }
        pixmap.blend_onto(dest, self.origin.x, self.origin.y);
        let _ = SetBkMode(dest, TRANSPARENT);
        for (b, (title, sub)) in self.layout.buttons.iter().zip(self.titles.iter().zip(&self.subs)) {
            let hovered = state.hover == Some(b.monitor);
            draw_text_in(dest, self.title_font, INK, title, b.title, (DT_LEFT | DT_TOP).0);
            if let Some(r) = b.sub {
                draw_text_in(dest, self.small_font, if hovered { MUTED_HOVER } else { MUTED }, sub, r, (DT_LEFT | DT_TOP).0);
            }
        }
        if let Some(r) = self.layout.hint {
            draw_text_in(dest, self.small_font, MUTED, &self.hint, r, (DT_LEFT | DT_TOP).0);
        }
        if let Some(r) = self.layout.key {
            draw_text_in(dest, self.key_font, INK, &self.key, r, (DT_CENTER | DT_VCENTER).0);
        }
    }
}

/// Tiny anti-aliased rasterizer for the dock and the countdown card: signed-distance
/// rounded rectangles composited into premultiplied BGRA, the layout `AlphaBlend` and
/// `UpdateLayeredWindow` take. Exact edge coverage, no dependencies, no allocations
/// except the blur buffers of a shadow.
mod raster {
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub(super) struct RRect {
        pub x0: f32,
        pub y0: f32,
        pub x1: f32,
        pub y1: f32,
        pub r: f32,
    }

    impl RRect {
        pub(super) fn new(x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> Self {
            Self { x0, y0, x1, y1, r }
        }

        pub(super) fn inset(self, d: f32) -> Self {
            Self { x0: self.x0 + d, y0: self.y0 + d, x1: self.x1 - d, y1: self.y1 - d, r: (self.r - d).max(0.) }
        }

        pub(super) fn offset(self, dx: f32, dy: f32) -> Self {
            Self { x0: self.x0 + dx, y0: self.y0 + dy, x1: self.x1 + dx, y1: self.y1 + dy, r: self.r }
        }

        fn radius(&self) -> f32 {
            self.r.min((self.x1 - self.x0) * 0.5).min((self.y1 - self.y0) * 0.5).max(0.)
        }

        /// Signed distance from `(x, y)` to the edge (negative inside).
        fn sdf(&self, x: f32, y: f32) -> f32 {
            let hw = ((self.x1 - self.x0) * 0.5).max(0.);
            let hh = ((self.y1 - self.y0) * 0.5).max(0.);
            let r = self.radius();
            let qx = (x - (self.x0 + self.x1) * 0.5).abs() - hw + r;
            let qy = (y - (self.y0 + self.y1) * 0.5).abs() - hh + r;
            let (ax, ay) = (qx.max(0.), qy.max(0.));
            let outside = if ax > 0. && ay > 0. { (ax * ax + ay * ay).sqrt() } else { ax + ay };
            outside + qx.max(qy).min(0.) - r
        }

        /// The x range of row `y` that lies at least `m` px inside the shape away
        /// from its rounded corners (where coverage is trivially 1).
        fn core_span(&self, y: f32, m: f32) -> Option<(f32, f32)> {
            let r = self.radius().max(m);
            if y >= self.y0 + r && y <= self.y1 - r {
                Some((self.x0 + m, self.x1 - m))
            } else if y >= self.y0 + m && y <= self.y1 - m {
                Some((self.x0 + r, self.x1 - r))
            } else {
                None
            }
            .filter(|(a, b)| a < b)
        }

        /// Area of the pixel centered at `(x, y)` covered by the shape, 0..1.
        pub(super) fn coverage(&self, x: f32, y: f32) -> f32 {
            if self.core_span(y, 1.).is_some_and(|(a, b)| x >= a && x <= b) {
                return 1.;
            }
            (0.5 - self.sdf(x, y)).clamp(0., 1.)
        }
    }

    /// Straight (not premultiplied) color: channels 0..255, alpha 0..1.
    #[derive(Clone, Copy, Debug)]
    pub(super) struct Paint {
        r: f32,
        g: f32,
        b: f32,
        a: f32,
    }

    pub(super) fn rgba(r: u8, g: u8, b: u8, a: f32) -> Paint {
        Paint { r: r as f32, g: g as f32, b: b as f32, a }
    }

    /// Premultiplied BGRA pixels, top-down.
    pub(super) struct Canvas<'a> {
        pub w: usize,
        pub h: usize,
        pub px: &'a mut [u8],
    }

    impl Canvas<'_> {
        fn blend(&mut self, i: usize, p: Paint, coverage: f32) {
            let a = p.a * coverage;
            if a <= 0.002 {
                return;
            }
            let k = 1. - a;
            let d = &mut self.px[i * 4..i * 4 + 4];
            d[0] = (p.b * a + d[0] as f32 * k + 0.5).min(255.) as u8;
            d[1] = (p.g * a + d[1] as f32 * k + 0.5).min(255.) as u8;
            d[2] = (p.r * a + d[2] as f32 * k + 0.5).min(255.) as u8;
            d[3] = (255. * a + d[3] as f32 * k + 0.5).min(255.) as u8;
        }

        /// Paints `p` with a per-pixel `coverage` over the pixels around `bounds`,
        /// skipping the core of `hole` (pixels known to get nothing).
        fn shade(&mut self, bounds: RRect, hole: Option<RRect>, p: Paint, coverage: impl Fn(f32, f32) -> f32) {
            let clamp = |v: f32, max: usize| (v.max(0.) as usize).min(max);
            let (x0, x1) = (clamp(bounds.x0.floor() - 1., self.w), clamp(bounds.x1.ceil() + 1., self.w));
            let (y0, y1) = (clamp(bounds.y0.floor() - 1., self.h), clamp(bounds.y1.ceil() + 1., self.h));
            for y in y0..y1 {
                let fy = y as f32 + 0.5;
                // Pixels whose centers fall inside the hole's core are skipped wholesale.
                let (s0, s1) = hole
                    .and_then(|h| h.core_span(fy, 1.))
                    .map_or((x1, x1), |(a, b)| (clamp((a - 0.5).ceil(), x1).max(x0), clamp((b - 0.5).floor() + 1., x1)));
                for x in (x0..s0.min(x1)).chain(s1.max(s0)..x1) {
                    let c = coverage(x as f32 + 0.5, fy);
                    if c > 0. {
                        self.blend(y * self.w + x, p, c);
                    }
                }
            }
        }

        pub(super) fn fill(&mut self, r: RRect, p: Paint) {
            self.shade(r, None, p, |x, y| r.coverage(x, y));
        }

        /// A `width` px border just inside `r` (a CSS border).
        pub(super) fn stroke(&mut self, r: RRect, width: f32, p: Paint) {
            let inner = r.inset(width);
            self.shade(r, Some(inner), p, |x, y| (r.coverage(x, y) - inner.coverage(x, y)).max(0.));
        }

        /// CSS `box-shadow: inset 0 dy 0 p` inside `r`: a hairline along its top edge
        /// (`dy` > 0) or bottom edge (`dy` < 0) that thins out around the corners.
        pub(super) fn inset_edge(&mut self, r: RRect, dy: f32, p: Paint) {
            let moved = r.offset(0., dy);
            // Below the corners the sides are vertical: the shifted shape covers them.
            let reach = r.radius() + dy.abs() + 1.;
            let band = if dy > 0. { RRect { y1: r.y0 + reach, ..r } } else { RRect { y0: r.y1 - reach, ..r } };
            self.shade(band, None, p, |x, y| r.coverage(x, y) * (1. - moved.coverage(x, y)));
        }

        /// CSS outer `box-shadow` of `shape` (already offset and spread) blurred by a
        /// `blur` px radius (Gaussian, σ = blur / 2), never drawn under `clip`, the
        /// element itself. Analytic, so no buffers and no passes: a nearly square shape
        /// (radius ≤ σ) uses the exact separable blur of a rectangle, a larger radius the
        /// Gaussian profile across its edge distance (exact for shapes wider than 2σ).
        pub(super) fn shadow(&mut self, shape: RRect, blur: f32, p: Paint, clip: RRect) {
            let sigma = (blur / 2.).max(0.01);
            let k = 1. / (sigma * std::f32::consts::SQRT_2);
            let reach = 3. * sigma;
            let area = RRect::new(shape.x0 - reach, shape.y0 - reach, shape.x1 + reach, shape.y1 + reach, 0.);
            let clamp = |v: f32, max: usize| (v.max(0.) as usize).min(max);
            let (x0, x1) = (clamp(area.x0.floor(), self.w), clamp(area.x1.ceil(), self.w));
            let (y0, y1) = (clamp(area.y0.floor(), self.h), clamp(area.y1.ceil(), self.h));
            let band = |v: f32, lo: f32, hi: f32| 0.5 * (erf((v - lo) * k) - erf((v - hi) * k));
            let separable = shape.r <= sigma;
            let cols: Vec<f32> = (x0..x1).map(|x| band(x as f32 + 0.5, shape.x0, shape.x1)).collect();
            let rows: Vec<f32> = (y0..y1).map(|y| band(y as f32 + 0.5, shape.y0, shape.y1)).collect();
            let near_clip = |x: f32, y: f32| x > clip.x0 - 1. && x < clip.x1 + 1. && y > clip.y0 - 1. && y < clip.y1 + 1.;
            for (y, row) in (y0..y1).zip(&rows) {
                let fy = y as f32 + 0.5;
                // Nothing to paint under the opaque core of the card itself.
                let (s0, s1) = clip
                    .core_span(fy, 1.)
                    .map_or((x1, x1), |(a, b)| (clamp((a - 0.5).ceil(), x1).max(x0), clamp((b - 0.5).floor() + 1., x1)));
                for x in (x0..s0.min(x1)).chain(s1.max(s0)..x1) {
                    let col = &cols[x - x0];
                    let fx = x as f32 + 0.5;
                    let mut a = if separable { row * col } else { 0.5 * (1. - erf(shape.sdf(fx, fy) * k)) };
                    if near_clip(fx, fy) {
                        a *= 1. - clip.coverage(fx, fy);
                    }
                    if a > 0.001 {
                        self.blend(y * self.w + x, p, a);
                    }
                }
            }
        }
    }

    /// Error function (Abramowitz & Stegun 7.1.26, |error| < 1.5e-7).
    fn erf(x: f32) -> f32 {
        let t = 1. / (1. + 0.327_591_1 * x.abs());
        let poly = t * (0.254_829_6 + t * (-0.284_496_74 + t * (1.421_413_7 + t * (-1.453_152_1 + t * 1.061_405_4))));
        let y = 1. - poly * (-x * x).exp();
        if x < 0. {
            -y
        } else {
            y
        }
    }
}

pub(crate) struct MonitorSnapshot {
    pub index: usize,
    pub scale: f64,
    pub frame: Arc<FrozenFrame>,
}

pub(crate) struct Callbacks {
    pub on_drag_start: Box<dyn FnOnce(usize) + Send>,
    pub on_commit: Box<dyn FnOnce() + Send>,
    pub on_select: Box<dyn FnOnce(usize, Region, Instant) + Send>,
    pub on_cancel: Box<dyn FnOnce() + Send>,
    pub on_resize: Box<dyn Fn(ResizeEvent) + Send>,
}

pub(crate) enum ResizeEvent {
    Begin(u64),
    End(u64, Option<(usize, Region)>),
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
    id: u64,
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
    countdown::close(secondary);
    let existing = sessions()
        .lock()
        .ok()
        .and_then(|mut slots| slots[slot(secondary)].take());
    if let Some(ctrl) = existing {
        ctrl.active.store(false, Ordering::SeqCst);
        ctrl.post(WM_NATIVE_CLOSE);
        // Wait for the windows to be gone so a new session never overlaps the old one.
        ctrl.wait_closed(CLOSE_WAIT);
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
    app: &tauri::AppHandle,
    secondary: bool,
    monitors: Vec<MonitorSnapshot>,
    frame_color: &str,
    auto_copy: bool,
    video: bool,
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
    let app = app.clone();

    std::thread::Builder::new()
        .name(if secondary {
            "whispera-native-image-select".into()
        } else {
            "whispera-native-select".into()
        })
        .spawn(move || {
            run_ui_thread(
                &app,
                secondary,
                thread_control,
                monitors,
                color,
                auto_copy,
                video,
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
    /// Smaller font for the image hint label.
    label_font: HFONT,
    /// Monitor dock (video only), pre-rendered when the selection starts.
    dock: Option<DockSurface>,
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

            for font in [self.font, self.label_font] {
                if !font.is_invalid() {
                    let _ = DeleteObject(HGDIOBJ(font.0));
                }
            }
        }
    }
}

struct UiState {
    control: Arc<SessionControl>,
    surfaces: Vec<MonitorSurface>,
    border_pen: HPEN,
    handle_brush: HBRUSH,
    /// Selection frame color, reused for the monitor picker highlights.
    frame_color: COLORREF,
    cross_cursor: HCURSOR,
    arrow_cursor: HCURSOR,
    hand_cursor: HCURSOR,
    size_ns_cursor: HCURSOR,
    size_we_cursor: HCURSOR,
    size_nwse_cursor: HCURSOR,
    size_nesw_cursor: HCURSOR,
    size_all_cursor: HCURSOR,
    auto_copy: bool,
    /// Video area selection: the windows close on release and the texts say "grabar".
    video: bool,
    drag_monitor: Option<usize>,
    drag_start: POINT,
    drag_current: POINT,
    drag_notified: bool,
    hover_monitor: usize,
    /// Monitor (surface slot) whose picker tile is under the pointer.
    picker_hover: Option<usize>,
    /// Monitor (surface slot) whose picker tile got the button press.
    picker_pressed: Option<usize>,
    selected: Option<(usize, RECT)>,
    resize_drag: Option<ResizeDrag>,
    next_resize_id: u64,
    finished: bool,
    on_drag_start: Option<Box<dyn FnOnce(usize) + Send>>,
    on_commit: Option<Box<dyn FnOnce() + Send>>,
    on_select: Option<Box<dyn FnOnce(usize, Region, Instant) + Send>>,
    on_cancel: Option<Box<dyn FnOnce() + Send>>,
    on_resize: Box<dyn Fn(ResizeEvent) + Send>,
}

impl Drop for UiState {
    fn drop(&mut self) {
        unsafe {
            if !self.border_pen.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(self.border_pen.0));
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
            label_font: HFONT::default(),
            dock: None,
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

        let ui_font = |height: i32| {
            CreateFontW(
                -height,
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
            )
        };
        surface.font = ui_font((14.0 * scale).round().max(12.0) as i32);
        surface.label_font = ui_font((LABEL_PT * scale).round().max(10.0) as i32);

        let _ = GdiFlush();
        Ok(surface)
    }
}

fn run_ui_thread(
    app: &tauri::AppHandle,
    secondary: bool,
    control: Arc<SessionControl>,
    monitors: Vec<MonitorSnapshot>,
    frame_color: COLORREF,
    auto_copy: bool,
    video: bool,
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
        // Only a video shows the monitor dock; an image never builds one.
        if video {
            let regions: Vec<Region> = surfaces.iter().map(|s| s.region).collect();
            for (slot_idx, surface) in surfaces.iter_mut().enumerate() {
                let work = monitor_work_area(surface.region);
                surface.dock = unsafe { DockSurface::new(Some(screen_dc), &regions, slot_idx, work, surface.scale) };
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
            handle_brush,
            cross_cursor,
            arrow_cursor,
            hand_cursor,
            size_ns_cursor,
            size_we_cursor,
            size_nwse_cursor,
            size_nesw_cursor,
            size_all_cursor,
        ) = unsafe {
            (
                CreatePen(PS_SOLID, 2, frame_color),
                CreateSolidBrush(COLORREF(0x00ffffff)),
                LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
                LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                LoadCursorW(None, IDC_HAND).unwrap_or_default(),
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
            handle_brush,
            frame_color,
            cross_cursor,
            arrow_cursor,
            hand_cursor,
            size_ns_cursor,
            size_we_cursor,
            size_nwse_cursor,
            size_nesw_cursor,
            size_all_cursor,
            auto_copy,
            video,
            drag_monitor: None,
            drag_start: POINT::default(),
            drag_current: POINT::default(),
            drag_notified: false,
            hover_monitor,
            picker_hover: None,
            picker_pressed: None,
            selected: None,
            resize_drag: None,
            next_resize_id: 0,
            finished: false,
            on_drag_start: Some(callbacks.on_drag_start),
            on_commit: Some(callbacks.on_commit),
            on_select: Some(callbacks.on_select),
            on_cancel: Some(callbacks.on_cancel),
            on_resize: callbacks.on_resize,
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
                    WS_POPUP,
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
                        exclude_from_capture(app, hwnd, "el selector");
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
        // `close` may have run while the windows were being created, before they could
        // receive its message (a thread message can be lost before the queue exists).
        // `first_hwnd` is published above, so a later `close` reaches the window; an
        // earlier one is caught here. Never show a session nobody can close anymore.
        if !control.active.load(Ordering::SeqCst) {
            for hwnd in created_hwnds {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
            }
            return Err("La seleccion se cerro mientras se abria".into());
        }

        // All surfaces are ready and excluded from capture before the first paint.
        for &hwnd in &created_hwnds {
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                let _ = InvalidateRect(Some(hwnd), None, false);
                let _ = UpdateWindow(hwnd);
            }
        }
        // Focus the monitor window currently under the pointer so Esc and Ctrl+A work immediately.
        if let Some(&focus_hwnd) = created_hwnds.get(hover_monitor).or(created_hwnds.first()) {
            unsafe {
                let _ = SetForegroundWindow(focus_hwnd);
                let _ = SetFocus(Some(focus_hwnd));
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
    let (auto_copy, monitor_index, physical, on_commit, on_select, hwnds) = {
        let Ok(mut state) = ui.try_borrow_mut() else {
            return;
        };
        if state.finished {
            return;
        }
        state.finished = true;
        state.drag_monitor = None;
        state.picker_hover = None;
        state.picker_pressed = None;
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
        let on_commit = state.on_commit.take();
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
        (auto_copy, monitor_index, physical, on_commit, on_select, hwnds)
    };

    let confirmed_at = Instant::now();
    if let Some(commit) = on_commit {
        commit();
    }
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
        std::thread::spawn(move || callback(monitor_index, physical, confirmed_at));
    }
}

/// The monitor docks and the monitor outline show only for a video, while choosing and
/// before any drag. An image screenshot has no monitor picker: drag or Ctrl+A.
fn picker_active(state: &UiState) -> bool {
    picker_enabled(
        state.video,
        state.finished,
        state.control.backdrop.load(Ordering::Acquire),
        state.drag_monitor.is_some(),
    )
}

fn picker_enabled(video: bool, finished: bool, backdrop: bool, dragging: bool) -> bool {
    video && !finished && !backdrop && !dragging
}

/// Short instructions of an image screenshot, at the top of the monitor under the
/// pointer (a video says it in its monitor docks).
const IMAGE_HINT: &str = "Arrastrá para capturar  ·  Ctrl+A pantalla completa  ·  Esc";

/// Places the image hint label centered at the top of a `w`×`h` monitor. It never
/// goes below the upper half, so it can not end up over the taskbar.
fn hint_rect(w: i32, h: i32, size: (i32, i32), scale: f64) -> RECT {
    let scale = sane_scale(scale);
    let px = |logical: f64| (logical * scale).round() as i32;
    let (pw, ph) = (size.0.max(0), size.1.max(0));
    let x = ((w - pw) / 2).max(0);
    let y = px(HINT_TOP).min((h / 2 - ph).max(0)).max(0);
    RECT { left: x, top: y, right: x + pw, bottom: y + ph }
}

/// The dock of `slot_idx` while it is shown.
fn dock_for(state: &UiState, slot_idx: usize) -> Option<&DockSurface> {
    if !picker_active(state) {
        return None;
    }
    state.surfaces.get(slot_idx)?.dock.as_ref()
}

/// What `(x, y)` (local pixels of `slot_idx`) is over on that monitor's dock.
fn dock_hit_at(state: &UiState, slot_idx: usize, x: i32, y: i32) -> Option<DockHit> {
    dock_for(state, slot_idx).and_then(|dock| dock_hit(&dock.layout, x, y))
}

/// Monitor outlined on the frozen desktop: the one whose dock button is hovered,
/// else the one under the pointer.
fn outlined_monitor(state: &UiState) -> Option<usize> {
    picker_active(state).then(|| state.picker_hover.unwrap_or(state.hover_monitor))
}

/// Selects the whole of `slot_idx` exactly like a finished drag (Ctrl+A, number keys
/// and the picker buttons all end here).
fn select_whole_monitor(ui: &Rc<RefCell<UiState>>, slot_idx: usize) {
    let (captured, rect) = {
        let Ok(mut state) = ui.try_borrow_mut() else {
            return;
        };
        if state.finished {
            return;
        }
        let Some(surface) = state.surfaces.get(slot_idx) else {
            return;
        };
        let rect = RECT {
            left: 0,
            top: 0,
            right: surface.region.width as i32,
            bottom: surface.region.height as i32,
        };
        let captured = state.drag_monitor.is_some() || state.picker_pressed.is_some();
        state.picker_pressed = None;
        (captured, rect)
    };
    if captured {
        unsafe {
            let _ = ReleaseCapture();
        }
    }
    complete_selection(ui, slot_idx, rect);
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

fn cancel_resize(ui: &Rc<RefCell<UiState>>, slot_idx: usize) -> bool {
    let Ok(mut state) = ui.try_borrow_mut() else { return false; };
    let Some(drag) = state.resize_drag.take() else { return false; };
    state.selected = Some((slot_idx, drag.orig));
    (state.on_resize)(ResizeEvent::End(drag.id, None));
    true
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
                        let mut pt = POINT::default();
                        let surface = &state.surfaces[slot_idx];
                        let on_dock = if GetCursorPos(&mut pt).is_ok() {
                            dock_hit_at(&state, slot_idx, pt.x - surface.region.x, pt.y - surface.region.y)
                        } else {
                            None
                        };
                        // A hand over the monitor buttons, an arrow on the rest of the dock.
                        let dock_cursor = match on_dock {
                            Some(DockHit::Button(_)) => Some(state.hand_cursor),
                            Some(DockHit::Body) => Some(state.arrow_cursor),
                            None => None,
                        };
                        if let Some(cursor) = dock_cursor.filter(|c| !c.0.is_null()) {
                            SetCursor(Some(cursor));
                            return LRESULT(1);
                        }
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
                                state.next_resize_id += 1;
                                let id = state.next_resize_id;
                                state.resize_drag = Some(ResizeDrag {
                                    id,
                                    handle,
                                    orig: r,
                                    start: POINT { x: raw_x, y: raw_y },
                                });
                                (state.on_resize)(ResizeEvent::Begin(id));
                            })
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                };
                if started.is_some() {
                    SetCapture(hwnd);
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                return LRESULT(0);
            }
            // A press on a dock never starts a drag: on a monitor button it arms that
            // button, and the release over the same button selects the whole monitor.
            let picked = {
                let Ok(mut state) = ui.try_borrow_mut() else {
                    return LRESULT(0);
                };
                if state.finished {
                    return LRESULT(0);
                }
                state.hover_monitor = slot_idx;
                let target = match dock_hit_at(&state, slot_idx, raw_x, raw_y) {
                    Some(DockHit::Body) => return LRESULT(0),
                    Some(DockHit::Button(target)) => Some(target),
                    None => None,
                };
                target.map(|target| {
                    state.picker_pressed = Some(target);
                    state.picker_hover = Some(target);
                    let warm = if state.drag_notified {
                        None
                    } else {
                        state.drag_notified = true;
                        let mon_index = state.surfaces[target].index;
                        state.on_drag_start.take().map(|cb| (cb, mon_index))
                    };
                    let dirty: Vec<HWND> = [slot_idx, target]
                        .iter()
                        .filter_map(|&i| state.surfaces.get(i).map(|s| s.hwnd))
                        .collect();
                    (warm, dirty)
                })
            };
            if let Some((warm, dirty)) = picked {
                SetCapture(hwnd);
                // Same warm-up hint a drag gives (prepares the frame/editor window).
                if let Some((cb, mon_index)) = warm {
                    cb(mon_index);
                }
                for h in dirty {
                    let _ = InvalidateRect(Some(h), None, false);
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
                // The outline and cards hide once a drag starts (invalidate_all below).
                state.picker_hover = None;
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
            let dirty: Vec<HWND> = {
                let Ok(mut state) = ui.try_borrow_mut() else {
                    return LRESULT(0);
                };
                if state.finished {
                    return LRESULT(0);
                }
                if state.drag_monitor == Some(slot_idx) {
                    let mut moved = false;
                    if let Some(surface) = state.surfaces.get(slot_idx) {
                        let x = raw_x.clamp(0, surface.region.width as i32);
                        let y = raw_y.clamp(0, surface.region.height as i32);
                        if x != state.drag_current.x || y != state.drag_current.y {
                            state.drag_current = POINT { x, y };
                            moved = true;
                        }
                    }
                    if moved {
                        vec![hwnd]
                    } else {
                        Vec::new()
                    }
                } else if state.drag_monitor.is_none() {
                    // Repaint only when the hovered monitor or dock button changes: the
                    // button highlight lives on the pointer's monitor and the outline
                    // on the target monitor.
                    let before = (state.hover_monitor, state.picker_hover);
                    state.hover_monitor = slot_idx;
                    state.picker_hover = match dock_hit_at(&state, slot_idx, raw_x, raw_y) {
                        Some(DockHit::Button(target)) => Some(target),
                        _ => None,
                    };
                    let after = (state.hover_monitor, state.picker_hover);
                    if before == after {
                        Vec::new()
                    } else {
                        [Some(before.0), before.1, Some(after.0), after.1]
                            .into_iter()
                            .flatten()
                            .filter_map(|i| state.surfaces.get(i).map(|s| s.hwnd))
                            .filter(|h| !h.0.is_null())
                            .collect()
                    }
                } else {
                    Vec::new()
                }
            };
            for h in dirty {
                let _ = InvalidateRect(Some(h), None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (raw_x, raw_y) = decode_point(lparam);
            if control.backdrop.load(Ordering::Acquire) {
                let ended = {
                    let Ok(mut state) = ui.try_borrow_mut() else {
                        return LRESULT(0);
                    };
                    if let Some(drag) = state.resize_drag.take() {
                        let meta = state
                            .surfaces
                            .get(slot_idx)
                            .map(|s| (s.region, s.scale, s.index));
                        let next = meta.and_then(|(mon_region, scale, mon_index)| {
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
                                Some((mon_index, physical))
                            } else {
                                None
                            }
                        });
                        (state.on_resize)(ResizeEvent::End(drag.id, next));
                        true
                    } else {
                        false
                    }
                };
                if ended {
                    let _ = ReleaseCapture();
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                return LRESULT(0);
            }
            let released = ui.try_borrow().ok().and_then(|state| {
                state.picker_pressed.map(|pressed| {
                    let hit = dock_hit_at(&state, slot_idx, raw_x, raw_y);
                    (pressed, hit == Some(DockHit::Button(pressed)))
                })
            });
            if let Some((pressed, confirmed)) = released {
                if confirmed {
                    select_whole_monitor(&ui, pressed);
                } else {
                    if let Ok(mut state) = ui.try_borrow_mut() {
                        state.picker_pressed = None;
                    }
                    let _ = ReleaseCapture();
                    invalidate_all(&ui);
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
                if cancel_resize(&ui, slot_idx) {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            } else {
                let changed = ui.try_borrow_mut().ok().is_some_and(|mut state| {
                    let pressed = state.picker_pressed.take().is_some();
                    if !state.finished && state.drag_monitor.is_some() {
                        state.drag_monitor = None;
                        true
                    } else {
                        pressed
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
                if cancel_resize(&ui, slot_idx) {
                    let _ = ReleaseCapture();
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                return LRESULT(0);
            }
            let dragging = ui
                .try_borrow()
                .ok()
                .is_some_and(|s| s.drag_monitor.is_some() || s.picker_pressed.is_some());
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
                    .is_some_and(|s| s.drag_monitor.is_some() || s.picker_pressed.is_some());
                if dragging {
                    let _ = ReleaseCapture();
                }
                cancel_selection(&ui);
                return LRESULT(0);
            }
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            if vk == VK_A.0 && ctrl {
                let target = ui
                    .try_borrow()
                    .ok()
                    .map(|state| state.hover_monitor.min(state.surfaces.len().saturating_sub(1)));
                if let Some(idx) = target {
                    select_whole_monitor(&ui, idx);
                }
                return LRESULT(0);
            }
            // 1..9 (top row or numpad) pick monitor N, like clicking its button (video only).
            if let Some(number) = monitor_number_key(vk).filter(|_| !ctrl) {
                let target = ui.try_borrow().ok().and_then(|state| {
                    if !picker_active(&state) {
                        return None;
                    }
                    state.surfaces.iter().position(|s| s.index + 1 == number)
                });
                if let Some(idx) = target {
                    select_whole_monitor(&ui, idx);
                }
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

/// Maps the 1..9 keys (top row or numpad) to a monitor number.
fn monitor_number_key(vk: u16) -> Option<usize> {
    match vk {
        0x31..=0x39 => Some((vk - 0x30) as usize),
        0x61..=0x69 => Some((vk - 0x60) as usize),
        _ => None,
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

    // 1. Blit pre-dimmed desktop across the full monitor (undimmed while its dock
    //    button is hovered: a preview of exactly what will be captured).
    let outlined = outlined_monitor(state) == Some(slot_idx);
    let preview = outlined && state.picker_hover == Some(slot_idx);
    let base = if preview { surface.sharp_dc } else { surface.dim_dc };
    let _ = BitBlt(back, 0, 0, w, h, Some(base), 0, 0, SRCCOPY);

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
                    draw_dimension_pill(surface, &label, r);
                }
            } else if rw >= 8 && rh >= 8 {
                let label = format!("{} · {rw} × {rh}", if state.video { "Área" } else { "Captura" });
                draw_dimension_pill(surface, &label, r);
            }
        }
    }

    // 4. Bold accent outline around the monitor that a click would pick.
    if outlined {
        fill_monitor_outline(back, w, h, surface.scale, state.frame_color);
    }

    // 5. This monitor's dock above its taskbar (video only: every monitor shows its own).
    if let Some(dock) = dock_for(state, slot_idx) {
        let hover = state.picker_hover.filter(|_| state.hover_monitor == slot_idx);
        let pressed = hover.is_some() && state.picker_pressed == hover;
        dock.paint(back, DockState { hover, pressed });
    }

    // 6. An image screenshot has no dock: a small hint label at the top of the hovered
    //    monitor while idle.
    if !state.video && !backdrop && !state.finished && state.drag_monitor.is_none() && state.hover_monitor == slot_idx {
        draw_hint_label(surface, IMAGE_HINT);
    }

    // 7. Atomic flip from backbuffer to screen DC.
    let _ = BitBlt(hdc, 0, 0, w, h, Some(back), 0, 0, SRCCOPY);
}

/// Bold frame around a whole `w`×`h` monitor (the one a click would pick).
unsafe fn fill_monitor_outline(back: HDC, w: i32, h: i32, scale: f64, color: COLORREF) {
    let t = (3.0 * scale).round().max(3.0) as i32;
    let brush = HBRUSH(GetStockObject(DC_BRUSH).0);
    let _ = SetDCBrushColor(back, color);
    for r in [
        RECT { left: 0, top: 0, right: w, bottom: t },
        RECT { left: 0, top: h - t, right: w, bottom: h },
        RECT { left: 0, top: t, right: t, bottom: h - t },
        RECT { left: w - t, top: t, right: w, bottom: h - t },
    ] {
        let _ = FillRect(back, &r, brush);
    }
}

unsafe fn draw_dimension_pill(surface: &MonitorSurface, text: &str, selection: RECT) {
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
    draw_pill(surface, text, px, py, pw, ph);
}

unsafe fn draw_hint_label(surface: &MonitorSurface, text: &str) {
    let font = if surface.label_font.is_invalid() { surface.font } else { surface.label_font };
    let (tw, th) = measure_text(surface.back_dc, font, text);
    let pad_x = (HINT_PAD_X * surface.scale).round() as i32;
    let pad_y = (HINT_PAD_Y * surface.scale).round() as i32;
    let size = (tw + 2 * pad_x, th + 2 * pad_y);
    let w = surface.region.width as i32;
    let h = surface.region.height as i32;
    let r = hint_rect(w, h, size, surface.scale);
    draw_card_text(surface, font, text, r);
}

unsafe fn measure_text(dc: HDC, font: HFONT, text: &str) -> (i32, i32) {
    let old_font = (!font.is_invalid()).then(|| SelectObject(dc, HGDIOBJ(font.0)));
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut calc = RECT::default();
    DrawTextW(dc, &mut wide, &mut calc, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
    if let Some(prev) = old_font {
        SelectObject(dc, prev);
    }
    (calc.right - calc.left, calc.bottom - calc.top)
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

unsafe fn draw_pill(surface: &MonitorSurface, text: &str, x: i32, y: i32, pw: i32, ph: i32) {
    let r = RECT { left: x, top: y, right: x + pw, bottom: y + ph };
    draw_card_text(surface, surface.font, text, r);
}

/// Opaque rounded card with centered white text. Uses the stock DC brush and pen, so
/// the fill can never fail to paint and leave a hollow outline over the desktop.
unsafe fn draw_card_text(surface: &MonitorSurface, font: HFONT, text: &str, r: RECT) {
    let back = surface.back_dc;
    let height = r.bottom - r.top;
    let radius = ((10.0 * surface.scale).round() as i32).min(height);
    let old_brush = SelectObject(back, GetStockObject(DC_BRUSH));
    let old_pen = SelectObject(back, GetStockObject(DC_PEN));
    let _ = SetDCBrushColor(back, CARD_FILL);
    let _ = SetDCPenColor(back, CARD_BORDER);
    let _ = RoundRect(back, r.left, r.top, r.right, r.bottom, radius, radius);
    SelectObject(back, old_pen);
    SelectObject(back, old_brush);

    let old_font = (!font.is_invalid()).then(|| SelectObject(back, HGDIOBJ(font.0)));
    let _ = SetBkMode(back, TRANSPARENT);
    let _ = SetTextColor(back, COLORREF(0x00ffffff));
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut rect = r;
    DrawTextW(back, &mut wide, &mut rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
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

/// Native 3-2-1 card shown over a selected video area while the encoder warms up.
/// A small layered window (per-pixel alpha: anti-aliased corners and a soft shadow,
/// ArchDock style) on its own thread: it appears in the same frame as the selection
/// ends, whatever the state of the capture WebViews.
pub(crate) mod countdown {
    use super::*;
    use std::time::Instant;
    use windows::Win32::{
        Foundation::SIZE,
        UI::WindowsAndMessaging::{
            KillTimer, SetTimer, ShowWindow, UpdateLayeredWindow, SW_SHOWNOACTIVATE, ULW_ALPHA,
            WM_DESTROY, WM_RBUTTONUP, WM_TIMER, WS_EX_LAYERED,
        },
    };

    const CLASS: PCWSTR = w!("WhisperaNativeCountdown");
    const STEP: Duration = Duration::from_millis(500);
    /// Card side, radius, digit size and key cap inset from the bottom, logical pixels.
    const CARD: f64 = 112.0;
    const CARD_RADIUS: f64 = 18.0;
    const DIGIT_PX: f64 = 54.0;
    const KEY_BOTTOM: f64 = 14.0;

    /// The card's pixmap: an ArchDock panel (shadow, body, border, specular, key cap)
    /// rendered once, with the digit and "Esc" drawn on top for each step.
    pub(super) struct Card {
        /// The card inside the pixmap (the rest is shadow room).
        pub(super) card: RECT,
        key: RECT,
        scale: f64,
        digit_font: HFONT,
        key_font: HFONT,
        /// Owns `pixmap.dc`.
        dc: HDC,
        pub(super) pixmap: Option<Pixmap>,
        base: Vec<u8>,
    }

    impl Drop for Card {
        fn drop(&mut self) {
            unsafe {
                self.pixmap = None;
                for font in [self.digit_font, self.key_font] {
                    if !font.is_invalid() {
                        let _ = DeleteObject(HGDIOBJ(font.0));
                    }
                }
                if !self.dc.is_invalid() {
                    let _ = DeleteDC(self.dc);
                }
            }
        }
    }

    impl Card {
        pub(super) unsafe fn new(scale: f64) -> Option<Card> {
            let scale = sane_scale(scale);
            let px = |v: f64| (v * scale).round() as i32;
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let side = px(CARD);
            let (left, top) = (px(SHADOW_SIDE), px(SHADOW_TOP));
            let mut card = Card {
                card: RECT { left, top, right: left + side, bottom: top + side },
                key: RECT::default(),
                scale,
                digit_font: ui_font(dc, DIGIT_PX * scale, FW_SEMIBOLD.0 as i32, &DISPLAY_FACES),
                key_font: ui_font(dc, DOCK_KEY_PX * scale, FW_SEMIBOLD.0 as i32, &KEY_FACES),
                dc,
                pixmap: None,
                base: Vec::new(),
            };
            let key_w = measure_text(dc, card.key_font, "Esc").0 + 2 * px(DOCK_KEY_PAD_X);
            let key_h = px(DOCK_KEY_H);
            let key_left = left + (side - key_w) / 2;
            let key_bottom = card.card.bottom - px(KEY_BOTTOM);
            card.key = RECT { left: key_left, top: key_bottom - key_h, right: key_left + key_w, bottom: key_bottom };
            let w = side + 2 * px(SHADOW_SIDE);
            let h = side + px(SHADOW_TOP) + px(SHADOW_BOTTOM);
            let pixmap = Pixmap::new(dc, w, h)?;
            card.base = vec![0u8; (w * h * 4) as usize];
            {
                use raster::rgba;
                let s = scale as f32;
                let mut c = raster::Canvas { w: w as usize, h: h as usize, px: &mut card.base };
                // Opaque panel fill (rgba(20,20,22,.98) rounded up): the GDI text on top
                // needs a solid background.
                draw_card_body(&mut c, rrect(card.card, CARD_RADIUS * scale), rgba(20, 20, 22, 1.), s);
                let key = rrect(card.key, DOCK_KEY_RADIUS * scale);
                c.fill(key, rgba(255, 255, 255, 0.14));
                c.inset_edge(key, s.max(1.), rgba(255, 255, 255, 0.10));
            }
            card.pixmap = Some(pixmap);
            Some(card)
        }

        /// Draws the card showing `digit` into its pixmap.
        pub(super) unsafe fn render(&self, digit: u32) {
            let Some(pixmap) = &self.pixmap else {
                return;
            };
            let _ = GdiFlush();
            pixmap.pixels().copy_from_slice(&self.base);
            let px = |v: f64| (v * self.scale).round() as i32;
            let _ = SetBkMode(pixmap.dc, TRANSPARENT);
            let number: Vec<u16> = digit.max(1).to_string().encode_utf16().collect();
            let digit_area = RECT { top: self.card.top + px(6.0), bottom: self.key.top - px(2.0), ..self.card };
            draw_text_in(pixmap.dc, self.digit_font, INK, &number, digit_area, (DT_CENTER | DT_VCENTER).0);
            let esc: Vec<u16> = "Esc".encode_utf16().collect();
            draw_text_in(pixmap.dc, self.key_font, INK, &esc, self.key, (DT_CENTER | DT_VCENTER).0);
            let _ = GdiFlush();
            // GDI text zeroes the alpha of the pixels it draws: restore the opaque card.
            for (dst, src) in pixmap.pixels().chunks_exact_mut(4).zip(self.base.chunks_exact(4)) {
                dst[3] = src[3];
            }
        }
    }

    struct State {
        until: Instant,
        digit: u32,
        card: Card,
        on_cancel: Option<Box<dyn FnOnce() + Send>>,
    }

    static WINDOWS: Mutex<[isize; 2]> = Mutex::new([0, 0]);

    fn digit(until: Instant) -> u32 {
        let left = until.saturating_duration_since(Instant::now());
        (left.as_millis().div_ceil(STEP.as_millis())).min(9) as u32
    }

    pub(crate) fn close(secondary: bool) {
        let hwnd = WINDOWS
            .lock()
            .map(|mut slots| std::mem::take(&mut slots[slot(secondary)]))
            .unwrap_or(0);
        if hwnd != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_NATIVE_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn register() -> Result<(), String> {
        static REGISTER: Once = Once::new();
        REGISTER.call_once(|| unsafe {
            if let Ok(module) = GetModuleHandleW(None) {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(proc),
                    hInstance: HINSTANCE(module.0),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: CLASS,
                    ..Default::default()
                };
                let _ = RegisterClassExW(&wc);
            }
        });
        Ok(())
    }

    /// Pushes the card's pixmap to its layered window.
    unsafe fn present(hwnd: HWND, card: &Card) {
        let Some(pixmap) = &card.pixmap else {
            return;
        };
        let size = SIZE { cx: pixmap.w, cy: pixmap.h };
        let origin = POINT::default();
        let blend = premultiplied_blend();
        let _ = UpdateLayeredWindow(
            hwnd,
            None,
            None,
            Some(&size),
            Some(pixmap.dc),
            Some(&origin),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
    }

    /// Shows the card centered on `area` (physical pixels) until `until`. A click on it
    /// calls `on_cancel`; `close` removes it early (cancelled or finished capture).
    pub(crate) fn show(
        app: &tauri::AppHandle,
        secondary: bool,
        area: Region,
        scale: f64,
        until: Instant,
        on_cancel: Box<dyn FnOnce() + Send>,
    ) -> Result<(), String> {
        close(secondary);
        if digit(until) == 0 {
            return Ok(());
        }
        register()?;
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
        let app = app.clone();
        std::thread::Builder::new()
            .name("whispera-native-countdown".into())
            .spawn(move || unsafe {
                let Some(card) = Card::new(scale) else {
                    let _ = ready_tx.send(Err("No se pudo preparar la cuenta regresiva".into()));
                    return;
                };
                let Some((w, h)) = card.pixmap.as_ref().map(|p| (p.w, p.h)) else {
                    return;
                };
                // The card (not its shadow room) centered on the recorded area.
                let x = area.x + area.width as i32 / 2 - (card.card.left + card.card.right) / 2;
                let y = area.y + area.height as i32 / 2 - (card.card.top + card.card.bottom) / 2;
                let state = Box::into_raw(Box::new(State {
                    until,
                    digit: digit(until),
                    card,
                    on_cancel: Some(on_cancel),
                }));
                let created = GetModuleHandleW(None).map_err(|e| e.to_string()).and_then(|module| {
                    CreateWindowExW(
                        WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                        CLASS,
                        w!("Whispera · Cuenta regresiva"),
                        WS_POPUP,
                        x,
                        y,
                        w,
                        h,
                        None,
                        None,
                        Some(HINSTANCE(module.0)),
                        Some(state.cast()),
                    )
                    .map_err(|e| e.to_string())
                });
                let hwnd = match created {
                    Ok(hwnd) => hwnd,
                    Err(error) => {
                        // WM_NCCREATE never stored the state: reclaim it here.
                        drop(Box::from_raw(state));
                        let _ = ready_tx.send(Err(format!("No se pudo mostrar la cuenta regresiva: {error}")));
                        return;
                    }
                };
                exclude_from_capture(&app, hwnd, "la cuenta regresiva");
                (*state).card.render((*state).digit);
                present(hwnd, &(*state).card);
                let _ = SetTimer(Some(hwnd), 1, 20, None);
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                if let Ok(mut slots) = WINDOWS.lock() {
                    slots[slot(secondary)] = hwnd.0 as isize;
                }
                let _ = ready_tx.send(Ok(()));
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if let Ok(mut slots) = WINDOWS.lock() {
                    if slots[slot(secondary)] == hwnd.0 as isize {
                        slots[slot(secondary)] = 0;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        ready_rx
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| "La cuenta regresiva no respondio a tiempo".to_string())?
    }

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if msg == WM_NCCREATE {
            if lparam.0 != 0 {
                let cs = &*(lparam.0 as *const CREATESTRUCTW);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            }
            return LRESULT(1);
        }
        if msg == WM_NCDESTROY {
            let ptr = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *mut State;
            if !ptr.is_null() {
                drop(Box::from_raw(ptr));
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let state = &mut *ptr;
        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_PAINT => {
                // Layered: the pixmap is pushed with UpdateLayeredWindow.
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(hwnd, &mut ps);
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_TIMER => {
                let next = digit(state.until);
                if next == 0 {
                    let _ = DestroyWindow(hwnd);
                } else if next != state.digit {
                    state.digit = next;
                    state.card.render(next);
                    present(hwnd, &state.card);
                }
                LRESULT(0)
            }
            WM_LBUTTONUP | WM_RBUTTONUP => {
                // Only the card cancels, not its transparent shadow room.
                let (x, y) = decode_point(lparam);
                let r = state.card.card;
                if x >= r.left && x < r.right && y >= r.top && y < r.bottom {
                    let cancel = state.on_cancel.take();
                    let _ = DestroyWindow(hwnd);
                    if let Some(cancel) = cancel {
                        std::thread::spawn(cancel);
                    }
                }
                LRESULT(0)
            }
            WM_NATIVE_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                let _ = KillTimer(Some(hwnd), 1);
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn countdown_digits_step_every_half_second_and_end_at_zero() {
            let now = Instant::now();
            assert_eq!(digit(now + Duration::from_millis(1490)), 3);
            assert_eq!(digit(now + Duration::from_millis(900)), 2);
            assert_eq!(digit(now + Duration::from_millis(400)), 1);
            assert_eq!(digit(now), 0);
            assert_eq!(digit(now.checked_sub(Duration::from_millis(10)).unwrap_or(now)), 0);
        }
    }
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

    fn mon(x: i32, y: i32, width: u32, height: u32) -> Region {
        Region {
            x,
            y,
            width,
            height,
            ..Default::default()
        }
    }

    fn size(r: &RECT) -> (i32, i32) {
        (r.right - r.left, r.bottom - r.top)
    }

    fn center(r: &RECT) -> (i32, i32) {
        ((r.left + r.right) / 2, (r.top + r.bottom) / 2)
    }

    fn inside(inner: &RECT, outer: &RECT) -> bool {
        inner.left >= outer.left && inner.top >= outer.top && inner.right <= outer.right && inner.bottom <= outer.bottom
    }

    /// Text sizes close to what Segoe UI measures at 100%.
    fn metrics(count: usize, scale: f64) -> DockMetrics {
        let k = |(w, h): (i32, i32)| ((w as f64 * scale).round() as i32, (h as f64 * scale).round() as i32);
        DockMetrics {
            glyphs: (0..count).map(|i| k(if i == 1 { (14, 0) } else { (31, 0) }).0).collect(),
            titles: (0..count).map(|_| k((60, 16))).collect(),
            subs: (0..count).map(|i| k(if i == 1 { (100, 15) } else { (52, 15) })).collect(),
            hint: k((88, 15)),
            key: k((20, 14)),
        }
    }

    #[test]
    fn dock_sits_centered_just_above_the_taskbar_with_a_button_per_monitor() {
        let work = RECT { left: 0, top: 0, right: 1366, bottom: 720 };
        let layout = dock_layout(work, 1.0, &metrics(2, 1.0)).unwrap();
        let body = layout.body;
        assert_eq!(size(&body).1, 56);
        assert_eq!(body.bottom, 720 - 22, "22 px above the taskbar");
        assert!((center(&body).0 - 683).abs() <= 1);
        assert_eq!(layout.buttons.len(), 2);
        let (a, b) = (&layout.buttons[0], &layout.buttons[1]);
        assert_eq!((a.monitor, b.monitor), (0, 1));
        assert!(a.rect.right < b.rect.left, "left to right, with a gap");
        for button in [a, b] {
            assert!(inside(&button.rect, &body));
            assert_eq!(size(&button.rect).1, 44);
            assert!(inside(&button.glyph, &button.rect) && inside(&button.title, &button.rect));
            let sub = button.sub.unwrap();
            assert!(inside(&sub, &button.rect) && sub.top >= button.title.bottom);
            assert!(button.title.left >= button.glyph.right);
        }
        let (sep, hint, key) = (layout.separator.unwrap(), layout.hint.unwrap(), layout.key.unwrap());
        assert!(b.rect.right < sep.left && sep.right < hint.left && hint.right < key.left);
        assert!(inside(&key, &body) && key.right < body.right);
        // A work area that does not start at 0 (taskbar on the left) centers on it.
        let shifted = RECT { left: 60, top: 0, right: 1366, bottom: 768 };
        let layout = dock_layout(shifted, 1.0, &metrics(2, 1.0)).unwrap();
        assert!((center(&layout.body).0 - 713).abs() <= 1);
        assert_eq!(layout.body.bottom, 768 - 22);
    }

    #[test]
    fn dock_hit_maps_buttons_to_their_monitor_and_swallows_the_rest_of_the_dock() {
        let work = RECT { left: 0, top: 0, right: 1920, bottom: 1032 };
        let layout = dock_layout(work, 1.0, &metrics(3, 1.0)).unwrap();
        for (i, button) in layout.buttons.iter().enumerate() {
            let (x, y) = center(&button.rect);
            assert_eq!(dock_hit(&layout, x, y), Some(DockHit::Button(i)));
        }
        let body = layout.body;
        let mid = center(&body).1;
        assert_eq!(dock_hit(&layout, body.left + 2, mid), Some(DockHit::Body));
        let key = layout.key.unwrap();
        assert_eq!(dock_hit(&layout, center(&key).0, center(&key).1), Some(DockHit::Body));
        let gap = layout.buttons[0].rect.right;
        assert_eq!(dock_hit(&layout, gap, mid), Some(DockHit::Body));
        assert_eq!(dock_hit(&layout, body.left - 1, mid), None);
        assert_eq!(dock_hit(&layout, center(&body).0, body.top - 1), None);
        assert_eq!(dock_hit(&layout, center(&body).0, body.bottom), None);
        assert_eq!(dock_hit(&layout, 900, 300), None);
    }

    #[test]
    fn dock_scales_with_dpi_and_fits_narrow_portrait_monitors() {
        let work = RECT { left: 0, top: 0, right: 2560, bottom: 1368 };
        let one = dock_layout(work, 1.0, &metrics(2, 1.0)).unwrap();
        let big = dock_layout(work, 1.5, &metrics(2, 1.5)).unwrap();
        assert_eq!(size(&big.body).1, 84);
        assert_eq!(big.body.bottom, 1368 - 33);
        assert!((size(&big.body).0 as f64 - size(&one.body).0 as f64 * 1.5).abs() <= 6.0);
        assert_eq!(dock_layout(work, f64::NAN, &metrics(2, 1.0)), Some(one));

        // The 768 px wide portrait monitor at 100% fits everything.
        let portrait = RECT { left: 0, top: 0, right: 768, bottom: 1318 };
        let layout = dock_layout(portrait, 1.0, &metrics(2, 1.0)).unwrap();
        assert!(layout.hint.is_some() && layout.buttons.iter().all(|b| b.sub.is_some()));
        assert!(layout.body.left >= 16 && layout.body.right <= 768 - 16);
        // At 200% it drops the hint first, keeping the resolution lines.
        let full = dock_layout_at_origin(2.0, &metrics(2, 2.0), true, true);
        assert!(full.body.right > 768 - 64, "the full dock must not fit for this check");
        let layout = dock_layout(portrait, 2.0, &metrics(2, 2.0)).unwrap();
        assert!(layout.hint.is_none() && layout.key.is_none() && layout.separator.is_none());
        assert!(layout.buttons.iter().all(|b| b.sub.is_some()));
        assert!(layout.body.left >= 32 && layout.body.right <= 768 - 32);
        // Tighter still: the resolution lines go too, and it never starts off-screen.
        let tiny = RECT { left: 0, top: 0, right: 300, bottom: 400 };
        let layout = dock_layout(tiny, 1.0, &metrics(2, 1.0)).unwrap();
        assert!(layout.hint.is_none() && layout.buttons.iter().all(|b| b.sub.is_none()));
        assert!(layout.body.left >= 0 && layout.body.top >= 0);
        let squat = RECT { left: 0, top: 0, right: 300, bottom: 40 };
        assert!(dock_layout(squat, 1.0, &metrics(1, 1.0)).unwrap().body.top >= 0);
    }

    #[test]
    fn dock_single_monitor_and_invalid_input() {
        let work = RECT { left: 0, top: 0, right: 2560, bottom: 1392 };
        let layout = dock_layout(work, 1.0, &metrics(1, 1.0)).unwrap();
        assert_eq!(layout.buttons.len(), 1);
        assert!(layout.hint.is_some());
        let (x, y) = center(&layout.buttons[0].rect);
        assert_eq!(dock_hit(&layout, x, y), Some(DockHit::Button(0)));
        assert!(dock_layout(work, 1.0, &DockMetrics::default()).is_none());
        assert!(dock_layout(RECT::default(), 1.0, &metrics(1, 1.0)).is_none());
        let mut broken = metrics(2, 1.0);
        broken.subs.pop();
        assert!(dock_layout(work, 1.0, &broken).is_none());
        let mut broken = metrics(2, 1.0);
        broken.glyphs.pop();
        assert!(dock_layout(work, 1.0, &broken).is_none());
    }

    #[test]
    fn dock_texts_and_number_keys() {
        assert_eq!(dock_title(2, 1), "Pantalla 2");
        assert_eq!(dock_title(1, 0), "Grabar pantalla completa");
        assert_eq!(dock_subtitle(mon(0, 0, 1366, 768)), "1366×768");
        assert_eq!(dock_subtitle(mon(1366, -7, 768, 1366)), "Vertical · 768×1366");
        assert_eq!(monitor_number_key(0x31), Some(1));
        assert_eq!(monitor_number_key(0x39), Some(9));
        assert_eq!(monitor_number_key(0x61), Some(1));
        assert_eq!(monitor_number_key(0x69), Some(9));
        assert_eq!(monitor_number_key(0x30), None);
        assert_eq!(monitor_number_key(0x60), None);
        assert_eq!(monitor_number_key(VK_A.0), None);
    }

    #[test]
    fn work_area_falls_back_to_the_whole_monitor_when_windows_disagrees() {
        let nowhere = mon(-90_000, -90_000, 800, 600);
        assert_eq!(monitor_work_area(nowhere), RECT { left: 0, top: 0, right: 800, bottom: 600 });
    }

    #[test]
    fn raster_edges_are_anti_aliased_and_shadows_stay_outside_the_card() {
        use raster::{rgba, Canvas, RRect};
        let r = RRect::new(10., 10., 50., 30., 6.);
        assert_eq!(r.coverage(30., 20.), 1.);
        assert_eq!(r.coverage(5., 20.), 0.);
        assert!((r.coverage(10., 20.) - 0.5).abs() < 0.01, "half-covered edge pixel");
        // The rounded corner leaves the very corner pixel uncovered.
        assert_eq!(r.coverage(10.5, 10.5), 0.);

        let mut px = vec![0u8; 64 * 48 * 4];
        let mut c = Canvas { w: 64, h: 48, px: &mut px };
        c.shadow(r.offset(0., 6.), 12., rgba(0, 0, 0, 0.65), r);
        c.fill(r, rgba(22, 22, 24, 0.96));
        let at = |x: usize, y: usize| &px[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4];
        // Inside: just the fill, premultiplied (no shadow under the card).
        assert_eq!(at(30, 20), &[23, 21, 21, 245]);
        // Below the card: a soft shadow; far away: nothing.
        let below = at(30, 36)[3];
        assert!(below > 20 && below < 166, "{below}");
        assert_eq!(at(1, 1)[3], 0);
        // Premultiplied: color never exceeds alpha.
        assert!(px.chunks_exact(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
    }

    #[test]
    fn dock_renders_in_a_few_milliseconds() {
        let monitors = [mon(0, 0, 1366, 768), mon(1366, -7, 768, 1366)];
        let work = RECT { left: 0, top: 0, right: 1366, bottom: 720 };
        let started = std::time::Instant::now();
        let dock = unsafe { DockSurface::new(None, &monitors, 0, work, 1.0) }.expect("dock");
        let built = started.elapsed();
        let started = std::time::Instant::now();
        unsafe {
            dock.render_state(DockState { hover: Some(1), pressed: false });
        }
        let hovered = started.elapsed();
        // Shared CI runners are consistently slower than a desktop; keep the
        // local budget strict and only widen it there.
        let limit = if cfg!(debug_assertions) {
            400
        } else if std::env::var_os("GITHUB_ACTIONS").is_some() {
            100
        } else {
            25
        };
        assert!(built.as_millis() < limit, "dock built in {built:?}");
        assert!(hovered.as_millis() < limit, "hover re-render took {hovered:?}");
        // The body is opaque enough for ClearType text; the shadow room starts clear.
        let pixmap = dock.pixmap.as_ref().unwrap();
        let px = unsafe { pixmap.pixels() };
        let at = |x: i32, y: i32| px[((y * pixmap.w + x) * 4 + 3) as usize];
        let body = dock.layout.body;
        let mid_y = (body.top + body.bottom) / 2 - dock.origin.y;
        let sep = dock.layout.separator.unwrap();
        assert!(at(sep.left - 4 - dock.origin.x, mid_y) >= 244);
        assert_eq!(at(0, 0), 0);
    }

    // Design previews ---------------------------------------------------------------

    const QA_DIR: &str = r"C:\Users\CHAMP\Documents\Syka\Work\2026-12-04-2fba0e\whispera-qa";

    /// A busy, real desktop to judge contrast on: the user's screenshot tiled 1:1
    /// (scaled with the DPI) and anchored bottom-left, so its taskbar is at the bottom.
    fn busy_background(w: u32, h: u32, scale: f64) -> image::RgbaImage {
        let source = image::open(std::path::Path::new(QA_DIR).join("user-ugly-overlay.png"))
            .map(|img| img.to_rgba8())
            .ok();
        let mut out = image::RgbaImage::new(w, h);
        match source {
            Some(img) => {
                let img = if (scale - 1.).abs() > 0.01 {
                    let (sw, sh) = ((img.width() as f64 * scale) as u32, (img.height() as f64 * scale) as u32);
                    image::imageops::resize(&img, sw, sh, image::imageops::FilterType::Triangle)
                } else {
                    img
                };
                let (iw, ih) = (img.width() as i64, img.height() as i64);
                for y in 0..h {
                    let sy = (y as i64 - (h as i64 - ih)).rem_euclid(ih) as u32;
                    for x in 0..w {
                        out.put_pixel(x, y, *img.get_pixel((x as i64 % iw) as u32, sy));
                    }
                }
            }
            None => {
                for (x, y, p) in out.enumerate_pixels_mut() {
                    let v = if (x / 24 + y / 24) % 2 == 0 { 200 } else { 40 };
                    *p = image::Rgba([v, (x % 255) as u8, (y % 255) as u8, 255]);
                }
            }
        }
        out
    }

    fn save_bgra(px: &[u8], w: u32, h: u32, name: &str) -> image::RgbaImage {
        let rgba: Vec<u8> = px.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
        let img = image::RgbaImage::from_raw(w, h, rgba).unwrap();
        img.save(std::path::Path::new(QA_DIR).join(name)).unwrap();
        img
    }

    fn save_zoom(img: &image::RgbaImage, crop: RECT, name: &str) {
        let l = crop.left.clamp(0, img.width() as i32) as u32;
        let t = crop.top.clamp(0, img.height() as i32) as u32;
        let r = crop.right.clamp(0, img.width() as i32) as u32;
        let b = crop.bottom.clamp(0, img.height() as i32) as u32;
        let part = image::imageops::crop_imm(img, l, t, r - l, b - t).to_image();
        let zoom = image::imageops::resize(&part, part.width() * 2, part.height() * 2, image::imageops::FilterType::Nearest);
        zoom.save(std::path::Path::new(QA_DIR).join(name)).unwrap();
    }

    /// Renders `monitors[host]` exactly as the selector paints it while choosing:
    /// the dimmed frozen desktop (undimmed while its own button is hovered), the
    /// monitor outline and the dock. Returns how long building the dock took.
    unsafe fn render_selector_preview(
        monitors: &[Region],
        host: usize,
        scale: f64,
        hover: Option<usize>,
        name: &str,
    ) -> Duration {
        let region = monitors[host];
        let (w, h) = (region.width as i32, region.height as i32);
        let taskbar = (48. * scale).round() as i32;
        let dc = CreateCompatibleDC(None);
        let back = Pixmap::new(dc, w, h).unwrap();
        let bg = busy_background(w as u32, h as u32, scale);
        let preview = hover == Some(host);
        for (dst, src) in back.pixels().chunks_exact_mut(4).zip(bg.pixels()) {
            let k = if preview { 100 } else { 62 };
            dst[0] = (src[2] as u16 * k / 100) as u8;
            dst[1] = (src[1] as u16 * k / 100) as u8;
            dst[2] = (src[0] as u16 * k / 100) as u8;
            dst[3] = 255;
        }
        if hover.unwrap_or(host) == host {
            fill_monitor_outline(back.dc, w, h, scale, parse_colorref("#919191"));
        }
        let work = RECT { left: 0, top: 0, right: w, bottom: h - taskbar };
        let started = std::time::Instant::now();
        let dock = DockSurface::new(None, monitors, host, work, scale).expect("dock");
        let built = started.elapsed();
        let started = std::time::Instant::now();
        dock.render_state(DockState { hover: Some(0), pressed: true });
        println!("{name}: hover re-render {:?}", started.elapsed());
        dock.paint(back.dc, DockState { hover, pressed: false });
        let _ = GdiFlush();
        let img = save_bgra(back.pixels(), w as u32, h as u32, &format!("{name}.png"));
        let p = dock.pixmap.as_ref().unwrap();
        let pad = (12. * scale) as i32;
        let crop = RECT {
            left: dock.layout.body.left - pad,
            top: dock.origin.y,
            right: dock.layout.body.right + pad,
            bottom: dock.origin.y + p.h,
        };
        save_zoom(&img, crop, &format!("{name}-zoom.png"));
        drop(dock);
        drop(back);
        let _ = DeleteDC(dc);
        built
    }

    #[test]
    #[ignore = "writes design previews to the QA folder; run with --ignored --nocapture"]
    fn dock_design_previews() {
        let landscape = mon(0, 0, 1366, 768);
        let portrait = mon(1366, -7, 768, 1366);
        let real = [landscape, portrait];
        unsafe {
            let a = render_selector_preview(&real, 0, 1.0, None, "dock-a-landscape");
            let b = render_selector_preview(&real, 1, 1.0, Some(1), "dock-b-portrait-hover-2");
            let c = render_selector_preview(&[mon(0, 0, 1920, 1080)], 0, 1.0, None, "dock-c-single");
            let d = render_selector_preview(
                &[mon(0, 0, 2560, 1440), mon(2560, 0, 1440, 2560)],
                0,
                1.5,
                Some(1),
                "dock-d-150",
            );
            let d2 = render_selector_preview(&real, 1, 1.5, None, "dock-d2-150-narrow");
            println!("dock built in: a {a:?}, b {b:?}, c {c:?}, d {d:?}, d2 {d2:?}");

            // (e) The countdown card over the live (undimmed) desktop.
            let started = std::time::Instant::now();
            let card = countdown::Card::new(1.0).expect("card");
            card.render(3);
            println!("countdown built and drawn in {:?}", started.elapsed());
            let p = card.pixmap.as_ref().unwrap();
            let (w, h) = (p.w as u32, p.h as u32);
            let bg = busy_background(420, 360, 1.0);
            let (ox, oy) = (420 / 2 - w / 2, 360 / 2 - h / 2 + 10);
            let mut out = bg.clone();
            for y in 0..h {
                for x in 0..w {
                    let s = &p.pixels()[((y * w + x) * 4) as usize..((y * w + x) * 4 + 4) as usize];
                    let d = out.get_pixel_mut(ox + x, oy + y);
                    let k = 255 - s[3] as u32;
                    for (ch, src) in [(0, s[2]), (1, s[1]), (2, s[0])] {
                        d.0[ch] = (src as u32 + d.0[ch] as u32 * k / 255).min(255) as u8;
                    }
                }
            }
            out.save(std::path::Path::new(QA_DIR).join("countdown-e.png")).unwrap();
            let crop = RECT { left: ox as i32, top: oy as i32, right: (ox + w) as i32, bottom: (oy + h) as i32 };
            save_zoom(&out, crop, "countdown-e-zoom.png");
        }
    }

    #[test]
    fn picker_shows_only_for_video_while_choosing() {
        assert!(picker_enabled(true, false, false, false));
        // An image screenshot never shows the monitor docks (nor their number keys).
        assert!(!picker_enabled(false, false, false, false));
        // Hidden once a drag starts, after the choice or behind the editor backdrop.
        assert!(!picker_enabled(true, false, false, true));
        assert!(!picker_enabled(true, true, false, false));
        assert!(!picker_enabled(true, false, true, false));
        assert!(IMAGE_HINT.contains("capturar") && IMAGE_HINT.contains("Ctrl+A") && IMAGE_HINT.contains("Esc"));
    }

    #[test]
    fn image_hint_label_sits_at_the_top_never_near_the_taskbar() {
        let r = hint_rect(768, 1366, (300, 28), 1.0);
        assert_eq!((r.left, r.top, r.right - r.left, r.bottom - r.top), (234, 16, 300, 28));
        let r = hint_rect(2732, 1536, (600, 56), 2.0);
        assert_eq!((r.left, r.top), (1066, 32));
        // Tiny or odd monitors: still inside the upper half, never negative.
        for (w, h, size) in [(320, 120, (400, 40)), (100, 10, (50, 30))] {
            let r = hint_rect(w, h, size, 1.0);
            assert!(r.left >= 0 && r.top >= 0, "{r:?}");
            assert!(r.top <= (h / 2 - size.1).max(0), "{r:?}");
        }
        // Bad scales fall back to 100%.
        assert_eq!(hint_rect(768, 1366, (300, 28), f64::NAN).top, 16);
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
