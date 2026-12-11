//! On-device transcription through transcribe.cpp: Vulkan on Windows, Metal on macOS,
//! CPU as the fallback. Models are downloaded on demand into the profile folder,
//! pinned to a revision and verified by size and SHA-256 before use.
use crate::storage::Settings;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc, Mutex, Once, OnceLock,
    },
    time::{Duration, Instant},
};
use transcribe_cpp::{
    Backend, Device, DeviceType, Model, ModelOptions, RunExtension, RunOptions, Session,
    SessionOptions, TimestampKind, VadOptions, VadSession, VadSessionOptions, WhisperRunOptions,
};

pub struct Spec {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    file: &'static str,
    repository: &'static str,
    revision: &'static str,
    pub bytes: u64,
    sha256: &'static str,
    /// Whisper takes a language hint; Parakeet detects it from the audio.
    language_hint: bool,
}

pub const MODELS: &[Spec] = &[
    Spec {
        id: "parakeet-v3",
        name: "Parakeet v3",
        description: "El más rápido (≈0,3 s). Detecta el idioma solo: en frases muy cortas puede confundirse.",
        file: "parakeet-tdt-0.6b-v3-Q8_0.gguf",
        repository: "handy-computer/parakeet-tdt-0.6b-v3-gguf",
        revision: "85ac09ea12fc4b1112fa76810059364bc6adc9de",
        bytes: 739_508_576,
        sha256: "5859f77944efcd8eafa23a6350731960b2b55b2203df51f319665c807d802cc7",
        language_hint: false,
    },
    Spec {
        id: "whisper-turbo",
        name: "Whisper large-v3-turbo",
        description: "Fija el idioma (español): mejor en frases cortas. Tarda ≈1 s.",
        file: "whisper-large-v3-turbo-Q8_0.gguf",
        repository: "handy-computer/whisper-large-v3-turbo-gguf",
        revision: "d222c9f621c1128299248f2ded4d8a1820519780",
        bytes: 886_381_824,
        sha256: "d5e65f2b0828802ae2c231673d31982cebe3a778c95d9494a9f3efee6bd17448",
        language_hint: true,
    },
];

pub fn spec(id: &str) -> Option<&'static Spec> {
    MODELS.iter().find(|m| m.id == id)
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Install {
    /// "", "downloading", "verifying" or "error".
    pub phase: String,
    pub model: String,
    pub downloaded: u64,
    pub total: u64,
    pub error: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStatus {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    bytes: u64,
    installed: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    models: Vec<ModelStatus>,
    install: Install,
    /// Device of the loaded model, e.g. "NVIDIA GeForce GTX 1660 Ti (vulkan)".
    device: String,
    loaded: String,
    /// Why the selected model could not be loaded, if it failed.
    error: String,
}

struct LoadedModel {
    id: String,
    // Drop the session before the model handle.
    session: Session,
    _model: Model,
    device: String,
    max_audio_ms: i64,
}

static INSTALL: Mutex<Install> = Mutex::new(Install { phase: String::new(), model: String::new(), downloaded: 0, total: 0, error: String::new() });
static CANCEL: AtomicBool = AtomicBool::new(false);
static LOADED: Mutex<Option<LoadedModel>> = Mutex::new(None);
static LAST_USED: Mutex<Option<Instant>> = Mutex::new(None);
static DETECTOR_LAST_USED: Mutex<Option<Instant>> = Mutex::new(None);
static LOAD_ERROR: Mutex<String> = Mutex::new(String::new());
static WARMED_MASK: AtomicU32 = AtomicU32::new(0);
const IDLE_UNLOAD: Duration = Duration::from_secs(600);
const DETECTOR_IDLE_UNLOAD: Duration = Duration::from_secs(120);

fn touch_last_used() {
    if let Ok(mut last) = LAST_USED.lock() {
        *last = Some(Instant::now());
    }
}

fn touch_detector_used() {
    if let Ok(mut last) = DETECTOR_LAST_USED.lock() {
        *last = Some(Instant::now());
    }
}

/// Releases the ~740-886 MB model after 10 minutes without local dictations and
/// the Silero VAD session after 2 minutes without speech checks.
/// The next shortcut press reloads them off the critical path or lazily.
fn ensure_idle_reaper() {
    static REAPER: Once = Once::new();
    REAPER.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("whispera-asr-idle".into())
            .spawn(|| loop {
                std::thread::sleep(Duration::from_secs(30));
                let model_stale = LAST_USED
                    .lock()
                    .ok()
                    .and_then(|last| *last)
                    .is_some_and(|at| at.elapsed() >= IDLE_UNLOAD);
                if model_stale {
                    if let Ok(mut current) = LOADED.try_lock() {
                        if current.is_some() {
                            *current = None;
                        }
                    }
                }
                let detector_stale = DETECTOR_LAST_USED
                    .lock()
                    .ok()
                    .and_then(|last| *last)
                    .is_some_and(|at| at.elapsed() >= DETECTOR_IDLE_UNLOAD);
                if detector_stale {
                    if let Ok(mut detector) = DETECTOR.try_lock() {
                        if detector.is_some() {
                            *detector = None;
                        }
                    }
                }
            });
    });
}

fn install_state() -> std::sync::MutexGuard<'static, Install> {
    INSTALL.lock().unwrap_or_else(|e| e.into_inner())
}

fn loaded() -> std::sync::MutexGuard<'static, Option<LoadedModel>> {
    LOADED.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn models_dir() -> Result<PathBuf, String> {
    let database = crate::profile::database_path()?;
    Ok(database.parent().ok_or("Perfil invalido")?.join("models"))
}

