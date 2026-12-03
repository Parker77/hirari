//! Japanese script detection and Katakana/Hiragana conversion helpers.

/// Returns true if `c` is a CJK Unified Ideograph or Japanese iteration/kanji marker.
#[inline]
pub fn is_kanji(c: char) -> bool {
    matches!(
        c,
        '\u{4E00}'..='\u{9FFF}'
            | '\u{3400}'..='\u{4DBF}'
            | '\u{F900}'..='\u{FAFF}'
            | '々'
            | 'ヶ'
            | 'ヵ'
    )
}

#[inline]
pub fn is_hiragana(c: char) -> bool {
    matches!(c, '\u{3041}'..='\u{3096}' | '\u{309D}'..='\u{309F}')
}

#[inline]
pub fn is_katakana(c: char) -> bool {
    matches!(c, '\u{30A1}'..='\u{30FA}' | '\u{30FD}'..='\u{30FF}' | 'ー')
}

#[inline]
pub fn is_kana(c: char) -> bool {
    is_hiragana(c) || is_katakana(c)
}

pub fn contains_kanji(s: &str) -> bool {
    s.chars().any(is_kanji)
}

pub fn contains_japanese(s: &str) -> bool {
    s.chars().any(|c| is_kanji(c) || is_kana(c))
}

pub fn is_pure_katakana(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| is_katakana(c) || c == '・')
}

/// Converts standard Katakana (`ァ..ヶ`, `ヴ`) to Hiragana (`ぁ..ゖ`, `ゔ`).
pub fn katakana_to_hiragana(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let code = c as u32;
        if (0x30A1..=0x30F6).contains(&code)
            && let Some(h) = char::from_u32(code - 0x60)
        {
            out.push(h);
            continue;
        }
        out.push(c);
    }
    out
}

/// Normalizes a UniDic Katakana reading for display:
/// - Always outputs kana (never romaji).
/// - Preserves Katakana if the surface token itself is pure Katakana (e.g., loanwords).
/// - Otherwise converts to Hiragana.
pub fn normalize_reading_for_surface(surface: &str, unidic_kana: &str) -> String {
    if is_pure_katakana(surface) {
        unidic_kana.to_string()
    } else {
        katakana_to_hiragana(unidic_kana)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_katakana_to_hiragana() {
        assert_eq!(katakana_to_hiragana("キョウ"), "きょう");
        assert_eq!(katakana_to_hiragana("タベル"), "たべる");
        assert_eq!(katakana_to_hiragana("ヴァ"), "ゔぁ");
        assert_eq!(katakana_to_hiragana("ラーメン"), "らーめん");
    }

    #[test]
    fn test_normalize_reading_for_surface() {
        assert_eq!(normalize_reading_for_surface("今日", "キョウ"), "きょう");
        assert_eq!(
            normalize_reading_for_surface("ブラウザ", "ブラウザ"),
            "ブラウザ"
        );
    }
}
