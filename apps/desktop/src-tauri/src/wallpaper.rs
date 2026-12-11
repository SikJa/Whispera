use image::{ImageFormat, ImageReader, Limits};
use std::{fs, io::Cursor, path::PathBuf};
use tauri::{http::{Method, Response, StatusCode}, WebviewWindow};

pub const SCHEME: &str = "whispera-wallpaper";
const MAX_BYTES: usize = 12 * 1024 * 1024;

fn path(id: &str) -> Option<PathBuf> {
    let id = uuid::Uuid::parse_str(id).ok()?;
    Some(crate::profile::data_directory().ok()?.join("wallpaper").join(format!("{id}.png")))
}

#[tauri::command]
pub async fn settings_wallpaper_store(window: WebviewWindow, request: tauri::ipc::Request<'_>) -> Result<String, String> {
    if window.label() != "main" { return Err("Ventana inválida".into()); }
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err("Imagen inválida".into()); };
    if bytes.len() > MAX_BYTES { return Err("La imagen es demasiado grande".into()); }
    let bytes = bytes.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut reader = ImageReader::with_format(Cursor::new(&bytes), ImageFormat::Png);
        let mut limits = Limits::default();
        limits.max_image_width = Some(1920);
        limits.max_image_height = Some(1200);
        limits.max_alloc = Some(20 * 1024 * 1024);
        reader.limits(limits);
        reader.decode().map_err(|_| "No se pudo leer la imagen de fondo")?;
        let id = uuid::Uuid::new_v4().to_string();
        let file = path(&id).ok_or("El perfil de Whispera no está disponible")?;
        fs::create_dir_all(file.parent().ok_or("Carpeta de fondo inválida")?).map_err(|e| e.to_string())?;
        crate::audio::write_new_fast(&file, &bytes)?;
        Ok(id)
    }).await.map_err(|e| e.to_string())?
}

pub fn remove_replaced(previous: &str, current: &str) {
    if previous != current {
        if let Some(file) = path(previous) { let _ = fs::remove_file(file); }
    }
}

pub fn serve(
    context: tauri::UriSchemeContext<'_, tauri::Wry>,
    request: tauri::http::Request<Vec<u8>>,
    responder: tauri::UriSchemeResponder,
) {
    let file = (context.webview_label() == "main" && request.method() == Method::GET)
        .then(|| request.uri().path().strip_prefix('/').and_then(path))
        .flatten();
    tauri::async_runtime::spawn_blocking(move || {
        let response = match file.and_then(|file| fs::read(file).ok()) {
            Some(bytes) => Response::builder()
                .header("Content-Type", "image/png")
                .header("Cache-Control", "private, max-age=86400, immutable")
                .body(bytes),
            None => Response::builder().status(StatusCode::NOT_FOUND).body(Vec::new()),
        };
        responder.respond(response.unwrap_or_default());
    });
}
