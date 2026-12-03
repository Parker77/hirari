//! UniDic 3.x feature string parser with exact column indices.
//!
//! IMPORTANT: Always use column 17 (`kana`) for orthographical kana readings,
//! NEVER column 9 (`pron`), which uses phonetic spellings like `キョー` instead of `キョウ`.

use crate::kana::normalize_reading_for_surface;

#[derive(Debug, Clone, Default)]
pub struct UniDicFeatures {
    pub pos1: String,
    pub pos2: String,
    pub c_type: String,
    pub c_form: String,
    pub lemma: String,
    pub orth_base: String,
    pub reading_kana: String,
    pub base_reading_kana: String,
}

/// Splits a MeCab/UniDic CSV feature line, respecting quoted fields containing commas.
fn split_csv_fields(feature: &str) -> Vec<&str> {
    let mut fields = Vec::with_capacity(24);
    let bytes = feature.as_bytes();
    let mut i = 0;
    let len = bytes.len();

    while i <= len {
        if i == len {
            fields.push("");
            break;
        }
        if bytes[i] == b'"' {
            let start = i + 1;
            i += 1;
            while i < len {
                if bytes[i] == b'"' {
                    if i + 1 < len && bytes[i + 1] == b'"' {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            fields.push(&feature[start..i]);
            if i < len && bytes[i] == b'"' {
                i += 1;
            }
            if i < len && bytes[i] == b',' {
                i += 1;
            } else {
                break;
            }
        } else {
            let start = i;
            while i < len && bytes[i] != b',' {
                i += 1;
            }
            fields.push(&feature[start..i]);
            if i < len && bytes[i] == b',' {
                i += 1;
            } else {
                break;
            }
        }
    }
    fields
}

#[inline]
fn field_opt<'a>(fields: &[&'a str], idx: usize) -> Option<&'a str> {
    fields.get(idx).copied().filter(|s| !s.is_empty() && *s != "*")
}

/// Strips UniDic disambiguation suffixes from `lemma` (e.g. `行く-自動詞` -> `行く`).
fn clean_lemma(raw: &str) -> &str {
    match raw.find('-') {
        Some(pos) if pos > 0 => &raw[..pos],
        _ => raw,
    }
}

/// Parses a UniDic 3.x feature string for `surface`.
pub fn parse_unidic(surface: &str, feature: &str) -> UniDicFeatures {
    let fields = split_csv_fields(feature);

    let pos1 = field_opt(&fields, 0).unwrap_or("").to_string();
    let pos2 = field_opt(&fields, 1).unwrap_or("").to_string();
    let c_type = field_opt(&fields, 4).unwrap_or("").to_string();
    let c_form = field_opt(&fields, 5).unwrap_or("").to_string();

    let raw_lemma = field_opt(&fields, 7).unwrap_or(surface);
    let lemma = clean_lemma(raw_lemma).to_string();

    let orth_base = field_opt(&fields, 10).unwrap_or(&lemma).to_string();

    // UniDic 3.x (29 columns) stores `kana` at index 20 and `kanaBase` at index 21.
    // Older UniDic 2.x (<=20 columns) stored them at indices 17 and 18.
    // NEVER use index 9 (`pron`), which is phonetic (`キョー`) rather than orthographical kana (`キョウ`).
    let (kana_idx, kana_base_idx) = if fields.len() >= 22 { (20, 21) } else { (17, 18) };

    let raw_kana = field_opt(&fields, kana_idx)
        .or_else(|| field_opt(&fields, 6))
        .unwrap_or(surface);
    let reading_kana = normalize_reading_for_surface(surface, raw_kana);

    let raw_base_kana = field_opt(&fields, kana_base_idx)
        .or_else(|| field_opt(&fields, 6))
        .unwrap_or(raw_kana);
    let base_reading_kana = normalize_reading_for_surface(&orth_base, raw_base_kana);

    UniDicFeatures {
        pos1,
        pos2,
        c_type,
        c_form,
        lemma,
        orth_base,
        reading_kana,
        base_reading_kana,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_unidic_uses_kana_not_pron() {
        // Real 29-column UniDic-CWJ 3.1.1 feature layout for 今日 (pron=キョー at idx 9, kana=キョウ at idx 20)
        let feat = "名詞,普通名詞,副詞可能,*,*,*,キョウ,今日,今日,キョー,今日,キョー,和,*,*,*,*,*,*,体,キョウ,キョウ,キョウ,キョウ,1,C3,*,2509094191768064,9128";
        let parsed = parse_unidic("今日", feat);
        assert_eq!(parsed.pos1, "名詞");
        assert_eq!(parsed.lemma, "今日");
        assert_eq!(parsed.orth_base, "今日");
        assert_eq!(parsed.reading_kana, "きょう");
        assert_eq!(parsed.base_reading_kana, "きょう");
    }

    #[test]
    fn test_unidic_strips_lemma_suffix() {
        let feat = "動詞,一般,*,*,五段-カ行,連用形-一般,イク,行く-自動詞,行っ,イッ,行く,イク,和,*,*,*,*,イッ,イク";
        let parsed = parse_unidic("行っ", feat);
        assert_eq!(parsed.lemma, "行く");
        assert_eq!(parsed.orth_base, "行く");
        assert_eq!(parsed.reading_kana, "いっ");
        assert_eq!(parsed.base_reading_kana, "いく");
    }
}
