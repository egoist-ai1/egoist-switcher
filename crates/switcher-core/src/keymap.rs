//! Точное двустороннее отображение физических клавиш US QWERTY ↔ Russian ЙЦУКЕН.

use crate::config::SwitchDirection;

/// Переводит латинский/символьный символ US QWERTY в соответствующий символ русской раскладки ЙЦУКЕН.
/// При `include_slash_punct = true` дополнительно конвертирует `/`, `?`, `@`, `#`, `$`, `^`, `&` (для ручной замены выделения).
pub fn char_en_to_ru(ch: char, include_slash_punct: bool) -> Option<char> {
    let mapped = match ch {
        'q' => 'й', 'Q' => 'Й',
        'w' => 'ц', 'W' => 'Ц',
        'e' => 'у', 'E' => 'У',
        'r' => 'к', 'R' => 'К',
        't' => 'е', 'T' => 'Е',
        'y' => 'н', 'Y' => 'Н',
        'u' => 'г', 'U' => 'Г',
        'i' => 'ш', 'I' => 'Ш',
        'o' => 'щ', 'O' => 'Щ',
        'p' => 'з', 'P' => 'З',
        '[' => 'х', '{' => 'Х',
        ']' => 'ъ', '}' => 'Ъ',
        'a' => 'ф', 'A' => 'Ф',
        's' => 'ы', 'S' => 'Ы',
        'd' => 'в', 'D' => 'В',
        'f' => 'а', 'F' => 'А',
        'g' => 'п', 'G' => 'П',
        'h' => 'р', 'H' => 'Р',
        'j' => 'о', 'J' => 'О',
        'k' => 'л', 'K' => 'Л',
        'l' => 'д', 'L' => 'Д',
        ';' => 'ж', ':' => 'Ж',
        '\'' => 'э', '"' => 'Э',
        'z' => 'я', 'Z' => 'Я',
        'x' => 'ч', 'X' => 'Ч',
        'c' => 'с', 'C' => 'С',
        'v' => 'м', 'V' => 'М',
        'b' => 'и', 'B' => 'И',
        'n' => 'т', 'N' => 'Т',
        'm' => 'ь', 'M' => 'Ь',
        ',' => 'б', '<' => 'Б',
        '.' => 'ю', '>' => 'Ю',
        '`' => 'ё', '~' => 'Ё',
        _ if include_slash_punct => match ch {
            '/' => '.',
            '?' => ',',
            '@' => '"',
            '#' => '№',
            '$' => ';',
            '^' => ':',
            '&' => '?',
            '|' => '/',
            _ => return None,
        },
        _ => return None,
    };
    Some(mapped)
}

/// Переводит кириллический символ русской раскладки ЙЦУКЕН в символ US QWERTY.
pub fn char_ru_to_en(ch: char, include_slash_punct: bool) -> Option<char> {
    let mapped = match ch {
        'й' => 'q', 'Й' => 'Q',
        'ц' => 'w', 'Ц' => 'W',
        'у' => 'e', 'У' => 'E',
        'к' => 'r', 'К' => 'R',
        'е' => 't', 'Е' => 'T',
        'н' => 'y', 'Н' => 'Y',
        'г' => 'u', 'Г' => 'U',
        'ш' => 'i', 'Ш' => 'I',
        'щ' => 'o', 'Щ' => 'O',
        'з' => 'p', 'З' => 'P',
        'х' => '[', 'Х' => '{',
        'ъ' => ']', 'Ъ' => '}',
        'ф' => 'a', 'Ф' => 'A',
        'ы' => 's', 'Ы' => 'S',
        'в' => 'd', 'В' => 'D',
        'а' => 'f', 'А' => 'F',
        'п' => 'g', 'П' => 'G',
        'р' => 'h', 'Р' => 'H',
        'о' => 'j', 'О' => 'J',
        'л' => 'k', 'Л' => 'K',
        'д' => 'l', 'Д' => 'L',
        'ж' => ';', 'Ж' => ':',
        'э' => '\'', 'Э' => '"',
        'я' => 'z', 'Я' => 'Z',
        'ч' => 'x', 'Ч' => 'X',
        'с' => 'c', 'С' => 'C',
        'м' => 'v', 'М' => 'V',
        'и' => 'b', 'И' => 'B',
        'т' => 'n', 'Т' => 'N',
        'ь' => 'm', 'Ь' => 'M',
        'б' => ',', 'Б' => '<',
        'ю' => '.', 'Ю' => '>',
        'ё' => '`', 'Ё' => '~',
        _ if include_slash_punct => match ch {
            '.' => '/',
            ',' => '?',
            '"' => '@',
            '№' => '#',
            ';' => '$',
            ':' => '^',
            '?' => '&',
            '/' => '|',
            _ => return None,
        },
        _ => return None,
    };
    Some(mapped)
}

/// Конвертирует строку в заданном направлении, сохраняя непереводимые символы.
pub fn convert_text(text: &str, dir: SwitchDirection, include_punct: bool) -> String {
    text.chars()
        .map(|ch| match dir {
            SwitchDirection::EnToRu => char_en_to_ru(ch, include_punct).unwrap_or(ch),
            SwitchDirection::RuToEn => char_ru_to_en(ch, include_punct).unwrap_or(ch),
        })
        .collect()
}

/// Переводит смешанный выделенный текст: определяет доминирующую сторону (или меняет каждый символ в противоположный алфавит).
pub fn swap_mixed_text(text: &str) -> (String, SwitchDirection) {
    let mut latin_or_en = 0usize;
    let mut cyrillic = 0usize;
    for ch in text.chars() {
        if is_russian_letter(ch) {
            cyrillic += 1;
        } else if ch.is_ascii_alphabetic() {
            latin_or_en += 1;
        }
    }
    let dir = if cyrillic > latin_or_en {
        SwitchDirection::RuToEn
    } else {
        SwitchDirection::EnToRu
    };
    (convert_text(text, dir, true), dir)
}

pub fn is_russian_letter(ch: char) -> bool {
    matches!(ch, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё')
}

/// Возвращает `true`, если символ используется как русская буква на раскладке US QWERTY (`;`, `'`, `[`, `]`, `,`, `.`, `` ` ``).
pub fn is_qwerty_ru_letter_punct(ch: char) -> bool {
    matches!(
        ch,
        '[' | '{' | ']' | '}' | ';' | ':' | '\'' | '"' | ',' | '<' | '.' | '>' | '`' | '~'
    )
}

/// Отделяет ведущую/хвостовую чистую пунктуацию (кроме буквенных клавиш QWERTY или в fallback-режиме — включая их).
pub fn split_token_edges(raw: &str, aggressive_punct: bool) -> (&str, &str, &str) {
    let is_trim = |c: char| -> bool {
        if matches!(c, '(' | ')' | '!' | '?' | '«' | '»' | '—' | '-') {
            return true;
        }
        aggressive_punct && matches!(c, '.' | ',' | ';' | ':' | '"' | '\'')
    };

    let bytes = raw.as_bytes();
    let mut start = 0usize;
    for (idx, ch) in raw.char_indices() {
        if is_trim(ch) {
            start = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    let mut end = bytes.len();
    for (idx, ch) in raw.char_indices().rev() {
        if idx < start {
            break;
        }
        if is_trim(ch) {
            end = idx;
        } else {
            break;
        }
    }
    if start >= end {
        return (raw, "", "");
    }
    (&raw[..start], &raw[start..end], &raw[end..])
}
