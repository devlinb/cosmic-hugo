// SPDX-License-Identifier: GPL-3.0

use std::{
    fmt::Display,
    path::PathBuf,
    sync::{Arc, LazyLock},
};

use cosmic::{
    Application,
    cosmic_config::{self, Config, CosmicConfigEntry, cosmic_config_derive::CosmicConfigEntry},
    cosmic_theme::{
        CosmicPalette, LIGHT_PALETTE, ThemeBuilder,
        palette::{Srgb, Srgba},
    },
    theme,
};
use serde::{Deserialize, Serialize};

use crate::fl;

pub const CONFIG_VERSION: u64 = 1;

#[derive(Debug, Clone, CosmicConfigEntry, Eq, PartialEq)]
#[version = 1]
pub struct CedillaConfig {
    pub app_theme: AppTheme,
    pub hugo_project: Option<PathBuf>,
    pub show_helper_header_bar: ShowState,
    pub show_status_bar: ShowState,
    pub last_navbar_showstate: ShowState,
    pub open_last_file: BoolState,
    pub last_open_file: Option<PathBuf>,
    pub text_size: i32,
    pub light_highlighter_theme: CedillaHighlighterTheme,
    pub dark_highlighter_theme: CedillaHighlighterTheme,
    pub linen_highlighter_theme: CedillaHighlighterTheme,
    pub selected_font_family: Option<String>,
}

impl Default for CedillaConfig {
    fn default() -> Self {
        Self {
            app_theme: AppTheme::default(),
            hugo_project: None,
            show_helper_header_bar: ShowState::default(),
            show_status_bar: ShowState::default(),
            last_navbar_showstate: ShowState::default(),
            open_last_file: BoolState::default(),
            last_open_file: None,
            text_size: 16,
            light_highlighter_theme: CedillaHighlighterTheme::from(
                cosmic::iced::highlighter::Theme::InspiredGitHub,
            ),
            dark_highlighter_theme: CedillaHighlighterTheme::from(
                cosmic::iced::highlighter::Theme::Base16Ocean,
            ),
            linen_highlighter_theme: CedillaHighlighterTheme::from(
                cosmic::iced::highlighter::Theme::InspiredGitHub,
            ),
            selected_font_family: None,
        }
    }
}

impl CedillaConfig {
    pub fn config_handler() -> Option<Config> {
        Config::new(crate::app::AppModel::APP_ID, CONFIG_VERSION).ok()
    }

