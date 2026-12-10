//! Hirari Japanese NLP engine (Vibrato + UniDic + kana/ruby alignment + deinflection).

pub mod deinflect;
pub mod kana;
pub mod ruby;
pub mod unidic;

use std::collections::HashSet;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use vibrato::tokenizer::worker::Worker;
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

/// Owns a heap-pinned `Tokenizer` alongside a reusable `Worker` so lattice buffers are never
/// reallocated on every hover/click lookup.
struct TokenizerInner {
    worker: Mutex<Option<Worker<'static>>>,
    tokenizer_ptr: *mut Tokenizer,
}

// SAFETY: `Tokenizer` is immutable after construction (`Send + Sync`), and `Worker` is guarded by `Mutex`.
unsafe impl Send for TokenizerInner {}
unsafe impl Sync for TokenizerInner {}

impl Drop for TokenizerInner {
    fn drop(&mut self) {
        // Drop the `Worker` (which borrows `tokenizer_ptr`) strictly BEFORE freeing the `Tokenizer`.
        if let Ok(mut guard) = self.worker.lock() {
            guard.take();
        }
        unsafe {
            drop(Box::from_raw(self.tokenizer_ptr));
        }
    }
}

#[derive(Clone)]
pub struct HirariTokenizer {
    inner: Arc<TokenizerInner>,
}

impl HirariTokenizer {
    /// Loads a zstd-compressed Vibrato UniDic dictionary (`.dic.zst`).
    pub fn from_zst_path(path: &Path) -> Result<Self, NlpError> {
        let file = File::open(path)?;
        let decoder = zstd::stream::read::Decoder::new(BufReader::new(file))?;
        let dict = Dictionary::read(decoder)?;
        let tokenizer_ptr = Box::into_raw(Box::new(Tokenizer::new(dict)));
        // SAFETY: `tokenizer_ptr` remains valid and immovable until `TokenizerInner::drop`,
        // which drops `worker` strictly before freeing `tokenizer_ptr`.
        let worker = unsafe { (&*tokenizer_ptr).new_worker() };
        Ok(Self {
            inner: Arc::new(TokenizerInner {
                worker: Mutex::new(Some(worker)),
                tokenizer_ptr,
            }),
        })
    }

