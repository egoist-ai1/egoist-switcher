//! Принятие решения об автопереключении и ручной перекодировке слова.

use crate::config::{AutoMode, SwitchDirection};
use crate::keymap::{
    char_en_to_ru, convert_text, is_qwerty_ru_letter_punct, is_russian_letter, split_token_edges,
};
use crate::lexicon::{
    in_builtin_en, in_builtin_ru, is_builtin_en_prefix, looks_plausible_en, looks_plausible_ru,
    looks_strong_ru,
};
use std::collections::BTreeSet;

/// Абстракция проверки реального существования слова (системный `ISpellChecker` + встроенный словарь).
pub trait WordOracle {
    fn is_valid_en(&self, lower_word: &str) -> bool;
    fn is_valid_ru(&self, lower_word: &str) -> bool;
}

/// Офлайн-оракул по умолчанию на базе встроенных словарей и фонотактики (без ОС-зависимостей).
#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultWordOracle;

impl WordOracle for DefaultWordOracle {
    fn is_valid_en(&self, lower_word: &str) -> bool {
        in_builtin_en(lower_word)
    }

    fn is_valid_ru(&self, lower_word: &str) -> bool {
        in_builtin_ru(lower_word)
    }
}

/// Подтверждённое решение автопереключателя заменить набранный токен.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoDecision {
    pub original: String,
    pub replacement: String,
    pub direction: SwitchDirection,
}

/// Минимальная длина для автопереключения RU → EN (чтобы не трогать короткие русские слова/сокращения).
const MIN_RU_TO_EN_CHARS: usize = 4;

/// Чистый движок классификации слов (без потоков и Win32).
pub struct DecisionEngine;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EvalPass {
    /// Точное словарное совпадение для полного токена (сохраняет буквенные клавиши `,`/`.`/`:`/`;`/`[`/`]`).
    ExactFull,
    /// Точное словарное совпадение после отделения ведущей/хвостовой пунктуации (`ghbdtn,`).
    ExactTrimmed,
    /// Уверенный фонотактический слой для опечаток, разговорных форм и редких склонений без словаря.
    Phonotactic,
}

impl DecisionEngine {
    /// Оценивает токен после нажатия разделителя (`Пробел` / `Enter`).
    pub fn decide(
        raw_token: &str,
        mode: AutoMode,
        ignored_words: &BTreeSet<String>,
        session_ignored: &BTreeSet<String>,
        oracle: &dyn WordOracle,
    ) -> Option<AutoDecision> {
        if mode == AutoMode::ManualOnly || raw_token.chars().count() < 2 {
            return None;
        }
        let lower_raw = raw_token.to_lowercase();
        if ignored_words.contains(&lower_raw) || session_ignored.contains(&lower_raw) {
            return None;
        }
        if should_skip_technical_token(raw_token) {
            return None;
        }

        // Проход 1: точное словарное совпадение целого токена (`vlf`, `e;`, `nj;`, `k.,k.`, `rfr-nj`).
        if let Some(res) = evaluate_with_pass(raw_token, EvalPass::ExactFull, mode, ignored_words, session_ignored, oracle) {
            return Some(res);
        }

        // Проход 2: точное словарное совпадение после отделения пунктуации (`ghbdtn,`, `"vlf"`).
        if let Some(res) = evaluate_with_pass(raw_token, EvalPass::ExactTrimmed, mode, ignored_words, session_ignored, oracle) {
            return Some(res);
        }

        // Проход 3: запасной фонотактический слой для несловарных опечаток и сленга (`ghbdnt` → `привте`, `ghbdtncndb` → `приветстви`).
        if let Some(res) = evaluate_with_pass(raw_token, EvalPass::Phonotactic, AutoMode::EnToRuOnly, ignored_words, session_ignored, oracle) {
            return Some(res);
        }

        // Проход 4: хвостовая русская пунктуация на EN-клавишах (`/`, `&`, `^`, `$`), например `ghbdtn/` → `привет.`.
        evaluate_trailing_ru_punct(raw_token, ignored_words, session_ignored, oracle)
    }

