//! Local offline settings persistence (%LOCALAPPDATA%\Hirari\settings.json).

use std::fs;
use std::path::PathBuf;

use hirari_reader::FontPreset;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Kinari,
    Yodoku,
}

impl Theme {
    pub fn is_dark(self) -> bool {
        matches!(self, Theme::Yodoku)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UserSettings {
    pub theme: Theme,
    pub hover_highlight: bool,
    pub default_js_enabled: bool,
    pub reader_font: FontPreset,
    pub reader_font_size: u16,
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            theme: Theme::Kinari,
            hover_highlight: true,
            default_js_enabled: true,
            reader_font: FontPreset::BizUdpMincho,
            reader_font_size: 19,
        }
    }
}

pub fn settings_path() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local).join("Hirari").join("settings.json");
    }
    PathBuf::from("settings.json")
}

impl UserSettings {
    pub fn load() -> Self {
        let path = settings_path();
        fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let path = settings_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(&path, json);
        }
    }
}
