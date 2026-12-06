//! Конечный автомат буфера текущего слова, истории последнего исправления и отката.

use crate::analyzer::{DecisionEngine, WordOracle};
use crate::config::{SwitchDirection, SwitcherConfig};
use crate::keymap::is_qwerty_ru_letter_punct;
use std::collections::BTreeSet;

/// Максимальная длина накапливаемого слова в буфере.
const MAX_WORD_CHARS: usize = 64;
/// Окно быстрого отката по `Backspace` сразу после автозамены (в миллисекундах).
const UNDO_WINDOW_MS: u64 = 6_000;

#[derive(Debug, Clone, PartialEq, Eq)]
struct UndoEntry {
    original: String,
    replacement: String,
    direction: SwitchDirection,
    trailing_delim: Option<char>,
    at_ms: u64,
    was_auto: bool,
}

/// Входное событие клавиатуры для конечного автомата `TypingTracker`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    ResetWord,
    Char(char),
    Backspace,
    BackspacePop,
    Delimiter(char),
    IdleTick,
    ManualHotkey,
}

/// Действие, которое платформенный слой должен применить после обработки нажатия клавиши.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyOutcome {
    Nothing,
    ReplaceWord {
        erase_chars: usize,
        replacement: String,
        trailing_delim: Option<char>,
        direction: SwitchDirection,
    },
    UndoLast {
        erase_chars: usize,
        restore_text: String,
        restore_direction: SwitchDirection,
    },
}

/// Состояние набора текущего слова и истории отката.
#[derive(Debug, Default)]
pub struct TypingTracker {
    current_word: String,
    last_completed_word: Option<(String, char)>,
    pending_undo: Option<UndoEntry>,
    last_summary: Option<(String, String)>,
    session_ignored: BTreeSet<String>,
    replacements_count: u64,
    idle_checked: bool,
}