    /// Оценивает незавершённый токен при короткой паузе ввода без нажатия пробела (`ghbdtn` → `привет`, `e;` → `уж`).
    /// Срабатывает только в сторону EN → RU и защищает незаконченные английские префиксы (`chro`, `ult`, `disc`).
    pub fn decide_idle(
        raw_token: &str,
        mode: AutoMode,
        ignored_words: &BTreeSet<String>,
        session_ignored: &BTreeSet<String>,
        oracle: &dyn WordOracle,
    ) -> Option<AutoDecision> {
        let char_len = raw_token.chars().count();
        let has_qwerty_punct = raw_token.chars().any(is_qwerty_ru_letter_punct);
        if mode == AutoMode::ManualOnly || char_len < 2 || (char_len == 2 && !has_qwerty_punct) {
            return None;
        }
        let lower_raw = raw_token.to_lowercase();
        if ignored_words.contains(&lower_raw) || session_ignored.contains(&lower_raw) {
            return None;
        }
        if should_skip_technical_token(raw_token) {
            return None;
        }
        // Не трогаем незаконченное слово с обычной пунктуацией, кроме буквенных клавиш QWERTY (`;`, `'`, `[`, `]`, `,`, `.`, `` ` ``).
        if raw_token
            .chars()
            .any(|ch| !ch.is_ascii_alphabetic() && !is_qwerty_ru_letter_punct(ch))
        {
            return None;
        }

        if !has_qwerty_punct && is_builtin_en_prefix(&lower_raw) {
            return None;
        }

        if char_len == 2 {
            // 2-символьный токен со знаковой буквой (`e;` → `уж`, `j[` → `ох`) меняем только при точном словарном совпадении.
            return evaluate_with_pass(
                raw_token,
                EvalPass::ExactFull,
                AutoMode::EnToRuOnly,
                ignored_words,
                session_ignored,
                oracle,
            );
        }

        let decision = evaluate_with_pass(
            raw_token,
            EvalPass::ExactFull,
            AutoMode::EnToRuOnly,
            ignored_words,
            session_ignored,
            oracle,
        )
        .or_else(|| {
            (char_len >= 4).then(|| {
                evaluate_with_pass(
                    raw_token,
                    EvalPass::Phonotactic,
                    AutoMode::EnToRuOnly,
                    ignored_words,
                    session_ignored,
                    oracle,
                )
            })?
        })?;

        if decision.direction != SwitchDirection::EnToRu {
            return None;
        }
        if char_len >= 4 || !looks_plausible_en(&lower_raw) || has_qwerty_punct {
            Some(decision)
        } else {
            None
        }
    }
}

fn evaluate_with_pass(
    raw_token: &str,
    pass: EvalPass,
    mode: AutoMode,
    ignored_words: &BTreeSet<String>,
    session_ignored: &BTreeSet<String>,
    oracle: &dyn WordOracle,
) -> Option<AutoDecision> {
    let aggressive_punct = pass != EvalPass::ExactFull;
    let (prefix, stem, suffix) = split_token_edges(raw_token, aggressive_punct);
    if stem.chars().count() < 2 {
        return None;
    }

    let lower_stem = stem.to_lowercase();
    if ignored_words.contains(&lower_stem) || session_ignored.contains(&lower_stem) {
        return None;
    }

    let mut has_ascii_alpha = false;
    let mut has_ru_alpha = false;
    let mut has_qwerty_ru_punct = false;
    let mut has_inner_hyphen = false;
    let mut upper_ascii_count = 0usize;
    let mut mixed_case_inner = false;

    for (idx, ch) in stem.char_indices() {
        if ch.is_ascii_alphabetic() {
            has_ascii_alpha = true;
            if ch.is_ascii_uppercase() {
                upper_ascii_count += 1;
                if idx > 0 && stem[..idx].chars().any(|c| c.is_ascii_lowercase()) {
                    mixed_case_inner = true;
                }
            }
        } else if is_russian_letter(ch) {
            has_ru_alpha = true;
        } else if is_qwerty_ru_letter_punct(ch) {
            has_qwerty_ru_punct = true;
        } else if ch == '-' && !has_inner_hyphen && idx > 0 && idx + 1 < stem.len() {
            has_inner_hyphen = true;
        } else {
            return None;
        }
    }

    // Не трогаем смешанный алфавит и camelCase (`GitHub`, `AirPods`, `iPhone`).
    if has_ascii_alpha && has_ru_alpha {
        return None;
    }
    if has_ascii_alpha && mixed_case_inner && !has_qwerty_ru_punct {
        return None;
    }

    let ascii_only = has_ascii_alpha && !has_ru_alpha && !has_qwerty_ru_punct && !has_inner_hyphen;
    if ascii_only && upper_ascii_count == stem.len() && stem.len() <= 6 {
        // Короткие ALL_CAPS (API, GPU, RAM, CPU, FPS, SSD, USB) оставляем как есть, если нет русских букв-символов.
        return None;
    }
    if is_keyboard_smash_or_repeat(&lower_stem) {
        return None;
    }

    if has_ascii_alpha || has_qwerty_ru_punct {
        // Кандидат EN → RU
        if !has_qwerty_ru_punct && is_valid_en_for_switcher(&lower_stem, oracle) {
            return None;
        }
        let converted = convert_text(stem, SwitchDirection::EnToRu, false);
        let lower_ru = converted.to_lowercase();
        if !looks_plausible_ru(&lower_ru) {
            return None;
        }

        let accept = match pass {
            EvalPass::ExactFull | EvalPass::ExactTrimmed => is_valid_ru_or_hyphenated(&lower_ru, oracle),
            EvalPass::Phonotactic => {
                let stem_chars = stem.chars().count();
                let en_vowel = lower_stem
                    .bytes()
                    .any(|b| matches!(b, b'a' | b'e' | b'i' | b'o' | b'u' | b'y'));
                let long_or_clear = stem_chars >= 4 || has_qwerty_ru_punct || (stem_chars >= 3 && !en_vowel);
                long_or_clear && !looks_plausible_en(&lower_stem) && looks_strong_ru(&lower_ru)
            }
        };
        if !accept {
            return None;
        }

        return Some(AutoDecision {
            original: raw_token.to_string(),
            replacement: format!("{prefix}{converted}{suffix}"),
            direction: SwitchDirection::EnToRu,
        });
    }

    if pass != EvalPass::Phonotactic
        && mode == AutoMode::SmartBidirectional
        && has_ru_alpha
        && stem.chars().count() >= MIN_RU_TO_EN_CHARS
    {
        // Кандидат RU → EN (осторожно, только если русского слова точно нет, а английское точно существует!)
        if oracle.is_valid_ru(&lower_stem) {
            return None;
        }
        let converted = convert_text(stem, SwitchDirection::RuToEn, false);
        let lower_en = converted.to_lowercase();
        if lower_en.chars().all(|c| c.is_ascii_alphabetic())
            && looks_plausible_en(&lower_en)
            && oracle.is_valid_en(&lower_en)
        {
            return Some(AutoDecision {
                original: raw_token.to_string(),
                replacement: format!("{prefix}{converted}{suffix}"),
                direction: SwitchDirection::RuToEn,
            });
        }
    }

    None
}

