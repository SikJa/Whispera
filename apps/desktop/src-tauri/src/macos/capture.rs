//! ScreenCaptureKit/AVFoundation bridge. Included by screen_capture, not main.
//! Build Capture*.swift into the shared native library, targeting macOS 13.
use crate::screen::Region;
use serde::Serialize;
use std::{
    ffi::{c_char, c_void, CStr, CString},
    io,
    os::fd::AsRawFd,
    process::ChildStdin,
    sync::{atomic::{AtomicBool, Ordering}, Arc, Condvar, Mutex},
    thread::JoinHandle,
    time::{Duration, Instant},
};

pub use super::capture_geometry::Display;
type Callback = unsafe extern "C" fn(*mut c_void, i32, *const u8, usize, f64);
unsafe extern "C" {
    fn whispera_capture_start(config: *const c_char, callback: Callback, context: *mut c_void,
        error: *mut c_char, capacity: usize) -> *mut c_void;
    fn whispera_capture_stop(handle: *mut c_void);
    fn whispera_capture_nonblocking(descriptor: i32) -> i32;
    fn whispera_capture_display(window: *mut c_void, x: i32, y: i32, width: u32, height: u32, out: *mut f64) -> i32;
    fn whispera_capture_window(window: *mut c_void, action: i32, x: f64, y: f64, width: f64, height: f64);
}

fn display(window: *mut c_void, region: Region) -> Result<Display, String> {
    let mut out = [0.; 4];
    let result = unsafe { whispera_capture_display(window, region.x, region.y, region.width, region.height, out.as_mut_ptr()) };
    if result == 0 || !out[3].is_finite() || out[3] <= 0. {
        return Err("La pantalla cambio o ya no esta disponible".into());
    }
    Ok(Display { id: out[0] as u32, x: out[1] as i32, y: out[2] as i32, scale: out[3] })
}
pub fn monitor_region(monitor: &tauri::Monitor) -> Result<Region, String> {
    let mut region = Region { x: monitor.position().x, y: monitor.position().y,
        width: monitor.size().width, height: monitor.size().height, ..Default::default() };
    region.display = Some(display(std::ptr::null_mut(), region)?);
    Ok(region)
}
pub fn bind(window: &tauri::WebviewWindow, mut region: Region) -> Result<Region, String> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let target = window.clone();
    window.run_on_main_thread(move || {
        let result = target.ns_window().map_err(|e| e.to_string()).and_then(|native| display(native, region));
        let _ = tx.send(result);
    }).map_err(|e| e.to_string())?;
    region.display = Some(rx.recv_timeout(Duration::from_secs(5)).map_err(|_| "La pantalla no respondio a tiempo")??);
    Ok(region)
}
pub fn window_action(window: &tauri::WebviewWindow, action: i32, rect: Option<crate::screen::Rect>) -> Result<(), String> {
    let target = window.clone();
    let rect = rect.unwrap_or(crate::screen::Rect { x: 0., y: 0., width: 0., height: 0. });
    window.run_on_main_thread(move || {
        // Resolve here: a queued task must not retain a raw pointer to a window
        // that may have been destroyed since the caller requested the action.
        if let Ok(native) = target.ns_window() {
            unsafe { whispera_capture_window(native, action, rect.x, rect.y, rect.width, rect.height); }
        }
    }).map_err(|e| e.to_string())
}
pub fn place(window: &tauri::WebviewWindow, region: Region, resize: bool) -> Result<(), String> {
    let display = region.display.ok_or("La ventana no tiene una pantalla asociada")?;
    window_action(window, if resize { 6 } else { 7 }, Some(crate::screen::Rect {
        x: region.x as f64 / display.scale, y: region.y as f64 / display.scale,
        width: region.width as f64 / display.scale, height: region.height as f64 / display.scale,
    }))
}

