#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod replay;
#[cfg(all(test, windows))]
mod audit_tests;
mod platform;
mod permissions;
mod replay_audio;
mod encoder_job;
mod video_trim;
mod updates;
mod update_transport;
mod audio;
mod capture_history;
mod capture_finalize;
mod capture_session;
mod library;
mod clipboard_events;
mod native_drag;
mod library_media;
mod video_transcript;
mod screen_capture;
mod engine;
mod floating_window;
mod groq;
mod local_asr;
mod video_timing;
mod lossless_upload;
mod image_clipboard;
#[cfg(test)]
mod timestamp_bench;
mod health;
mod lifecycle;
mod incremental;
mod upload_tail;
mod retention;
mod unification;
mod legacy;
mod onboarding;
mod startup;
mod paste;
mod paste_focus;
mod video_audio_clock;
mod profile;
mod windows_capture_keys;
mod screen;
mod screen_editor;
mod capture_docks;
mod shortcuts;
mod sounds;
mod storage;
mod system_audio;
mod trace;
mod tray;
use storage::{Rule, Settings, Snapshot, Store};
use tauri::{Manager, State};
use tauri_plugin_clipboard_manager::ClipboardExt;

#[tauri::command]
fn open_groq_console() -> Result<(), String> {
    platform::open_url("https://console.groq.com/keys")
}