fn is_valid_en_for_switcher(lower: &str, oracle: &dyn WordOracle) -> bool {
    if in_builtin_en(lower) {
        return true;
    }
    // 2-буквенные комбинации вне встроенного списка не отдаём ISpellChecker(en-US), чтобы не блокировать `pf`, `bp`, `ns`, `ds`.
    if lower.len() == 2 {
        return false;
    }
    // Частые 3-буквенные русские слова в QWERTY имеют приоритет над редкими EN-аббревиатурами ISpellChecker.
    if matches!(
        lower,
        "ult" | "ofc" | "tot" | "vlf" | "ytf" | "bpb" | "gjy" | "rjh" | "pyf"
    ) {
        return false;
    }
    if oracle.is_valid_en(lower) {
        return true;
    }
    if let Some((a, b)) = lower.split_once('-') {
        return is_valid_en_for_switcher(a, oracle) && is_valid_en_for_switcher(b, oracle);
    }
    false
}

fn is_valid_ru_or_hyphenated(lower: &str, oracle: &dyn WordOracle) -> bool {
    if oracle.is_valid_ru(lower) {
        return true;
    }
    if let Some((a, b)) = lower.split_once('-') {
        return oracle.is_valid_ru(a) && oracle.is_valid_ru(b);
    }
    false
}

fn evaluate_trailing_ru_punct(
    raw_token: &str,
    ignored_words: &BTreeSet<String>,
    session_ignored: &BTreeSet<String>,
    oracle: &dyn WordOracle,
) -> Option<AutoDecision> {
    let head = raw_token.trim_end_matches(['/', '&', '^', '$']);
    if head.is_empty() || head.len() == raw_token.len() {
        return None;
    }
    let tail = &raw_token[head.len()..];
    let head_dec = evaluate_with_pass(
        head,
        EvalPass::ExactFull,
        AutoMode::EnToRuOnly,
        ignored_words,
        session_ignored,
        oracle,
    )
    .or_else(|| {
        evaluate_with_pass(
            head,
            EvalPass::ExactTrimmed,
            AutoMode::EnToRuOnly,
            ignored_words,
            session_ignored,
            oracle,
        )
    })
    .or_else(|| {
        evaluate_with_pass(
            head,
            EvalPass::Phonotactic,
            AutoMode::EnToRuOnly,
            ignored_words,
            session_ignored,
            oracle,
        )
    })?;
    let mapped_tail: String = tail
        .chars()
        .map(|ch| char_en_to_ru(ch, true).unwrap_or(ch))
        .collect();
    Some(AutoDecision {
        original: raw_token.to_string(),
        replacement: format!("{}{}", head_dec.replacement, mapped_tail),
        direction: SwitchDirection::EnToRu,
    })
}

