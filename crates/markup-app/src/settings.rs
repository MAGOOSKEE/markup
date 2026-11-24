//! Preferences kept between sessions.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub dark: bool,
    pub font: String,
    pub size: f32,
    pub zoom: f32,
    pub hover_reveal: bool,
    pub outline: bool,
    pub ai_access: bool,
    pub recent: Vec<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dark: false,
            font: crate::theme::DEFAULT_FONT.to_owned(),
            size: 16.0,
            zoom: 1.0,
            hover_reveal: false,
            outline: true,
            ai_access: false,
            recent: Vec::new(),
        }
    }
}

pub fn folder() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("Markup"))
}

impl Settings {
    pub fn load() -> Self {
        let read = || serde_json::from_slice(&std::fs::read(folder()?.join("settings.json")).ok()?).ok();
        let mut s: Self = read().unwrap_or_default();
        s.size = s.size.clamp(10.0, 32.0);
        s.zoom = s.zoom.clamp(0.5, 2.5);
        s
    }

    pub fn store(&self) {
        // Tests must not touch the preferences of whoever runs them.
        if cfg!(test) {
            return;
        }
        let Some(dir) = folder() else { return };
        let Ok(text) = serde_json::to_vec_pretty(self) else { return };
        if std::fs::create_dir_all(&dir).is_ok() {
            let _ = std::fs::write(dir.join("settings.json"), text);
        }
    }
}