#[tauri::command]
async fn snapshot(app: tauri::AppHandle) -> Result<Snapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let store = app.state::<Store>();
        Ok(Snapshot {
            settings: store.get("settings")?,
            rules: store.get("rules")?,
            history: store.history()?,
            key_configured: groq::api_key().is_ok(),
            logs: store.logs()?,
            native: true,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn audio_input_devices() -> Vec<String> {
    tauri::async_runtime::spawn_blocking(audio::input_devices).await.unwrap_or_default()
}
#[tauri::command]
fn local_models() -> local_asr::Status {
    local_asr::status()
}
#[tauri::command]
async fn local_model_install(id: String) -> Result<(), String> {
    local_asr::install(id).await
}
#[tauri::command]
fn local_model_cancel() {
    local_asr::cancel()
}
#[tauri::command]
fn local_model_remove(id: String) -> Result<(), String> {
    local_asr::remove(&id)
}
#[tauri::command]
async fn read_settings(app: tauri::AppHandle) -> Result<Settings, String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<Store>().get("settings"))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn read_history(app: tauri::AppHandle) -> Result<Vec<storage::Transcript>, String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<Store>().history())
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn save_transcript(
    id: String,
    text: String,
    app: tauri::AppHandle,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Store>().update_transcript(&id, &text)?;
        app.state::<engine::Engine>().recorder.change(|state| {
            if state.session == id && state.phase == "done" {
                state.text = text;
            }
        });
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn save_settings(
    settings: Settings,
    app: tauri::AppHandle,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let store = app.state::<Store>();
        settings.validate()?;
        let old: Settings = store.get("settings")?;
        let video: screen::Preferences = store.get("screen_preferences").unwrap_or_default();
        // An unparseable video/capture key cannot collide; it must not block saving.
        let dictation = shortcuts::parse(&settings.hotkey)?;
        if [&video.hotkey, &video.image_hotkey]
            .into_iter()
            .any(|value| shortcuts::parse(value).is_ok_and(|key| key == dictation))
        {
            return Err("El atajo de dictado debe ser distinto de los de video y captura".into());
        }
        shortcuts::update(&app, &old.hotkey, &settings.hotkey)?;
        store.put("settings", &settings)?;
        local_asr::preload(&settings);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn read_rules(app: tauri::AppHandle) -> Result<Vec<Rule>, String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<Store>().get("rules"))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn save_rules(rules: Vec<Rule>, expected_rules: Vec<Rule>, app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        groq::validate_rules(&rules)?;
        app.state::<Store>().replace_rules(&rules, &expected_rules)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn save_api_key(key: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let key = key.trim();
        if key.is_empty() || key.len() > 1024 || key.chars().any(char::is_whitespace) {
            return Err("Clave no valida".into());
        }
        groq::save_key(key)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn transcribe_file(
    path: String,
    app: tauri::AppHandle,
    store: State<'_, Store>,
) -> Result<String, String> {
    let _updating = updates::work(&app)?;
    let engine = app.state::<engine::Engine>();
    {
        let _lock = engine.gate.lock().map_err(|_| "Motor ocupado")?;
        if health::busy(&engine.recorder.snapshot().phase)
            || engine
                .processing
                .swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            return Err("Termina la grabacion o transcripcion actual antes de importar".into());
        }
    }
    struct Permit<'a>(&'a std::sync::atomic::AtomicBool);
    impl Drop for Permit<'_> {
        fn drop(&mut self) {
            self.0.store(false, std::sync::atomic::Ordering::SeqCst);
        }
    }
    let _permit = Permit(&engine.processing);
    let settings: Settings = store.get("settings")?;
    let rules: Vec<Rule> = store.get("rules")?;
    store.event("Transcripcion de archivo iniciada")?;
    let source = std::path::PathBuf::from(&path);
    let binary = screen::ffmpeg(&app).ok();
    let compact = tauri::async_runtime::spawn_blocking(move || compact_audio(binary.as_deref(), &source))
        .await
        .map_err(|e| e.to_string())??;
    let upload = compact.as_ref().map(|c| c.0.join("audio.ogg")).unwrap_or_else(|| path.clone().into());
    match groq::transcribe(&upload, &settings, &rules).await {
        Ok(text) => {
            store.append(&text)?;
            store.event("Transcripcion guardada en historial")?;
            if settings.auto_copy && app.clipboard().write_text(&text).is_err() {
                store.event("No se pudo copiar. El texto permanece en Historial.")?;
            }
            Ok(text)
        }
        Err(e) => {
            let _ = store.event(&e);
            Err(e)
        }
    }
}
struct Scratch(std::path::PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}
// Groq accepts 25 MB and a few containers. Long recordings or video files are
// converted to 16 kHz mono Opus (~100 minutes per 24 MB); the original is untouched.
fn compact_audio(binary: Option<&std::path::Path>, source: &std::path::Path) -> Result<Option<Scratch>, String> {
    let extension = source.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let size = std::fs::metadata(source).map_err(|_| "No se pudo abrir el audio")?.len();
    let supported = ["wav", "mp3", "m4a", "ogg", "webm", "flac", "mp4", "mpeg", "mpga"].contains(&extension.as_str());
    if supported && size <= 24_000_000 { return Ok(None); }
    let binary = binary.ok_or("Falta el motor de audio para convertir este archivo")?;
    let scratch = Scratch(std::env::temp_dir().join(format!("whispera-import-{}", uuid::Uuid::new_v4())));
    std::fs::create_dir(&scratch.0).map_err(|e| e.to_string())?;
    let output = scratch.0.join("audio.ogg");
    let status = screen::command(binary)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"]).arg(source)
        .args(["-vn", "-ac", "1", "-ar", "16000", "-c:a", "libopus", "-b:a", "24k", "-application", "voip"])
        .arg(&output)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() || !output.is_file() {
        return Err("No se pudo leer el audio de ese archivo".into());
    }
    if std::fs::metadata(&output).map_err(|e| e.to_string())?.len() > 24_000_000 {
        return Err("El audio dura demasiado para un solo envío (más de ~2 horas). Dividilo en partes.".into());
    }
    Ok(Some(scratch))
}
#[tauri::command]
fn import_legacy(path: String, store: State<Store>) -> Result<String, String> {
    legacy::import(&store, std::path::Path::new(&path))
}