fn model_path(spec: &Spec) -> Result<PathBuf, String> {
    Ok(models_dir()?.join(spec.file))
}

// The download is verified before the rename, so a file at its final path with
// the pinned size is a complete, checked model.
pub fn installed(spec: &Spec) -> bool {
    model_path(spec).ok().and_then(|p| std::fs::metadata(p).ok()).is_some_and(|m| m.len() == spec.bytes)
}

pub fn status() -> Status {
    // A load in progress holds the lock for seconds; report "not loaded yet" instead of waiting.
    let (loaded, device) = match LOADED.try_lock() {
        Ok(current) => current.as_ref().map(|m| (m.id.clone(), m.device.clone())).unwrap_or_default(),
        Err(std::sync::TryLockError::Poisoned(current)) => current.into_inner().as_ref().map(|m| (m.id.clone(), m.device.clone())).unwrap_or_default(),
        Err(std::sync::TryLockError::WouldBlock) => Default::default(),
    };
    Status {
        models: MODELS.iter().map(|m| ModelStatus { id: m.id, name: m.name, description: m.description, bytes: m.bytes, installed: installed(m) }).collect(),
        install: install_state().clone(),
        device,
        loaded,
        error: LOAD_ERROR.lock().map(|e| e.clone()).unwrap_or_default(),
    }
}

pub async fn install(id: String) -> Result<(), String> {
    let spec = spec(&id).ok_or("Modelo local desconocido")?;
    {
        let mut state = install_state();
        if matches!(state.phase.as_str(), "downloading" | "verifying") {
            return Err("Ya se está descargando un modelo".into());
        }
        *state = Install { phase: "downloading".into(), model: id.clone(), total: spec.bytes, ..Default::default() };
    }
    CANCEL.store(false, Ordering::SeqCst);
    let result = download(spec, true).await;
    let mut state = install_state();
    match &result {
        Ok(()) => *state = Install::default(),
        Err(e) => {
            state.phase = if CANCEL.load(Ordering::SeqCst) { String::new() } else { "error".into() };
            state.error = if CANCEL.load(Ordering::SeqCst) { String::new() } else { e.clone() };
        }
    }
    result
}

pub fn cancel() {
    CANCEL.store(true, Ordering::SeqCst);
}

pub fn remove(id: &str) -> Result<(), String> {
    let spec = spec(id).ok_or("Modelo local desconocido")?;
    let mut current = loaded();
    if current.as_ref().is_some_and(|m| m.id == id) {
        *current = None;
    }
    drop(current);
    match std::fs::remove_file(model_path(spec)?) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("No se pudo borrar el modelo: {e}")),
        _ => Ok(()),
    }
}

async fn download(spec: &Spec, report: bool) -> Result<(), String> {
    let dir = models_dir()?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let target = dir.join(spec.file);
    let partial = dir.join(format!("{}.part", spec.file));
    let client = reqwest::Client::builder()
        .user_agent("Whispera")
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;
    let url = format!("https://huggingface.co/{}/resolve/{}/{}", spec.repository, spec.revision, spec.file);
    let mut response = client.get(&url).send().await.map_err(|e| format!("No se pudo conectar con Hugging Face: {e}"))?
        .error_for_status().map_err(|e| format!("Descarga rechazada: {e}"))?;
    let mut file = std::fs::File::create(&partial).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut downloaded = 0u64;
    let mut reported = Instant::now();
    let outcome: Result<(), String> = async {
        while let Some(chunk) = response.chunk().await.map_err(|e| format!("La descarga se cortó: {e}"))? {
            if report && CANCEL.load(Ordering::SeqCst) {
                return Err("Descarga cancelada".into());
            }
            downloaded += chunk.len() as u64;
            if downloaded > spec.bytes {
                return Err("El archivo descargado es más grande de lo esperado".into());
            }
            hasher.update(&chunk);
            file.write_all(&chunk).map_err(|e| format!("No se pudo guardar el modelo: {e}"))?;
            if report && reported.elapsed() > Duration::from_millis(200) {
                install_state().downloaded = downloaded;
                reported = Instant::now();
            }
        }
        if report {
            install_state().phase = "verifying".into();
        }
        file.flush().map_err(|e| e.to_string())?;
        let digest: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if downloaded != spec.bytes || digest != spec.sha256 {
            return Err("El modelo descargado no pasó la verificación de integridad".into());
        }
        Ok(())
    }
    .await;
    drop(file);
    if let Err(e) = outcome {
        let _ = std::fs::remove_file(&partial);
        return Err(e);
    }
    std::fs::rename(&partial, &target).map_err(|e| e.to_string())
}

fn ensure_backends_ready() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        transcribe_cpp::disable_logging();
        // On Windows, vulkan-1.dll is delay-loaded. If the system has no Vulkan
        // loader, restrict ggml's backend mask to CPU before the first device scan
        // so Silero VAD (CPU) and CPU fallback never touch missing vulkan-1.dll.
        #[cfg(windows)]
        if !vulkan_available() {
            let _ = transcribe_cpp::init_backends_with(
                None::<&Path>,
                transcribe_cpp::BackendMask::CPU,
            );
        }
    });
}

fn session_threads() -> i32 {
    std::thread::available_parallelism()
        .map(|n| (n.get() / 2).clamp(2, 6) as i32)
        .unwrap_or(4)
}

fn warmup_bit(id: &str) -> u32 {
    MODELS
        .iter()
        .position(|m| m.id == id)
        .map(|i| 1u32 << i)
        .unwrap_or(0)
}

