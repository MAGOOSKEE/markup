//! Preferences kept between sessions.

use eframe::egui::Theme;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// How the colors are chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    /// Follows the light or dark choice of the operating system, and changes with it.
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub const ALL: [ThemeMode; 3] = [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark];

    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::System => "System",
            ThemeMode::Light => "Light",
            ThemeMode::Dark => "Dark",
        }
    }

    /// Whether dark colors are used, given what the system asks for.
    pub fn is_dark(self, system: Option<Theme>) -> bool {
        match self {
            ThemeMode::System => system == Some(Theme::Dark),
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
        }
    }

    /// The next choice when a button steps through them.
    pub fn next(self) -> Self {
        match self {
            ThemeMode::System => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::System,
        }
    }
}

/// What to do about pictures that are on the web, which tell their site that the page was opened.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WebPictures {
    /// Block them, and ask on each page that has some.
    #[default]
    Ask,
    Never,
    Always,
}

impl WebPictures {
    pub const ALL: [WebPictures; 3] = [WebPictures::Ask, WebPictures::Never, WebPictures::Always];

    pub fn label(self) -> &'static str {
        match self {
            WebPictures::Ask => "Ask me first",
            WebPictures::Never => "Never load them",
            WebPictures::Always => "Always load them",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            WebPictures::Ask => "Blocked until you choose to load them, for each page. Recommended.",
            WebPictures::Never => "Shown as labels. Nothing is ever asked of a site.",
            WebPictures::Always => "Loaded as soon as a page is opened, without asking.",
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeMode,
    pub font: String,
    pub size: f32,
    pub zoom: f32,
    pub hover_reveal: bool,
    pub web_pictures: WebPictures,
    /// Computers whose pictures are loaded without asking.
    pub trusted_hosts: Vec<String>,
    /// Whether typed Markdown turns into formatting as you type.
    pub autoformat: bool,
    pub outline: bool,
    pub ai_access: bool,
    /// Set once the welcome page has been shown on its own.
    pub welcomed: bool,
    /// Whether Markup opens on the home page. Off opens a blank document.
    pub start_home: bool,
    /// The last greeting and tip shown, so that they are not repeated at once.
    pub last_greeting: String,
    pub last_tip: String,
    /// Whether to look for new versions without being asked.
    pub check_updates: bool,
    /// Whether a new version is downloaded when found and installed when Markup closes.
    pub install_updates: bool,
    /// When the last check finished, in seconds since 1970.
    pub last_check: u64,
    /// A version the user chose not to hear about again.
    pub skipped_update: String,
    pub recent: Vec<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            font: crate::theme::DEFAULT_FONT.to_owned(),
            size: 16.0,
            zoom: 1.0,
            hover_reveal: false,
            web_pictures: WebPictures::Ask,
            trusted_hosts: Vec::new(),
            autoformat: true,
            outline: true,
            ai_access: false,
            welcomed: false,
            start_home: true,
            last_greeting: String::new(),
            last_tip: String::new(),
            check_updates: true,
            install_updates: true,
            last_check: 0,
            skipped_update: String::new(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_from_before_the_theme_choice_still_load() {
        let s: Settings = serde_json::from_str(r#"{"dark":true,"size":18.0}"#).expect("loads");
        assert_eq!(s.theme, ThemeMode::System);
        assert_eq!(s.size, 18.0);
        assert!(s.autoformat);
    }

    #[test]
    fn the_theme_is_saved_by_name_and_resolved_against_the_system() {
        let text = serde_json::to_string(&Settings { theme: ThemeMode::Dark, ..Settings::default() }).expect("saves");
        assert!(text.contains(r#""theme":"dark""#), "{text}");
        assert!(ThemeMode::System.is_dark(Some(Theme::Dark)));
        assert!(!ThemeMode::System.is_dark(Some(Theme::Light)));
        assert!(!ThemeMode::System.is_dark(None));
        assert!(ThemeMode::Dark.is_dark(Some(Theme::Light)));
        assert!(!ThemeMode::Light.is_dark(Some(Theme::Dark)));
        assert_eq!(ThemeMode::System.next().next().next(), ThemeMode::System);
    }
}