#[tauri::command]
async fn import_groq_key(path: String) -> Result<(), String> {
    let path = std::path::Path::new(&path);
    let mut key = String::new();
    if let Ok(values) = dotenvy::from_path_iter(path.join(".env")) {
        for (name, value) in values.flatten() {
            if name == "GROQ_API_KEY" {
                key = value;
                break;
            }
        }
    }
    if key.is_empty() {
        if let Ok(bytes) = std::fs::read(path.join("whispera.settings.json")) {
            if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                key = value
                    .get("groq_api_key")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .into();
            }
        }
    }
    if key.is_empty() {
        return Err("No se encontro una clave Groq en esa carpeta".into());
    }
    save_api_key(key).await
}
#[tauri::command]
fn copy_text(text: String, app: tauri::AppHandle) -> Result<(), String> {
    app.clipboard().write_text(text).map_err(|e| e.to_string())
}
#[tauri::command]
async fn open_recorder(app: tauri::AppHandle, visible: Option<bool>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || prepare_recorder(app, visible.unwrap_or(true)))
        .await
        .map_err(|e| e.to_string())?
}
fn show_recorder(app: tauri::AppHandle) -> Result<(), String> {
    prepare_recorder(app, true)
}
#[tauri::command]
async fn toggle_recorder(window: tauri::WebviewWindow, app: tauri::AppHandle) -> Result<(), String> {
    if window.label() != "main" { return Err("Control disponible únicamente en Configuración".into()); }
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(recorder) = app.get_webview_window("recorder") {
            if recorder.is_visible().map_err(|e| e.to_string())? {
                let _ = recorder.set_ignore_cursor_events(true);
                recorder.hide().map_err(|e| e.to_string())?;
                set_webview_visible(&recorder, false);
                return Ok(());
            }
        }
        prepare_recorder(app, true)
    }).await.map_err(|e| e.to_string())?
}
fn prepare_recorder(app: tauri::AppHandle, visible: bool) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("recorder") {
        // Show via SWP_SHOWWINDOW|SWP_NOACTIVATE so tao's ShowWindow(SW_SHOW) never steals focus.
        if visible {
            set_webview_visible(&w, true);
            floating_window::show_passive(&w)?;
        } else {
            let _ = w.set_ignore_cursor_events(true);
            floating_window::apply_passive(&w)?;
            set_webview_visible(&w, false);
        }
        return Ok(());
    }
    let window = tauri::WebviewWindowBuilder::new(
        &app,
        "recorder",
        tauri::WebviewUrl::App("recorder.html".into()),
    )
    .title("Whispera · Grabadora")
    .inner_size(520., 520.)
    .transparent(true)
    .decorations(false)
    .shadow(false)
    .skip_taskbar(true)
    .always_on_top(true)
    .resizable(false)
    .focused(false)
    .visible(false)
    .build()
    .map_err(|e| e.to_string())?;
    // Stay click-through until FloatingRecorder commits its exact hit region via recorder_region.
    let _ = window.set_ignore_cursor_events(true);
    if visible {
        set_webview_visible(&window, true);
        floating_window::show_passive(&window)?;
    } else {
        floating_window::apply_passive(&window)?;
        set_webview_visible(&window, false);
    }
    Ok(())
}