fn run_options(spec: &Spec, language: Option<String>) -> RunOptions {
    if spec.language_hint {
        RunOptions {
            language,
            timestamps: TimestampKind::None,
            family: Some(RunExtension::Whisper(WhisperRunOptions {
                temperature: Some(0.0),
                temperature_inc: Some(0.0),
                ..Default::default()
            })),
            ..Default::default()
        }
    } else {
        RunOptions {
            language: None,
            timestamps: TimestampKind::None,
            ..Default::default()
        }
    }
}

fn preferred_gpu_devices() -> Vec<(Backend, Device)> {
    // On Intel Macs, pre-Apple7 Metal GPUs lack simdgroup matmul and produce
    // garbage if forced explicitly; let Backend::Auto filter them safely.
    #[cfg(all(target_os = "macos", not(target_arch = "aarch64")))]
    {
        Vec::new()
    }
    #[cfg(not(all(target_os = "macos", not(target_arch = "aarch64"))))]
    {
        let mut candidates: Vec<(u8, u64, Backend, Device)> = Vec::new();
        for dev in transcribe_cpp::devices() {
            if matches!(dev.device_type, DeviceType::Cpu | DeviceType::Accel) {
                continue;
            }
            let backend = match dev.kind.as_str() {
                #[cfg(windows)]
                "vulkan" => Backend::Vulkan,
                #[cfg(target_os = "macos")]
                "metal" => Backend::Metal,
                "cuda" => Backend::Cuda,
                "rocm" => Backend::Rocm,
                _ => continue,
            };
            let preferred_kind = match dev.kind.as_str() {
                #[cfg(windows)]
                "vulkan" => true,
                #[cfg(target_os = "macos")]
                "metal" => true,
                _ => false,
            };
            // Strict priority: discrete GPU (Vulkan/Metal) > other discrete GPU >
            // integrated GPU (Vulkan/Metal) > other iGPU > any remaining GPU.
            let rank = match (dev.device_type, preferred_kind) {
                (DeviceType::Gpu, true) => 0,
                (DeviceType::Gpu, false) => 1,
                (DeviceType::Igpu, true) => 2,
                (DeviceType::Igpu, false) => 3,
                (_, true) => 4,
                (_, false) => 5,
            };
            candidates.push((rank, dev.memory_total, backend, dev));
        }
        candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
        candidates
            .into_iter()
            .map(|(_, _, backend, dev)| (backend, dev))
            .collect()
    }
}

fn load_best_model(path: &Path) -> Result<Model, String> {
    ensure_backends_ready();
    let mut last_error = None;
    for (backend, device) in preferred_gpu_devices() {
        let options = ModelOptions {
            backend,
            device: Some(device),
            ..Default::default()
        };
        match Model::load_with(path, &options) {
            Ok(model) => return Ok(model),
            Err(e) => last_error = Some(e),
        }
    }
    match Model::load_with(path, &ModelOptions { backend: Backend::Auto, ..Default::default() }) {
        Ok(model) => Ok(model),
        Err(auto_err) => {
            Model::load_with(path, &ModelOptions { backend: Backend::Cpu, ..Default::default() })
                .map_err(|cpu_err| {
                    let detail = last_error.unwrap_or(auto_err);
                    format!("No se pudo cargar el modelo local: {detail} (CPU: {cpu_err})")
                })
        }
    }
}

fn describe_device(model: &Model) -> String {
    match model.device() {
        Ok(d) => {
            let tier = match d.device_type {
                DeviceType::Gpu => "GPU",
                DeviceType::Igpu => "iGPU",
                DeviceType::Cpu => "CPU",
                DeviceType::Accel => "Accel",
                DeviceType::Unknown => "",
            };
            if tier.is_empty() || d.kind.eq_ignore_ascii_case(tier) {
                format!("{} ({})", d.description, d.kind)
            } else {
                format!("{} ({}, {})", d.description, d.kind, tier)
            }
        }
        Err(_) => model.backend(),
    }
}

/// Loads (or reuses) the selected model and its persistent inference session.
/// The first GPU run per process compiles shaders; reloads after idle skip warmup.
pub fn prepare(id: &str) -> Result<(), String> {
    let spec = spec(id).ok_or("Modelo local desconocido")?;
    let mut current = loaded();
    if current.as_ref().is_some_and(|m| m.id == id) {
        touch_last_used();
        return Ok(());
    }
    if !installed(spec) {
        return Err(format!("Instalá el modelo local {} en Configuración › Transcripción", spec.name));
    }
    *current = None;
    let model = load_best_model(&model_path(spec)?)?;
    let device = describe_device(&model);
    let max_audio_ms = model.capabilities().map(|c| c.max_audio_ms).unwrap_or(0);
    let mut session = model
        .session_with(&SessionOptions {
            n_threads: session_threads(),
            ..Default::default()
        })
        .map_err(|e| format!("No se pudo iniciar la sesión local: {e}"))?;
    // Compile GPU pipelines once per process per model, with minimal non-fallback options.
    let bit = warmup_bit(spec.id);
    let is_gpu = model
        .device()
        .map(|d| matches!(d.device_type, DeviceType::Gpu | DeviceType::Igpu))
        .unwrap_or_else(|_| !model.backend().eq_ignore_ascii_case("cpu"));
    if is_gpu && bit != 0 && (WARMED_MASK.load(Ordering::Relaxed) & bit) == 0 {
        let warmup_opts = run_options(spec, spec.language_hint.then(|| "en".to_owned()));
        let _ = session.run(&vec![0.0; 16_000], &warmup_opts);
        WARMED_MASK.fetch_or(bit, Ordering::Relaxed);
    }
    *current = Some(LoadedModel {
        id: id.to_owned(),
        session,
        _model: model,
        device,
        max_audio_ms,
    });
    touch_last_used();
    ensure_idle_reaper();
    Ok(())
}