#[derive(Serialize)]
struct Config {
    mode: &'static str, display: u32, x: f64, y: f64, width: f64, height: f64,
    output_width: u32, output_height: u32, ink: bool, cursor: bool,
}
fn expected_frame_len(mode: &str, width: u32, height: u32) -> usize {
    match mode {
        "video" => (width as usize).saturating_mul(height as usize).saturating_mul(3) / 2,
        "snapshot" => (width as usize).saturating_mul(height as usize).saturating_mul(4),
        _ => 0,
    }
}
fn config(region: Region, size: (u32, u32), mode: &'static str, ink: bool) -> Result<Config, String> {
    super::buffer_len(size.0, size.1)?;
    if mode == "video" && (size.0 % 2 != 0 || size.1 % 2 != 0) {
        return Err("Las dimensiones del video deben ser pares".into());
    }
    let display = region.display.ok_or("La captura no tiene una pantalla asociada")?;
    let [x, y, width, height] = display.local_rect(region.x, region.y, region.width, region.height)?;
    Ok(Config { mode, display: display.id,
        x, y, width, height,
        output_width: size.0, output_height: size.1, ink, cursor: mode == "video" })
}

type AudioCallback = Box<dyn Fn(Instant, Vec<i16>) + Send + Sync>;
#[derive(Default)]
struct FrameSlot {
    latest: Vec<u8>,
    has_frame: bool,
    seq: u64,
}
struct Context {
    frame: Arc<(Mutex<FrameSlot>, Condvar)>,
    error: Arc<Mutex<String>>,
    audio: Option<AudioCallback>,
    expected: usize,
}
unsafe extern "C" fn receive(context: *mut c_void, kind: i32, bytes: *const u8, len: usize, age: f64) {
    // Swift serializes callbacks and stop drains that queue before releasing this box.
    if context.is_null() || bytes.is_null() { return; }
    let context = unsafe { &*(context as *const Context) };
    if len > 256 * 1024 * 1024 { return; }
    let data = unsafe { std::slice::from_raw_parts(bytes, len) };
    // A consumer panic must not unwind through the Swift/C ABI.
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| receive_data(context, kind, data, age))).is_err() {
        if let Ok(mut error) = context.error.lock() { *error = "Fallo el receptor de captura".into(); }
        context.frame.1.notify_all();
    }
}
fn receive_data(context: &Context, kind: i32, data: &[u8], age: f64) {
    match kind {
        0 if context.expected > 0 && data.len() == context.expected => {
            if let Ok(mut slot) = context.frame.0.lock() {
                if slot.latest.len() != data.len() {
                    slot.latest.resize(data.len(), 0);
                }
                slot.latest.copy_from_slice(data);
                slot.has_frame = true;
                slot.seq = slot.seq.wrapping_add(1);
                context.frame.1.notify_all();
            }
        }
        1 => {
            if let Some(callback) = &context.audio {
                let Some(values) = super::capture_geometry::stereo_pcm(data) else {
                    if let Ok(mut error) = context.error.lock() { *error = "El audio llego con un cuadro estereo incompleto".into(); }
                    return;
                };
                if values.is_empty() { return; }
                let age = if age.is_finite() { age.clamp(0., 60.) } else { 0. };
                let now = Instant::now();
                callback(now.checked_sub(Duration::from_secs_f64(age)).unwrap_or(now), values);
            }
        }
        2 => {
            if let Ok(mut error) = context.error.lock() { *error = String::from_utf8_lossy(data).into_owned(); }
            context.frame.1.notify_all();
        }
        _ => {}
    }
}
struct Native {
    handle: *mut c_void,
    context: Box<Context>,
}
impl Native {
    fn new(config: Config, audio: Option<AudioCallback>) -> Result<Self, String> {
        let expected = expected_frame_len(config.mode, config.output_width, config.output_height);
        let mut context = Box::new(Context {
            frame: Arc::new((Mutex::new(FrameSlot::default()), Condvar::new())),
            error: Arc::new(Mutex::new(String::new())),
            expected,
            audio,
        });
        let json = CString::new(serde_json::to_vec(&config).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let mut error = [0 as c_char; 2048];
        let handle = unsafe { whispera_capture_start(json.as_ptr(), receive, (&mut *context as *mut Context).cast(), error.as_mut_ptr(), error.len()) };
        if handle.is_null() {
            return Err(unsafe { CStr::from_ptr(error.as_ptr()) }.to_string_lossy().into_owned());
        }
        Ok(Self { handle, context })
    }
    fn error(&self) -> Result<(), String> {
        let error = self.context.error.lock().map_err(|_| "Captura ocupada")?;
        if error.is_empty() { Ok(()) } else { Err(error.clone()) }
    }
    fn wait_first_frame(&self) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut slot = self.context.frame.0.lock().map_err(|_| "Captura ocupada")?;
        loop {
            self.error()?;
            if slot.has_frame { return Ok(()); }
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                return Err("ScreenCaptureKit no entrego una imagen a tiempo".into());
            };
            let (next, _) = self
                .context
                .frame
                .1
                .wait_timeout(slot, remaining.min(Duration::from_millis(250)))
                .map_err(|_| "Captura ocupada")?;
            slot = next;
        }
    }
    fn take_first_frame(&self) -> Result<Vec<u8>, String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut slot = self.context.frame.0.lock().map_err(|_| "Captura ocupada")?;
        loop {
            self.error()?;
            if slot.has_frame {
                return Ok(std::mem::take(&mut slot.latest));
            }
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                return Err("ScreenCaptureKit no entrego una imagen a tiempo".into());
            };
            let (next, _) = self
                .context
                .frame
                .1
                .wait_timeout(slot, remaining.min(Duration::from_millis(250)))
                .map_err(|_| "Captura ocupada")?;
            slot = next;
        }
    }
}
impl Drop for Native { fn drop(&mut self) { unsafe { whispera_capture_stop(self.handle); } } }

