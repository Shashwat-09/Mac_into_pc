//! Sound of single apps, and where the sound goes. The work is in vt_system::mixer.
use crate::commands::run;
use vt_system::mixer::{self, AppSound, Output};

#[tauri::command]
pub async fn sound_apps() -> Result<Vec<AppSound>, String> { run(|| Ok(mixer::apps())).await }

/// `level` 0 to 100 or null, `muted` or null: null stays as it is.
#[tauri::command]
pub async fn sound_set_app(id: String, level: Option<f64>, muted: Option<bool>) -> Result<(), String> {
    if level.is_some_and(|l| !(0.0..=100.0).contains(&l)) { return Err("Volume cannot be set to that.".into()); }
    run(move || mixer::set_app(&id, level.map(|l| l.round() as u8), muted)).await
}

#[tauri::command]
pub async fn sound_outputs() -> Result<Vec<Output>, String> { run(|| Ok(mixer::outputs())).await }

#[tauri::command]
pub async fn sound_set_output(id: String) -> Result<(), String> { run(move || mixer::set_output(&id)).await }
