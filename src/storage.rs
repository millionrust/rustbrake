//! State JSON persistence in the platform data directory.

use std::fs;
use std::io;
use std::path::PathBuf;

use crate::models::SavedState;

const STATE_FILE: &str = "state.json";

pub fn data_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("rustbrake"))
}

fn state_path() -> Option<PathBuf> {
    data_dir().map(|d| d.join(STATE_FILE))
}

pub fn load_saved_state() -> io::Result<SavedState> {
    let Some(path) = state_path() else {
        return Ok(SavedState::default());
    };
    if !path.exists() {
        return Ok(SavedState::default());
    }
    let bytes = fs::read(&path)?;
    let state = serde_json::from_slice::<SavedState>(&bytes).unwrap_or_default();
    Ok(state)
}

pub fn save_saved_state(state: &SavedState) -> io::Result<()> {
    let Some(dir) = data_dir() else {
        return Ok(());
    };
    fs::create_dir_all(&dir)?;
    let bytes = serde_json::to_vec_pretty(state)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    fs::write(dir.join(STATE_FILE), bytes)
}
