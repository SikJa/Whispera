use crate::storage::Settings;
#[cfg(target_os = "windows")]
use windows::{
    core::PCWSTR,
    Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC},
};
pub fn play(settings: &Settings, stop: bool) {
    if !settings.sounds {
        return;
    }
    macro_rules! pair {
        ($name:literal) => {
            if stop {
                include_bytes!(concat!("../../public/sound-lab/", $name, "-stop.wav")).as_slice()
            } else {
                include_bytes!(concat!("../../public/sound-lab/", $name, "-start.wav")).as_slice()
            }
        };
    }
    let data: &'static [u8] = match settings.sound_theme.as_str() {
        "pop" => pair!("pop"),
        "marimba" => pair!("marimba"),
        "gota" => pair!("gota"),
        "madera" => pair!("madera"),
        "seda" => pair!("seda"),
        "pulso" => pair!("pulso"),
        "orbita" => pair!("orbita"),
        "tecla" => pair!("tecla"),
        "destello" => pair!("destello"),
        _ => pair!("cristal"),
    };
    // Play synchronously on a background thread: SND_MEMORY must not be combined
    // with SND_ASYNC, and WAV decoding/caching happens off the dictation start path.
    let _ = std::thread::Builder::new()
        .name("whispera-sound".into())
        .spawn(move || unsafe {
            let Ok(data) = cached_quiet_wav(data) else {
                return;
            };
            #[cfg(target_os = "windows")]
            let _ = PlaySoundW(
                PCWSTR(data.as_ptr().cast()),
                None,
                SND_MEMORY | SND_SYNC | SND_NODEFAULT,
            );
            #[cfg(target_os = "macos")]
            {
                unsafe extern "C" {
                    fn whispera_sound_play(bytes: *const u8, length: usize) -> i32;
                }
                if whispera_sound_play(data.as_ptr(), data.len()) != 0 {
                    eprintln!("Whispera: macOS no pudo reproducir el sonido seleccionado");
                }
            }
        });
}
/// Decodes and scales each embedded WAV once per process instead of on every dictation.
fn cached_quiet_wav(data: &'static [u8]) -> Result<std::sync::Arc<Vec<u8>>, String> {
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex, OnceLock},
    };
    static CACHE: OnceLock<Mutex<HashMap<usize, Arc<Vec<u8>>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = data.as_ptr() as usize;
    if let Ok(map) = cache.lock() {
        if let Some(wav) = map.get(&key) {
            return Ok(Arc::clone(wav));
        }
    }
    let wav = Arc::new(quiet_wav(data)?);
    if let Ok(mut map) = cache.lock() {
        map.insert(key, Arc::clone(&wav));
    }
    Ok(wav)
}
fn quiet_wav(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut reader =
        hound::WavReader::new(std::io::Cursor::new(data)).map_err(|e| e.to_string())?;
    let spec = reader.spec();
    let mut output = std::io::Cursor::new(Vec::with_capacity(data.len()));
    {
        let mut writer = hound::WavWriter::new(
            &mut output,
            hound::WavSpec {
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
                ..spec
            },
        )
        .map_err(|e| e.to_string())?;
        if spec.sample_format == hound::SampleFormat::Float {
            for sample in reader.samples::<f32>() {
                let s = sample.map_err(|e| e.to_string())? as f64;
                writer
                    .write_sample((s.clamp(-1., 1.) * 0.35 * 32767.) as i16)
                    .map_err(|e| e.to_string())?;
            }
        } else {
            let max = 2f64.powi(spec.bits_per_sample as i32 - 1);
            for sample in reader.samples::<i32>() {
                let s = sample.map_err(|e| e.to_string())? as f64 / max;
                writer
                    .write_sample((s.clamp(-1., 1.) * 0.35 * 32767.) as i16)
                    .map_err(|e| e.to_string())?;
            }
        }
        writer.finalize().map_err(|e| e.to_string())?;
    }
    Ok(output.into_inner())
}
#[cfg(test)]
mod tests {
    #[test]
    fn selected_sound_is_decodable_at_preview_volume() {
        for data in [
            include_bytes!("../../public/sound-lab/cristal-start.wav").as_slice(),
            include_bytes!("../../public/sound-lab/pop-start.wav").as_slice(),
        ] {
            let wav = super::quiet_wav(data).unwrap();
            assert!(
                hound::WavReader::new(std::io::Cursor::new(wav))
                    .unwrap()
                    .duration()
                    > 0
            );
        }
    }
}