fn should_skip_technical_token(raw: &str) -> bool {
    let lower = raw.to_lowercase();
    let trimmed_slash = raw.trim_end_matches('/');
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("www.")
        || raw.contains('@')
        || raw.contains('\\')
        || trimmed_slash.is_empty()
        || trimmed_slash.contains('/')
        || raw.contains('_')
        || raw.contains('=')
        || raw.contains('#')
    {
        return true;
    }
    if raw.chars().any(|c| c.is_ascii_digit()) {
        return true;
    }
    const CODE_OR_DOMAIN_SUFFIXES: &[&str] = &[
        ".com", ".ru", ".org", ".net", ".io", ".dev", ".rs", ".py", ".js", ".ts", ".exe", ".dll",
        ".json", ".toml", ".md", ".txt", ".png", ".jpg",
    ];
    CODE_OR_DOMAIN_SUFFIXES.iter().any(|suf| lower.ends_with(suf))
}

fn is_keyboard_smash_or_repeat(lower: &str) -> bool {
    let mut chars = lower.chars();
    let Some(first) = chars.next() else {
        return true;
    };
    if chars.all(|c| c == first) {
        return true;
    }
    matches!(
        lower,
        "qwe" | "qwer" | "qwerty" | "asdf" | "asdfg" | "zxcv" | "йцук" | "фыва" | "ячсм"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::swap_mixed_text;

    #[test]
    fn converts_broken_en_words_to_russian() {
        let oracle = DefaultWordOracle;
        let empty = BTreeSet::new();
        for (input, expected) in [
            ("ghbdtn", "привет"),
            ("cjukfcty", "согласен"),
            ("k.,k.", "люблю"),
            ("to`", "ещё"),
            ("lf;t", "даже"),
            ("[jhjij", "хорошо"),
            (",kby", "блин"),
            ("rfr", "как"),
            ("ghbdtn,", "привет,"),
            ("ghbdtn.", "привет."),
            ("Ghbdtn!", "Привет!"),
            ("gthtghjdthm", "перепроверь"),
            ("z,kjrj", "яблоко"),
            ("rfr-nj", "как-то"),
            ("xnj-nj", "что-то"),
            ("ult-nj", "где-то"),
            ("ghbdtn/", "привет."),
            ("ghbdtn///", "привет..."),
            ("rfr&", "как?"),
            ("ghbvth^", "пример:"),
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
            ("ytf", "неа"),
            ("dfot", "ваще"),
            ("djot", "воще"),
            ("bpb", "изи"),
            ("gjy", "пон"),
            ("rjhjx", "короч"),
            ("ghbdnt", "привте"),
            ("rfrjqnj", "какойто"),
            ("ghbdtncndb", "приветстви"),
            ("cjukfcy", "согласн"),
            ("xnjk", "чтол"),
            ("njkmr", "тольк"),
            ("vlf/", "мда."),
        ] {
            let dec = DecisionEngine::decide(
                input,
                AutoMode::SmartBidirectional,
                &empty,
                &empty,
                &oracle,
            )
            .unwrap_or_else(|| panic!("должно переключиться: {input}"));
            assert_eq!(dec.replacement, expected);
            assert_eq!(dec.direction, SwitchDirection::EnToRu);
        }
    }

    #[test]
    fn preserves_real_english_it_gaming_and_technical_tokens() {
        let oracle = DefaultWordOracle;
        let empty = BTreeSet::new();
        for safe_token in [
            "hello",
            "discord",
            "steam",
            "git",
            "cargo",
            "rust",
            "nvidia",
            "vs",
            "ok",
            "to",
            "net",
            "god",
            "api-key",
            "cd/",
            "src/main",
            "a&b",
            "logitech",
            "deepseek",
            "kubernetes",
            "cloudflare",
            "antigravity",
            "tailwindcss",
            "kysona",
            "keychron",
            "wireguard",
            "neovim",
            "playwright",
            "clippy",
            "hyperx",
            "subagent",
            "rustacean",
            "postgresql",
            "json",
            "rtx",
            "dlss",
            "vpn",
            "ssh",
            "docker",
            "GitHub",
            "AirPods",
            "API",
            "FPS",
            "x64",
            "v2.2.0",
            "https://github.com",
            "snake_case",
            "user@mail.ru",
            "aaaa",
            "qwerty",
        ] {
            let dec = DecisionEngine::decide(
                safe_token,
                AutoMode::SmartBidirectional,
                &empty,
                &empty,
                &oracle,
            );
            assert!(dec.is_none(), "токен '{safe_token}' не должен трогаться, но дал {dec:?}");
        }
    }

    #[test]
    fn smart_bidirectional_fixes_long_ru_to_en_without_false_positives() {
        let oracle = DefaultWordOracle;
        let empty = BTreeSet::new();

        let d1 = DecisionEngine::decide(
            "руддщ",
            AutoMode::SmartBidirectional,
            &empty,
            &empty,
            &oracle,
        )
        .unwrap();
        assert_eq!(d1.replacement, "hello");
        assert_eq!(d1.direction, SwitchDirection::RuToEn);

        let d2 = DecisionEngine::decide(
            "вшысщкв",
            AutoMode::SmartBidirectional,
            &empty,
            &empty,
            &oracle,
        )
        .unwrap();
        assert_eq!(d2.replacement, "discord");

        // В режиме EnToRuOnly русский ввод не переводится в английский
        assert!(
            DecisionEngine::decide("руддщ", AutoMode::EnToRuOnly, &empty, &empty, &oracle).is_none()
        );
        // Настоящие русские слова никогда не переводятся в EN
        for ru in ["привет", "нет", "год", "мир", "согласен"] {
            assert!(
                DecisionEngine::decide(ru, AutoMode::SmartBidirectional, &empty, &empty, &oracle)
                    .is_none(),
                "русское слово '{ru}' не должно меняться"
            );
        }
    }

    #[test]
    fn respect_ignored_words_and_swap_mixed() {
        let oracle = DefaultWordOracle;
        let mut ignored = BTreeSet::new();
        ignored.insert("ghbdtn".to_string());
        let empty = BTreeSet::new();
        assert!(
            DecisionEngine::decide("ghbdtn", AutoMode::SmartBidirectional, &ignored, &empty, &oracle)
                .is_none()
        );

        let (swapped, dir) = swap_mixed_text("Ghbdtn vbh!");
        assert_eq!(dir, SwitchDirection::EnToRu);
        assert_eq!(swapped, "Привет мир!");
    }

    #[test]
    fn decide_idle_converts_obvious_ru_and_protects_en_prefixes() {
        let oracle = DefaultWordOracle;
        let empty = BTreeSet::new();

        // Пауза на слове без пробела: EN → RU срабатывает, включая `e;` (2 символа) и опечатки `ghbdnt`
        for (input, expected) in [
            ("vlf", "мда"),
            ("e;", "уж"),
            ("nj;", "тож"),
            ("ghbdtn", "привет"),
            ("ghbdnt", "привте"),
            ("cjukfcty", "согласен"),
            ("k.,k.", "люблю"),
            ("[jhjij", "хорошо"),
            (",kby", "блин"),
            ("rfr", "как"),
            ("xnj", "что"),
            ("vbh", "мир"),
        ] {
            let dec = DecisionEngine::decide_idle(
                input,
                AutoMode::SmartBidirectional,
                &empty,
                &empty,
                &oracle,
            )
            .unwrap_or_else(|| panic!("decide_idle должен сработать на '{input}'"));
            assert_eq!(dec.replacement, expected);
            assert_eq!(dec.direction, SwitchDirection::EnToRu);
        }

        // Незаконченные префиксы английских слов, валидные слова и случайная 2-символьная пунктуация не трогаются
        for prefix_or_en in ["ult", "tot", "chro", "disc", "tele", "ant", "hello", "pro", "a,"] {
            assert!(
                DecisionEngine::decide_idle(
                    prefix_or_en,
                    AutoMode::SmartBidirectional,
                    &empty,
                    &empty,
                    &oracle,
                )
                .is_none(),
                "префикс/слово '{prefix_or_en}' нельзя трогать при паузе"
            );
        }

        // Но после пробела `"ult "` (не являющееся полным EN-словом) штатно переходит в `"где"`
        let after_space = DecisionEngine::decide(
            "ult",
            AutoMode::SmartBidirectional,
            &empty,
            &empty,
            &oracle,
        )
        .unwrap();
        assert_eq!(after_space.replacement, "где");
    }
}