pub fn snapshot(region: Region, ink: bool) -> Result<Vec<u8>, String> {
    let native = Native::new(config(region, (region.width, region.height), "snapshot", ink)?, None)?;
    native.take_first_frame()
}

pub struct AudioStream { native: Native }
impl AudioStream {
    pub fn new(system: bool, callback: AudioCallback) -> Result<Self, String> {
        if !system { crate::permissions::ensure_microphone()?; }
        let native = Native::new(Config { mode: if system { "system" } else { "microphone" }, display: 0,
            x: 0., y: 0., width: 0., height: 0., output_width: 2, output_height: 2, ink: false, cursor: false }, Some(callback))?;
        Ok(Self { native })
    }
    pub fn error(&self) -> Result<(), String> { self.native.error() }
}

pub struct Video {
    native: Option<Native>,
    stop: Arc<AtomicBool>,
    writer: Option<JoinHandle<()>>,
    error: Arc<Mutex<String>>,
    pub started: Instant,
}
impl Video {
    pub fn start(region: Region, size: (u32, u32), mut input: ChildStdin) -> Result<Self, String> {
        if unsafe { whispera_capture_nonblocking(input.as_raw_fd()) } != 0 {
            return Err(format!("No se pudo preparar el pipe de video: {}", io::Error::last_os_error()));
        }
        let native = Native::new(config(region, size, "video", true)?, None)?;
        native.wait_first_frame()?;
        let frames = native.context.frame.clone();
        let expected = native.context.expected;
        let error = native.context.error.clone();
        let worker_error = error.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = stop.clone();
        let started = Instant::now();
        let writer = std::thread::spawn(move || {
            const FRAME_INTERVAL: Duration = Duration::from_nanos(33_333_333);
            // Reusable ping-pong buffer avoids 12-33 MB/frame heap churn under 30 fps capture.
            let mut send_buf = Vec::with_capacity(expected);
            let mut last_seq = 0u64;
            let mut next_tick = started;
            while !worker_stop.load(Ordering::Acquire) {
                if let Ok(mut slot) = frames.0.lock() {
                    if slot.has_frame && slot.seq != last_seq {
                        std::mem::swap(&mut slot.latest, &mut send_buf);
                        last_seq = slot.seq;
                    }
                }
                if !send_buf.is_empty() {
                    match super::capture_geometry::write_frame_fd(
                        &mut input,
                        &send_buf,
                        &worker_stop,
                        Duration::from_secs(10),
                    ) {
                        Ok(true) => {}
                        Ok(false) => break,
                        Err(e) => {
                            if let Ok(mut error) = worker_error.lock() { *error = format!("FFmpeg cerro el video: {e}"); }
                            break;
                        }
                    }
                }
                // Repeat the most recent complete frame when the desktop is idle, and
                // coalesce/skip stale frame slots under backpressure instead of aborting:
                // FFmpeg (-use_wallclock_as_timestamps 1 + -fps_mode cfr -r 30) keeps exact A/V sync.
                next_tick += FRAME_INTERVAL;
                let now = Instant::now();
                if let Some(delay) = next_tick.checked_duration_since(now) {
                    let mut remaining = delay;
                    while !remaining.is_zero() && !worker_stop.load(Ordering::Acquire) {
                        std::thread::sleep(remaining.min(Duration::from_millis(15)));
                        remaining = next_tick.saturating_duration_since(Instant::now());
                    }
                } else {
                    next_tick = now;
                }
            }
            // Closing stdin is the FFmpeg EOF; never write `q` into raw video.
        });
        Ok(Self { native: Some(native), stop, writer: Some(writer), error, started })
    }
    pub fn error(&self) -> Result<(), String> {
        let error = self.error.lock().map_err(|_| "Captura ocupada")?;
        if error.is_empty() { Ok(()) } else { Err(error.clone()) }
    }
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.native.take();
    }
    pub fn join(&mut self) { if let Some(writer) = self.writer.take() { let _ = writer.join(); } }
}
impl Drop for Video {
    fn drop(&mut self) {
        // Nonblocking writes have a deadline even if the encoder stops reading.
        self.stop();
        self.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retina_regions_are_display_local_points_not_global_pixels() {
        let region = Region { x: -2800, y: -600, width: 1200, height: 800,
            display: Some(Display { id: 42, x: -2880, y: -800, scale: 2. }) };
        let config = config(region, (600, 400), "video", true).unwrap();
        assert_eq!((config.display, config.x, config.y, config.width, config.height), (42, 40., 100., 600., 400.));
        assert_eq!((config.output_width, config.output_height), (600, 400));
    }
    #[test]
    fn overlapping_mixed_dpi_coordinates_keep_the_selected_display() {
        let a = Region { x: 1600, y: 0, width: 100, height: 100, display: Some(Display { id: 1, x: 0, y: 0, scale: 2. }) };
        let b = Region { display: Some(Display { id: 2, x: 1440, y: 0, scale: 1. }), ..a };
        assert_eq!(config(a, (100, 100), "snapshot", false).unwrap().x, 800.);
        assert_eq!(config(b, (100, 100), "snapshot", false).unwrap().x, 160.);
    }
    fn context(audio: Option<AudioCallback>) -> Context {
        Context {
            frame: Arc::new((Mutex::new(FrameSlot::default()), Condvar::new())),
            error: Arc::new(Mutex::new(String::new())),
            expected: 4,
            audio,
        }
    }
    #[test]
    fn ffi_copies_frame_bytes_before_swift_reuses_the_buffer() {
        let mut context = context(None);
        let mut bytes = [1, 2, 3, 4];
        unsafe { receive((&mut context as *mut Context).cast(), 0, bytes.as_ptr(), bytes.len(), 0.); }
        bytes.fill(0);
        let first_ptr = context.frame.0.lock().unwrap().latest.as_ptr();
        assert_eq!(context.frame.0.lock().unwrap().latest.as_slice(), &[1, 2, 3, 4]);
        let next = [5, 6, 7, 8];
        unsafe { receive((&mut context as *mut Context).cast(), 0, next.as_ptr(), next.len(), 0.); }
        let slot = context.frame.0.lock().unwrap();
        assert_eq!(slot.latest.as_slice(), &[5, 6, 7, 8]);
        assert_eq!(slot.latest.as_ptr(), first_ptr);
        assert_eq!(expected_frame_len("video", 1920, 1080), 1920 * 1080 * 3 / 2);
        assert_eq!(expected_frame_len("snapshot", 1920, 1080), 1920 * 1080 * 4);
    }
    #[test]
    fn consumer_panic_cannot_cross_the_capture_ffi() {
        let mut context = context(Some(Box::new(|_, _| panic!("fixture consumer panic"))));
        let bytes = [0; 8];
        unsafe { receive((&mut context as *mut Context).cast(), 1, bytes.as_ptr(), bytes.len(), 0.); }
        assert_eq!(*context.error.lock().unwrap(), "Fallo el receptor de captura");
    }
    #[test]
    fn malformed_audio_is_an_error_without_calling_the_consumer() {
        let context = context(Some(Box::new(|_, _| panic!("must not deliver half a stereo frame"))));
        receive_data(&context, 1, &[0; 4], 0.);
        assert_eq!(*context.error.lock().unwrap(), "El audio llego con un cuadro estereo incompleto");
    }
}
