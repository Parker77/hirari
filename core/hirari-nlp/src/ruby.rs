//! Ruby (furigana) span alignment over kanji runs, skipping okurigana.

use serde::{Deserialize, Serialize};

use crate::kana::{contains_kanji, is_kanji, katakana_to_hiragana};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RubySegment {
    pub text: String,
    pub ruby: Option<String>,
}

#[derive(Debug)]
struct Run {
    text: String,
    is_kanji: bool,
}

fn split_runs(surface: &str) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for ch in surface.chars() {
        let k = is_kanji(ch);
        if let Some(last) = runs.last_mut()
            && last.is_kanji == k
        {
            last.text.push(ch);
            continue;
        }
        runs.push(Run {
            text: ch.to_string(),
            is_kanji: k,
        });
    }
    runs
}

/// Aligns `reading_hiragana` strictly over the kanji runs of `surface`, leaving kana/okurigana unannotated.
pub fn align_ruby(surface: &str, reading: &str) -> Vec<RubySegment> {
    if !contains_kanji(surface) || reading.is_empty() {
        return vec![RubySegment {
            text: surface.to_string(),
            ruby: None,
        }];
    }

    let reading_hira = katakana_to_hiragana(reading);
    let runs = split_runs(surface);

    // Fast path: entire surface is kanji (e.g. 今日, 日本語)
    if runs.len() == 1 && runs[0].is_kanji {
        return vec![RubySegment {
            text: surface.to_string(),
            ruby: Some(reading_hira),
        }];
    }

    let mut segments: Vec<RubySegment> = Vec::with_capacity(runs.len());
    let mut r_pos = 0usize;

    for (idx, run) in runs.iter().enumerate() {
        if !run.is_kanji {
            let expected = katakana_to_hiragana(&run.text);
            if reading_hira[r_pos..].starts_with(&expected) {
                r_pos += expected.len();
                segments.push(RubySegment {
                    text: run.text.clone(),
                    ruby: None,
                });
            } else {
                // Alignment mismatch (e.g. irregular ateji) — fall back to whole-word ruby.
                return vec![RubySegment {
                    text: surface.to_string(),
                    ruby: Some(reading_hira),
                }];
            }
        } else {
            // Find where the next non-kanji run appears in the remaining reading.
            if let Some(next_kana_run) = runs.get(idx + 1) {
                let next_expected = katakana_to_hiragana(&next_kana_run.text);
                // Kanji must consume at least one char of reading before the next kana anchor.
                let search_start = reading_hira[r_pos..]
                    .chars()
                    .next()
                    .map(|c| r_pos + c.len_utf8())
                    .unwrap_or(reading_hira.len());

                if let Some(rel) = reading_hira[search_start..].find(&next_expected) {
                    let end = search_start + rel;
                    segments.push(RubySegment {
                        text: run.text.clone(),
                        ruby: Some(reading_hira[r_pos..end].to_string()),
                    });
                    r_pos = end;
                } else {
                    return vec![RubySegment {
                        text: surface.to_string(),
                        ruby: Some(reading_hira),
                    }];
                }
            } else {
                // Trailing kanji run consumes the rest of the reading.
                if r_pos >= reading_hira.len() {
                    return vec![RubySegment {
                        text: surface.to_string(),
                        ruby: Some(reading_hira),
                    }];
                }
                segments.push(RubySegment {
                    text: run.text.clone(),
                    ruby: Some(reading_hira[r_pos..].to_string()),
                });
                r_pos = reading_hira.len();
            }
        }
    }

    if r_pos != reading_hira.len() {
        return vec![RubySegment {
            text: surface.to_string(),
            ruby: Some(reading_hira),
        }];
    }

    segments
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(text: &str, ruby: Option<&str>) -> RubySegment {
        RubySegment {
            text: text.to_string(),
            ruby: ruby.map(str::to_string),
        }
    }

    #[test]
    fn test_align_ruby_standard_cases() {
        assert_eq!(
            align_ruby("食べる", "たべる"),
            vec![seg("食", Some("た")), seg("べる", None)]
        );
        assert_eq!(
            align_ruby("食べ物", "たべもの"),
            vec![
                seg("食", Some("た")),
                seg("べ", None),
                seg("物", Some("もの"))
            ]
        );
        assert_eq!(align_ruby("今日", "きょう"), vec![seg("今日", Some("きょう"))]);
        assert_eq!(
            align_ruby("お兄さん", "おにいさん"),
            vec![
                seg("お", None),
                seg("兄", Some("にい")),
                seg("さん", None)
            ]
        );
        assert_eq!(
            align_ruby("カタカナ", "かたかな"),
            vec![seg("カタカナ", None)]
        );
    }
}
