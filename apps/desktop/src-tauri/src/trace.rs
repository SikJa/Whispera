//! Where one dictation spent its time, from the stop shortcut to the paste.
//! Stages are kept in memory and reported as a single diagnostic line, so that
//! measuring adds no disk write to the path it measures.
use std::{sync::Mutex, time::Instant};

static ACTIVE: Mutex<Option<(Instant, Vec<(&'static str, u128)>)>> = Mutex::new(None);

pub fn begin() {
    if let Ok(mut active) = ACTIVE.lock() {
        *active = Some((Instant::now(), Vec::new()));
    }
}

/// Records the time since `begin`. Outside a dictation (file imports, video
/// transcripts) there is no trace and this does nothing.
pub fn mark(stage: &'static str) {
    if let Ok(mut active) = ACTIVE.lock() {
        if let Some((started, stages)) = active.as_mut() {
            if stages.len() < 32 {
                stages.push((stage, started.elapsed().as_millis()));
            }
        }
    }
}

/// Ends the trace: "cola 201 · cierre 214 · …", each stage in milliseconds since the stop.
pub fn finish() -> String {
    let stages = ACTIVE.lock().ok().and_then(|mut active| active.take()).map(|(_, stages)| stages).unwrap_or_default();
    stages.iter().map(|(stage, at)| format!("{stage} {at}")).collect::<Vec<_>>().join(" · ")
}

#[cfg(test)]
mod tests {
    #[test]
    fn stages_are_reported_once_and_only_inside_a_trace() {
        // One test owns the shared trace; parallel tests never begin one.
        super::finish();
        super::mark("ignorada");
        assert_eq!(super::finish(), "");
        super::begin();
        super::mark("cola");
        super::mark("texto");
        let line = super::finish();
        assert!(line.starts_with("cola ") && line.contains(" · texto "), "{line}");
        assert_eq!(super::finish(), "");
    }
}
