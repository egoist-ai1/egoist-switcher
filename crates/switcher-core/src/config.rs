//! Конфигурация приложения, режимы автопереключения и геометрия всплывающих окон.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// Режим автоматического переключения раскладки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AutoMode {
    /// Приоритет русского: EN→RU на любых несвязных словах, RU→EN на длинных (>=4) английских словах.
    #[default]
    SmartBidirectional,
    /// Автопереключение только EN → RU; RU → EN только вручную по горячей клавише.
    EnToRuOnly,
    /// Только ручное переключение по горячей клавише (автозамена отключена).
    ManualOnly,
}

impl AutoMode {
    pub fn next(self) -> Self {
        match self {
            Self::SmartBidirectional => Self::EnToRuOnly,
            Self::EnToRuOnly => Self::ManualOnly,
            Self::ManualOnly => Self::SmartBidirectional,
        }
    }

    pub fn label_ru(self) -> &'static str {
        match self {
            Self::SmartBidirectional => "Умный EN ↔ RU",
            Self::EnToRuOnly => "Только EN → RU",
            Self::ManualOnly => "По клавише",
        }
    }
}

/// Горячая клавиша ручной перекодировки и смены раскладки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum HotkeyMode {
    Pause,
    DoubleShift,
    #[default]
    Both,
}

impl HotkeyMode {
    pub fn next(self) -> Self {
        match self {
            Self::Both => Self::Pause,
            Self::Pause => Self::DoubleShift,
            Self::DoubleShift => Self::Both,
        }
    }

    pub fn label_ru(self) -> &'static str {
        match self {
            Self::Pause => "Pause/Break",
            Self::DoubleShift => "2× Shift",
            Self::Both => "Pause + 2× Shift",
        }
    }
}

/// Направление конвертации раскладки.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchDirection {
    EnToRu,
    RuToEn,
}

impl SwitchDirection {
    pub fn target_lang(self) -> LayoutLang {
        match self {
            Self::EnToRu => LayoutLang::Ru,
            Self::RuToEn => LayoutLang::En,
        }
    }
}

/// Язык активной раскладки клавиатуры Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutLang {
    En,
    Ru,
}

/// Сохраняемые пользовательские настройки.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SwitcherConfig {
    pub enabled: bool,
    pub auto_mode: AutoMode,
    pub hotkey_mode: HotkeyMode,
    pub backspace_undo: bool,
    pub pause_in_fullscreen: bool,
    pub ignored_words: BTreeSet<String>,
    pub excluded_processes: BTreeSet<String>,
}

impl Default for SwitcherConfig {
    fn default() -> Self {
        let excluded_processes = [
            "cs2.exe",
            "dota2.exe",
            "valorant.exe",
            "valorant-win64-shipping.exe",
            "pathofexilesteam.exe",
            "pathofexile2steam.exe",
            "wow.exe",
            "anydesk.exe",
            "rustdesk.exe",
            "mstsc.exe",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();

        Self {
            enabled: true,
            auto_mode: AutoMode::SmartBidirectional,
            hotkey_mode: HotkeyMode::Both,
            backspace_undo: true,
            pause_in_fullscreen: true,
            ignored_words: BTreeSet::new(),
            excluded_processes,
        }
    }
}

impl SwitcherConfig {
    pub fn load_or_default(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str::<Self>(&raw).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn add_ignored_word(&mut self, word: &str) {
        let clean = word.trim().to_lowercase();
        if !clean.is_empty() {
            self.ignored_words.insert(clean);
        }
    }
}

/// Экранный прямоугольник в пикселях.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RectI {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Размеры прямоугольника в пикселях.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizeI {
    pub width: i32,
    pub height: i32,
}

/// Вычисляет позицию всплывающего окна над `anchor`, зажимая в рабочей области монитора `work_area`.
pub fn clamp_popup_rect(anchor: RectI, size: SizeI, work_area: RectI, margin_px: i32) -> RectI {
    let w = size.width.max(1);
    let h = size.height.max(1);
    let anchor_cx = anchor.left + (anchor.right - anchor.left) / 2;

    let mut x = anchor_cx - w / 2;
    let min_x = work_area.left + margin_px;
    let max_x = (work_area.right - margin_px - w).max(min_x);
    x = x.clamp(min_x, max_x);

    let gap = (margin_px / 2).max(4);
    let mut y = anchor.top - gap - h;
    if y < work_area.top + margin_px {
        let below = anchor.bottom + gap;
        if below + h <= work_area.bottom - margin_px {
            y = below;
        } else {
            let min_y = work_area.top + margin_px;
            let max_y = (work_area.bottom - margin_px - h).max(min_y);
            y = y.clamp(min_y, max_y);
        }
    }
    RectI {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

/// Склонение счётчика замен на русском языке (`1 замена`, `2 замены`, `5 замен`).
pub fn format_replacements_ru(count: u64) -> String {
    let mod100 = count % 100;
    let word = if (11..=14).contains(&mod100) {
        "замен"
    } else {
        match count % 10 {
            1 => "замена",
            2..=4 => "замены",
            _ => "замен",
        }
    };
    format!("{count} {word}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_and_fallback() {
        let dir = std::env::temp_dir().join("egoist_switcher_cfg_test");
        let _ = fs::remove_dir_all(&dir);
        let p = dir.join("config.json");

        let mut cfg = SwitcherConfig {
            auto_mode: AutoMode::EnToRuOnly,
            ..Default::default()
        };
        cfg.add_ignored_word("Ghbdtn");
        cfg.save(&p).unwrap();

        let loaded = SwitcherConfig::load_or_default(&p);
        assert_eq!(loaded, cfg);

        fs::write(&p, "{bad").unwrap();
        assert_eq!(SwitcherConfig::load_or_default(&p), SwitcherConfig::default());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn clamps_popup_inside_work_area() {
        let work = RectI { left: 0, top: 0, right: 1920, bottom: 1032 };
        let anchor = RectI { left: 1850, top: 1032, right: 1910, bottom: 1080 };
        let r = clamp_popup_rect(anchor, SizeI { width: 296, height: 240 }, work, 12);
        assert!(r.right <= work.right - 12);
        assert!(r.bottom <= work.bottom);
    }

    #[test]
    fn formats_russian_replacement_counts() {
        assert_eq!(format_replacements_ru(0), "0 замен");
        assert_eq!(format_replacements_ru(1), "1 замена");
        assert_eq!(format_replacements_ru(2), "2 замены");
        assert_eq!(format_replacements_ru(5), "5 замен");
        assert_eq!(format_replacements_ru(11), "11 замен");
        assert_eq!(format_replacements_ru(21), "21 замена");
        assert_eq!(format_replacements_ru(24), "24 замены");
    }
}
