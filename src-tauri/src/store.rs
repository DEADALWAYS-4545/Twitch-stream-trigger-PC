use crate::models::PersistedData;
use std::fs;
use std::path::PathBuf;

const APP_DIR_NAME: &str = "com.twitchstreamqueue.pc";
const STATE_FILE_NAME: &str = "state.json";

pub fn state_file_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config").into_os_string()))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(APP_DIR_NAME).join(STATE_FILE_NAME)
}

pub fn load_persisted() -> PersistedData {
    let path = state_file_path();
    match fs::read_to_string(&path) {
        Ok(raw) => serde_json::from_str::<PersistedData>(&raw).unwrap_or_default(),
        Err(_) => PersistedData::default(),
    }
}

pub fn save_persisted(data: &PersistedData) -> Result<(), String> {
    let path = state_file_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {e}"))?;
    }
    let tmp = path.with_extension("json.tmp");
    let json = serde_json::to_string_pretty(data).map_err(|e| format!("Serialize error: {e}"))?;
    fs::write(&tmp, json).map_err(|e| format!("Write error: {e}"))?;
    fs::rename(&tmp, &path).map_err(|e| format!("Rename error: {e}"))?;
    Ok(())
}

pub fn clear_persisted() {
    let path = state_file_path();
    let _ = fs::remove_file(path);
}
