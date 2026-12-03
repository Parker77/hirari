//! Hirari Japanese NLP engine (Vibrato + UniDic + kana/ruby alignment + deinflection).

pub mod deinflect;
pub mod kana;
pub mod ruby;
pub mod unidic;

use std::collections::HashSet;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use vibrato::{Dictionary, Tokenizer};

pub use deinflect::DeinflectionCandidate;
pub use ruby::RubySegment;

#[derive(Debug, Error)]
pub enum NlpError {
    #[error("I/O error loading dictionary: {0}")]
    Io(#[from] std::io::Error),
    #[error("Vibrato dictionary error: {0}")]
    Vibrato(#[from] vibrato::errors::VibratoError),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Token {
    pub surface: String,
    pub byte_start: usize,
    pub byte_end: usize,
    pub char_start: usize,
    pub char_end: usize,
    pub pos1: String,
    pub pos2: String,
    pub lemma: String,
    pub orth_base: String,
    pub reading_kana: String,
    pub base_reading_kana: String,
    pub ruby_segments: Vec<RubySegment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LookupCandidate {
    pub term: String,
    pub surface: String,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyzedSpan {
    pub primary_token: Token,
    pub candidates: Vec<LookupCandidate>,
}

#[derive(Clone)]
pub struct HirariTokenizer {
    inner: Arc<Tokenizer>,
}

impl HirariTokenizer {
    /// Loads a zstd-compressed Vibrato UniDic dictionary (`.dic.zst`).
    pub fn from_zst_path(path: &Path) -> Result<Self, NlpError> {
        let file = File::open(path)?;
        let decoder = zstd::stream::read::Decoder::new(BufReader::new(file))?;
        let dict = Dictionary::read(decoder)?;
        let tokenizer = Tokenizer::new(dict);
        Ok(Self {
            inner: Arc::new(tokenizer),
        })
    }

    /// Tokenizes a Japanese sentence into context-resolved tokens with kana readings & ruby spans.
    pub fn tokenize(&self, sentence: &str) -> Vec<Token> {
        if sentence.is_empty() {
            return Vec::new();
        }
        let mut worker = self.inner.new_worker();
        worker.reset_sentence(sentence);
        worker.tokenize();

        worker
            .token_iter()
            .map(|t| {
                let surface = t.surface().to_string();
                let byte_range = t.range_byte();
                let char_range = t.range_char();
                let feat = unidic::parse_unidic(&surface, t.feature());
                let ruby_segments = ruby::align_ruby(&surface, &feat.reading_kana);

                Token {
                    surface,
                    byte_start: byte_range.start,
                    byte_end: byte_range.end,
                    char_start: char_range.start,
                    char_end: char_range.end,
                    pos1: feat.pos1,
                    pos2: feat.pos2,
                    lemma: feat.lemma,
                    orth_base: feat.orth_base,
                    reading_kana: feat.reading_kana,
                    base_reading_kana: feat.base_reading_kana,
                    ruby_segments,
                }
            })
            .collect()
    }

    /// Analyzes the sentence at `char_offset`, returning the primary context-resolved token
    /// plus prioritized dictionary lookup candidates (compound windows, deinflections, and UniDic lemmas).
    pub fn analyze_at(&self, sentence: &str, char_offset: usize) -> Option<AnalyzedSpan> {
        let tokens = self.tokenize(sentence);
        let primary_idx = tokens
            .iter()
            .position(|t| char_offset >= t.char_start && char_offset < t.char_end)?;
        let primary = tokens[primary_idx].clone();

        let chars: Vec<char> = sentence.chars().collect();
        let start = primary.char_start;
        let max_window = (chars.len().saturating_sub(start)).min(16);

        let mut seen: HashSet<String> = HashSet::new();
        let mut candidates: Vec<LookupCandidate> = Vec::new();

        let is_conjugating = matches!(primary.pos1.as_str(), "動詞" | "形容詞" | "助動詞");

        // For non-conjugating tokens (e.g. nouns like 今日 in 今日はいい天気),
        // trust UniDic's context-aware segmentation FIRST so 今日は doesn't falsely match こんにちは!
        if !is_conjugating {
            for direct in [&primary.orth_base, &primary.lemma, &primary.surface] {
                if !direct.is_empty() && seen.insert(direct.clone()) {
                    candidates.push(LookupCandidate {
                        term: direct.clone(),
                        surface: primary.surface.clone(),
                        reasons: Vec::new(),
                    });
                }
            }
        }

        // Longest-first substring windows starting at primary token's start, with deinflection.
        for len in (1..=max_window).rev() {
            let window: String = chars[start..start + len].iter().collect();
            if window.chars().any(|c| c == '。' || c == '、' || c == '\n') {
                continue;
            }
            for cand in deinflect::deinflect(&window) {
                if seen.insert(cand.term.clone()) {
                    candidates.push(LookupCandidate {
                        term: cand.term,
                        surface: window.clone(),
                        reasons: cand.reasons,
                    });
                }
            }
        }

        // Direct UniDic orth_base & lemma fallback for conjugating tokens.
        if is_conjugating {
            for direct in [&primary.orth_base, &primary.lemma, &primary.surface] {
                if !direct.is_empty() && seen.insert(direct.clone()) {
                    candidates.push(LookupCandidate {
                        term: direct.clone(),
                        surface: primary.surface.clone(),
                        reasons: Vec::new(),
                    });
                }
            }
        }

        Some(AnalyzedSpan {
            primary_token: primary,
            candidates,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn default_unidic_path() -> Option<PathBuf> {
        let local = std::env::var_os("LOCALAPPDATA")?;
        let p = PathBuf::from(local).join("Hirari").join("data").join("unidic.dic.zst");
        if p.exists() { Some(p) } else { None }
    }

    #[test]
    fn test_milestone3_unidic_acceptance() {
        let Some(path) = default_unidic_path() else {
            eprintln!("Skipping UniDic integration test: unidic.dic.zst not found");
            return;
        };

        let tokenizer = HirariTokenizer::from_zst_path(&path).expect("load unidic.dic.zst");

        // 1. 今日はいい天気 -> 今日 must be きょう (NOT キョー!)
        let tokens = tokenizer.tokenize("今日はいい天気");
        let kyou = tokens
            .iter()
            .find(|t| t.surface == "今日")
            .expect("token 今日");
        assert_eq!(kyou.reading_kana, "きょう");
        assert_ne!(kyou.reading_kana, "キョー");

        // 2. 曲がり角 -> 曲がり角 must be まがりかど (with 角 = かど)
        let tokens_kado = tokenizer.tokenize("曲がり角");
        let magarikado = tokens_kado
            .iter()
            .find(|t| t.surface.contains('角'))
            .expect("token containing 角");
        assert!(
            magarikado.reading_kana.ends_with("かど"),
            "Expected reading ending in かど, got: {}",
            magarikado.reading_kana
        );

        // 3. 食べさせられなかった at offset 0 -> deinflects to 食べる
        let span = tokenizer
            .analyze_at("食べさせられなかった", 0)
            .expect("analyze_at offset 0");
        assert!(
            span.candidates.iter().any(|c| c.term == "食べる"),
            "Expected '食べる' in candidates: {:?}",
            span.candidates
        );
    }
}