// vulkan-1.dll is delay-loaded (build.rs); probe once without leaking the module handle.
#[cfg(windows)]
fn vulkan_available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        use windows::{
            core::w,
            Win32::{Foundation::FreeLibrary, System::LibraryLoader::LoadLibraryW},
        };
        unsafe {
            match LoadLibraryW(w!("vulkan-1.dll")) {
                Ok(module) => {
                    let _ = FreeLibrary(module);
                    true
                }
                Err(_) => false,
            }
        }
    })
}

/// Warms the model off the dictation path; errors surface when transcribing.
pub fn preload(settings: &Settings) {
    if settings.transcription_engine != "local" {
        return;
    }
    let id = settings.local_model.clone();
    std::thread::spawn(move || {
        let result = prepare(&id);
        if let Ok(mut error) = LOAD_ERROR.lock() {
            *error = result.err().unwrap_or_default();
        }
    });
}

/// Silero VAD, as Hex uses it: models invent "Gracias" or "Ss." for clicks,
/// bumps and room noise, so audio it hears no speech in is never transcribed.
const SPEECH_DETECTOR: Spec = Spec {
    id: "silero-vad",
    name: "Detector de voz",
    description: "",
    file: "silero-vad-v6.2-F32.gguf",
    repository: "handy-computer/silero-vad-v6.2-gguf",
    revision: "a9b2d61c20ae4ddf3644edb34969e8185a485448",
    bytes: 1_241_056,
    sha256: "0d871a800c420fdd5d1b17a3aea4296d1c39608f0ff4a9295eb76457eb1c88e6",
    language_hint: false,
};
static DETECTOR: Mutex<Option<VadSession>> = Mutex::new(None);

/// Downloads (1.2 MB, once) the speech detector off the dictation path without
/// loading it into RAM or probing Vulkan at startup; it loads lazily on first dictation.
pub async fn prepare_speech_detector() {
    static DOWNLOAD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let Ok(_download) = DOWNLOAD.try_lock() else { return; };
    // Retry transient network errors, then stop waking up in the background.
    for delay in [5, 30, 120] {
        if installed(&SPEECH_DETECTOR) {
            return;
        }
        tokio::time::sleep(Duration::from_secs(delay)).await;
        if installed(&SPEECH_DETECTOR) || download(&SPEECH_DETECTOR, false).await.is_ok() {
            return;
        }
    }
}

pub(crate) fn speech_detector_ready() -> bool {
    !cfg!(test) && installed(&SPEECH_DETECTOR)
}

/// Whether 16 kHz mono audio holds speech; `None` while the detector is
/// unavailable, in which case callers keep their level-based check.
fn speech_in(pcm: &[f32]) -> Option<bool> {
    let mut detector = DETECTOR.lock().unwrap_or_else(|e| e.into_inner());
    if detector.is_none() {
        if !installed(&SPEECH_DETECTOR) {
            return None;
        }
        ensure_backends_ready();
        let path = model_path(&SPEECH_DETECTOR).ok()?;
        let model = Model::load_with(path, &ModelOptions { backend: Backend::Cpu, ..Default::default() }).ok()?;
        *detector = Some(model.vad_session_with(&VadSessionOptions { n_threads: 2 }).ok()?);
        ensure_idle_reaper();
    }
    touch_detector_used();
    // Hex's tuning: 0.4 still hears a whisper at -43 dBFS; 160 ms keeps a short
    // "Ok" and rejects clicks, keys and bumps.
    let options = VadOptions { threshold: 0.4, min_speech_ms: 160, ..Default::default() };
    let result = detector.as_mut()?.run(pcm, &options).ok().map(|result| !result.segments.is_empty());
    touch_detector_used();
    result
}

pub(crate) fn speech_in_pcm(pcm: &[f32]) -> Option<bool> {
    if cfg!(test) {
        return None;
    }
    speech_in(pcm)
}

pub fn contains_speech(wav: &[u8]) -> Option<bool> {
    // Unit tests must not depend on a detector installed in this machine's profile.
    if cfg!(test) {
        return None;
    }
    speech_in(&pcm_16k(wav).ok()?)
}

pub fn transcribe(path: &Path, settings: &Settings) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    transcribe_bytes(&bytes, settings)
}

pub fn transcribe_bytes(bytes: &[u8], settings: &Settings) -> Result<String, String> {
    let spec = spec(&settings.local_model).ok_or("Modelo local desconocido")?;
    let mut pcm = pcm_16k(bytes)?;
    if pcm.len() < 1_600 {
        return Ok(String::new());
    }
    let speech = speech_in(&pcm);
    if speech == Some(false) {
        return Ok(String::new());
    }
    // Parakeet drops the last word of a take ending right at release and garbles
    // very short takes without surrounding silence. Whisper already zero-pads to 30 s.
    if !spec.language_hint {
        let pad = 8_000usize.max(24_000usize.saturating_sub(pcm.len()) / 2);
        let mut padded = Vec::with_capacity(pcm.len() + pad * 2);
        padded.resize(pad, 0.0);
        padded.extend_from_slice(&pcm);
        padded.resize(padded.len() + pad, 0.0);
        pcm = padded;
    }
    prepare(spec.id)?;
    let mut current = loaded();
    let entry = current.as_mut().ok_or("El modelo local no está cargado")?;
    let language = (spec.language_hint && settings.language != "auto").then(|| settings.language.clone());
    let options = run_options(spec, language);
    let limit = entry.max_audio_ms;
    // Models with a window (Whisper: 30 s) get consecutive chunks; Parakeet takes it whole.
    let chunk = if limit > 0 { (limit as usize * 16).max(16_000) } else { pcm.len() };
    let mut texts = vec![];
    for part in pcm.chunks(chunk) {
        let result = entry
            .session
            .run(part, &options)
            .map_err(|e| format!("Falló la transcripción local: {e}"))?;
        let text = result.text.trim();
        if !text.is_empty() {
            texts.push(text.to_owned());
        }
    }
    touch_last_used();
    let joined = texts.join(" ");
    // Skip redundant WAV re-parse when Silero VAD already confirmed real speech.
    if speech == Some(true) {
        Ok(joined)
    } else {
        Ok(crate::groq::drop_phantom(&joined, bytes))
    }
}

