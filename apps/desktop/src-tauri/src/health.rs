use crate::{
    engine::Engine,
    storage::{Settings, Store},
};
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{Manager, State};
pub struct Health {
    beats: Mutex<HashMap<String, Instant>>,
    restarts: Mutex<Vec<Instant>>,
}
#[tauri::command]
pub fn ui_heartbeat(window: tauri::WebviewWindow, health: State<Health>) {
    if let Ok(mut beats) = health.beats.lock() {
        beats.insert(window.label().into(), Instant::now());
    }
}
pub fn busy(phase: &str) -> bool {
    ["recording", "paused", "processing"].contains(&phase)
}
fn stale_heartbeat(beat: Option<&mut Instant>, reset: bool) -> bool {
    let Some(beat) = beat else { return false; };
    if reset { *beat = Instant::now(); }
    beat.elapsed() > Duration::from_secs(30)
}
fn monitored_window(visible: bool, minimized: bool) -> bool {
    // Windows keeps WS_VISIBLE set while minimized; its WebView may suspend
    // document heartbeats. Treat restore like show, with a fresh grace period.
    visible && !minimized
}
#[cfg(test)]
mod tests {
    #[test]
    fn minimized_windows_get_a_fresh_watchdog_grace_on_restore() {
        assert!(!super::monitored_window(false, false));
        assert!(!super::monitored_window(true, true));
        assert!(super::monitored_window(true, false));
        let mut old = std::time::Instant::now() - std::time::Duration::from_secs(60);
        assert!(!super::stale_heartbeat(Some(&mut old), true));
        assert!(!super::stale_heartbeat(Some(&mut old), false));
    }
    #[test]
    fn never_reload_during_audio_work() {
        for phase in ["recording", "paused", "processing"] {
            assert!(super::busy(phase));
        }
        assert!(!super::busy("idle"));
    }
    #[test]
    fn watchdog_requires_opt_in_and_resets_on_show_or_recording() {
        assert!(!super::stale_heartbeat(None, false));
        let mut old = std::time::Instant::now() - std::time::Duration::from_secs(60);
        assert!(super::stale_heartbeat(Some(&mut old), false));
        assert!(!super::stale_heartbeat(Some(&mut old), true));
        assert!(!super::stale_heartbeat(Some(&mut old), false));
    }
}
#[tauri::command]
pub fn restart_app(app: tauri::AppHandle) -> Result<(), String> {
    if crate::screen::busy(&app) {
        return Err("Termina la grabacion de pantalla antes de reiniciar".into());
    }
    if busy(&app.state::<Engine>().recorder.snapshot().phase)
        || app
            .state::<Engine>()
            .processing
            .load(std::sync::atomic::Ordering::SeqCst)
    {
        return Err("Termina o guarda la grabacion antes de reiniciar".into());
    }
    crate::engine::shutdown(&app);
    crate::lifecycle::record("Manual restart requested");
    app.restart();
}
pub fn start(app: &tauri::AppHandle) {
    app.manage(Health {
        beats: Mutex::new(HashMap::new()),
        restarts: Mutex::new(vec![]),
    });
    let app = app.clone();
    std::thread::spawn(move || {
        let mut visible = std::collections::HashSet::new();
        loop {
            std::thread::sleep(Duration::from_secs(3));
            let enabled = app
                .state::<Store>()
                .get::<Settings>("settings")
                .map(|s| s.watchdog)
                .unwrap_or(false);
            // Skip main-thread visibility queries across all windows when the watchdog is off.
            if !enabled {
                visible.clear();
                continue;
            }
            let occupied = busy(&app.state::<Engine>().recorder.snapshot().phase)
                || crate::screen::busy(&app)
                || app
                    .state::<Engine>()
                    .processing
                    .load(std::sync::atomic::Ordering::SeqCst);
            let health = app.state::<Health>();
            let windows = app.webview_windows();
            visible.retain(|label| windows.contains_key(label));
            if let Ok(mut beats) = health.beats.lock() { beats.retain(|label, _| windows.contains_key(label)); }
            for (label, window) in windows {
                if !monitored_window(window.is_visible().unwrap_or(false), window.is_minimized().unwrap_or(false)) {
                    visible.remove(&label);
                    continue;
                }
                let first = visible.insert(label.clone());
                let stale = {
                    let mut beats = match health.beats.lock() {
                        Ok(b) => b,
                        Err(_) => continue,
                    };
                    // Auxiliary editors do not implement heartbeats; silence is not a hang.
                    stale_heartbeat(beats.get_mut(&label), first || occupied || !enabled)
                };
                if stale {
                    let mut attempts = match health.restarts.lock() {
                        Ok(a) => a,
                        Err(_) => continue,
                    };
                    attempts.retain(|a| a.elapsed() < Duration::from_secs(600));
                    if attempts.len() >= 2 {
                        continue;
                    }
                    attempts.push(Instant::now());
                    // Reload only the unresponsive renderer, never stop the audio engine.
                    let _ = app
                        .state::<Store>()
                        .event("UI sin respuesta: recargando ventana (audio intacto)");
                    if let Ok(url) = window.url() {
                        let _ = window.navigate(url);
                    }
                    if let Ok(mut b) = health.beats.lock() {
                        b.insert(label, Instant::now());
                    }
                }
            }
        }
    });
}