impl TypingTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn stats(&self) -> (u64, Option<(String, String)>) {
        (self.replacements_count, self.last_summary.clone())
    }

    /// Возвращает `true`, если в буфере достаточно букв (или 2 символа с русской буквой-пунктуацией, например `e;` → `уж`) для отложенной автопроверки.
    pub fn can_check_idle(&self) -> bool {
        if self.idle_checked {
            return false;
        }
        let len = self.current_word.chars().count();
        len >= 3 || (len == 2 && self.current_word.chars().any(is_qwerty_ru_letter_punct))
    }

    /// Возвращает `true`, если активно окно быстрого отката по `Backspace` после автозамены.
    pub fn has_pending_auto_undo(&self) -> bool {
        self.pending_undo.as_ref().is_some_and(|u| u.was_auto)
    }

    /// Единая точка обработки событий ввода, разделителей, отката и ручной клавиши.
    pub fn handle(
        &mut self,
        event: InputEvent,
        config: &SwitcherConfig,
        oracle: &dyn WordOracle,
        now_ms: u64,
    ) -> KeyOutcome {
        match event {
            InputEvent::ResetWord => {
                self.current_word.clear();
                self.pending_undo = None;
                self.idle_checked = false;
                KeyOutcome::Nothing
            }
            InputEvent::Char(ch) => {
                self.pending_undo = None;
                self.last_completed_word = None;
                self.idle_checked = false;
                if self.current_word.chars().count() >= MAX_WORD_CHARS {
                    self.current_word.clear();
                } else {
                    self.current_word.push(ch);
                }
                KeyOutcome::Nothing
            }
            InputEvent::Backspace => self.on_backspace(config.backspace_undo, now_ms),
            InputEvent::BackspacePop => {
                self.pending_undo = None;
                self.current_word.pop();
                KeyOutcome::Nothing
            }
            InputEvent::Delimiter(ch) => self.on_delimiter(ch, config, oracle, now_ms),
            InputEvent::IdleTick => self.on_idle_tick(config, oracle, now_ms),
            InputEvent::ManualHotkey => self.on_manual_hotkey(now_ms),
        }
    }

    fn on_backspace(&mut self, enable_backspace_undo: bool, now_ms: u64) -> KeyOutcome {
        if enable_backspace_undo {
            if let Some(undo) = self.pending_undo.take() {
                if undo.was_auto && now_ms.saturating_sub(undo.at_ms) <= UNDO_WINDOW_MS {
                    return self.build_undo(undo);
                }
            }
        }
        self.current_word.pop();
        KeyOutcome::Nothing
    }

    fn on_delimiter(
        &mut self,
        delim: char,
        config: &SwitcherConfig,
        oracle: &dyn WordOracle,
        now_ms: u64,
    ) -> KeyOutcome {
        self.pending_undo = None;
        if self.current_word.is_empty() {
            return KeyOutcome::Nothing;
        }
        let mut tracker_token = std::mem::take(&mut self.current_word);
        let token = std::mem::take(&mut tracker_token);
        self.idle_checked = true;
        self.last_completed_word = Some((token.clone(), delim));

        let Some(decision) = DecisionEngine::decide(
            &token,
            config.auto_mode,
            &config.ignored_words,
            &self.session_ignored,
            oracle,
        ) else {
            return KeyOutcome::Nothing;
        };

        let erase_chars = decision.original.chars().count();
        self.pending_undo = Some(UndoEntry {
            original: decision.original.clone(),
            replacement: decision.replacement.clone(),
            direction: decision.direction,
            trailing_delim: Some(delim),
            at_ms: now_ms,
            was_auto: true,
        });
        self.last_summary = Some((decision.original, decision.replacement.clone()));
        self.replacements_count += 1;

        KeyOutcome::ReplaceWord {
            erase_chars,
            replacement: decision.replacement,
            trailing_delim: Some(delim),
            direction: decision.direction,
        }
    }

    fn on_idle_tick(
        &mut self,
        config: &SwitcherConfig,
        oracle: &dyn WordOracle,
        now_ms: u64,
    ) -> KeyOutcome {
        self.idle_checked = true;
        let Some(decision) = DecisionEngine::decide_idle(
            &self.current_word,
            config.auto_mode,
            &config.ignored_words,
            &self.session_ignored,
            oracle,
        ) else {
            return KeyOutcome::Nothing;
        };

        let erase_chars = decision.original.chars().count();
        self.current_word.clear();
        self.pending_undo = Some(UndoEntry {
            original: decision.original.clone(),
            replacement: decision.replacement.clone(),
            direction: decision.direction,
            trailing_delim: None,
            at_ms: now_ms,
            was_auto: true,
        });
        self.last_summary = Some((decision.original, decision.replacement.clone()));
        self.replacements_count += 1;

        KeyOutcome::ReplaceWord {
            erase_chars,
            replacement: decision.replacement,
            trailing_delim: None,
            direction: decision.direction,
        }
    }

    fn on_manual_hotkey(&mut self, now_ms: u64) -> KeyOutcome {
        if let Some(undo) = self.pending_undo.take() {
            if now_ms.saturating_sub(undo.at_ms) <= 15_000 {
                return self.build_undo(undo);
            }
        }

        let (word, trailing) = if !self.current_word.is_empty() {
            (std::mem::take(&mut self.current_word), None)
        } else if let Some((prev, delim)) = self.last_completed_word.take() {
            (prev, Some(delim))
        } else {
            return KeyOutcome::Nothing;
        };

        let (converted, dir) = crate::keymap::swap_mixed_text(&word);
        let erase_chars = word.chars().count() + usize::from(trailing.is_some());
        self.pending_undo = Some(UndoEntry {
            original: word.clone(),
            replacement: converted.clone(),
            direction: dir,
            trailing_delim: trailing,
            at_ms: now_ms,
            was_auto: false,
        });
        self.last_summary = Some((word, converted.clone()));
        self.replacements_count += 1;

        KeyOutcome::ReplaceWord {
            erase_chars,
            replacement: converted,
            trailing_delim: trailing,
            direction: dir,
        }
    }

    fn build_undo(&mut self, undo: UndoEntry) -> KeyOutcome {
        let delim_len = usize::from(undo.trailing_delim.is_some());
        let erase_chars = undo.replacement.chars().count() + delim_len;
        let mut restore_text = undo.original.clone();
        if let Some(d) = undo.trailing_delim {
            restore_text.push(d);
        }
        if undo.was_auto {
            self.session_ignored.insert(undo.original.to_lowercase());
            if let Some(delim) = undo.trailing_delim {
                // Т.к. в окно возвращается слово с завершающим разделителем (`ghbdtn `), текущее слово очищается.
                self.last_completed_word = Some((undo.original, delim));
                self.current_word.clear();
            } else {
                // При откате замены по паузе возвращаем оригинал в активный буфер, чтобы можно было дописать слово.
                self.current_word = undo.original;
                self.idle_checked = true;
            }
        } else {
            self.current_word.clear();
        }
        let restore_direction = match undo.direction {
            SwitchDirection::EnToRu => SwitchDirection::RuToEn,
            SwitchDirection::RuToEn => SwitchDirection::EnToRu,
        };
        KeyOutcome::UndoLast {
            erase_chars,
            restore_text,
            restore_direction,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyzer::DefaultWordOracle;

    #[test]
    fn backspace_after_auto_replace_restores_original_and_ignores_word() {
        let mut tracker = TypingTracker::new();
        let oracle = DefaultWordOracle;
        let cfg = SwitcherConfig::default();

        for ch in "ghbdtn".chars() {
            tracker.handle(InputEvent::Char(ch), &cfg, &oracle, 900);
        }
        let res = tracker.handle(InputEvent::Delimiter(' '), &cfg, &oracle, 1_000);
        match res {
            KeyOutcome::ReplaceWord {
                erase_chars,
                replacement,
                trailing_delim,
                ..
            } => {
                assert_eq!(erase_chars, 6);
                assert_eq!(replacement, "привет");
                assert_eq!(trailing_delim, Some(' '));
            }
            other => panic!("ожидался ReplaceWord, получено {other:?}"),
        }
        assert_eq!(
            tracker.stats(),
            (1, Some(("ghbdtn".to_string(), "привет".to_string())))
        );

        let undo = tracker.handle(InputEvent::Backspace, &cfg, &oracle, 2_200);
        match undo {
            KeyOutcome::UndoLast {
                erase_chars,
                restore_text,
                ..
            } => {
                assert_eq!(erase_chars, 7);
                assert_eq!(restore_text, "ghbdtn ");
            }
            other => panic!("ожидался UndoLast, получено {other:?}"),
        }

        // Повторный ввод "ghbdtn " в этой сессии игнорируется, а новое слово после отката не склеивается со старым!
        for ch in "ghbdtn".chars() {
            tracker.handle(InputEvent::Char(ch), &cfg, &oracle, 4_000);
        }
        assert_eq!(
            tracker.handle(InputEvent::Delimiter(' '), &cfg, &oracle, 5_000),
            KeyOutcome::Nothing
        );

        // Сразу после отката набираем новое слово без пробела — не должно склеиться с `ghbdtn`
        for ch in "vbh".chars() {
            tracker.handle(InputEvent::Char(ch), &cfg, &oracle, 5_100);
        }
        let next = tracker.handle(InputEvent::Delimiter('\n'), &cfg, &oracle, 5_200);
        assert!(matches!(next, KeyOutcome::ReplaceWord { ref replacement, erase_chars: 3, trailing_delim: Some('\n'), .. } if replacement == "мир"));
    }

    #[test]
    fn manual_hotkey_preserves_enter_delimiter_after_word() {
        let mut tracker = TypingTracker::new();
        let oracle = DefaultWordOracle;
        let cfg = SwitcherConfig::default();

        for ch in "vbh".chars() {
            tracker.handle(InputEvent::Char(ch), &cfg, &oracle, 100);
        }
        // Нажат Enter, но автозамена не сработала (например, режим ManualOnly)
        let manual_cfg = SwitcherConfig {
            auto_mode: crate::config::AutoMode::ManualOnly,
            ..cfg
        };
        assert_eq!(
            tracker.handle(InputEvent::Delimiter('\n'), &manual_cfg, &oracle, 200),
            KeyOutcome::Nothing
        );
        let manual = tracker.handle(InputEvent::ManualHotkey, &manual_cfg, &oracle, 500);
        assert!(matches!(
            manual,
            KeyOutcome::ReplaceWord {
                erase_chars: 4,
                ref replacement,
                trailing_delim: Some('\n'),
                ..
            } if replacement == "мир"
        ));
    }

    #[test]
    fn manual_hotkey_converts_and_reverts() {
        let mut tracker = TypingTracker::new();
        let oracle = DefaultWordOracle;
        let cfg = SwitcherConfig::default();

        for ch in "vbh".chars() {
            tracker.handle(InputEvent::Char(ch), &cfg, &oracle, 500);
        }
        let first = tracker.handle(InputEvent::ManualHotkey, &cfg, &oracle, 1_000);
        assert!(matches!(first, KeyOutcome::ReplaceWord { ref replacement, .. } if replacement == "мир"));

        let second = tracker.handle(InputEvent::ManualHotkey, &cfg, &oracle, 2_000);
        assert!(matches!(second, KeyOutcome::UndoLast { ref restore_text, .. } if restore_text == "vbh"));
    }

    #[test]
    fn idle_tick_replaces_without_space_and_backspace_restores_word() {
        let mut tracker = TypingTracker::new();
        let oracle = DefaultWordOracle;
        let cfg = SwitcherConfig::default();

        // Неполный английский префикс `"ult"` на паузе не трогается, но `"ult "` по пробелу становится `"где "`
        for ch in "ult".chars() {
            tracker.handle(InputEvent::Char(ch), &cfg, &oracle, 100);
        }
        assert!(tracker.can_check_idle());
        assert_eq!(
            tracker.handle(InputEvent::IdleTick, &cfg, &oracle, 700),
            KeyOutcome::Nothing
        );
        assert!(!tracker.can_check_idle());
        assert!(matches!(
            tracker.handle(InputEvent::Delimiter(' '), &cfg, &oracle, 800),
            KeyOutcome::ReplaceWord { ref replacement, trailing_delim: Some(' '), .. } if replacement == "где"
        ));

        // Полноценное ошибочное слово `"ghbdtn"` на паузе меняется само без пробела
        for ch in "ghbdtn".chars() {
            tracker.handle(InputEvent::Char(ch), &cfg, &oracle, 1_000);
        }
        assert!(tracker.can_check_idle());
        let auto_idle = tracker.handle(InputEvent::IdleTick, &cfg, &oracle, 1_600);
        assert!(matches!(
            auto_idle,
            KeyOutcome::ReplaceWord {
                erase_chars: 6,
                ref replacement,
                trailing_delim: None,
                ..
            } if replacement == "привет"
        ));

        // Откат по Backspace восстанавливает `ghbdtn` и отключает повторную автозамену на паузе
        let undo = tracker.handle(InputEvent::Backspace, &cfg, &oracle, 2_100);
        assert!(matches!(
            undo,
            KeyOutcome::UndoLast {
                erase_chars: 6,
                ref restore_text,
                ..
            } if restore_text == "ghbdtn"
        ));
        assert!(!tracker.can_check_idle());
        assert_eq!(
            tracker.handle(InputEvent::IdleTick, &cfg, &oracle, 2_800),
            KeyOutcome::Nothing
        );

        // Сброс и проверка `vlf` + `e;` (2 символа с точкой с запятой)
        tracker.handle(InputEvent::ResetWord, &cfg, &oracle, 2_900);
        for ch in "vlf".chars() {
            tracker.handle(InputEvent::Char(ch), &cfg, &oracle, 3_000);
        }
        assert!(matches!(
            tracker.handle(InputEvent::Delimiter(' '), &cfg, &oracle, 3_100),
            KeyOutcome::ReplaceWord { ref replacement, trailing_delim: Some(' '), .. } if replacement == "мда"
        ));
        for ch in "e;".chars() {
            tracker.handle(InputEvent::Char(ch), &cfg, &oracle, 3_200);
        }
        assert!(tracker.can_check_idle());
        assert!(matches!(
            tracker.handle(InputEvent::IdleTick, &cfg, &oracle, 3_700),
            KeyOutcome::ReplaceWord { ref replacement, trailing_delim: None, .. } if replacement == "уж"
        ));
        for ch in "a,".chars() {
            tracker.handle(InputEvent::Char(ch), &cfg, &oracle, 3_800);
        }
        assert_eq!(
            tracker.handle(InputEvent::IdleTick, &cfg, &oracle, 4_300),
            KeyOutcome::Nothing
        );
    }
}
