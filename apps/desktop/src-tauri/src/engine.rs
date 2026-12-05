use crate::{
    audio::{self, Recorder, RecordingState},
    groq,
    storage::{Rule, Settings, Store},
    system_audio,
};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tauri::{Manager, State};
use tauri_plugin_clipboard_manager::ClipboardExt;

pub struct Engine {
    pub recorder: Recorder,
    pub gate: Arc<Mutex<()>>,
    pub processing: AtomicBool,
    pub mute_journal: PathBuf,
    pub paste_target: Mutex<Option<crate::paste::Target>>,
    pub live: Mutex<std::collections::HashMap<String, crate::incremental::Live>>,
}
impl Engine {
    pub fn new(root: PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        let mute_journal = root.join("sound-restore.json");
        let recorder = Recorder::new(root.join("recordings"))?;
        if let Err(e) = system_audio::restore(&mute_journal) {
            recorder.change(|s| s.error = e);
        }
        let gate = Arc::new(Mutex::new(()));
        let weak_gate = Arc::downgrade(&gate);
        let view = Arc::downgrade(&recorder.state);
        let journal = mute_journal.clone();
        std::thread::Builder::new()
            .name("whispera-sound-recovery".into())
            .spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_secs(2));
                let (Some(gate), Some(view)) = (weak_gate.upgrade(), view.upgrade()) else {
                    break;
                };
                // Check state first so idle ticks never contend on `engine.gate`.
                let needs_restore = view
                    .lock()
                    .map(|s| s.phase == "error" && s.muted)
                    .unwrap_or(false);
                if !needs_restore {
                    continue;
                }
                let Ok(_guard) = gate.lock() else {
                    break;
                };
                let Ok(mut state) = view.lock() else {
                    break;
                };
                if state.phase == "error" && state.muted && system_audio::restore(&journal).is_ok()
                {
                    state.muted = false;
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            recorder,
            gate,
            processing: AtomicBool::new(false),
            mute_journal,
            paste_target: Mutex::new(None),
            live: Mutex::new(std::collections::HashMap::new()),
        })
    }
    pub fn restore(&self) {
        match system_audio::restore(&self.mute_journal) {
            Ok(()) => self.recorder.change(|s| s.muted = false),
            Err(e) => self.recorder.change(|s| s.error = e),
        }
    }
}
#[tauri::command]
pub async fn recording_state(engine: State<'_, Engine>) -> Result<RecordingState, String> {
    Ok(engine.recorder.snapshot())
}
#[tauri::command]
pub async fn pending_recordings(app: tauri::AppHandle) -> Result<Vec<audio::Recovery>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let engine = app.state::<Engine>();
        let current = engine.recorder.snapshot();
        Ok(audio::recoveries(&engine.recorder.root)?
            .into_iter()
            .filter(|r| {
                r.id != current.session
                    || !["recording", "paused", "processing"].contains(&current.phase.as_str())
            })
            .collect())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn recording_action(action: String, app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || control(&app, &action))
        .await
        .map_err(|e| e.to_string())?
}
/// Decides start vs stop inside `engine.gate` so a second keypress while the
/// microphone is opening stops the take instead of failing with "Ya estas grabando".
/// Returns `Ok(true)` only when a new recording was started.
pub fn toggle_dictation(app: &tauri::AppHandle) -> Result<bool, String> {
    let pressed = std::time::Instant::now();
    let _updating = crate::updates::work(app)?;
    let engine = app.state::<Engine>();
    // Start capturing the foreground text field in parallel before acquiring `gate`
    // if we look idle; discarded if the locked phase turns out to be active.
    let maybe_start = !["recording", "paused", "processing"]
        .contains(&engine.recorder.snapshot().phase.as_str());
    let target_handle = maybe_start.then(|| std::thread::spawn(crate::paste::capture));
    let _guard = engine.gate.lock().map_err(|_| "El motor esta ocupado")?;
    let state = engine.recorder.snapshot();
    if state.phase == "processing" || engine.processing.load(Ordering::SeqCst) {
        return Ok(false);
    }
    let action = if ["recording", "paused"].contains(&state.phase.as_str()) {
        "stop"
    } else {
        "start"
    };
    let target_handle = target_handle
        .or_else(|| (action == "start").then(|| std::thread::spawn(crate::paste::capture)));
    control_locked(app, &engine, &state, action, pressed, target_handle)?;
    Ok(action == "start")
}
pub fn control(app: &tauri::AppHandle, action: &str) -> Result<(), String> {
    let pressed = std::time::Instant::now();
    let _updating = crate::updates::work(app)?;
    // Capture in parallel while opening the microphone so UIA never delays recording start.
    let target_handle = (action == "start").then(|| std::thread::spawn(crate::paste::capture));
    let engine = app.state::<Engine>();
    let _guard = engine.gate.lock().map_err(|_| "El motor esta ocupado")?;
    let state = engine.recorder.snapshot();
    if engine.processing.load(Ordering::SeqCst) {
        return Err("La transcripcion sigue en curso".into());
    }
    control_locked(app, &engine, &state, action, pressed, target_handle)
}
fn control_locked(
    app: &tauri::AppHandle,
    engine: &Engine,
    state: &RecordingState,
    action: &str,
    pressed: std::time::Instant,
    target_handle: Option<std::thread::JoinHandle<Option<crate::paste::Target>>>,
) -> Result<(), String> {
    match action {
        "start" => {
            let settings: Settings = app.state::<Store>().get("settings")?;
            let rules: Vec<Rule> = app.state::<Store>().get("rules")?;
            let local = settings.transcription_engine == "local";
            if local {
                let model = crate::local_asr::spec(&settings.local_model).ok_or("Modelo local desconocido")?;
                if !crate::local_asr::installed(model) {
                    return Err(format!("Instalá el modelo local {} en Configuración › Transcripción", model.name));
                }
                crate::local_asr::preload(&settings);
            } else if groq::api_key().is_err() {
                return Err("Configura o importa la clave Groq antes de grabar".into());
            } else {
                groq::warm();
            }
            if !["recording", "paused"].contains(&state.phase.as_str()) {
                system_audio::restore(&engine.mute_journal)?;
            }
            let id = engine.recorder.start(&settings.microphone)?;
            log_microphone_latency(app.clone(), engine.recorder.state.clone(), pressed);
            // The upload compressor runs at stop; load it while the user speaks.
            if let Ok(binary) = crate::screen::ffmpeg(app) { crate::screen::warm_encoder(&binary); }
            // A local model transcribes the whole take in well under a second, so
            // the windowed upload pipeline only matters for Groq.
            if settings.incremental_transcription && !local {
                let dir = audio::session_dir(&engine.recorder.root, &id)?;
                if let Err(e) = crate::incremental::prepare(&dir, settings.clone(), rules) {
                    let _ = engine.recorder.stop();
                    return Err(e);
                }
                let stop = Arc::new(AtomicBool::new(false));
                let signal = stop.clone();
                let wake=Arc::new(tokio::sync::Notify::new());
                let wake_worker=wake.clone();
                let done = Arc::new(AtomicBool::new(false));
                let completed = done.clone();
                let view = engine.recorder.clone();
                let session = id.clone();
                let app_copy = app.clone();
                let task = tauri::async_runtime::spawn(async move {
                    let work = crate::incremental::run_notified(dir, signal.clone(),wake_worker.clone());
                    tokio::pin!(work);
                    let result = tokio::select! {
                        result = &mut work => result,
                        _ = async {
                            loop {
                                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                                let state = view.snapshot();
                                if state.session != session || state.phase == "error" {
                                    signal.store(true, Ordering::SeqCst);
                                    wake_worker.notify_one();
                                    break;
                                }
                            }
                        } => work.await,
                    };
                    if result.is_err() && !signal.load(Ordering::SeqCst) {
                        let _ = app_copy.state::<Store>().event("Envio anticipado pendiente; el audio sigue guardado y se reintentara al detener.");
                    }
                    completed.store(true, Ordering::SeqCst);
                    result
                });
                let mut jobs = engine.live.lock().map_err(|_| "Cola ocupada")?;
                jobs.retain(|_, job| !job.done.load(Ordering::SeqCst));
                jobs.insert(id, crate::incremental::Live { stop, wake, done, task });
            }
            let original_target = target_handle
                .and_then(|handle| handle.join().ok())
                .flatten();
            *engine.paste_target.lock().map_err(|_| "Destino ocupado")? = original_target;
            crate::sounds::play(&settings, false);
        }
        "pause" => {
            engine.recorder.pause()?;
        }
        "mute" => {
            if !["recording", "paused"].contains(&state.phase.as_str()) {
                return Err("No hay grabacion activa".into());
            }
            if state.muted {
                system_audio::restore(&engine.mute_journal)?;
            } else {
                system_audio::mute(&engine.mute_journal)?;
            }
            engine.recorder.change(|s| s.muted = !state.muted);
        }
        "stop" | "save" | "cancel" => {
            // People release the shortcut while still finishing the last syllable;
            // keep 200 ms more (as Hex does) so the final word is not clipped.
            if action == "stop" {
                crate::trace::begin();
                // A long take outlives the pooled connection: reopen it during the tail.
                if app.state::<Store>().get::<Settings>("settings").is_ok_and(|s| s.transcription_engine != "local") {
                    groq::warm();
                }
            }
            if action == "stop" && state.phase == "recording" {
                std::thread::sleep(std::time::Duration::from_millis(200));
                crate::trace::mark("cola");
            }
            let result = engine.recorder.stop();
            crate::trace::mark("microfono cerrado");
            {
                let live = engine.live.lock().map_err(|_| "Cola ocupada")?;
                if let Some(job) = live.get(&state.session) {
                    job.stop.store(true, Ordering::SeqCst);
                    job.wake.notify_one();
                }
                // An already-sent request may finish caching, but never publishes
                // or pastes anything after save/cancel.
            }
            engine.restore();
            let id = result?;
            crate::sounds::play(&app.state::<Store>().get::<Settings>("settings")?, true);
            if action == "stop" {
                schedule(app.clone(), &engine, id, true)?;
            } else {
                *engine.paste_target.lock().map_err(|_| "Destino ocupado")? = None;
                if action == "cancel" {
                    let dir = audio::session_dir(&engine.recorder.root, &id)?;
                    audio::write_new(&dir.join("cancelled.json"), b"{\"cancelled\":true}")?;
                    engine.recorder.change(|s| {
                        s.phase = "idle".into();
                        s.seconds = 0.;
                        s.text.clear();
                    });
                    hide_recorder(app);
                }
            }
        }
        _ => return Err("Accion no valida".into()),
    }
    wake_recorder_watcher();
    Ok(())
}
fn hide_recorder(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("recorder") {
        let _ = crate::floating_window::hide_passive(&window);
        crate::set_webview_visible(&window, false);
    }
}
fn hide_after_completion(live_dictation: bool, state: &RecordingState) -> bool {
    live_dictation && state.phase == "done" && state.error.is_empty()
}
/// Logs how long the microphone took to open and to deliver its first audio after the shortcut.
/// Speech before the first audio is not recorded, so this is the delay the user feels at the start.
fn log_microphone_latency(app: tauri::AppHandle, state: Arc<std::sync::Mutex<RecordingState>>, pressed: std::time::Instant) {
    let opened = pressed.elapsed().as_millis();
    let _ = std::thread::Builder::new().name("whispera-mic-latency".into()).spawn(move || {
        let deadline = pressed + std::time::Duration::from_secs(5);
        let first = loop {
            if state.lock().unwrap_or_else(|e| e.into_inner()).seconds > 0.0 { break Some(pressed.elapsed().as_millis()); }
            if std::time::Instant::now() > deadline { break None; }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let first = first.map_or("sin audio en 5 s".to_owned(), |ms| format!("primer audio en {ms} ms"));
        let _ = app.state::<Store>().event(&format!("Grabacion: microfono abierto en {opened} ms; {first}"));
    });
}
/// What the floating recorder must react to at once; timer and level changes are left to its poll.
fn recording_signal(state: &RecordingState) -> (String, bool, String, bool) {
    (state.phase.clone(), state.muted, state.session.clone(), state.error.is_empty())
}
static RECORDER_WAKE: std::sync::OnceLock<(std::sync::Mutex<u64>, std::sync::Condvar)> =
    std::sync::OnceLock::new();
fn wake_recorder_watcher() {
    let (lock, cvar) = RECORDER_WAKE.get_or_init(|| (std::sync::Mutex::new(0), std::sync::Condvar::new()));
    if let Ok(mut seq) = lock.lock() {
        *seq = seq.wrapping_add(1);
        cvar.notify_one();
    }
}
/// The recorder window polls every 250 ms, which delayed its reaction to the dictation shortcut.
/// The state changes in several places (including the audio thread), so a cheap in-process watch
/// notifies the window as soon as any of them changes the phase; while idle it sleeps on a
/// condvar instead of waking 66 times per second.
pub fn watch_recorder(app: tauri::AppHandle) {
    let _ = std::thread::Builder::new()
        .name("whispera-recorder-watch".into())
        .spawn(move || {
            let (lock, cvar) = RECORDER_WAKE
                .get_or_init(|| (std::sync::Mutex::new(0), std::sync::Condvar::new()));
            let mut last: Option<(String, bool, String, bool)> = None;
            let mut seen_seq = 0u64;
            loop {
                let active = last
                    .as_ref()
                    .is_some_and(|(phase, ..)| !["idle", "done"].contains(&phase.as_str()));
                let wait = if active {
                    std::time::Duration::from_millis(15)
                } else {
                    std::time::Duration::from_secs(1)
                };
                if let Ok(guard) = lock.lock() {
                    if *guard == seen_seq {
                        let (guard, _) = cvar.wait_timeout(guard, wait).unwrap_or_else(|e| e.into_inner());
                        seen_seq = *guard;
                    } else {
                        seen_seq = *guard;
                    }
                }
                let signal = {
                    let state = app.state::<Engine>().recorder.state.clone();
                    let state = state.lock().unwrap_or_else(|e| e.into_inner());
                    recording_signal(&state)
                };
                if last.as_ref() != Some(&signal) {
                    if last.is_some() {
                        let _ = tauri::Emitter::emit_to(&app, "recorder", "recording-changed", ());
                    }
                    last = Some(signal);
                }
            }
        });
}
/// The realistic 3D folder plays a short closing animation after a dictation; keep the
/// recorder visible for it. Other artworks hide immediately, as before.
fn completion_hide_delay(artwork: &str) -> Option<std::time::Duration> {
    (artwork == "realistic").then(|| std::time::Duration::from_millis(1600))
}
fn schedule(
    app: tauri::AppHandle,
    engine: &Engine,
    id: String,
    live_dictation: bool,
) -> Result<(), String> {
    if engine.processing.swap(true, Ordering::SeqCst) {
        return Err("Ya hay una transcripcion en curso".into());
    }
    let audio_seconds = engine.recorder.snapshot().seconds;
    engine.recorder.change(|s| {
        s.phase = "processing".into();
        s.session = id.clone();
        s.error.clear();
        s.text.clear();
        s.progress = "Preparando audio".into();
    });
    tauri::async_runtime::spawn(async move {
        // Cleared on every exit, a panic included: a flag left set would refuse
        // every later dictation until Whispera restarts.
        let processing = Processing(app.clone());
        let processing_started = std::time::Instant::now();
        let result = transcribe(&app, &id).await;
        crate::trace::mark("texto listo");
        let text_ready_ms = processing_started.elapsed().as_millis();
        let engine = app.state::<Engine>();
        match result {
            Ok((text, settings)) => {
                let target = engine.paste_target.lock().ok().and_then(|mut p| p.take());
                let pasting = live_dictation && settings.auto_paste && !text.trim().is_empty();
                // The text reaches its destination while it is saved, not after: the
                // history and its files are synced to disk, which takes the longest
                // exactly when the machine is busy.
                let saving = {
                    let (app, id, text) = (app.clone(), id.clone(), text.clone());
                    let copy = settings.auto_copy && !pasting;
                    tauri::async_runtime::spawn_blocking(move || persist(&app, &id, &text, copy))
                };
                if pasting {
                    hide_recorder(&app);
                    let app_copy = app.clone();
                    let value = text.clone();
                    let pasted = tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
                        // The clipboard history reads this text once the paste is done.
                        crate::library::hold_collection(std::time::Duration::from_secs(3));
                        let _resume = CollectionResume;
                        let mut copied = false;
                        for attempt in 0..3 {
                            if app_copy.clipboard().read_text().ok().as_deref() == Some(&value)
                                || (app_copy.clipboard().write_text(&value).is_ok()
                                    && app_copy.clipboard().read_text().ok().as_deref() == Some(&value)) {
                                copied = true; break;
                            }
                            if attempt < 2 { std::thread::sleep(std::time::Duration::from_millis(20)); }
                        }
                        if !copied { return Err("No se pudo verificar el portapapeles. El texto esta guardado.".into()); }
                        match target {
                            Some(target) => crate::paste::restore_and_paste_text(target, &value),
                            None => {
                                let _ = app_copy.state::<Store>().event("Texto copiado al portapapeles (sin campo de destino externo al iniciar)");
                                Ok(())
                            }
                        }
                    }).await.map_err(|e| e.to_string()).and_then(|r| r);
                    if let Err(e) = pasted {
                        let _ = app.state::<Store>().event(&e);
                        engine.recorder.change(|s| s.error = e);
                        if let Some(window) = app.get_webview_window("recorder") {
                            crate::set_webview_visible(&window, true);
                            let _ = crate::floating_window::show_passive(&window);
                            let _ = tauri::Emitter::emit_to(&app, "recorder", "recorder-shown", ());
                        }
                    }
                }
                if pasting { crate::trace::mark("pegado"); }
                let pasted_ms = processing_started.elapsed().as_millis().saturating_sub(text_ready_ms);
                if let Err(e) = saving.await.map_err(|e| e.to_string()).and_then(|r| r) {
                    let _ = app.state::<Store>().event(&e);
                    engine.recorder.change(|s| s.error = e);
                }
                // A take with no speech (pressed by mistake) keeps the previous
                // transcription as "the last one": nothing is copied or replaced.
                engine.recorder.change(|s| {
                    s.phase = "done".into();
                    if !text.trim().is_empty() {
                        s.text = text;
                    }
                    s.progress.clear();
                });
                wake_recorder_watcher();
                // "done" and a free engine go together: a shortcut pressed between
                // them would be refused as still transcribing.
                drop(processing);
                let _ = app.state::<Store>().event(&format!("Dictado: {audio_seconds:.1} s de audio; texto listo en {text_ready_ms} ms; copia/pegado en {pasted_ms} ms"));
                let stages = crate::trace::finish();
                if !stages.is_empty() {
                    let _ = app.state::<Store>().event(&format!("Dictado, etapas desde el atajo (ms): {stages}"));
                }
                if hide_after_completion(live_dictation, &engine.recorder.snapshot()) {
                    let artwork = app.state::<Store>().get::<Settings>("settings").map(|s| s.dictation_artwork).unwrap_or_default();
                    match completion_hide_delay(&artwork) {
                        None => hide_recorder(&app),
                        Some(delay) => {
                            // Let the folder finish its closing animation; skip the hide if a new take started.
                            let app = app.clone();
                            let id = id.clone();
                            std::thread::spawn(move || {
                                std::thread::sleep(delay);
                                let state = app.state::<Engine>().recorder.snapshot();
                                if state.session == id && hide_after_completion(true, &state) {
                                    hide_recorder(&app);
                                }
                            });
                        }
                    }
                }
            }
            Err(e) => {
                crate::trace::finish();
                let _ = app.state::<Store>().event(&e);
                engine.recorder.change(|s| {
                    s.phase = "error".into();
                    s.error = e;
                    s.progress.clear();
                });
            }
        }
    });
    Ok(())
}
struct Processing(tauri::AppHandle);
impl Drop for Processing {
    fn drop(&mut self) {
        self.0.state::<Engine>().processing.store(false, Ordering::SeqCst);
    }
}
/// Gives the destination a moment to read the pasted text before the clipboard
/// history opens the clipboard again.
struct CollectionResume;
impl Drop for CollectionResume {
    fn drop(&mut self) {
        crate::library::hold_collection(std::time::Duration::from_millis(250));
    }
}
/// The transcript and its bookkeeping, synced to disk. `copy` leaves the text in the
/// clipboard when no paste is going to put it there.
fn persist(app: &tauri::AppHandle, id: &str, text: &str, copy: bool) -> Result<(), String> {
    let engine = app.state::<Engine>();
    let dir = audio::session_dir(&engine.recorder.root, id)?;
    let result = dir.join("result.txt");
    if !result.exists() {
        audio::write_new(&result, text.as_bytes())?;
    }
    if !text.trim().is_empty() { app.state::<Store>().append_once(id, text)?; }
    if copy && !text.trim().is_empty() {
        crate::library::hold_collection(std::time::Duration::from_millis(400));
        let mut copied = false;
        for attempt in 0..8 {
            if app.clipboard().write_text(text).is_ok() {
                copied = true;
                break;
            }
            if attempt < 7 {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
        }
        if !copied {
            engine
                .recorder
                .change(|s| s.error = "Texto guardado; no se pudo copiar automaticamente.".into());
        }
    }
    if !dir.join("completed.json").exists() {
        audio::write_new(&dir.join("completed.json"), b"{\"done\":true}")?;
    }
    app.state::<Store>()
        .event("Grabacion transcrita y guardada")
}
async fn transcribe(app: &tauri::AppHandle, id: &str) -> Result<(String, Settings), String> {
    let engine = app.state::<Engine>();
    let dir = audio::session_dir(&engine.recorder.root, id)?;
    let settings: Settings = app.state::<Store>().get("settings")?;
    let rules: Vec<Rule> = app.state::<Store>().get("rules")?;
    let live = {
        let mut pending = engine.live.lock().map_err(|_| "Cola ocupada")?;
        pending.remove(id)
    };
    if let Some(job) = live {
        job.stop.store(true, Ordering::SeqCst);
        job.wake.notify_one();
        // Missing/failed parts are retried below from the durable PCM.
        let _ = job.task.await;
    }
    let text = if crate::incremental::enabled(&dir) {
        crate::incremental::finish(&dir).await?
    } else {
        let target = dir.clone();
        let parts =
            tauri::async_runtime::spawn_blocking(move || audio::materialize(&target, 16_000_000))
                .await
                .map_err(|e| e.to_string())??;
        let mut texts = vec![];
        for (index, path) in parts.iter().enumerate() {
            engine
                .recorder
                .change(|s| s.progress = format!("Parte {} de {}", index + 1, parts.len()));
            let cache = dir.join(format!("part-{index:04}.txt"));
            let text = if cache.exists() {
                std::fs::read_to_string(&cache).map_err(|e| e.to_string())?
            } else {
                let original = path.clone();
                let trim = settings.trim_silence;
                let prepared = tauri::async_runtime::spawn_blocking(move || {
                    if trim {
                        audio::trimmed_copy(&original)
                    } else {
                        Ok(Some(original))
                    }
                })
                .await
                .map_err(|e| e.to_string())??;
                let text = match prepared {
                    Some(prepared) => groq::transcribe_raw(&prepared, &settings, &rules).await?,
                    None => String::new(),
                };
                audio::write_new(&cache, text.as_bytes())?;
                text
            };
            texts.push(text);
        }
        groq::corrections(&texts.join("\n\n"), &rules)
    };
    Ok((text, settings))
}
#[tauri::command]
pub async fn retry_recording(id: String, app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _updating = crate::updates::work(&app)?;
        let engine = app.state::<Engine>();
        let _guard = engine.gate.lock().map_err(|_| "Motor ocupado")?;
        if ["recording", "paused", "processing"].contains(&engine.recorder.snapshot().phase.as_str()) {
            return Err("Finaliza la grabacion actual primero".into());
        }
        audio::session_dir(&engine.recorder.root, &id)?;
        schedule(app.clone(), &engine, id, false)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn copy_recording(app: tauri::AppHandle) -> Result<(), String> {
    let text = app.state::<Engine>().recorder.snapshot().text;
    if text.is_empty() {
        return Err("No hay texto para copiar".into());
    }
    app.clipboard().write_text(text).map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn reveal_recording(id: String, app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let engine = app.state::<Engine>();
        let _guard = engine.gate.lock().map_err(|_| "Motor ocupado")?;
        if ["recording", "paused", "processing"]
            .contains(&engine.recorder.snapshot().phase.as_str())
        {
            return Err("Espera a que termine el proceso actual".into());
        }
        let dir = audio::session_dir(&engine.recorder.root, &id)?;
        audio::materialize(&dir, 16_000_000)?;
        crate::platform::open_directory(&dir)
    })
    .await
    .map_err(|e| e.to_string())?
}
pub fn shutdown(app: &tauri::AppHandle) {
    let engine = app.state::<Engine>();
    // Quitting or updating must still finish the recording if a worker panicked.
    let _guard = engine.gate.lock().unwrap_or_else(|e| e.into_inner());
    if ["recording", "paused"].contains(&engine.recorder.snapshot().phase.as_str()) {
        let _ = engine.recorder.stop();
    }
    engine.restore();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recorder_signal_tracks_phase_mute_session_and_errors_but_not_the_timer() {
        let base = RecordingState { phase: "recording".into(), session: "a".into(), ..Default::default() };
        let mut ticked = base.clone();
        ticked.seconds = base.seconds + 1.0;
        assert_eq!(recording_signal(&base), recording_signal(&ticked));
        for change in [
            |s: &mut RecordingState| s.phase = "processing".into(),
            |s: &mut RecordingState| s.muted = !s.muted,
            |s: &mut RecordingState| s.session = "b".into(),
            |s: &mut RecordingState| s.error = "Microfono desconectado".into(),
        ] {
            let mut changed = base.clone();
            change(&mut changed);
            assert_ne!(recording_signal(&base), recording_signal(&changed));
        }
    }
    #[test]
    fn only_the_realistic_folder_delays_hiding_for_its_closing_animation() {
        assert_eq!(completion_hide_delay("realistic"), Some(std::time::Duration::from_millis(1600)));
        assert_eq!(completion_hide_delay("original"), None);
        assert_eq!(completion_hide_delay("metallic"), None);
        assert_eq!(completion_hide_delay(""), None);
    }
    #[test]
    fn completed_dictation_hides_but_processing_and_errors_stay_visible() {
        let mut state = RecordingState {
            phase: "done".into(),
            ..Default::default()
        };
        assert!(hide_after_completion(true, &state));
        assert!(!hide_after_completion(false, &state));
        state.error = "Clipboard failed".into();
        assert!(!hide_after_completion(true, &state));
        state.error.clear();
        for phase in ["idle", "recording", "paused", "processing", "error"] {
            state.phase = phase.into();
            assert!(!hide_after_completion(true, &state));
        }
    }
}
