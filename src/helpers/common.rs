use crate::error::Error;
use directories::ProjectDirs;
use gpui::{Action, KeyBinding};
use schemars::JsonSchema;
use serde::Deserialize;
use std::path::PathBuf;

type Result<T, E = Error> = std::result::Result<T, E>;

pub fn get_or_create_config_dir() -> Result<PathBuf> {
    let project_dirs = ProjectDirs::from("com", "mysqlgpui", "mysql-gpui")
        .ok_or_else(|| Error::Config("Failed to get project directories".to_string()))?;

    let config_dir = project_dirs.config_dir();
    if !config_dir.exists() {
        std::fs::create_dir_all(config_dir)?;
    }
    Ok(config_dir.to_path_buf())
}

pub fn is_development() -> bool {
    cfg!(debug_assertions)
}

pub fn is_windows() -> bool {
    cfg!(target_os = "windows")
}

#[derive(Clone, Copy, PartialEq, Debug, Deserialize, JsonSchema, Action)]
pub enum MenuAction {
    Quit,
    About,
}

pub fn new_hot_keys() -> Vec<KeyBinding> {
    vec![
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-q", MenuAction::Quit, None),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("alt-f4", MenuAction::Quit, None),
    ]
}