#[tauri::command]
fn settings_window_action(window:tauri::WebviewWindow,action:String)->Result<bool,String>{
    if window.label()!="main"{return Err("Control disponible únicamente en Configuración".into());}
    match action.as_str(){
        "state"=>{},
        "minimize"=>window.minimize().map_err(|e|e.to_string())?,
        "maximize"=>{if window.is_maximized().map_err(|e|e.to_string())?{window.unmaximize().map_err(|e|e.to_string())?;}else{window.maximize().map_err(|e|e.to_string())?;}},
        "close"=>window.close().map_err(|e|e.to_string())?,
        _=>return Err("Acción de ventana no válida".into()),
    }
    window.is_maximized().map_err(|e|e.to_string())
}
/// Prevents Windows 11 Efficiency Mode / EcoQoS from throttling Whispera's
/// background process while games or builds saturate the CPU.
fn disable_power_throttling() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Threading::{
            GetCurrentProcess, ProcessPowerThrottling, SetProcessInformation,
            PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            PROCESS_POWER_THROTTLING_STATE,
        };
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: 0,
        };
        let _ = SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            (&state as *const PROCESS_POWER_THROTTLING_STATE).cast(),
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
    }
}
/// Elevates a dedicated latency-sensitive thread (audio worker, focus tracker)
/// so short wakeups are not delayed under heavy CPU load.
pub(crate) fn boost_current_thread() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
        };
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    }
}
/// Applies native Windows 11 Acrylic translucency and rounded corners to the
/// frameless Settings window so the dark theme sits over a soft frosted glass backdrop.
fn apply_settings_backdrop(window: &tauri::WebviewWindow) {
    #[cfg(windows)]
    {
        let clone = window.clone();
        let _ = window.run_on_main_thread(move || {
            let Ok(raw) = clone.hwnd() else { return; };
            unsafe {
                use windows::Win32::{
                    Foundation::HWND,
                    Graphics::Dwm::{
                        DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE,
                        DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
                    },
                };
                let hwnd = HWND(raw.0);
                let dark = 1u32;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE,
                    (&dark as *const u32).cast(),
                    4,
                );
                // 3 = DWMSBT_TRANSIENTWINDOW (Acrylic translucent blur)
                let acrylic = 3u32;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE,
                    (&acrylic as *const u32).cast(),
                    4,
                );
                // 2 = DWMWCP_ROUND
                let round = 2u32;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    (&round as *const u32).cast(),
                    4,
                );
            }
        });
    }
    #[cfg(not(windows))]
    let _ = window;
}
/// Switches WebView2 memory target between LOW and NORMAL, and optionally calls
/// `TrySuspend` when hidden so idle Chromium renderers flush caches and trim RAM.
pub(crate) fn set_webview_memory_low(window: &tauri::WebviewWindow, low: bool, suspend: bool) {
    #[cfg(windows)]
    {
        let _ = window.with_webview(move |webview| unsafe {
            use webview2_com::Microsoft::Web::WebView2::Win32::{
                ICoreWebView2_19, ICoreWebView2_3,
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
            };
            use webview2_com::TrySuspendCompletedHandler;
            use windows::core::Interface;
            let Ok(core) = webview.controller().CoreWebView2() else { return; };
            if !low {
                if let Ok(v3) = core.cast::<ICoreWebView2_3>() {
                    let _ = v3.Resume();
                }
            }
            if let Ok(v19) = core.cast::<ICoreWebView2_19>() {
                let level = if low {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                } else {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                };
                let _ = v19.SetMemoryUsageTargetLevel(level);
            }
            if low && suspend {
                if let Ok(v3) = core.cast::<ICoreWebView2_3>() {
                    let handler = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
                    let _ = v3.TrySuspend(&handler);
                }
            }
        });
    }
    #[cfg(not(windows))]
    let _ = (window, low, suspend);
}
/// Tells WebView2 itself whether the window is visible so `document.hidden`
/// becomes reliable, Chromium stops compositing, and hidden windows trim RAM.
pub(crate) fn set_webview_visible(window: &tauri::WebviewWindow, visible: bool) {
    #[cfg(windows)]
    {
        let suspend = !visible && window.label() == "main";
        let _ = window.with_webview(move |webview| unsafe {
            use webview2_com::Microsoft::Web::WebView2::Win32::{
                ICoreWebView2_19, ICoreWebView2_3,
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
            };
            use webview2_com::TrySuspendCompletedHandler;
            use windows::core::Interface;
            let controller = webview.controller();
            if visible {
                if let Ok(core) = controller.CoreWebView2() {
                    if let Ok(v3) = core.cast::<ICoreWebView2_3>() {
                        let _ = v3.Resume();
                    }
                    if let Ok(v19) = core.cast::<ICoreWebView2_19>() {
                        let _ = v19.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL);
                    }
                }
                let _ = controller.SetIsVisible(true);
            } else {
                let _ = controller.SetIsVisible(false);
                if let Ok(core) = controller.CoreWebView2() {
                    if let Ok(v19) = core.cast::<ICoreWebView2_19>() {
                        let _ = v19.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
                    }
                    if suspend {
                        if let Ok(v3) = core.cast::<ICoreWebView2_3>() {
                            let handler = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
                            let _ = v3.TrySuspend(&handler);
                        }
                    }
                }
            }
        });
    }
    #[cfg(not(windows))]
    let _ = (window, visible);
}
#[tauri::command]
fn open_settings(app: tauri::AppHandle) -> Result<(), String> {
    let w = app
        .get_webview_window("main")
        .ok_or("Configuracion no disponible")?;
    let _ = library::hide(&app);
    set_webview_visible(&w, true);
    w.unminimize().map_err(|e| e.to_string())?;
    w.show().map_err(|e| e.to_string())?;
    let window = w.clone();
    w.run_on_main_thread(move || {
        #[cfg(windows)]
        if let Ok(handle) = window.hwnd() {
            // Restore even if an external hide left the toolkit visibility flag stale.
            unsafe {
                use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::{ShowWindow, SetForegroundWindow, SW_RESTORE}};
                let _ = ShowWindow(HWND(handle.0), SW_RESTORE);
                let _ = SetForegroundWindow(HWND(handle.0));
            }
        }
        let _ = window.set_focus();
    }).map_err(|e| e.to_string())
}
#[tauri::command]
fn open_updates(app: tauri::AppHandle) -> Result<(), String> {
    open_settings(app.clone())?;
    tauri::Emitter::emit_to(&app, "main", "updater-open", ()).map_err(|e| e.to_string())
}
#[tauri::command]
async fn open_recording_details(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(w) = app.get_webview_window("details") {
            w.show().map_err(|e| e.to_string())?;
            return w.set_focus().map_err(|e| e.to_string());
        }
        tauri::WebviewWindowBuilder::new(
            &app,
            "details",
            tauri::WebviewUrl::App("index.html?view=details".into()),
        )
        .title("Whispera - Audios y transcripcion")
        .inner_size(700., 640.)
        .min_inner_size(540., 480.)
        .build()
        .map_err(|e| e.to_string())?;
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn open_import(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(w) = app.get_webview_window("import") {
            w.show().map_err(|e| e.to_string())?;
            return w.set_focus().map_err(|e| e.to_string());
        }
        tauri::WebviewWindowBuilder::new(
            &app,
            "import",
            tauri::WebviewUrl::App("index.html?view=import".into()),
        )
        .title("Whispera - Transcribir audio")
        .inner_size(480., 430.)
        .min_inner_size(420., 360.)
        .build()
        .map_err(|e| e.to_string())?;
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

static APP_STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
fn main() {
    let _ = APP_STARTED.set(std::time::Instant::now());
    // A drag helper never opens the profile, registers shortcuts, or starts audio.
    if let Some(code) = native_drag::helper_entry() { std::process::exit(code); }
    tauri::Builder::default()
        .plugin(tauri_plugin_autostart::Builder::new().app_name("Whispera").args(["--autostart"]).build())
        // A second autostart stays in the tray, but opening Whispera from Start or the
        // desktop while it already runs must show something instead of doing nothing.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            // At sign-in Windows can start Whispera twice (autostart plus an old
            // Startup shortcut); that duplicate must not open a window.
            let early = APP_STARTED.get().is_none_or(|at| at.elapsed() < std::time::Duration::from_secs(30));
            if !early && !args.iter().any(|arg| arg == "--autostart") {
                if let Err(error) = open_settings(app.clone()) { let _ = app.state::<Store>().event(&error); }
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if app
                        .state::<shortcuts::Capture>()
                        .active
                        .load(std::sync::atomic::Ordering::SeqCst)
                    {
                        return;
                    }
                    if event.state == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        // Dispatch off the main thread immediately: no SQLite reads on the UI thread.
                        let app = app.clone();
                        let pressed = *shortcut;
                        tauri::async_runtime::spawn_blocking(move || {
                            if let Ok(settings) = app.state::<Store>().get::<Settings>("settings") {
                                if shortcuts::parse(&settings.hotkey).is_ok_and(|key| key == pressed) {
                                    match engine::toggle_dictation(&app) {
                                        Ok(true) => { let _ = show_recorder(app); }
                                        Ok(false) => {}
                                        Err(e) => app.state::<engine::Engine>().recorder.change(|s| s.error = e),
                                    }
                                    return;
                                }
                            }
                            if shortcuts::parse("Escape").is_ok_and(|key| key == pressed)
                                && (app.state::<screen::Screen>().busy() || app.state::<capture_session::ImageCapture>().screen.busy())
                            {
                                if let Err(error) = screen::escape(&app) {
                                    screen::report_error(&app, error);
                                }
                                return;
                            }
                            let preferences: screen::Preferences = app
                                .state::<Store>()
                                .get("screen_preferences")
                                .unwrap_or_default();
                            if shortcuts::parse(&preferences.image_hotkey).is_ok_and(|key| key == pressed) {
                                if let Err(error) = screen::select_image(&app) {
                                    screen::report_image_error(&app, error);
                                }
                                return;
                            }
                            if shortcuts::parse(&preferences.hotkey).is_ok_and(|key| key == pressed) {
                                if let Err(error) = screen::toggle(&app) {
                                    screen::report_error(&app, error);
                                }
                                return;
                            }
                            if shortcuts::parse(&library::hotkey(&app)).is_ok_and(|key| key == pressed) {
                                tauri::async_runtime::spawn(async move { let _ = library::library_toggle(app).await; });
                                return;
                            }
                            if shortcuts::parse(&replay::hotkey(&app)).is_ok_and(|key| key == pressed) {
                                if let Err(error) = replay::save(&app) {
                                    replay::report_error(&app, error);
                                }
                            }
                        });
                    }
                })
                .build(),
        )
        .setup(|app| {
            disable_power_throttling();
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            #[cfg(target_os = "macos")]
            startup::initialize(app.handle()).map_err(std::io::Error::other)?;
            // Set the live window and tray icons explicitly as well as the EXE resource.
            // Windows can otherwise keep the previous icon when the app is upgraded in place.
            if let Some(window) = app.get_webview_window("main") {
                window.set_icon(tauri::image::Image::from_bytes(include_bytes!("../icons/cristal/64x64.png"))?)?;
                apply_settings_backdrop(&window);
            }
            paste_focus::start();
            let dir = app.path().app_data_dir()?;
            lifecycle::init(app.path().app_log_dir()?);
            // A redirected data drive may mount after Windows starts tray apps.
            // Do not create a replacement profile while its junction is unavailable.
            // The settings database lives in the profile folder, so wait for that too.
            if std::env::args().any(|arg| arg == "--autostart") {
                let profile = profile::database_path().ok().and_then(|p| p.parent().map(|d| d.to_path_buf()));
                let pending = |path: &std::path::Path| std::fs::symlink_metadata(path).is_ok() && !path.is_dir();
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(90);
                while (pending(&dir) || profile.as_deref().is_some_and(pending))
                    && std::time::Instant::now() < deadline
                {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                }
            }
            std::fs::create_dir_all(&dir)?;
            let store = profile::open(&dir.join("whispera.sqlite")).map_err(std::io::Error::other)?;
            store
                .event("Whispera 2 iniciada")
                .map_err(std::io::Error::other)?;
            if let Ok(settings) = store.get::<Settings>("settings") { local_asr::preload(&settings); }
            tauri::async_runtime::spawn(local_asr::prepare_speech_detector());
            app.manage(store);
            if let Ok(binary)=screen::ffmpeg(app.handle()) {screen::warm_encoder(&binary);lossless_upload::configure(binary);}
            let startup_app=app.handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                if let Err(error)=startup::reconcile() {
                    let _=startup_app.state::<Store>().event(&format!("Inicio automático: {error}"));
                }
            });
            app.manage(library::Library::default());
            library::start(app.handle());
            video_transcript::start(app.handle());
            if let Err(error) = shortcuts::register(app.handle(), &library::hotkey(app.handle())) {
                let _ = app.state::<Store>().event(&format!("Biblioteca: {error}"));
            }
            if let Err(error) = unification::import_screen_settings(&app.state::<Store>()) {
                let _ = app.state::<Store>().event(&format!("Importacion de capturas pendiente: {error}"));
            }
            app.manage(shortcuts::Capture::default());
            app.manage(screen::Screen::new());
            app.manage(capture_session::ImageCapture::default());
            app.manage(screen_editor::Editor::default());
            app.manage(engine::Engine::new(dir.clone()).map_err(std::io::Error::other)?);
            engine::watch_recorder(app.handle().clone());
            app.manage(replay::Replay::default());
            app.manage(video_trim::Editors::default());
            app.manage(updates::Updates::default());
            updates::start(app.handle());
            health::start(app.handle());
            retention::start(app.handle());
            let settings: Settings = app
                .state::<Store>()
                .get("settings")
                .map_err(std::io::Error::other)?;
            if let Err(e) = shortcuts::register(app.handle(), &settings.hotkey) {
                let _ = app.state::<Store>().event(&e);
            }
            let video: screen::Preferences = app
                .state::<Store>()
                .get("screen_preferences")
                .unwrap_or_default();
            if let Err(e) = shortcuts::register(app.handle(), &video.hotkey) {
                let _ = app.state::<Store>().event(&e);
            }
            if let Err(e) = shortcuts::register(app.handle(), &video.image_hotkey) {
                let _ = app.state::<Store>().event(&e);
            }
            replay::initialize(app.handle());
            windows_capture_keys::start(app.handle());
            // Creating the dictation window takes about a second (a new WebView2);
            // do it hidden after startup instead of on the first shortcut press.
            let recorder_app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                let _ = tauri::async_runtime::spawn_blocking(move || prepare_recorder(recorder_app, false)).await;
            });
            let capture_app = app.handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                if let Err(error) = screen::warm_selectors(&capture_app) {
                    let _ = capture_app.state::<Store>().event(&format!("Preparacion de capturas: {error}"));
                }
            });
            app.manage(tray::TrayMenu::default());
            tray::prewarm(app.handle());
            tauri::tray::TrayIconBuilder::new()
                .icon(tauri::image::Image::from_bytes(include_bytes!("../icons/cristal/32x32.png"))?)
                .tooltip("Whispera")
                // Whispera draws its own menu next to the cursor on either click.
                .on_tray_icon_event(|tray, event| {
                    if let tauri::tray::TrayIconEvent::Click { button_state: tauri::tray::MouseButtonState::Up, position, .. } = event {
                        if let Err(error) = tray::show(tray.app_handle(), position) {
                            let _ = tray.app_handle().state::<Store>().event(&format!("Menú de la bandeja: {error}"));
                        }
                    }
                })
                .build(app)?;
            if std::env::args().any(|arg| arg == "--settings")
                || !app
                    .state::<Store>()
                    .get::<bool>("setup_complete")
                    .unwrap_or(false)
            {
                if let Some(window) = app.get_webview_window("main") {
                    set_webview_visible(&window, true);
                    window.show()?;
                    window.set_focus()?;
                }
            } else if let Some(window) = app.get_webview_window("main") {
                set_webview_visible(&window, false);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            permissions::platform_permissions, permissions::platform_request_permission,
            replay::replay_preferences, replay::replay_status, replay::replay_create_folder, replay::replay_save_preferences, replay::replay_save,
            video_trim::video_trim_open, video_trim::video_trim_context, video_trim::video_trim_close, video_trim::video_trim_save,
            tray::tray_menu_state, tray::tray_menu_fit, tray::tray_menu_action,
            updates::updater_status, updates::updater_check, updates::updater_install,
            library::library_state,
            library::library_collect,
            library::library_action,
            library::library_toggle,
            library::library_drag,
            library::library_prepare_drag,
            library::library_pick,
            library::library_window,
            library::library_cursor,
            library_media::library_media_info,
            library_media::library_media_open,
            library_media::library_media_window,
            library_media::library_media_export,
            library_media::library_media_save,
            shortcuts::shortcut_capture,
            screen::screen_preferences,
            screen::screen_escape,
            screen::screen_appearance,
            screen::screen_save_preferences,
            screen::screen_status,
            screen::screen_select,
            screen::screen_monitors,
            screen::screen_start_monitor,
            screen::screen_cancel_selection,
            screen::screen_start,
            screen::screen_select_image,
            screen::screen_selection_kind,
            screen::screen_selection_image,
            screen::screen_selection_frames,
            screen::screen_editor_background,
            screen::screen_frozen_state,
            screen::screen_frozen_ready,
            screen::screen_overlay_ready,
            screen::screen_frame_drag,
            screen::screen_frame_preview,
            screen::screen_resize_region,
            screen_editor::screen_editor_context,
            screen_editor::screen_editor_image,
            screen_editor::screen_editor_sample,
            screen_editor::screen_editor_ready,
            screen_editor::screen_editor_action,
            screen_editor::screen_editor_feedback,
            screen_editor::screen_editor_feedback_get,
            screen_editor::screen_editor_print,
            screen_editor::screen_image_export,
            screen_editor::screen_image_export_binary,
            screen_editor::screen_video_snapshot,
            screen::screen_stop,
            screen::screen_copy,
            screen::screen_reveal,
            screen::screen_pending,
            screen::screen_pending_reveal,
            screen::screen_pending_discard,
            screen::screen_pending_recover,
            onboarding::setup_info,
            open_groq_console,
            shortcuts::save_all_shortcuts,
            library::library_preferences,
            video_transcript::video_transcript_action,
            screen::screen_audio_devices,
            screen::screen_pause,
            screen::screen_cancel,
            screen::screen_restart,
            screen_editor::screen_overlay_layout,
            screen_editor::screen_overlay_customize,
            screen_editor::screen_tools_panel,
            onboarding::complete_setup,
            onboarding::set_startup,
            onboarding::startup_enabled,
            onboarding::validate_key,
            windows_capture_keys::windows_capture_shortcuts,
            windows_capture_keys::save_windows_capture_shortcuts,
            snapshot,
            audio_input_devices,
            local_models,
            local_model_install,
            local_model_cancel,
            local_model_remove,
            save_settings,
            read_settings,
            read_history,
            save_transcript,
            capture_history::screen_recent,
            capture_history::screen_recent_copy,
            capture_history::screen_recent_reveal,
            save_rules,
            read_rules,
            save_api_key,
            transcribe_file,
            import_legacy,
            import_groq_key,
            open_recorder,
            open_settings,
            open_updates,
            settings_window_action,
            open_recording_details,
            open_import,
            copy_text,
            toggle_recorder,
            floating_window::recorder_region,
            floating_window::recorder_size,
            health::ui_heartbeat,
            health::restart_app,
            engine::recording_state,
            engine::recording_action,
            engine::pending_recordings,
            engine::retry_recording,
            engine::copy_recording,
            engine::reveal_recording
        ])
        .on_window_event(|window, event| {
            if window.label() == "tray-menu" {
                if let tauri::WindowEvent::Focused(false) = event { let _ = tray::hide(window.app_handle()); }
                return;
            }
            if window.label().starts_with("video-trim-") {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    if window.app_handle().state::<video_trim::Editors>().busy.load(std::sync::atomic::Ordering::SeqCst) { api.prevent_close(); }
                    else { video_trim::destroyed(window.app_handle(),window.label()); }
                }
                if matches!(event, tauri::WindowEvent::Destroyed) { video_trim::destroyed(window.app_handle(),window.label()); }
                return;
            }
            if window.label() == "main"
                && matches!(
                    event,
                    tauri::WindowEvent::Focused(false)
                        | tauri::WindowEvent::CloseRequested { .. }
                        | tauri::WindowEvent::Destroyed
                )
            {
                let app = window.app_handle().clone();
                tauri::async_runtime::spawn_blocking(move || {
                    if let Err(error) = shortcuts::capture(&app, false) {
                        let _ = app.state::<Store>().event(&error);
                    }
                });
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if !lifecycle::keep_on_close(window.label()) { return; }
                api.prevent_close();
                let _ = window.hide();
                if window.label() == "main" {
                    if let Some(wv) = window.app_handle().get_webview_window("main") {
                        set_webview_visible(&wv, false);
                    }
                }
                if capture_session::selector(window.label()) {
                    let app = window.app_handle().clone();
                    let scope=window.label().to_string();
                    tauri::async_runtime::spawn_blocking(move || {
                        let _ = screen::cancel_selection_for(app,&scope);
                    });
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("No se pudo iniciar Whispera Preview")
        .run(|_app, event| match event {
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Ready if std::env::var("GITHUB_ACTIONS").as_deref()==Ok("true")
                && std::env::var("WHISPERA_CI_SMOKE").as_deref()==Ok("1")
                && std::env::args().any(|arg|arg=="--ci-smoke") => {
                let app=app.clone();
                std::thread::spawn(move||{
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    println!("WHISPERA_CI_READY");
                    app.exit(0);
                });
            }
            tauri::RunEvent::ExitRequested { code, api, .. } => {
                if lifecycle::prevent_implicit_exit(code) {
                    api.prevent_exit();
                    lifecycle::record("Implicit exit prevented; tray app remains active");
                } else { lifecycle::record(&format!("Explicit exit requested: {code:?}")); }
            }
            tauri::RunEvent::Exit => lifecycle::clean_exit(),
            _ => {}
        });
}
