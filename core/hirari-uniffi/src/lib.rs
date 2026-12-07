//! UniFFI Rust-to-Kotlin facade exposing Hirari's shared core (`hirari-nlp`, `hirari-dict`,
//! `hirari-adblock`, `hirari-reader`) to the native Android Kotlin application.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use hirari_adblock::AdblockEngine;
use hirari_dict::{DictEngine, DictLangMode, LookupRequest};
use hirari_nlp::HirariTokenizer;
use hirari_reader::{FontPreset, ReaderOptions, WritingMode, extract_article, render_reader_html};
use thiserror::Error;

uniffi::setup_scaffolding!();

#[derive(Debug, Error, uniffi::Error)]
pub enum HirariFfiError {
    #[error("Dictionary import failed: {msg}")]
    ImportFailed { msg: String },
}

#[derive(uniffi::Object)]
pub struct HirariEngine {
    tokenizer: Arc<OnceLock<HirariTokenizer>>,
    dict: Option<DictEngine>,
    adblock: Option<AdblockEngine>,
}

#[uniffi::export]
impl HirariEngine {
    /// Initializes Hirari's offline engines from `data_dir`.
    /// SQLite & Adblock open immediately; UniDic loads asynchronously on a background thread
    /// so Android app startup stays instant.
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Arc<Self> {
        let dir = PathBuf::from(data_dir);
        let unidic_path = dir.join("unidic.dic.zst");
        let dict_path = dir.join("hirari_dict.db");
        let filters_path = dir.join("hirari_filters.dat");

        let tokenizer = Arc::new(OnceLock::new());
        if unidic_path.exists() {
            let slot = Arc::clone(&tokenizer);
            std::thread::spawn(move || {
                if let Ok(tok) = HirariTokenizer::from_zst_path(&unidic_path) {
                    let _ = slot.set(tok);
                }
            });
        }

        let dict = if dict_path.exists() {
            DictEngine::open(&dict_path).ok()
        } else {
            None
        };

        let adblock = if filters_path.exists() {
            AdblockEngine::from_dat_path(&filters_path).ok()
        } else {
            None
        };

        Arc::new(Self {
            tokenizer,
            dict,
            adblock,
        })
    }

    pub fn is_tokenizer_ready(&self) -> bool {
        self.tokenizer.get().is_some()
    }

    pub fn has_dictionary(&self) -> bool {
        self.dict.is_some()
    }

    pub fn has_adblock(&self) -> bool {
        self.adblock.is_some()
    }

    /// Context-aware Japanese lookup returning a JSON-serialized `LookupResponse` (fetches Both
    /// EN + J-J once so the Android bottom sheet switches modes at 0ms with zero re-queries).
    pub fn lookup_in_context_json(
        &self,
        sentence: String,
        char_offset: u32,
        max_examples: u32,
        include_kanji: bool,
    ) -> Option<String> {
        let (Some(tok), Some(dict)) = (self.tokenizer.get(), &self.dict) else {
            return None;
        };
        let resp = dict
            .lookup_in_context(
                tok,
                &LookupRequest {
                    sentence,
                    char_offset: char_offset as usize,
                    mode: DictLangMode::Both,
                    max_examples: max_examples as usize,
                    include_kanji,
                },
            )
            .ok()??;
        serde_json::to_string(&resp).ok()
    }

    /// Direct offline dictionary + FTS5 search returning JSON-serialized `Vec<DictEntry>`.
    pub fn search_dict_json(&self, query: String, limit: u32) -> String {
        let entries = if let Some(dict) = &self.dict {
            dict.search(&query, DictLangMode::Both, limit as usize)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        serde_json::to_string(&entries).unwrap_or_else(|_| "[]".to_string())
    }

    /// Network-level adblock check (called from Android WebView's `shouldInterceptRequest`).
    pub fn should_block_request(
        &self,
        url: String,
        source_url: String,
        resource_type: String,
    ) -> bool {
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return false;
        }
        self.adblock
            .as_ref()
            .map(|ab| ab.check_request(&url, &source_url, &resource_type))
            .unwrap_or(false)
    }

    /// Returns cosmetic hiding CSS rules for `url`.
    pub fn cosmetic_css(&self, url: String) -> String {
        self.adblock
            .as_ref()
            .map(|ab| ab.cosmetic_css(&url))
            .unwrap_or_default()
    }

    /// Extracts main article content from `raw_html` and renders clean Japanese Reader Mode HTML.
    pub fn render_reader_html(
        &self,
        raw_html: String,
        source_url: String,
        vertical: bool,
        dark_theme: bool,
        font_size_px: u16,
    ) -> Option<String> {
        let doc = extract_article(&raw_html, &source_url).ok()?;
        let opts = ReaderOptions {
            writing_mode: if vertical {
                WritingMode::Vertical
            } else {
                WritingMode::Horizontal
            },
            font: FontPreset::BizUdpMincho,
            font_size_px: font_size_px.clamp(14, 32),
            dark_theme,
        };
        Some(render_reader_html(&doc, &opts))
    }

    /// Imports a local offline Yomitan `.zip` dictionary into `target_db_path`.
    pub fn import_yomitan_zip(
        &self,
        zip_path: String,
        target_db_path: String,
        lang: String,
    ) -> Result<String, HirariFfiError> {
        let (title, count) = hirari_dict::yomitan::import_yomitan_zip(
            &PathBuf::from(zip_path),
            &PathBuf::from(target_db_path),
            &lang,
        )
        .map_err(|e| HirariFfiError::ImportFailed { msg: e.to_string() })?;
        Ok(format!("{title} ({count} entries)"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ffi_engine_smoke() {
        let engine = HirariEngine::new("nonexistent_dir_for_unit_test".to_string());
        assert!(!engine.has_dictionary());
        assert!(!engine.has_adblock());
        assert!(!engine.should_block_request(
            "https://ja.wikipedia.org/".into(),
            "https://ja.wikipedia.org/".into(),
            "document".into()
        ));
        let html = engine
            .render_reader_html(
                "<article><p>吾輩は猫である。</p></article>".into(),
                "https://www.aozora.gr.jp/".into(),
                true,
                true,
                19,
            )
            .expect("reader html");
        assert!(html.contains("writing-mode: vertical-rl;"));
    }
}
