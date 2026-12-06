//! Офлайн-оракул слов на базе системного COM-сервиса Windows `ISpellChecker` (`en-US`, `ru-RU`)
//! в связке со встроенным словарём IT/игровых и частотных русских слов.

use std::cell::RefCell;
use std::collections::HashMap;
use switcher_core::{DefaultWordOracle, WordOracle};
use windows::core::{w, HSTRING};
use windows::Win32::Globalization::{ISpellChecker, ISpellCheckerFactory, SpellCheckerFactory};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

const CACHE_CAP: usize = 4096;

/// Локальный проверяющий словарь без нейросетей и сетевых запросов.
pub struct WindowsSpellOracle {
    en_checker: Option<ISpellChecker>,
    ru_checker: Option<ISpellChecker>,
    en_cache: RefCell<HashMap<String, bool>>,
    ru_cache: RefCell<HashMap<String, bool>>,
}

impl WindowsSpellOracle {
    /// Создаёт обёртку над системным `SpellCheckerFactory`. При отсутствии языкового пакета работает через встроенный лексикон.
    pub fn new() -> Self {
        let factory: Option<ISpellCheckerFactory> =
            unsafe { CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER) }.ok();

        let create = |tag| {
            let f = factory.as_ref()?;
            let supported = unsafe { f.IsSupported(tag) }.ok()?.as_bool();
            if supported {
                unsafe { f.CreateSpellChecker(tag) }.ok()
            } else {
                None
            }
        };

        Self {
            en_checker: create(w!("en-US")),
            ru_checker: create(w!("ru-RU")),
            en_cache: RefCell::new(HashMap::with_capacity(512)),
            ru_cache: RefCell::new(HashMap::with_capacity(512)),
        }
    }

    pub fn has_system_en(&self) -> bool {
        self.en_checker.is_some()
    }

    pub fn has_system_ru(&self) -> bool {
        self.ru_checker.is_some()
    }

    /// Прогревает системный COM-сервис орфографии при запуске фонового потока,
    /// чтобы первые реальные слова пользователя проверялись без холодной задержки.
    pub fn warmup(&self) {
        let _ = Self::query_checker(self.en_checker.as_ref(), &self.en_cache, "warming");
        let _ = Self::query_checker(self.ru_checker.as_ref(), &self.ru_cache, "проверка");
    }

    fn query_checker(
        checker: Option<&ISpellChecker>,
        cache: &RefCell<HashMap<String, bool>>,
        word: &str,
    ) -> bool {
        if let Some(&cached) = cache.borrow().get(word) {
            return cached;
        }
        let Some(sp) = checker else {
            return false;
        };
        let hw = HSTRING::from(word);
        let valid = match unsafe { sp.Check(&hw) } {
            Ok(errors) => {
                let mut err_item = None;
                let hr = unsafe { errors.Next(&mut err_item) };
                hr.0 != 0 && err_item.is_none()
            }
            Err(_) => false,
        };
        let mut map = cache.borrow_mut();
        if map.len() >= CACHE_CAP {
            map.clear();
        }
        map.insert(word.to_string(), valid);
        valid
    }
}

impl Default for WindowsSpellOracle {
    fn default() -> Self {
        Self::new()
    }
}

impl WordOracle for WindowsSpellOracle {
    fn is_valid_en(&self, lower_word: &str) -> bool {
        if DefaultWordOracle.is_valid_en(lower_word) {
            return true;
        }
        Self::query_checker(self.en_checker.as_ref(), &self.en_cache, lower_word)
    }

    fn is_valid_ru(&self, lower_word: &str) -> bool {
        if DefaultWordOracle.is_valid_ru(lower_word) {
            return true;
        }
        Self::query_checker(self.ru_checker.as_ref(), &self.ru_cache, lower_word)
    }
}

#[cfg(test)]
mod tests {
    use super::WindowsSpellOracle;
    use switcher_core::WordOracle;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    #[test]
    fn windows_spell_oracle_validates_real_and_rejects_gibberish() {
        let co_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        let oracle = WindowsSpellOracle::new();
        assert!(oracle.is_valid_en("hello"));
        assert!(oracle.is_valid_en("discord"));
        assert!(!oracle.is_valid_en("ghbdtn"));

        assert!(oracle.is_valid_ru("привет"));
        assert!(!oracle.is_valid_ru("пщв"));
        assert!(!oracle.is_valid_ru("руддщ"));
        if oracle.has_system_ru() {
            assert!(oracle.is_valid_ru("синхронизировавшийся"));
            let empty = std::collections::BTreeSet::new();
            let d_hyphen = switcher_core::DecisionEngine::decide(
                "rfr-nj",
                switcher_core::AutoMode::SmartBidirectional,
                &empty,
                &empty,
                &oracle,
            )
            .unwrap();
            assert_eq!(d_hyphen.replacement, "как-то");

            let d_slash = switcher_core::DecisionEngine::decide(
                "ghbdtn/",
                switcher_core::AutoMode::SmartBidirectional,
                &empty,
                &empty,
                &oracle,
            )
            .unwrap();
            assert_eq!(d_slash.replacement, "привет.");

            for (raw, exp) in [
                ("vlf", "мда"),
                ("e;", "уж"),
                ("nj;", "тож"),
                ("pf", "за"),
                ("bp", "из"),
                ("ns", "ты"),
                ("ds", "вы"),
                ("ult", "где"),
                ("ofc", "щас"),
                ("tot", "еще"),
                ("ghbdnt", "привте"),
                ("dfot", "ваще"),
                ("bpb", "изи"),
                ("vlf/", "мда."),
            ] {
                let d = switcher_core::DecisionEngine::decide(
                    raw,
                    switcher_core::AutoMode::SmartBidirectional,
                    &empty,
                    &empty,
                    &oracle,
                )
                .unwrap_or_else(|| panic!("должно переключиться при живом ISpellChecker: {raw}"));
                assert_eq!(d.replacement, exp);
            }
            for keep in ["deepseek", "kubernetes", "kysona", "wireguard", "subagent"] {
                assert!(
                    switcher_core::DecisionEngine::decide(
                        keep,
                        switcher_core::AutoMode::SmartBidirectional,
                        &empty,
                        &empty,
                        &oracle,
                    )
                    .is_none(),
                    "'{keep}' не должно переводиться"
                );
            }
        }
        drop(oracle);
        if co_ok {
            unsafe { CoUninitialize() };
        }
    }
}