    /// Tokenizes a Japanese sentence into context-resolved tokens with kana readings & ruby spans.
    pub fn tokenize(&self, sentence: &str) -> Vec<Token> {
        if sentence.is_empty() {
            return Vec::new();
        }
        let mut guard = self.inner.worker.lock().expect("tokenizer worker mutex poisoned");
        let worker = guard.as_mut().expect("tokenizer worker dropped");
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

    /// Analyzes the sentence at `char_offset`, returning the context-resolved token (or full
    /// conjugated verb/adjective phrase) plus prioritized dictionary lookup candidates.
    pub fn analyze_at(&self, sentence: &str, char_offset: usize) -> Option<AnalyzedSpan> {
        let tokens = self.tokenize(sentence);
        let primary_idx = tokens
            .iter()
            .position(|t| char_offset >= t.char_start && char_offset < t.char_end)?;

        // Helper: is this token a conjugation suffix/auxiliary attached to a preceding verb/adj?
        let is_aux_suffix = |t: &Token| -> bool {
            t.pos1 == "助動詞"
                || (t.pos1 == "助詞"
                    && t.pos2 == "接続助詞"
                    && matches!(t.surface.as_str(), "て" | "で" | "ちゃ" | "じゃ"))
                || (t.pos1 == "動詞"
                    && t.pos2 == "非自立可能"
                    && matches!(
                        t.orth_base.as_str(),
                        "いる" | "居る" | "てる" | "しまう" | "仕舞う" | "おく" | "置く"
                    ))
        };

        // 1. If hovering an auxiliary/conjugation suffix (e.g. させ/られ/なかっ/た in 食べさせられなかった),
        //    walk backwards to the head verb/adjective of the conjugation chain.
        let mut head_idx = primary_idx;
        if is_aux_suffix(&tokens[head_idx]) {
            let mut probe = head_idx;
            while probe > 0 && is_aux_suffix(&tokens[probe]) {
                probe -= 1;
                if matches!(tokens[probe].pos1.as_str(), "動詞" | "形容詞")
                    && !is_aux_suffix(&tokens[probe])
                {
                    head_idx = probe;
                    break;
                }
            }
        }

        // 2. If head is a verb or adjective, extend forwards across all contiguous conjugation suffixes
        //    to capture the complete inflected phrase (e.g. 食べ + させ + られ + なかっ + た).
        let is_conjugating = matches!(tokens[head_idx].pos1.as_str(), "動詞" | "形容詞");
        let mut end_idx = head_idx;
        if is_conjugating {
            while end_idx + 1 < tokens.len() && is_aux_suffix(&tokens[end_idx + 1]) {
                end_idx += 1;
            }
        }

        // Build the primary Token representing either the single token or the merged conjugated phrase.
        let primary = if end_idx > head_idx {
            let head = &tokens[head_idx];
            let tail = &tokens[end_idx];
            let merged_surface: String = tokens[head_idx..=end_idx]
                .iter()
                .map(|t| t.surface.as_str())
                .collect();
            let merged_reading: String = tokens[head_idx..=end_idx]
                .iter()
                .map(|t| t.reading_kana.as_str())
                .collect();
            let merged_ruby: Vec<RubySegment> = tokens[head_idx..=end_idx]
                .iter()
                .flat_map(|t| t.ruby_segments.iter().cloned())
                .collect();
            Token {
                surface: merged_surface,
                byte_start: head.byte_start,
                byte_end: tail.byte_end,
                char_start: head.char_start,
                char_end: tail.char_end,
                pos1: head.pos1.clone(),
                pos2: head.pos2.clone(),
                lemma: head.lemma.clone(),
                orth_base: head.orth_base.clone(),
                reading_kana: merged_reading,
                base_reading_kana: head.base_reading_kana.clone(),
                ruby_segments: merged_ruby,
            }
        } else {
            tokens[head_idx].clone()
        };

        let mut seen: HashSet<String> = HashSet::new();
        let mut candidates: Vec<LookupCandidate> = Vec::new();

        if is_conjugating {
            // Prioritize deinflecting the exact full conjugated phrase FIRST (keeps exact inflection chain!),
            // then fall back to UniDic head verb's orth_base/lemma (handles irregulars & rare forms).
            for cand in deinflect::deinflect(&primary.surface) {
                if seen.insert(cand.term.clone()) {
                    candidates.push(LookupCandidate {
                        term: cand.term,
                        surface: primary.surface.clone(),
                        reasons: cand.reasons,
                    });
                }
            }
            for direct in [&primary.orth_base, &primary.lemma, &primary.surface] {
                if !direct.is_empty() && seen.insert(direct.clone()) {
                    candidates.push(LookupCandidate {
                        term: direct.clone(),
                        surface: primary.surface.clone(),
                        reasons: Vec::new(),
                    });
                }
            }
        } else {
            // For non-conjugating tokens (e.g. nouns like 今日 in 今日はいい天気),
            // trust UniDic's context-aware segmentation FIRST so 今日は doesn't falsely match こんにちは!
            for direct in [&primary.orth_base, &primary.lemma, &primary.surface] {
                if !direct.is_empty() && seen.insert(direct.clone()) {
                    candidates.push(LookupCandidate {
                        term: direct.clone(),
                        surface: primary.surface.clone(),
                        reasons: Vec::new(),
                    });
                }
            }

            // Secondary fallback: multi-token compound windows LONGER than primary.surface
            // starting at primary token's start (e.g. when UniDic splits a dictionary compound).
            // Never shrink below primary.surface, so proper nouns like 神日本磐余彦 don't
            // degrade into a 1-kanji false match like 神 while keeping the 6-kanji reading.
            let chars: Vec<char> = sentence.chars().collect();
            let start = primary.char_start;
            let primary_char_len = primary.surface.chars().count();
            let max_window = (chars.len().saturating_sub(start)).min(12);
            for len in ((primary_char_len + 1)..=max_window).rev() {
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

        // 3. Every character offset in 食べさせられなかった (offsets 7..17 in full sentence) -> 食べる
        let full = "昨日の晩ご飯は食べさせられなかったけれど";
        for offset in 7..17 {
            let span = tokenizer
                .analyze_at(full, offset)
                .expect("analyze_at verb phrase");
            assert_eq!(
                span.primary_token.surface, "食べさせられなかった",
                "Expected full merged phrase at offset {offset}"
            );
            assert_eq!(span.primary_token.reading_kana, "たべさせられなかった");
            assert!(
                span.candidates.iter().any(|c| c.term == "食べる"),
                "Expected '食べる' at offset {offset}, got: {:?}",
                span.candidates
            );
        }
    }
}
