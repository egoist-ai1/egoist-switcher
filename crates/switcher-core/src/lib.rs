//! Чистая доменная логика Egoist Switcher: раскладки QWERTY ↔ ЙЦУКЕН,
//! лексикон, анализатор автопереключения, буфер набираемого слова и конфигурация.

mod analyzer;
mod buffer;
mod config;
mod keymap;
mod lexicon;

pub use analyzer::{AutoDecision, DecisionEngine, DefaultWordOracle, WordOracle};
pub use buffer::{InputEvent, KeyOutcome, TypingTracker};
pub use config::{
    clamp_popup_rect, format_replacements_ru, AutoMode, HotkeyMode, LayoutLang, RectI, SizeI,
    SwitchDirection, SwitcherConfig,
};
pub use keymap::swap_mixed_text;
