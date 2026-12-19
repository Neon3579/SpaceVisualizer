use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::filter::FilterMode;
use crate::theme::ColorMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Language {
    #[default]
    Ko,
    En,
    Ja,
}

impl Language {
    pub const ALL: [Language; 3] = [Language::Ko, Language::En, Language::Ja];

    /// Detects the user's Windows UI language on first launch so general users worldwide
    /// immediately get a matching interface without manual configuration.
    pub fn detect_system_default() -> Self {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
            let lang_id = unsafe { GetUserDefaultUILanguage() };
            let primary = lang_id & 0x03FF;
            match primary {
                0x12 => Language::Ko, // LANG_KOREAN
                0x11 => Language::Ja, // LANG_JAPANESE
                _ => Language::En,
            }
        }
        #[cfg(not(windows))]
        {
            Language::En
        }
    }

    pub fn native_name(self) -> &'static str {
        match self {
            Language::Ko => "한국어",
            Language::En => "English",
            Language::Ja => "日本語",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Language::Ko => "KO",
            Language::En => "EN",
            Language::Ja => "JA",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SizeUnit {
    /// 1024-based with Windows-style labels (KB / MB / GB / TB)
    #[default]
    BinaryWindows,
    /// 1024-based with strict IEC labels (KiB / MiB / GiB / TiB)
    BinaryIec,
    /// 1000-based SI decimal labels (KB / MB / GB / TB)
    DecimalSi,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StartupBehavior {
    #[default]
    HomeDashboard,
    LastScannedFolder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TileDensity {
    Clean,
    #[default]
    Balanced,
    Detailed,
}

impl TileDensity {
    pub fn min_areas(self) -> (f64, f64) {
        match self {
            TileDensity::Clean => (2200.0, 2800.0),
            TileDensity::Balanced => (1300.0, 1800.0),
            TileDensity::Detailed => (520.0, 720.0),
        }
    }

    pub fn max_siblings(self) -> (usize, usize) {
        match self {
            TileDensity::Clean => (22, 14),
            TileDensity::Balanced => (32, 20),
            TileDensity::Detailed => (64, 38),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CornerStyle {
    #[default]
    Rounded,
    Sharp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PreferredTerminal {
    #[default]
    Auto,
    WindowsTerminal,
    PowerShell,
    Cmd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SavedColorMode {
    #[default]
    VividFolders,
    ByCategory,
}

impl From<SavedColorMode> for ColorMode {
    fn from(v: SavedColorMode) -> Self {
        match v {
            SavedColorMode::VividFolders => ColorMode::VividFolders,
            SavedColorMode::ByCategory => ColorMode::ByCategory,
        }
    }
}

impl From<ColorMode> for SavedColorMode {
    fn from(v: ColorMode) -> Self {
        match v {
            ColorMode::VividFolders => SavedColorMode::VividFolders,
            ColorMode::ByCategory => SavedColorMode::ByCategory,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SavedFilterMode {
    #[default]
    Highlight,
    FilterOnly,
}

impl From<SavedFilterMode> for FilterMode {
    fn from(v: SavedFilterMode) -> Self {
        match v {
            SavedFilterMode::Highlight => FilterMode::Highlight,
            SavedFilterMode::FilterOnly => FilterMode::FilterOnly,
        }
    }
}

impl From<FilterMode> for SavedFilterMode {
    fn from(v: FilterMode) -> Self {
        match v {
            FilterMode::Highlight => SavedFilterMode::Highlight,
            FilterMode::FilterOnly => SavedFilterMode::FilterOnly,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AppSettings {
    // General & Language
    pub language: Language,
    pub size_unit: SizeUnit,
    pub startup: StartupBehavior,
    pub last_scanned_path: Option<String>,

    // Appearance & Treemap
    pub dark_mode: bool,
    pub color_mode: SavedColorMode,
    pub max_depth: u8, // 0 = Auto (3), 1..=4
    pub tile_density: TileDensity,
    pub corner_style: CornerStyle,
    pub show_tile_percentages: bool,
    pub show_sidebar_default: bool,
    pub animations: bool,

    // Scan Engine
    pub worker_threads: u8, // 0 = Auto, or 2 / 4 / 8 / 16
    pub live_preview: bool,
    pub include_hidden: bool,
    pub start_as_admin: bool,
    pub exclude_patterns: Vec<String>,

    // Behavior & Safety
    pub confirm_before_delete: bool,
    pub preferred_terminal: PreferredTerminal,
    pub filter_mode: SavedFilterMode,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: Language::detect_system_default(),
            size_unit: SizeUnit::BinaryWindows,
            startup: StartupBehavior::HomeDashboard,
            last_scanned_path: None,

            dark_mode: true,
            color_mode: SavedColorMode::VividFolders,
            max_depth: 0,
            tile_density: TileDensity::Balanced,
            corner_style: CornerStyle::Rounded,
            show_tile_percentages: true,
            show_sidebar_default: true,
            animations: true,

            worker_threads: 0,
            live_preview: true,
            include_hidden: true,
            start_as_admin: false,
            exclude_patterns: Vec::new(),

            confirm_before_delete: true,
            preferred_terminal: PreferredTerminal::Auto,
            filter_mode: SavedFilterMode::Highlight,
        }
    }
}

impl AppSettings {
    pub fn config_path() -> PathBuf {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata)
                .join("SpaceVisualizer")
                .join("settings.json");
        }
        if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
            return PathBuf::from(home)
                .join(".space_visualizer")
                .join("settings.json");
        }
        PathBuf::from("settings.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        match fs::read_to_string(&path) {
            Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize settings: {e}"))?;
        fs::write(&path, json).map_err(|e| format!("Failed to write settings: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_settings_roundtrip_json() {
        let mut s = AppSettings::default();
        s.language = Language::En;
        s.size_unit = SizeUnit::DecimalSi;
        s.worker_threads = 8;
        s.exclude_patterns = vec!["node_modules".into(), ".git".into()];
        let json = serde_json::to_string(&s).unwrap();
        let back: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(s, back);
    }
}