/// Extracts `(sample_rate, pcm_le_bytes)` directly from a standard 16-bit mono PCM WAV
/// without allocating or invoking `hound`, returning `None` for other formats.
pub(crate) fn pcm16_mono_slice(bytes: &[u8]) -> Option<(u32, &[u8])> {
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return None;
    }
    let mut offset = 12usize;
    let mut rate = None;
    while offset.checked_add(8)? <= bytes.len() {
        let id = &bytes[offset..offset + 4];
        let len = u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().ok()?) as usize;
        let start = offset + 8;
        if id == b"fmt " {
            if len < 16 || start.checked_add(len)? > bytes.len() {
                return None;
            }
            let fmt = u16::from_le_bytes([bytes[start], bytes[start + 1]]);
            let channels = u16::from_le_bytes([bytes[start + 2], bytes[start + 3]]);
            let sample_rate = u32::from_le_bytes(bytes[start + 4..start + 8].try_into().ok()?);
            let bits = u16::from_le_bytes([bytes[start + 14], bytes[start + 15]]);
            if fmt != 1 || channels != 1 || bits != 16 || sample_rate == 0 {
                return None;
            }
            rate = Some(sample_rate);
        } else if id == b"data" {
            let rate = rate?;
            let end = start.checked_add(len)?;
            if end > bytes.len() || len % 2 != 0 {
                return None;
            }
            return Some((rate, &bytes[start..end]));
        }
        let next = start.checked_add(len)?.checked_add(len & 1)?;
        if next <= offset {
            return None;
        }
        offset = next;
    }
    None
}

/// Decodes a WAV into 16 kHz mono f32, the input every transcribe.cpp model takes.
fn pcm_16k(bytes: &[u8]) -> Result<Vec<f32>, String> {
    if let Some((rate, pcm_le)) = pcm16_mono_slice(bytes) {
        return Ok(resample_le_i16_mono_to_16k(pcm_le, rate));
    }
    let mut wav = hound::WavReader::new(std::io::Cursor::new(bytes)).map_err(|e| format!("Audio no válido: {e}"))?;
    let spec = wav.spec();
    let channels = usize::from(spec.channels.max(1));
    if channels == 1 {
        let mono: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Float => wav.samples::<f32>().filter_map(Result::ok).collect(),
            hound::SampleFormat::Int => {
                let inv = 1.0f32 / (1i64 << (spec.bits_per_sample.max(1) - 1)) as f32;
                wav.samples::<i32>().filter_map(Result::ok).map(|s| s as f32 * inv).collect()
            }
        };
        return Ok(resample(&mono, spec.sample_rate));
    }
    let interleaved: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => wav.samples::<f32>().filter_map(Result::ok).collect(),
        hound::SampleFormat::Int => {
            let inv = 1.0f32 / (1i64 << (spec.bits_per_sample.max(1) - 1)) as f32;
            wav.samples::<i32>().filter_map(Result::ok).map(|s| s as f32 * inv).collect()
        }
    };
    let inv_ch = 1.0f32 / channels as f32;
    let mono: Vec<f32> = interleaved
        .chunks(channels)
        .map(|f| f.iter().sum::<f32>() * if f.len() == channels { inv_ch } else { 1.0 / f.len() as f32 })
        .collect();
    Ok(resample(&mono, spec.sample_rate))
}

#[inline]
fn sinc_blackman(t: f64, cutoff: f64, width: f64) -> f64 {
    let x = std::f64::consts::PI * cutoff * t;
    let sinc = if x.abs() < 1e-9 { 1.0 } else { x.sin() / x };
    let u = std::f64::consts::PI * t / width;
    sinc * (0.42 + 0.5 * u.cos() + 0.08 * (2.0 * u).cos())
}

#[inline(always)]
fn dot_f32(window: &[f32], taps: &[f32]) -> f32 {
    let mut s0 = 0.0f32;
    let mut s1 = 0.0f32;
    let mut s2 = 0.0f32;
    let mut s3 = 0.0f32;
    let mut ws = window.chunks_exact(4);
    let mut ts = taps.chunks_exact(4);
    for (w, t) in ws.by_ref().zip(ts.by_ref()) {
        s0 += w[0] * t[0];
        s1 += w[1] * t[1];
        s2 += w[2] * t[2];
        s3 += w[3] * t[3];
    }
    let mut sum = (s0 + s1) + (s2 + s3);
    for (&w, &t) in ws.remainder().iter().zip(ts.remainder()) {
        sum += w * t;
    }
    sum
}

