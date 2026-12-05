use crate::{paste, storage::Store};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};
use tauri::{Emitter, Manager};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_global_shortcut::GlobalShortcutExt;
#[cfg(any(target_os = "macos", test))]
#[path = "macos/clipboard.rs"]
pub(crate) mod clipboard;
static GATE: Mutex<()> = Mutex::new(());
static INCOMING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
pub fn enqueue(path: &Path) {
    if let Ok(mut queue) = INCOMING.lock() {
        if !queue.contains(&path.to_path_buf()) {
            queue.push(path.to_path_buf());
        }
        if queue.len() > 64 {
            queue.remove(0);
        }
    }
}
fn image_hash(rgba: &[u8], width: u32, height: u32) -> String {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    rgba.hash(&mut hash);
    width.hash(&mut hash);
    height.hash(&mut hash);
    format!("{:x}", hash.finish())
}

#[derive(Default)]
pub struct Library {
    opening: Mutex<Option<std::time::Instant>>,
    target: Mutex<Option<paste::Target>>,
    sequence: Mutex<Option<u64>>,
    open_requested: std::sync::atomic::AtomicBool,
}
fn clipboard_sequence() -> Option<u64> {
    #[cfg(windows)]
    { clipboard_win::seq_num().map(|n| u64::from(n.get())) }
    #[cfg(target_os = "macos")]
    { clipboard::sequence() }
}
/// A paste in flight needs the clipboard to itself: a second reader holding it open
/// makes the target application's own read fail. Collection resumes afterwards.
static HELD_UNTIL: Mutex<Option<std::time::Instant>> = Mutex::new(None);
pub(crate) fn hold_collection(duration: Duration) {
    if let Ok(mut held) = HELD_UNTIL.lock() {
        *held = Some(std::time::Instant::now() + duration);
    }
}
fn collection_held() -> Option<Duration> {
    let until = (*HELD_UNTIL.lock().ok()?)?;
    until.checked_duration_since(std::time::Instant::now()).filter(|left| !left.is_zero())
}
pub(crate) fn suppress_clipboard(app: &tauri::AppHandle) {
    // Never hold this mutex while dispatching AppKit work to the main thread.
    suppress_clipboard_sequence(app, clipboard_sequence());
}
pub(crate) fn suppress_clipboard_sequence(app: &tauri::AppHandle, value: Option<u64>) {
    if let Ok(mut sequence) = app.state::<Library>().sequence.lock() {
        *sequence = value;
    }
}
pub(crate) fn rows(store: &Store) -> Result<Vec<Value>, String> {
    store.get("library_items")
}
pub(crate) fn settings(store: &Store) -> Result<Value, String> {
    store.get("library_settings")
}
#[tauri::command]
pub fn library_preferences(app: tauri::AppHandle) -> Result<Value, String> {
    let mut config = settings(&app.state::<Store>())?;
    if !config.is_object() { config = json!({}); }
    config["toggleHotkey"] = json!(hotkey(&app));
    Ok(config)
}
pub fn hotkey(app: &tauri::AppHandle) -> String {
    settings(&app.state::<Store>())
        .ok()
        .and_then(|v| v["toggleHotkey"].as_str().map(String::from))
        .unwrap_or_else(|| "Alt+C".into())
}
fn update_settings(app: &tauri::AppHandle, patch: &Value) -> Result<Value, String> {
    validate_preferences(patch)?;
    let store = app.state::<Store>();
    let mut config = settings(&store)?;
    if !config.is_object() {
        config = json!({});
    }
    for (k, v) in patch.as_object().ok_or("Configuracion invalida")? {
        config[k] = v.clone();
    }
    if let Some(enabled) = patch["launchAtLogin"].as_bool() {
        crate::startup::set_enabled(enabled)?;
    }
    if let Some(key) = config["toggleHotkey"].as_str() {
        let parsed = crate::shortcuts::parse(key)?;
        let old = hotkey(app);
        if key != old {
            if app.global_shortcut().is_registered(parsed) {
                return Err("Ese atajo ya esta en uso".into());
            }
            crate::shortcuts::register(app, key)?;
            if let Err(e) = store.put("library_settings", &config) {
                let _ = app.global_shortcut().unregister(parsed);
                return Err(e);
            }
            if let Ok(old) = crate::shortcuts::parse(&old) {
                let _ = app.global_shortcut().unregister(old);
            }
            return Ok(config);
        }
    }
    store.put("library_settings", &config)?;
    Ok(config)
}
fn validate_preferences(patch: &Value) -> Result<(), String> {
    let object=patch.as_object().ok_or("Configuracion invalida")?;
    if let Some(color)=object.get("backgroundColor") {
        if !color.as_str().is_some_and(|value|value.len()==7 && value.starts_with('#') && value.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)) {
            return Err("Color de fondo invalido".into());
        }
    }
    for name in ["captureGlobal","incognito","clearUnpinnedOnRestart","transcribeVideo","videoTranscriptAttachment"] {
        if object.get(name).is_some_and(|v|!v.is_boolean()) { return Err(format!("Opcion invalida: {name}")); }
    }
    for (name,min,max) in [("historyLimit",10,1000),("autoDeleteHours",0,8760)] {
        if let Some(value)=object.get(name) { if !value.as_u64().is_some_and(|v|v>=min && v<=max) { return Err(format!("{name} debe estar entre {min} y {max}")); } }
    }
    Ok(())
}
fn save(store: &Store, items: Vec<Value>) -> Result<Vec<Value>, String> {
    retain_and_save(store, rows(store)?, items, &settings(store)?)
}
fn retain_and_save(store: &Store, previous: Vec<Value>, mut items: Vec<Value>, config: &Value) -> Result<Vec<Value>, String> {
    retain_items(&mut items, config);
    if previous != items { store.put("library_items", &items)?; }
    Ok(items)
}
/// Expiry window in hours (0 keeps everything) and the library entries still alive,
/// serialized so screen retention can tell which capture sessions are in use.
pub(crate) fn screen_retention(store: &Store) -> Result<(i64, Vec<String>), String> {
    let config = settings(store)?;
    let mut items = rows(store)?;
    retain_items(&mut items, &config);
    let hours = config["autoDeleteHours"].as_i64().unwrap_or(48).clamp(0, 8760);
    Ok((hours, items.iter().map(Value::to_string).collect()))
}
fn retain_items(items: &mut Vec<Value>, config: &Value) {
    let limit = config["historyLimit"]
        .as_u64()
        .unwrap_or(250)
        .clamp(10, 1000) as usize;
    let hours = config["autoDeleteHours"]
        .as_i64()
        .unwrap_or(48)
        .clamp(0, 8760);
    let cutoff = chrono::Utc::now().timestamp_millis() - hours * 3_600_000;
    let mut count = 0;
    items.retain(|i| {
        if i["data"]["processing"].is_object() { return true; }
        if i["pinned"].as_bool().unwrap_or(false) {
            return true;
        }
        if hours != 0 && i["capturedAt"].as_i64().unwrap_or(0) < cutoff {
            return false;
        }
        count += 1;
        count <= limit
    });
}
fn add(store: &Store, data: Value) -> Result<(), String> {
    let mut items = rows(store)?;
    if let Some(index) = items.iter().position(|i| {
        i["data"] == data
            || (data["fingerprint"].is_string()
                && i["data"]["fingerprint"] == data["fingerprint"])
    }) {
        // A repeated copy is a new use, not a new identity. Refresh retention and ordering.
        let mut item = items.remove(index);
        item["data"] = data;
        item["capturedAt"] = json!(chrono::Utc::now().timestamp_millis());
        item["hitCount"] = json!(item["hitCount"].as_u64().unwrap_or(0).saturating_add(1));
        items.insert(0, item);
        save(store, items)?;
        return Ok(());
    }
    items.insert(0, json!({"id":uuid::Uuid::new_v4().to_string(),"data":data,"capturedAt":chrono::Utc::now().timestamp_millis(),"hitCount":1,"pinned":false}));
    save(store, items)?;
    Ok(())
}
fn files_data(paths: &[String]) -> Value {
    let entries: Vec<Value> = paths.iter().map(|p| { let path=Path::new(p); json!({"name":path.file_name().unwrap_or_default().to_string_lossy(),"ext":path.extension().unwrap_or_default().to_string_lossy(),"size":fs::metadata(path).map(|m|m.len()).unwrap_or(0),"isImage":false}) }).collect();
    json!({"kind":"files","paths":paths,"entries":entries})
}
pub(crate) fn processing_video(store: &Store, directory: &Path, seconds: f64) -> Result<(), String> {
    let _guard = GATE.lock().map_err(|_| "Biblioteca ocupada")?;
    if settings(store)?["incognito"].as_bool().unwrap_or(false) { return Ok(()); }
    let id = directory.file_name().and_then(|n| n.to_str()).ok_or("Sesion de video invalida")?;
    let mut items = rows(store)?;
    if items.iter().any(|i| i["id"] == id) { return Ok(()); }
    items.insert(0, json!({"id":id,"capturedAt":chrono::Utc::now().timestamp_millis(),"hitCount":1,"pinned":false,
        "data":{"kind":"files","paths":[directory.join("video-pending.mp4").to_string_lossy()],
        "entries":[{"name":"Video de Whispera","ext":"mp4","size":0,"isImage":false}],
        "processing":{"status":"processing","seconds":seconds,"directory":directory.to_string_lossy()}}}));
    save(store, items)?;
    Ok(())
}
pub(crate) fn finish_processing_video(store: &Store, directory: &Path, path: Option<&Path>, error: &str) -> Result<(), String> {
    let _guard = GATE.lock().map_err(|_| "Biblioteca ocupada")?;
    let id = directory.file_name().and_then(|n| n.to_str()).ok_or("Sesion de video invalida")?;
    let mut items = rows(store)?;
    // A deleted or incognito card must not be resurrected by a late worker.
    if let Some(item) = items.iter_mut().find(|i| i["id"] == id && i["data"]["processing"].is_object()) {
        if let Some(path) = path { item["data"] = files_data(&[path.to_string_lossy().into_owned()]); item["capturedAt"] = json!(chrono::Utc::now().timestamp_millis()); }
        else { item["data"]["processing"]["status"] = json!("error"); item["data"]["processing"]["error"] = json!(error); }
        if path.is_some() {
            let data = item["data"].clone();
            let pinned = items.iter().any(|i| i["data"] == data && i["pinned"] == true);
            items.retain(|i| i["id"] == id || i["data"] != data);
            if pinned { if let Some(item) = items.iter_mut().find(|i| i["id"] == id) { item["pinned"] = json!(true); } }
        }
        save(store, items)?;
    }
    Ok(())
}
fn recover_processing_videos(store: &Store) -> Result<(), String> {
    let _guard = GATE.lock().map_err(|_| "Biblioteca ocupada")?;
    let mut items = rows(store)?;
    for item in &mut items {
        if item["data"]["processing"]["status"] == "processing" {
            item["data"]["processing"]["status"] = json!("error");
            item["data"]["processing"]["error"] = json!("El procesamiento se interrumpio al cerrar Whispera. Los originales siguen en la carpeta de recuperacion.");
        }
    }
    save(store, items)?;
    Ok(())
}
pub fn remember_file(store: &Store, path: &Path) -> Result<(), String> {
    let _guard = GATE.lock().map_err(|_| "Biblioteca ocupada")?;
    remember_file_unlocked(store, path)
}
fn remember_file_unlocked(store: &Store, path: &Path) -> Result<(), String> {
    if settings(store)?["incognito"].as_bool().unwrap_or(false) {
        return Ok(());
    }
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"))
    {
        if let Ok(bytes) = fs::read(path) {
            if let Ok(image) = image::load_from_memory(&bytes) {
                let fingerprint =
                    image_hash(image.to_rgba8().as_raw(), image.width(), image.height());
                return add(
                    store,
                    json!({"kind":"image","imageId":path.to_string_lossy(),"fingerprint":fingerprint,"width":image.width(),"height":image.height(),"bytes":bytes.len(),"ext":"png","source":"screenshot"}),
                );
            }
        }
    }
    add(store, files_data(&[path.to_string_lossy().into_owned()]))
}
fn payload(store: &Store) -> Result<Value, String> {
    let items = save(store, rows(store)?)?;
    Ok(
        json!({"items":items,"settings":settings(store)?,"version":env!("CARGO_PKG_VERSION"),"isStoreBuild":false}),
    )
}
fn image_data(app: &tauri::AppHandle, image: tauri::image::Image<'_>) -> Result<Value, String> {
    if image.width() as u64 * image.height() as u64 > 40_000_000 {
        return Err("Imagen demasiado grande".into());
    }
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("library-images");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let rgba = image.rgba();
    let fingerprint = image_hash(rgba, image.width(), image.height());
    let path = dir.join(format!("{fingerprint}.png"));
    let bitmap = image::RgbaImage::from_raw(image.width(), image.height(), rgba.to_vec())
        .ok_or("Imagen no valida")?;
    if !path.exists() {
        bitmap.save(&path).map_err(|e| e.to_string())?;
    }
    Ok(
        json!({"kind":"image","imageId":path.to_string_lossy(),"fingerprint":fingerprint,"width":image.width(),"height":image.height(),"bytes":fs::metadata(&path).map(|m|m.len()).unwrap_or(0),"ext":"png","source":"image"}),
    )
}
#[cfg(windows)]
fn collect(app: &tauri::AppHandle) -> Result<(), String> {
    let state = app.state::<Library>();
    let _guard = GATE.lock().map_err(|_| "Biblioteca ocupada")?;
    let store = app.state::<Store>();
    let sequence = clipboard_sequence();
    if sequence == *state.sequence.lock().map_err(|_| "Biblioteca ocupada")? {
        return Ok(());
    }
    if clipboard_win::register_format("ExcludeClipboardContentFromMonitorProcessing")
        .is_some_and(|format| clipboard_win::is_format_avail(format.get()))
    {
        *state.sequence.lock().map_err(|_| "Biblioteca ocupada")? = sequence;
        return Ok(());
    }
    let paths: Result<Vec<String>, _> =
        clipboard_win::get_clipboard(clipboard_win::formats::FileList);
    if let Ok(paths) = paths {
        let paths: Vec<_> = paths
            .into_iter()
            .filter(|p| Path::new(p).is_file())
            .take(10)
            .collect();
        if !paths.is_empty() {
            add(&store, files_data(&paths))?;
        }
    } else if let Ok(image) = app.clipboard().read_image() {
        add(&store, image_data(app, image)?)?;
    } else if let Ok(text) = app.clipboard().read_text() {
        let secret = text.trim().starts_with("gsk_") || text.trim().starts_with("sk-proj-");
        if !secret && !text.is_empty() && text.len() <= 262144 {
            let is_url = text.starts_with("https://") || text.starts_with("http://");
            add(&store, json!({"kind":"text","text":text,"isUrl":is_url}))?;
        }
    } else {
        // Cut/Copy owners can still hold OpenClipboard during the notification.
        // Do not acknowledge the sequence until its content was readable.
        return Err("El portapapeles todavia esta ocupado".into());
    }
    *state.sequence.lock().map_err(|_| "Biblioteca ocupada")? = sequence;
    Ok(())
}
#[cfg(target_os = "macos")]
fn collect(app: &tauri::AppHandle) -> Result<(), String> {
    let state = app.state::<Library>();
    let previous = *state.sequence.lock().map_err(|_| "Biblioteca ocupada")?;
    // AppKit runs before taking the history gate. A synchronous UI command must
    // never wait for a worker that is itself waiting for the main queue.
    let snapshot = clipboard::snapshot(previous)?;
    let _guard = GATE.lock().map_err(|_| "Biblioteca ocupada")?;
    if !clipboard::snapshot_is_current(previous, *state.sequence.lock().map_err(|_| "Biblioteca ocupada")?, snapshot.sequence) {
        return Ok(());
    }
    let store = app.state::<Store>();
    if !settings(&store)?["incognito"].as_bool().unwrap_or(false) {
        match snapshot.content {
            clipboard::Content::Files(paths) => {
                let paths: Vec<_> = paths.into_iter().filter(|p| Path::new(p).is_file()).take(10).collect();
                if !paths.is_empty() { add(&store, files_data(&paths))?; }
            }
            clipboard::Content::Image(bytes) => {
                let image = tauri::image::Image::from_bytes(&bytes).map_err(|e| e.to_string())?;
                add(&store, image_data(app, image)?)?;
            }
            clipboard::Content::Text(text) => {
                if let Some(data) = clipboard::history_text(&text) { add(&store, data)?; }
            }
            clipboard::Content::Empty => {}
        }
    }
    let mut current = state.sequence.lock().map_err(|_| "Biblioteca ocupada")?;
    if *current == previous { *current = Some(snapshot.sequence); }
    Ok(())
}
fn is_plain_file(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.is_file() && metadata.file_attributes() & 0x400 == 0
    }
    #[cfg(not(windows))]
    { metadata.is_file() && !metadata.file_type().is_symlink() }
}
fn reveal_file(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe").arg(format!("/select,{}", path.display()))
            .spawn().map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("/usr/bin/open").arg("-R").arg(path)
            .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null()).status().map_err(|e| e.to_string())?;
        if !status.success() { return Err("No se pudo mostrar el archivo en Finder".into()); }
    }
    Ok(())
}
pub fn start(app: &tauri::AppHandle) {
    let store = app.state::<Store>();
    if settings(&store).unwrap_or(Value::Null).is_null() {
        let _ = store.put("library_settings", &json!({"captureGlobal":true,"autoDeleteHours":48,"historyLimit":250,"incognito":false,"toggleHotkey":"Alt+C"}));
    }
    let _ = recover_processing_videos(&store);
    if settings(&store)
        .ok()
        .is_some_and(|c| c["clearUnpinnedOnRestart"] == true)
    {
        if let Ok(_guard) = GATE.lock() {
            if let Ok(mut items) = rows(&store) {
                items.retain(|i| i["pinned"] == true || i["data"]["processing"].is_object());
                let _ = save(&store, items);
            }
        }
    }
    #[cfg(windows)]
    let clipboard_events=app.get_webview_window("main").map(|w|crate::clipboard_events::subscribe(&w));
    #[cfg(windows)]
    watch_edge(app.clone());
    let app = app.clone();
    std::thread::spawn(move || {
        let mut maintenance=std::time::Instant::now()-Duration::from_secs(3600);
        loop {
            #[cfg(windows)]
            if let Some(events)=&clipboard_events {
                // WM_CLIPBOARDUPDATE wakes us immediately on clipboard changes; a 5 s fallback
                // still drains incoming files and runs hourly maintenance without hammering SQLite.
                let _=events.recv_timeout(Duration::from_secs(5));
            } else {
                std::thread::sleep(Duration::from_millis(750));
            }
            #[cfg(not(windows))]
            std::thread::sleep(Duration::from_millis(750));
            if maintenance.elapsed()>=Duration::from_secs(3600) {
                maintenance=std::time::Instant::now();
                if let Ok(_guard) = GATE.lock() {
                    let store = app.state::<Store>();
                    if let Ok(items) = rows(&store).and_then(|items| save(&store, items)) {
                        if let Ok(root) = app.path().app_data_dir() {
                            let directory = root.join("library-images");
                            let used: Vec<_> =
                                items.iter().flat_map(|i| paths(&i["data"])).collect();
                            if let Ok(entries) = fs::read_dir(directory) {
                                for entry in entries.flatten() {
                                    let path = entry.path();
                                    if path.extension().is_some_and(|e| e == "png")
                                        && !used.contains(&path)
                                        && fs::symlink_metadata(&path).is_ok_and(|m| is_plain_file(&m))
                                    {
                                        let _ = fs::remove_file(path);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let config = settings(&app.state::<Store>()).unwrap_or(Value::Null);
            let pending = INCOMING
                .lock()
                .map(|mut q| std::mem::take(&mut *q))
                .unwrap_or_default();
            if !pending.is_empty() && !config["incognito"].as_bool().unwrap_or(false) {
                if let Ok(_guard) = GATE.lock() {
                    let store = app.state::<Store>();
                    for path in pending {
                        if path.is_file() {
                            let _ = remember_file_unlocked(&store, &path);
                        }
                    }
                }
                let _ = app.emit("library-changed", ());
            }
            if config["captureGlobal"].as_bool().unwrap_or(false)
                && !config["incognito"].as_bool().unwrap_or(false)
            {
                while let Some(left) = collection_held() {
                    std::thread::sleep(left.min(Duration::from_millis(50)));
                }
                for attempt in 0..4 {
                    if collect(&app).is_ok(){break;}
                    std::thread::sleep(Duration::from_millis(15*(attempt+1)));
                }
            }
        }
    });
}
fn state_snapshot(store: &Store, revision: Option<&str>, startup: bool) -> Result<Value, String> {
        let mut items = rows(store)?;
        let config = settings(store)?;
        let previous_len = items.len();
        retain_items(&mut items, &config);
        // Retention only removes entries; unchanged length means identical content.
        if items.len() != previous_len { store.put("library_items", &items)?; }
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        serde_json::to_string(&(&items, &config, startup))
            .map_err(|e| e.to_string())?
            .hash(&mut hash);
        let current = format!("{:x}", hash.finish());
        if revision == Some(&current) {
            return Ok(json!({"unchanged":true}));
        }
        let mut result = json!({"items":items,"settings":config,"version":env!("CARGO_PKG_VERSION"),"isStoreBuild":false});
        result["revision"] = json!(current);
        Ok(result)
}
#[tauri::command]
pub async fn library_state(
    app: tauri::AppHandle,
    revision: Option<String>,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = GATE.lock().map_err(|_| "Biblioteca ocupada")?;
        let store = app.state::<Store>();
        let startup=crate::startup::cached_enabled()?;
        let mut result = state_snapshot(&store, revision.as_deref(), startup)?;
        if result["unchanged"] == true { return Ok(result); }
        for item in result["items"].as_array().into_iter().flatten() {
            for path in paths(&item["data"]) {
                if path.is_file() {
                    let _ = app.asset_protocol_scope().allow_file(path);
                }
            }
        }
        if !result["settings"].is_object() {
            result["settings"] = json!({});
        }
        result["settings"]["launchAtLogin"] =
            json!(startup);
        Ok(result)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn library_collect(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || collect(&app))
        .await
        .map_err(|e| e.to_string())?
}
pub(crate) fn paths(data: &Value) -> Vec<PathBuf> {
    if data["kind"] == "image" {
        data["imageId"]
            .as_str()
            .map(PathBuf::from)
            .into_iter()
            .collect()
    } else if data["kind"] == "image-collection" {
        data["images"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|i| i["imageId"].as_str().map(PathBuf::from))
            .collect()
    } else {
        data["paths"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|i| i.as_str().map(PathBuf::from))
            .collect()
    }
}
fn selected(data: &Value, request: &Value) -> Result<Value, String> {
    if let Some(image_id) = request["imageId"].as_str() {
        let mut image = data["images"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|i| i["imageId"].as_str() == Some(image_id))
            .cloned()
            .ok_or("Imagen inexistente")?;
        image["kind"] = json!("image");
        return Ok(image);
    }
    if let Some(requested) = request["paths"].as_array() {
        let allowed = paths(data);
        let selected: Vec<String> = requested
            .iter()
            .filter_map(|p| p.as_str())
            .filter(|p| allowed.contains(&PathBuf::from(p)))
            .map(String::from)
            .collect();
        if selected.is_empty() {
            return Err("Archivo inexistente".into());
        }
        return Ok(files_data(&selected));
    }
    Ok(data.clone())
}
fn detach(data: &mut Value, request: &Value) -> Result<Value, String> {
    let extracted = selected(data, request)?;
    if data["kind"] == "image-collection" {
        let id = extracted["imageId"]
            .as_str()
            .ok_or("Selecciona una imagen")?;
        let images = data["images"].as_array_mut().ok_or("Grupo invalido")?;
        images.retain(|image| image["imageId"].as_str() != Some(id));
        if images.len() == 1 {
            let mut remaining = images[0].clone();
            remaining["kind"] = json!("image");
            *data = remaining;
        }
    } else if data["kind"] == "files" {
        let selected = paths(&extracted);
        let remaining: Vec<_> = paths(data)
            .into_iter()
            .filter(|p| !selected.contains(p))
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        *data = files_data(&remaining);
    } else {
        return Err("No es un grupo".into());
    }
    Ok(extracted)
}
#[tauri::command]
pub async fn library_action(
    app: tauri::AppHandle,
    action: String,
    id: Option<String>,
    value: Value,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move||{
    let state=app.state::<Library>();let _guard=GATE.lock().map_err(|_|"Biblioteca ocupada")?;let store=app.state::<Store>();let mut items=rows(&store)?;
    if action=="settings" { return update_settings(&app,&value); }
    let index=id.as_ref().and_then(|id|items.iter().position(|i|i["id"].as_str()==Some(id)));
    if index.is_some_and(|i| items[i]["data"]["processing"].is_object()) {
        match action.as_str() {
            "reveal" => {
                let i=index.unwrap(); let path=items[i]["data"]["processing"]["directory"].as_str().ok_or("Carpeta no disponible")?;
                crate::platform::reveal_path(Path::new(path))?; return Ok(json!(true));
            },
            "pin" | "delete" | "clear" | "settings" => {},
            _ => return Err("El video todavia se esta preparando. Los originales estan conservados.".into()),
        }
    }
    match action.as_str(){
      "pin"=>{let i=index.ok_or("Elemento inexistente")?;items[i]["pinned"]=json!(value.as_bool().unwrap_or(false));},
      "delete"=>{if let Some(i)=index{items.remove(i);}},
      "clear"=>items.retain(|i|i["pinned"].as_bool().unwrap_or(false)),
      "merge"=>{let source=index.ok_or("Elemento inexistente")?;let target=items.iter().position(|i|i["id"]==value).ok_or("Destino inexistente")?;if source==target{return Err("Selecciona otro elemento".into());}let a=items[source]["data"].clone();let b=items[target]["data"].clone();if a["kind"]=="files"&&b["kind"]=="files"{let mut ps=b["paths"].as_array().cloned().unwrap_or_default();ps.extend(a["paths"].as_array().cloned().unwrap_or_default());if ps.len()>10{return Err("Maximo 10 archivos".into());}let ps:Vec<_>=ps.iter().filter_map(|p|p.as_str().map(String::from)).collect();items[target]["data"]=files_data(&ps);}else{let imgs=|d:&Value|->Vec<Value>{if d["kind"]=="image"{vec![d.clone()]}else if d["kind"]=="image-collection"{d["images"].as_array().cloned().unwrap_or_default()}else{vec![]}};let mut images=imgs(&b);let more=imgs(&a);if images.is_empty()||more.is_empty(){return Err("Tipos incompatibles".into());}images.extend(more);if images.len()>10{return Err("Maximo 10 imagenes".into());}items[target]["data"]=json!({"kind":"image-collection","images":images});}items.remove(source);},
      "split"|"remove-part"=>{let i=index.ok_or("Elemento inexistente")?;let part=detach(&mut items[i]["data"],&value)?;if paths(&items[i]["data"]).is_empty(){items.remove(i);}if action=="split"{items.insert(0,json!({"id":uuid::Uuid::new_v4().to_string(),"data":part,"capturedAt":chrono::Utc::now().timestamp_millis(),"hitCount":1,"pinned":false}));}},
      "reveal"=>{let i=index.ok_or("Elemento inexistente")?;let data=selected(&items[i]["data"],&value)?;let path=paths(&data).into_iter().next().filter(|p|p.is_file()).ok_or("Archivo inexistente")?;reveal_file(&path)?;return Ok(json!(true));},
      "copy-path"=>{
        let i=index.ok_or("Elemento inexistente")?;
        let data=selected(&items[i]["data"],&value)?;
        let p=paths(&data);if p.is_empty(){return Err("Los archivos ya no existen".into());}
        crate::video_transcript::copy_paths(&app,&p)?;
        return Ok(json!(true));
      },
      "copy"|"paste"=>{let i=index.ok_or("Elemento inexistente")?;let data=selected(&items[i]["data"],&value)?;if data["kind"]=="text"{app.clipboard().write_text(data["text"].as_str().unwrap_or("")).map_err(|e|e.to_string())?;}else if data["kind"]=="image"{let path=paths(&data).into_iter().next().ok_or("Imagen inexistente")?;let bytes=fs::read(path).map_err(|e|e.to_string())?;let image=tauri::image::Image::from_bytes(&bytes).map_err(|e|e.to_string())?;app.clipboard().write_image(&image).map_err(|e|e.to_string())?;}else{let p=paths(&data);if p.is_empty(){return Err("Los archivos ya no existen".into());}
        let path_only=p.iter().any(|path|path.extension().and_then(|ext|ext.to_str()).is_some_and(|ext|ext.eq_ignore_ascii_case("mp4"))) && state.target.lock().map_err(|_|"Destino ocupado")?.is_some_and(paste::prefers_video_path);
        if path_only {crate::video_transcript::copy_paths(&app,&p)?;}else{crate::video_transcript::copy_files(&app,&p)?;}}
        if data["kind"]=="text"||data["kind"]=="image"{suppress_clipboard(&app);}
        if action=="paste"{hide(&app)?;let target=state.target.lock().map_err(|_|"Destino ocupado")?.ok_or("No hay destino. Contenido copiado para pegar manualmente")?;paste::restore_and_paste(target)?;}return Ok(json!(true));},
      "add"=>{let p:Vec<String>=value.as_array().ok_or("Archivos invalidos")?.iter().filter_map(|p|p.as_str().map(String::from)).filter(|p|Path::new(p).is_file()).take(10).collect();if !p.is_empty(){add(&store,files_data(&p))?;}return payload(&store);},
      _=>return Err("Accion no disponible todavia".into())
    }save(&store,items)?;payload(&store)
}).await.map_err(|e|e.to_string())?
}
#[tauri::command]
pub async fn library_prepare_drag(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    id: String,
    request: Value,
) -> Result<(), String> {
    if window.label() != "library" && !window.label().starts_with("media-") {
        return Err("Arrastre solo desde Biblioteca".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let data = rows(&app.state::<Store>())?.into_iter()
            .find(|i| i["id"] == id).ok_or("Elemento inexistente")?;
        let files = paths(&selected(&data["data"], &request)?);
        if files.is_empty() || files.iter().any(|p| !p.is_file()) {
            return Err("El archivo ya no existe".into());
        }
        // Export before the drag gesture; large videos must not consume its duration.
        let (shared, _) = crate::video_transcript::package(&app.state::<Store>(), &files)?;
        crate::video_transcript::share_files(&app, &shared)?;
        let _ = crate::library_media::info(&app, &files[0]);
        Ok(())
    }).await.map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn library_drag(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    id: String,
    request: Value,
) -> Result<(), String> {
    if window.label() != "library" && !window.label().starts_with("media-") {
        return Err("Arrastre solo desde Biblioteca".into());
    }
    let permit = crate::native_drag::reserve()?;
    if !crate::native_drag::button_down() {
        return Err("El arrastre termino antes de empezar. Mantene pulsado el boton del mouse y volve a arrastrar.".into());
    }
    #[cfg(windows)]
    crate::native_drag::release_source_capture(&window)?;
    #[cfg(windows)]
    let source = window.hwnd().map_err(|e| e.to_string())?.0 as usize as i64;
    #[cfg(target_os = "macos")]
    let source = window;
    tauri::async_runtime::spawn_blocking(move || {
    let data = rows(&app.state::<Store>())?
        .into_iter()
        .find(|i| i["id"] == id)
        .ok_or("Elemento inexistente")?;
    let files = paths(&selected(&data["data"], &request)?);
    if files.is_empty() || files.iter().any(|p| !p.is_file()) {
        return Err("El archivo ya no existe".into());
    }
    let preview = crate::library_media::drag_image(&app, &files[0])
        .unwrap_or_else(|_| include_bytes!("../icons/wave/32x32.png").to_vec());
    let (files, _) = crate::video_transcript::package(&app.state::<Store>(), &files)?;
    let files = crate::video_transcript::share_files(&app, &files)?;
    let files: Vec<PathBuf> = files.into_iter().map(PathBuf::from).collect();
    crate::native_drag::run(source, files, preview, permit)
    }).await.map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn library_pick(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri_plugin_dialog::DialogExt;
        let picked = app.dialog().file().blocking_pick_files();
        if let Some(picked) = picked {
            let store = app.state::<Store>();
            let _guard = GATE.lock().map_err(|_| "Biblioteca ocupada")?;
            for path in picked.into_iter().take(10) {
                if let Ok(path) = path.into_path() {
                    remember_file_unlocked(&store, &path)?;
                }
            }
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapshot_reuses_reads_preserves_retention_and_revision() {
        let store = Store::open(Path::new(":memory:")).unwrap();
        store.put("library_settings", &json!({"historyLimit":10,"autoDeleteHours":1})).unwrap();
        let now = chrono::Utc::now().timestamp_millis();
        let mut items: Vec<Value> = (0..20).map(|i| json!({"id":i,"capturedAt":now,"data":{"kind":"text","text":"reference"}})).collect();
        items.insert(0, json!({"id":"expired","capturedAt":0}));
        items.push(json!({"id":"pinned","capturedAt":0,"pinned":true}));
        items.push(json!({"id":"processing","capturedAt":0,"data":{"processing":{}}}));
        store.put("library_items", &items).unwrap();
        let expected = payload(&store).unwrap();
        store.put("library_items", &items).unwrap();
        let actual = state_snapshot(&store, None, false).unwrap();
        assert_eq!(actual["items"], expected["items"]);
        assert_eq!(actual["settings"], expected["settings"]);
        assert_eq!(rows(&store).unwrap(), actual["items"].as_array().unwrap().clone());
        assert_eq!(actual["items"].as_array().unwrap().len(),12);
        assert_eq!(state_snapshot(&store, actual["revision"].as_str(), false).unwrap(), json!({"unchanged":true}));
        assert_ne!(state_snapshot(&store, actual["revision"].as_str(), true).unwrap(), json!({"unchanged":true}));
    }

    #[test]
    fn snapshot_synthetic_comparison() {
        use std::{hash::{Hash,Hasher},time::Instant};
        for count in [0,250,1000] {
            let store = Store::open(Path::new(":memory:")).unwrap();
            store.put("library_settings", &json!({"historyLimit":1000,"autoDeleteHours":0})).unwrap();
            let items: Vec<Value> = (0..count).map(|i| json!({"id":i,"capturedAt":0,"data":{"kind":"text","text":"synthetic reference ".repeat(20)}})).collect();
            store.put("library_items", &items).unwrap();
            let old = |revision: Option<&str>| {
                let items=save(&store,rows(&store).unwrap()).unwrap();
                let mut hash=std::collections::hash_map::DefaultHasher::new();
                serde_json::to_string(&(items,settings(&store).unwrap(),false)).unwrap().hash(&mut hash);
                let current=format!("{:x}",hash.finish());
                if revision==Some(&current) {return json!({"unchanged":true});}
                let mut value=payload(&store).unwrap();value["revision"]=json!(current);value
            };
            let expected=old(None);assert_eq!(expected,state_snapshot(&store,None,false).unwrap());
            for revision in [None,expected["revision"].as_str()] {
                assert_eq!(old(revision),state_snapshot(&store,revision,false).unwrap());
                let mut before=vec![];let mut after=vec![];
                for iteration in 0..21 {
                    let mut measure_old=||{let at=Instant::now();std::hint::black_box(old(revision));before.push(at.elapsed());};
                    let mut measure_new=||{let at=Instant::now();std::hint::black_box(state_snapshot(&store,revision,false).unwrap());after.push(at.elapsed());};
                    if iteration%2==0 {measure_old();measure_new();} else {measure_new();measure_old();}
                }
                before.sort();after.sort();
                println!("library snapshot items={count} unchanged={} baseline={:?} candidate={:?}; static SELECT counts changed 8->2, unchanged 4->2",revision.is_some(),before[10],after[10]);
            }
        }
    }
    #[test]
    fn video_processing_survives_retention_and_keeps_identity_when_ready() {
        let store = Store::open(Path::new(":memory:")).unwrap();
        let directory = Path::new("screen-recordings/test-session");
        processing_video(&store, directory, 2400.).unwrap();
        processing_video(&store, directory, 2400.).unwrap();
        let mut items = rows(&store).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["data"]["processing"]["seconds"], 2400.);
        items[0]["capturedAt"] = json!(0);
        store.put("library_items", &items).unwrap();
        assert_eq!(save(&store, items).unwrap().len(), 1);
        let path = Path::new("ready.mp4");
        add(&store, files_data(&["ready.mp4".into()])).unwrap();
        finish_processing_video(&store, directory, Some(path), "").unwrap();
        let items = rows(&store).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["id"], "test-session");
        assert!(items[0]["data"]["processing"].is_null());
        assert_eq!(items[0]["data"]["paths"][0], "ready.mp4");
    }
    #[test]
    fn interrupted_processing_remains_visible_and_deleted_cards_stay_deleted() {
        let store = Store::open(Path::new(":memory:")).unwrap();
        let directory = Path::new("screen-recordings/interrupted");
        processing_video(&store, directory, 1800.).unwrap();
        recover_processing_videos(&store).unwrap();
        assert_eq!(rows(&store).unwrap()[0]["data"]["processing"]["status"], "error");
        store.put("library_items", &Vec::<Value>::new()).unwrap();
        finish_processing_video(&store, directory, None, "failure").unwrap();
        assert!(rows(&store).unwrap().is_empty());
        store.put("library_settings", &json!({"incognito":true})).unwrap();
        processing_video(&store, directory, 1800.).unwrap();
        assert!(rows(&store).unwrap().is_empty());
    }
    #[test]
    fn main_library_preferences_reject_invalid_limits_and_flags() {
        assert!(validate_preferences(&json!({"captureGlobal":true,"historyLimit":250,"autoDeleteHours":0})).is_ok());
        for value in [json!({"historyLimit":0}),json!({"historyLimit":1001}),json!({"autoDeleteHours":-1}),json!({"transcribeVideo":"yes"}),json!({"backgroundColor":"red"}),json!({"backgroundColor":"#abcd"}),json!({"backgroundColor":null})] { assert!(validate_preferences(&value).is_err()); }
        assert!(validate_preferences(&json!({"backgroundColor":"#9024DC"})).is_ok());
    }
    #[test]
    fn identical_capture_keeps_id_and_pin_but_updates_the_real_file() {
        let s = Store::open(Path::new(":memory:")).unwrap();
        add(
            &s,
            json!({"kind":"image","imageId":"clipboard.png","fingerprint":"same"}),
        )
        .unwrap();
        let mut items = rows(&s).unwrap();
        let id = items[0]["id"].clone();
        items[0]["pinned"] = json!(true);
        s.put("library_items", &items).unwrap();
        add(
            &s,
            json!({"kind":"image","imageId":"capture.png","fingerprint":"same"}),
        )
        .unwrap();
        let items = rows(&s).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["id"], id);
        assert_eq!(items[0]["pinned"], true);
        assert_eq!(items[0]["data"]["imageId"], "capture.png");
    }
    #[test]
    fn retention_preserves_pins_and_limits_recent() {
        let s = Store::open(Path::new(":memory:")).unwrap();
        s.put(
            "library_settings",
            &json!({"historyLimit":10,"autoDeleteHours":1}),
        )
        .unwrap();
        let mut items = vec![json!({"id":"pin","pinned":true,"capturedAt":0})];
        for n in 0..25 {
            items.push(json!({"id":n,"capturedAt":chrono::Utc::now().timestamp_millis()}));
        }
        assert_eq!(save(&s, items).unwrap().len(), 11);
    }
    #[test]
    fn repeated_text_is_deduplicated() {
        let s = Store::open(Path::new(":memory:")).unwrap();
        let data = json!({"kind":"text","text":"test","isUrl":false});
        add(&s, data.clone()).unwrap();
        add(&s, data).unwrap();
        assert_eq!(rows(&s).unwrap().len(), 1);
        assert_eq!(rows(&s).unwrap()[0]["hitCount"], 2);
    }
    #[test]
    fn repeated_copy_refreshes_expired_item_and_moves_it_first() {
        let s = Store::open(Path::new(":memory:")).unwrap();
        let data = json!({"kind":"text","text":"again"});
        s.put("library_items", &vec![
            json!({"id":"other","pinned":true,"capturedAt":1}),
            json!({"id":"reused","data":data,"capturedAt":1,"hitCount":3}),
        ]).unwrap();
        add(&s, data).unwrap();
        let items = rows(&s).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["id"], "reused");
        assert_eq!(items[0]["hitCount"], 4);
        assert!(items[0]["capturedAt"].as_i64().unwrap() > 1);
    }
    #[test]
    fn expired_rows_do_not_consume_history_capacity() {
        let s = Store::open(Path::new(":memory:")).unwrap();
        s.put("library_settings", &json!({"historyLimit":10,"autoDeleteHours":1})).unwrap();
        let mut items: Vec<_> = (0..10).map(|n| json!({"id":n,"capturedAt":1})).collect();
        items.push(json!({"id":"recent","capturedAt":chrono::Utc::now().timestamp_millis()}));
        let saved = save(&s, items).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0]["id"], "recent");
    }
    #[test]
    fn groups_normalize_after_detaching_and_reject_foreign_paths() {
        let mut images =
            json!({"kind":"image-collection","images":[{"imageId":"a.png"},{"imageId":"b.png"}]});
        assert_eq!(
            detach(&mut images, &json!({"imageId":"a.png"})).unwrap()["kind"],
            "image"
        );
        assert_eq!(images["kind"], "image");
        assert_eq!(images["imageId"], "b.png");
        let mut files = files_data(&["a.mp4".into(), "b.pdf".into()]);
        assert!(selected(&files, &json!({"paths":["not-in-history.txt"]})).is_err());
        detach(&mut files, &json!({"paths":["a.mp4"]})).unwrap();
        assert_eq!(paths(&files), vec![PathBuf::from("b.pdf")]);
        assert_eq!(files["entries"].as_array().unwrap().len(), 1);
    }
    #[test]
    fn incognito_does_not_add_capture_items() {
        let s = Store::open(Path::new(":memory:")).unwrap();
        s.put("library_settings", &json!({"incognito":true}))
            .unwrap();
        remember_file(&s, Path::new("fixture.mp4")).unwrap();
        assert!(rows(&s).unwrap().is_empty());
    }
    #[test]
    fn expiration_can_be_disabled_and_expired_unpinned_items_are_removed() {
        let s = Store::open(Path::new(":memory:")).unwrap();
        let old = json!({"id":"old","capturedAt":1});
        assert!(save(&s, vec![old.clone()]).unwrap().is_empty());
        s.put("library_settings", &json!({"autoDeleteHours":0}))
            .unwrap();
        assert_eq!(save(&s, vec![old]).unwrap().len(), 1);
    }
}
#[tauri::command]
pub async fn library_toggle(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || toggle(app))
        .await
        .map_err(|e| e.to_string())?
}
pub(crate) fn hide(app: &tauri::AppHandle) -> Result<(), String> {
    app.state::<Library>().open_requested.store(false, std::sync::atomic::Ordering::SeqCst);
    if let Some(window) = app.get_webview_window("library") {
        // A transparent webview must stop intercepting clicks before hiding.
        let _ = window.emit("library-close", ());
        let input = window.set_ignore_cursor_events(true);
        let hidden = window.hide();
        crate::set_webview_memory_low(&window, true, false);
        input.and(hidden).map_err(|e| e.to_string())?;
    }
    Ok(())
}
fn toggle(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("library") {
        if w.is_visible().map_err(|e| e.to_string())? {
            return hide(&app);
        }
        *app.state::<Library>().opening.lock().map_err(|_|"Biblioteca ocupada")? = Some(std::time::Instant::now());
        *app.state::<Library>()
            .target
            .lock()
            .map_err(|_| "Destino ocupado")? = paste::capture();
        app.state::<Library>().open_requested.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = w.emit("library-open", ());
        // If the panel page is stuck (suspended renderer, lost event), reload it;
        // a fresh page opens itself once hydrated while the request is pending.
        let watch = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(2));
            let Some(w) = watch.get_webview_window("library") else { return; };
            if watch.state::<Library>().open_requested.load(std::sync::atomic::Ordering::SeqCst)
                && !w.is_visible().unwrap_or(true)
            {
                let _ = watch.state::<Store>().event("Portapapeles sin respuesta: recargando el panel");
                if let Ok(url) = w.url() { let _ = w.navigate(url); }
            }
        });
        return Ok(()); // The frontend commits its hit region before showing.
    }
    *app.state::<Library>().opening.lock().map_err(|_|"Biblioteca ocupada")? = Some(std::time::Instant::now());
    *app.state::<Library>()
        .target
        .lock()
        .map_err(|_| "Destino ocupado")? = paste::capture();
    let w = tauri::WebviewWindowBuilder::new(
        &app,
        "library",
        tauri::WebviewUrl::App("library/browser-preview.html".into()),
    )
    .title("Whispera - Biblioteca")
    .inner_size(740., 720.)
    .decorations(false)
    .shadow(false)
    .transparent(true)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    .focused(false)
    .visible(false)
    .build()
    .map_err(|e| e.to_string())?;
    crate::floating_window::apply(&w)?;
    w.set_ignore_cursor_events(true).map_err(|e| e.to_string())?;
    app.state::<Library>().open_requested.store(true, std::sync::atomic::Ordering::SeqCst);
    if let Some(m) = w.current_monitor().map_err(|e| e.to_string())? {
        let work = m.work_area();
        let scale = m.scale_factor();
        let _ = w.set_size(tauri::LogicalSize::new(
            work.size.width as f64 / scale,
            work.size.height as f64 / scale,
        ));
        let _ = w.set_position(tauri::PhysicalPosition::new(
            work.position.x,
            work.position.y,
        ));
    }
    Ok(())
}
#[tauri::command]
pub fn library_window(app: tauri::AppHandle, window: tauri::WebviewWindow, operation: String) -> Result<(), String> {
    if window.label() != "library" {
        return Err("Ventana invalida".into());
    }
    match operation.as_str() {
        "show" => {
            if !app.state::<Library>().open_requested.load(std::sync::atomic::Ordering::SeqCst) {
                return Err("El panel ya se cerro".into());
            }
            crate::set_webview_memory_low(&window, false, false);
            window.show().map_err(|e| e.to_string())?;
            window.set_ignore_cursor_events(false).map_err(|e| e.to_string())?;
            if !app.state::<Library>().open_requested.load(std::sync::atomic::Ordering::SeqCst) {
                return hide(&app);
            }
            if let Ok(mut started) = app.state::<Library>().opening.lock() {
                if let Some(started) = started.take() { let _=app.state::<Store>().event(&format!("Portapapeles visible en {} ms desde solicitud",started.elapsed().as_millis())); }
            }
            Ok(())
        },
        "hide" => {
            app.state::<Library>().open_requested.store(false, std::sync::atomic::Ordering::SeqCst);
            let input = window.set_ignore_cursor_events(true);
            let hidden = window.hide();
            crate::set_webview_memory_low(&window, true, false);
            input.and(hidden)
        },
        "focus" => window.set_focus(),
        _ => return Err("Accion invalida".into()),
    }
    .map_err(|e| e.to_string())
}
#[tauri::command]
pub fn library_cursor(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
) -> Result<Value, String> {
    if window.label() != "library" {
        return Err("Ventana invalida".into());
    }
    let origin = window.outer_position().map_err(|e| e.to_string())?;
    let size = window.inner_size().map_err(|e| e.to_string())?;
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let cursor = {
        let mut point = windows::Win32::Foundation::POINT::default();
        unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut point).map_err(|e| e.to_string())?; }
        tauri::PhysicalPosition::new(point.x as f64, point.y as f64)
    };
    #[cfg(target_os = "macos")]
    let cursor = window.cursor_position().map_err(|e| e.to_string())?;
    #[allow(unused_mut)]
    let mut value = json!({"x":(cursor.x-origin.x as f64)/scale,"y":(cursor.y-origin.y as f64)/scale,"displayWidth":size.width as f64/scale,"displayHeight":size.height as f64/scale,"stickPosition":settings(&app.state::<Store>())?["stickPosition"]});
    #[cfg(windows)]
    pointer_buttons(&mut value);
    Ok(value)
}
// The open panel stays until a click outside it. "clicked" (the low bit) also
// reports a click that started and ended between two polls.
#[cfg(windows)]
fn pointer_buttons(value: &mut Value) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    let states = [VK_LBUTTON, VK_RBUTTON].map(|key| unsafe { GetAsyncKeyState(i32::from(key.0)) } as u16);
    value["down"] = json!(states.iter().any(|state| state & 0x8000 != 0));
    value["clicked"] = json!(states.iter().any(|state| state & 0x0001 != 0));
}
/// Where the closed shelf waits for the pointer, in physical pixels.
#[cfg(windows)]
struct Edge { x: i32, y: i32, width: i32, height: i32, scale: f64, stick: String }
#[cfg(windows)]
impl Edge {
    fn read(app: &tauri::AppHandle, window: &tauri::WebviewWindow) -> Option<Self> {
        let config = settings(&app.state::<Store>()).ok()?;
        if !config["hoverActivation"].as_bool().unwrap_or(false) { return None; }
        let (origin, size) = (window.outer_position().ok()?, window.inner_size().ok()?);
        Some(Self { x: origin.x, y: origin.y, width: size.width as i32, height: size.height as i32,
            scale: window.scale_factor().ok()?, stick: config["stickPosition"].as_str().unwrap_or("left").to_owned() })
    }
    /// Trigger band along the configured monitor edge (narrow enough not to misfire on sidebars).
    fn near(&self, x: i32, y: i32) -> bool {
        let band = (28. * self.scale) as i32;
        let inside = x >= self.x - band && x <= self.x + self.width + band && y >= self.y - band && y <= self.y + self.height + band;
        inside && match self.stick.as_str() {
            "right" => x >= self.x + self.width - band,
            "top" => y <= self.y + band,
            _ => x <= self.x + band,
        }
    }
}
/// Watches for the pointer reaching the edge that opens the shelf on hover. The
/// shelf's page used to ask for the pointer ten times a second for as long as
/// Whispera ran; now nothing reaches the webview until the pointer is at that edge.
/// Once open, the page tracks the pointer itself.
#[cfg(windows)]
fn watch_edge(app: tauri::AppHandle) {
    let _ = std::thread::Builder::new().name("whispera-library-edge".into()).spawn(move || {
        let mut edge: Option<Edge> = None;
        let mut read = std::time::Instant::now() - Duration::from_secs(60);
        let mut was_near = false;
        let mut requested_at: Option<std::time::Instant> = None;
        loop {
            // When hover-to-open is off, wake only once a second instead of ten times.
            let delay = if edge.is_some() { 100 } else { 1000 };
            std::thread::sleep(Duration::from_millis(delay));
            let Some(window) = app.get_webview_window("library") else { continue; };
            if app.state::<Library>().open_requested.load(std::sync::atomic::Ordering::SeqCst) {
                if window.is_visible().unwrap_or(false) {
                    requested_at = None;
                    was_near = false;
                    continue;
                }
                // If hover grazed the edge and the panel did not open within 1.2s, clear the flag.
                if requested_at.is_some_and(|at| at.elapsed() > Duration::from_millis(1200)) {
                    app.state::<Library>().open_requested.store(false, std::sync::atomic::Ordering::SeqCst);
                    requested_at = None;
                } else {
                    was_near = false;
                    continue;
                }
            }
            // Settings and monitors rarely change; the pointer is all that is read each time.
            if read.elapsed() >= Duration::from_secs(2) {
                edge = Edge::read(&app, &window);
                read = std::time::Instant::now();
            }
            let Some(edge) = &edge else { was_near = false; continue; };
            let mut point = windows::Win32::Foundation::POINT::default();
            if unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut point) }.is_err() { continue; }
            let near = edge.near(point.x, point.y);
            // One more report after leaving lets the page cancel its pending open.
            if near || was_near {
                if near {
                    app.state::<Library>().open_requested.store(true, std::sync::atomic::Ordering::SeqCst);
                    requested_at = Some(std::time::Instant::now());
                }
                let mut value = json!({"x":(point.x-edge.x) as f64/edge.scale,"y":(point.y-edge.y) as f64/edge.scale,
                    "displayWidth":edge.width as f64/edge.scale,"displayHeight":edge.height as f64/edge.scale,"stickPosition":edge.stick});
                pointer_buttons(&mut value);
                let _ = app.emit_to("library", "library-cursor", value);
            }
            was_near = near;
        }
    });
}