    pub fn config() -> Self {
        match Self::config_handler() {
            Some(config_handler) => {
                CedillaConfig::get_entry(&config_handler).unwrap_or_else(|(error, config)| {
                    eprintln!("Error whilst loading config: {error:#?}");
                    config
                })
            }
            None => CedillaConfig::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum AppTheme {
    Dark,
    Light,
    Linen,
    #[default]
    System,
}

impl AppTheme {
    pub fn theme(&self) -> theme::Theme {
        match self {
            Self::Dark => theme::system_dark(),
            Self::Light => theme::system_light(),
            Self::Linen => {
                // Warm, low-contrast linen paper palette: replace all neutral grays
                // with warm cream/linen/sand/espresso tones so no cold gray appears.
                let mut palette = LIGHT_PALETTE.clone().inner();
                palette.name = "Linen".into();
                palette.gray_1 = Srgba::new(0.953, 0.929, 0.882, 1.0); // #F3EDE1
                palette.gray_2 = Srgba::new(0.918, 0.882, 0.820, 1.0); // #EAE1D1
                palette.neutral_0 = Srgba::new(0.988, 0.976, 0.949, 1.0); // #FCF9F2
                palette.neutral_1 = Srgba::new(0.973, 0.953, 0.910, 1.0); // #F8F3E8
                palette.neutral_2 = Srgba::new(0.949, 0.922, 0.851, 1.0); // #F2EBD9
                palette.neutral_3 = Srgba::new(0.910, 0.875, 0.800, 1.0); // #E8DFCC
                palette.neutral_4 = Srgba::new(0.867, 0.824, 0.737, 1.0); // #DDD2BC
                palette.neutral_5 = Srgba::new(0.788, 0.737, 0.643, 1.0); // #C9BCA4
                palette.neutral_6 = Srgba::new(0.659, 0.608, 0.518, 1.0); // #A89B84
                palette.neutral_7 = Srgba::new(0.529, 0.478, 0.400, 1.0); // #877A66
                palette.neutral_8 = Srgba::new(0.400, 0.357, 0.298, 1.0); // #665B4C
                palette.neutral_9 = Srgba::new(0.290, 0.255, 0.216, 1.0); // #4A4137
                palette.neutral_10 = Srgba::new(0.227, 0.196, 0.165, 1.0); // #3A322A

                let linen = ThemeBuilder::palette(CosmicPalette::Light(palette))
                    .bg_color(Srgba::new(0.945, 0.918, 0.863, 1.0))
                    .primary_container_bg(Srgba::new(0.922, 0.890, 0.827, 1.0))
                    .neutral_tint(Srgb::new(0.56, 0.50, 0.42))
                    .text_tint(Srgb::new(0.275, 0.239, 0.204))
                    .accent(Srgb::new(0.580, 0.400, 0.220))
                    .build();

                theme::Theme::custom(Arc::new(linen))
            }
            Self::System => theme::system_preference(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum ShowState {
    #[default]
    Show,
    Hide,
}

impl Display for ShowState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ShowState::Show => write!(f, "{}", fl!("show")),
            ShowState::Hide => write!(f, "{}", fl!("hide")),
        }
    }
}

impl ShowState {
    pub fn all_labels() -> &'static [String] {
        static LABELS: LazyLock<Vec<String>> = LazyLock::new(|| vec![fl!("show"), fl!("hide")]);
        &LABELS
    }

    pub fn from_index(index: usize) -> Self {
        match index {
            0 => ShowState::Show,
            1 => ShowState::Hide,
            _ => ShowState::default(),
        }
    }

    pub fn to_index(self) -> usize {
        match self {
            ShowState::Show => 0,
            ShowState::Hide => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum BoolState {
    #[default]
    Yes,
    No,
}

impl Display for BoolState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BoolState::Yes => write!(f, "{}", fl!("yes")),
            BoolState::No => write!(f, "{}", fl!("no")),
        }
    }
}

impl BoolState {
    pub fn all_labels() -> &'static [String] {
        static LABELS: LazyLock<Vec<String>> = LazyLock::new(|| vec![fl!("yes"), fl!("no")]);
        &LABELS
    }

    pub fn from_index(index: usize) -> Self {
        match index {
            0 => BoolState::Yes,
            1 => BoolState::No,
            _ => BoolState::default(),
        }
    }

    pub fn to_index(self) -> usize {
        match self {
            BoolState::Yes => 0,
            BoolState::No => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CedillaHighlighterTheme(pub cosmic::iced::highlighter::Theme);

impl Serialize for CedillaHighlighterTheme {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_u8(self.0 as u8)
    }
}

impl<'de> Deserialize<'de> for CedillaHighlighterTheme {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let n = u8::deserialize(deserializer)?;
        cosmic::iced::highlighter::Theme::ALL
            .get(n as usize)
            .copied()
            .map(CedillaHighlighterTheme)
            .ok_or_else(|| serde::de::Error::custom(format!("invalid theme index: {n}")))
    }
}

impl From<cosmic::iced::highlighter::Theme> for CedillaHighlighterTheme {
    fn from(theme: cosmic::iced::highlighter::Theme) -> Self {
        CedillaHighlighterTheme(theme)
    }
}

impl From<CedillaHighlighterTheme> for cosmic::iced::highlighter::Theme {
    fn from(theme: CedillaHighlighterTheme) -> Self {
        theme.0
    }
}

/// Represents the different inputs that can happen in the config [`ContextPage`]
#[derive(Debug, Clone)]
pub enum ConfigInput {
    /// Automatic theme detection changed
    SystemThemeModeChange,
    /// Update the application theme
    UpdateTheme(usize),
    /// Update the help bar show state
    HelperHeaderBarShowState(ShowState),
    /// Update the status bar show state
    StatusBarShowState(ShowState),
    /// Update if the user wants to open last opened file or not
    OpenLastFile(BoolState),
    /// Update the editor text size
    UpdateTextSize(u16),
    /// Update the highlighter theme for light app themes
    UpdateLightHighlighterTheme(usize),
    /// Update the highlighter theme for dark app themes
    UpdateDarkHighlighterTheme(usize),
    /// Update the highlighter theme for the built-in Linen theme
    UpdateLinenHighlighterTheme(usize),
    /// Update the selected font for the preview and editor tabs
    UpdateFont(usize),
    /// Reset to the default font
    ResetFont,
}