#[inline(always)]
fn dot_le_i16(bytes: &[u8], taps_scaled: &[f32]) -> f32 {
    let mut s0 = 0.0f32;
    let mut s1 = 0.0f32;
    let mut s2 = 0.0f32;
    let mut s3 = 0.0f32;
    let mut bs = bytes.chunks_exact(8);
    let mut ts = taps_scaled.chunks_exact(4);
    for (b, t) in bs.by_ref().zip(ts.by_ref()) {
        s0 += i16::from_le_bytes([b[0], b[1]]) as f32 * t[0];
        s1 += i16::from_le_bytes([b[2], b[3]]) as f32 * t[1];
        s2 += i16::from_le_bytes([b[4], b[5]]) as f32 * t[2];
        s3 += i16::from_le_bytes([b[6], b[7]]) as f32 * t[3];
    }
    let mut sum = (s0 + s1) + (s2 + s3);
    for (b, &t) in bs.remainder().chunks_exact(2).zip(ts.remainder()) {
        sum += i16::from_le_bytes([b[0], b[1]]) as f32 * t;
    }
    sum
}

#[inline]
fn edge_sample_f32(input: &[f32], center: f64, first: i64, last: i64, cutoff: f64, width: f64) -> f32 {
    let lo = first.max(0) as usize;
    let hi = last.min(input.len() as i64 - 1) as usize;
    let (mut sum, mut weights) = (0.0f64, 0.0f64);
    for (offset, &sample) in input[lo..=hi].iter().enumerate() {
        let w = sinc_blackman((lo + offset) as f64 - center, cutoff, width);
        sum += f64::from(sample) * w;
        weights += w;
    }
    if weights == 0.0 { 0.0 } else { (sum / weights) as f32 }
}

#[inline]
fn edge_sample_le_i16(pcm_le: &[u8], n: usize, center: f64, first: i64, last: i64, cutoff: f64, width: f64) -> f32 {
    let lo = first.max(0) as usize;
    let hi = last.min(n as i64 - 1) as usize;
    let (mut sum, mut weights) = (0.0f64, 0.0f64);
    for k in lo..=hi {
        let s = i16::from_le_bytes([pcm_le[k * 2], pcm_le[k * 2 + 1]]);
        let w = sinc_blackman(k as f64 - center, cutoff, width);
        sum += (f64::from(s) / 32768.0) * w;
        weights += w;
    }
    if weights == 0.0 { 0.0 } else { (sum / weights) as f32 }
}

const FIR_48K_HALF: usize = 50;
const FIR_48K_TAPS: usize = FIR_48K_HALF * 2 + 1;

struct Fir48k {
    taps: [f32; FIR_48K_TAPS],
    taps_i16: [f32; FIR_48K_TAPS],
    cutoff: f64,
    width: f64,
}

fn fir_48k() -> &'static Fir48k {
    static FIR: OnceLock<Fir48k> = OnceLock::new();
    FIR.get_or_init(|| {
        let cutoff = (16_000.0 / 48_000.0) * 0.95;
        let width = 16.0 / cutoff;
        let mut raw = [0.0f64; FIR_48K_TAPS];
        let mut total = 0.0f64;
        for (idx, slot) in raw.iter_mut().enumerate() {
            let offset = idx as i64 - FIR_48K_HALF as i64;
            let w = sinc_blackman(offset as f64, cutoff, width);
            *slot = w;
            total += w;
        }
        let mut taps = [0.0f32; FIR_48K_TAPS];
        let mut taps_i16 = [0.0f32; FIR_48K_TAPS];
        for idx in 0..FIR_48K_TAPS {
            let norm = raw[idx] / total;
            taps[idx] = norm as f32;
            taps_i16[idx] = (norm / 32768.0) as f32;
        }
        Fir48k { taps, taps_i16, cutoff, width }
    })
}

struct PolyphaseTable {
    up: usize,
    step_q: i64,
    step_r: usize,
    stride: usize,
    meta: Vec<(i64, usize)>,
    taps: Vec<f32>,
    taps_i16: Vec<f32>,
    cutoff: f64,
    width: f64,
}

fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

impl PolyphaseTable {
    fn build(rate: u32) -> Self {
        let g = gcd_u64(u64::from(rate), 16_000);
        let up = (16_000 / g) as usize;
        let down = u64::from(rate) / g;
        let ratio = 16_000.0 / f64::from(rate);
        let cutoff = ratio.min(1.0) * 0.95;
        let width = 16.0 / cutoff;
        let mut meta = Vec::with_capacity(up);
        let mut stride = 0usize;
        for phase in 0..up {
            let fraction = phase as f64 / up as f64;
            let low = (fraction - width).ceil() as i64;
            let high = (fraction + width).floor() as i64;
            let len = (high - low + 1).max(0) as usize;
            stride = stride.max(len);
            meta.push((low, len));
        }
        let mut taps = vec![0.0f32; up * stride];
        let mut taps_i16 = vec![0.0f32; up * stride];
        let mut raw = Vec::with_capacity(stride);
        for (phase, &(low, len)) in meta.iter().enumerate() {
            let fraction = phase as f64 / up as f64;
            raw.clear();
            let mut total = 0.0f64;
            for j in 0..len {
                let w = sinc_blackman((low + j as i64) as f64 - fraction, cutoff, width);
                raw.push(w);
                total += w;
            }
            let row = phase * stride;
            for (j, &w) in raw.iter().enumerate() {
                let norm = w / total;
                taps[row + j] = norm as f32;
                taps_i16[row + j] = (norm / 32768.0) as f32;
            }
        }
        Self {
            up,
            step_q: (down / up as u64) as i64,
            step_r: (down % up as u64) as usize,
            stride,
            meta,
            taps,
            taps_i16,
            cutoff,
            width,
        }
    }
}

fn cached_polyphase(rate: u32) -> Option<Arc<PolyphaseTable>> {
    // Lock-free OnceLock tables for standard capture rates.
    macro_rules! fast_table {
        ($rate:expr) => {{
            static TABLE: OnceLock<Arc<PolyphaseTable>> = OnceLock::new();
            Some(Arc::clone(TABLE.get_or_init(|| Arc::new(PolyphaseTable::build($rate)))))
        }};
    }
    match rate {
        44_100 => return fast_table!(44_100),
        96_000 => return fast_table!(96_000),
        32_000 => return fast_table!(32_000),
        24_000 => return fast_table!(24_000),
        22_050 => return fast_table!(22_050),
        8_000 => return fast_table!(8_000),
        _ => {}
    }
    let up = 16_000 / gcd_u64(u64::from(rate), 16_000);
    if up > 1024 {
        return None;
    }
    static EXTRA: OnceLock<Mutex<HashMap<u32, Arc<PolyphaseTable>>>> = OnceLock::new();
    let cache = EXTRA.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(table) = guard.get(&rate) {
        return Some(Arc::clone(table));
    }
    let table = Arc::new(PolyphaseTable::build(rate));
    if guard.len() < 16 {
        guard.insert(rate, Arc::clone(&table));
    }
    Some(table)
}

/// Direct 16-bit mono little-endian PCM to 16 kHz mono f32 resampler without
/// intermediate `Vec<f32>` allocations. Uses a direct 3:1 low-pass FIR for 48 kHz
/// and cached flat f32 polyphase tap tables for other standard rates.
pub(crate) fn resample_le_i16_mono_to_16k(pcm_le: &[u8], rate: u32) -> Vec<f32> {
    let n = pcm_le.len() / 2;
    if n == 0 {
        return Vec::new();
    }
    if rate == 16_000 || rate == 0 {
        const INV: f32 = 1.0 / 32768.0;
        let mut out = Vec::with_capacity(n);
        for pair in pcm_le.chunks_exact(2) {
            out.push(i16::from_le_bytes([pair[0], pair[1]]) as f32 * INV);
        }
        return out;
    }
    if rate == 48_000 {
        let fir = fir_48k();
        let count = (n as f64 * (16_000.0 / 48_000.0)).floor() as usize;
        let mut out = Vec::with_capacity(count);
        let first_interior = if n > FIR_48K_HALF {
            ((FIR_48K_HALF + 2) / 3).min(count)
        } else {
            count
        };
        let end_interior = if n > FIR_48K_HALF {
            ((n - FIR_48K_HALF - 1) / 3 + 1).min(count).max(first_interior)
        } else {
            count
        };
        for i in 0..first_interior {
            let base = (i * 3) as i64;
            out.push(edge_sample_le_i16(
                pcm_le,
                n,
                base as f64,
                base - FIR_48K_HALF as i64,
                base + FIR_48K_HALF as i64,
                fir.cutoff,
                fir.width,
            ));
        }
        for i in first_interior..end_interior {
            let base = i * 3;
            let start = (base - FIR_48K_HALF) * 2;
            let end = (base + FIR_48K_HALF + 1) * 2;
            out.push(dot_le_i16(&pcm_le[start..end], &fir.taps_i16));
        }
        for i in end_interior..count {
            let base = (i * 3) as i64;
            out.push(edge_sample_le_i16(
                pcm_le,
                n,
                base as f64,
                base - FIR_48K_HALF as i64,
                base + FIR_48K_HALF as i64,
                fir.cutoff,
                fir.width,
            ));
        }
        return out;
    }
    if let Some(table) = cached_polyphase(rate) {
        let count = (n as f64 * (16_000.0 / f64::from(rate))).floor() as usize;
        let mut out = Vec::with_capacity(count);
        let mut base = 0i64;
        let mut phase = 0usize;
        let last_valid = n as i64 - 1;
        for _ in 0..count {
            let (low, len) = table.meta[phase];
            let first = base + low;
            let last = first + len as i64 - 1;
            if first >= 0 && last <= last_valid {
                let row = phase * table.stride;
                let taps = &table.taps_i16[row..row + len];
                let slice = &pcm_le[(first as usize) * 2..(last as usize + 1) * 2];
                out.push(dot_le_i16(slice, taps));
            } else {
                let center = base as f64 + phase as f64 / table.up as f64;
                out.push(edge_sample_le_i16(pcm_le, n, center, first, last, table.cutoff, table.width));
            }
            base += table.step_q;
            phase += table.step_r;
            if phase >= table.up {
                phase -= table.up;
                base += 1;
            }
        }
        return out;
    }
    const INV: f32 = 1.0 / 32768.0;
    let mono: Vec<f32> = pcm_le
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 * INV)
        .collect();
    resample(&mono, rate)
}

// Band-limited Blackman-sinc resampling in f32:
// - 48 kHz -> 16 kHz uses a direct 3:1 FIR decimation kernel (no phase table or HashMap).
// - Other standard rates reuse a cached flat f32 polyphase table (OnceLock) with
//   incremental phase stepping (zero divisions and zero HashMap lookups per sample).
fn resample(input: &[f32], rate: u32) -> Vec<f32> {
    if rate == 16_000 || rate == 0 || input.is_empty() {
        return input.to_vec();
    }
    let n = input.len();
    if rate == 48_000 {
        let fir = fir_48k();
        let count = (n as f64 * (16_000.0 / 48_000.0)).floor() as usize;
        let mut out = Vec::with_capacity(count);
        let first_interior = if n > FIR_48K_HALF {
            ((FIR_48K_HALF + 2) / 3).min(count)
        } else {
            count
        };
        let end_interior = if n > FIR_48K_HALF {
            ((n - FIR_48K_HALF - 1) / 3 + 1).min(count).max(first_interior)
        } else {
            count
        };
        for i in 0..first_interior {
            let base = (i * 3) as i64;
            out.push(edge_sample_f32(
                input,
                base as f64,
                base - FIR_48K_HALF as i64,
                base + FIR_48K_HALF as i64,
                fir.cutoff,
                fir.width,
            ));
        }
        for i in first_interior..end_interior {
            let base = i * 3;
            out.push(dot_f32(&input[base - FIR_48K_HALF..base + FIR_48K_HALF + 1], &fir.taps));
        }
        for i in end_interior..count {
            let base = (i * 3) as i64;
            out.push(edge_sample_f32(
                input,
                base as f64,
                base - FIR_48K_HALF as i64,
                base + FIR_48K_HALF as i64,
                fir.cutoff,
                fir.width,
            ));
        }
        return out;
    }
    if let Some(table) = cached_polyphase(rate) {
        let count = (n as f64 * (16_000.0 / f64::from(rate))).floor() as usize;
        let mut out = Vec::with_capacity(count);
        let mut base = 0i64;
        let mut phase = 0usize;
        let last_valid = n as i64 - 1;
        for _ in 0..count {
            let (low, len) = table.meta[phase];
            let first = base + low;
            let last = first + len as i64 - 1;
            if first >= 0 && last <= last_valid {
                let row = phase * table.stride;
                let taps = &table.taps[row..row + len];
                out.push(dot_f32(&input[first as usize..=last as usize], taps));
            } else {
                let center = base as f64 + phase as f64 / table.up as f64;
                out.push(edge_sample_f32(input, center, first, last, table.cutoff, table.width));
            }
            base += table.step_q;
            phase += table.step_r;
            if phase >= table.up {
                phase -= table.up;
                base += 1;
            }
        }
        return out;
    }
    let ratio = 16_000.0 / f64::from(rate);
    let cutoff = ratio.min(1.0) * 0.95;
    let width = 16.0 / cutoff;
    let count = (n as f64 * ratio).floor() as usize;
    (0..count)
        .map(|i| {
            let center = i as f64 / ratio;
            let first = (center - width).ceil() as i64;
            let last = (center + width).floor() as i64;
            edge_sample_f32(input, center, first, last, cutoff, width)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampling_keeps_duration_and_level() {
        let tone: Vec<f32> = (0..48_000).map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5).collect();
        let out = resample(&tone, 48_000);
        assert_eq!(out.len(), 16_000);
        let peak = out.iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!((0.45..=0.52).contains(&peak), "{peak}");
        assert_eq!(resample(&tone[..10], 16_000).len(), 10);
        assert_eq!(resample(&tone[..100], 8_000).len(), 200);
    }

    /// The original per-sample windowed sinc, kept to pin the cached-phase version to it.
    fn resample_reference(input: &[f32], rate: u32) -> Vec<f32> {
        let ratio = 16_000.0 / rate as f64;
        let cutoff = ratio.min(1.0) * 0.95;
        let width = 16.0 / cutoff;
        let count = (input.len() as f64 * ratio).floor() as usize;
        (0..count)
            .map(|i| {
                let center = i as f64 / ratio;
                let first = (center - width).ceil().max(0.0) as usize;
                let last = ((center + width).floor() as usize).min(input.len() - 1);
                let (mut sum, mut weights) = (0.0f64, 0.0f64);
                for (k, sample) in input.iter().enumerate().take(last + 1).skip(first) {
                    let t = k as f64 - center;
                    let x = std::f64::consts::PI * cutoff * t;
                    let sinc = if x.abs() < 1e-9 { 1.0 } else { x.sin() / x };
                    let u = std::f64::consts::PI * t / width;
                    let window = 0.42 + 0.5 * u.cos() + 0.08 * (2.0 * u).cos();
                    sum += f64::from(*sample) * sinc * window;
                    weights += sinc * window;
                }
                (sum / weights) as f32
            })
            .collect()
    }

    #[test]
    fn cached_phase_resampling_matches_the_per_sample_kernel() {
        for rate in [48_000u32, 44_100, 32_000, 22_050, 8_000] {
            let signal: Vec<f32> = (0..rate as usize / 2)
                .map(|i| (i as f32 * 0.05).sin() * 0.3 + (i as f32 * 0.31).sin() * 0.1 + ((i * 7919) % 101) as f32 / 1_000.0)
                .collect();
            let (fast, reference) = (resample(&signal, rate), resample_reference(&signal, rate));
            assert_eq!(fast.len(), reference.len(), "{rate}");
            let worst = fast.iter().zip(&reference).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
            assert!(worst < 1e-5, "{rate} Hz differs by {worst}");
        }
    }

    #[test]
    fn resampling_rejects_frequencies_above_the_new_nyquist() {
        // 11 kHz cannot exist at 16 kHz; a box average folds it back to 5 kHz.
        let hiss: Vec<f32> = (0..48_000).map(|i| (i as f32 * 11_000.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5).collect();
        let out = resample(&hiss, 48_000);
        let rms = (out[1_000..15_000].iter().map(|s| s * s).sum::<f32>() / 14_000.0).sqrt();
        assert!(rms < 0.01, "{rms}");
    }

    #[test]
    fn catalog_ids_are_unique_and_pinned() {
        for model in MODELS {
            assert_eq!(MODELS.iter().filter(|m| m.id == model.id).count(), 1);
            assert_eq!(model.sha256.len(), 64);
            assert_eq!(model.revision.len(), 40);
        }
    }
}
