//! Hirari offline SQLite dictionary engine (JMdict, KANJIDIC2, Ja-Wiktionary, Tatoeba, Yomitan import).

pub mod query;
pub mod schema;
pub mod yomitan;

use std::path::Path;
use std::sync::Mutex;

use hirari_nlp::HirariTokenizer;
use rusqlite::Connection;
use thiserror::Error;

pub use query::{
    DictEntry, DictLangMode, ExampleSentence, KanjiInfo, LookupRequest, LookupResponse,
};

#[derive(Debug, Error)]
pub enum DictError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Zip error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("Invalid Yomitan dictionary: {0}")]
    InvalidYomitan(String),
}

pub struct DictEngine {
    conn: Mutex<Connection>,
}

impl DictEngine {
    /// Opens `hirari_dict.db` in read-only mode.
    pub fn open(path: &Path) -> Result<Self, DictError> {
        let conn = schema::open_readonly(path)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Context-aware lookup at `req.char_offset` inside `req.sentence`.
    pub fn lookup_in_context(
        &self,
        tokenizer: &HirariTokenizer,
        req: &LookupRequest,
    ) -> Result<Option<LookupResponse>, DictError> {
        let conn = self.conn.lock().expect("dict mutex poisoned");
        query::lookup_in_context(&conn, tokenizer, req)
    }

    /// Direct dictionary & FTS5 search for the omnibox / side-panel search bar.
    pub fn search(
        &self,
        query_str: &str,
        mode: DictLangMode,
        limit: usize,
    ) -> Result<Vec<DictEntry>, DictError> {
        let conn = self.conn.lock().expect("dict mutex poisoned");
        query::search_dictionary(&conn, query_str, mode, limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn data_dir() -> Option<PathBuf> {
        let local = std::env::var_os("LOCALAPPDATA")?;
        let dir = PathBuf::from(local).join("Hirari").join("data");
        if dir.exists() { Some(dir) } else { None }
    }

    #[test]
    fn test_milestone4_dict_acceptance() {
        let Some(dir) = data_dir() else {
            eprintln!("Skipping dict integration test: data dir not found");
            return;
        };
        let db_path = dir.join("hirari_dict.db");
        let dic_path = dir.join("unidic.dic.zst");
        if !db_path.exists() || !dic_path.exists() {
            eprintln!("Skipping dict integration test: hirari_dict.db or unidic.dic.zst missing");
            return;
        }

        let tokenizer = HirariTokenizer::from_zst_path(&dic_path).expect("load unidic");
        let dict = DictEngine::open(&db_path).expect("open hirari_dict.db");

        let resp = dict
            .lookup_in_context(
                &tokenizer,
                &LookupRequest {
                    sentence: "今日はいい天気ですね。".to_string(),
                    char_offset: 0,
                    mode: DictLangMode::Both,
                    max_examples: 3,
                    include_kanji: true,
                },
            )
            .expect("lookup")
            .expect("some lookup response");

        assert_eq!(resp.matched_surface, "今日");
        assert_eq!(resp.in_context_reading, "きょう");
        assert!(
            resp.entries.iter().any(|e| e.source == "jmdict" && e.lang == "en"),
            "Expected JMdict J-E entry for 今日"
        );
        assert!(
            resp.entries.iter().any(|e| e.source == "ja_wiktionary" && e.lang == "ja"),
            "Expected Ja-Wiktionary J-J entry for 今日"
        );
        assert!(
            resp.alternative_readings.iter().any(|r| r == "こんにち"),
            "Expected alternative reading 'こんにち', got: {:?}",
            resp.alternative_readings
        );
        assert!(
            resp.kanji_breakdown.iter().any(|k| k.literal == "今")
                && resp.kanji_breakdown.iter().any(|k| k.literal == "日"),
            "Expected kanji breakdown for 今 and 日"
        );
        assert!(
            !resp.examples.is_empty(),
            "Expected >= 1 Tatoeba example sentence for 今日"
        );

        // Verify every character offset in 食べさせられなかった resolves to 食べる
        let verb_sentence = "昨日の晩ご飯は食べさせられなかったけれど、明日こそ美味しいラーメンを食べに行きたい。";
        for offset in 7..17 {
            let vresp = dict
                .lookup_in_context(
                    &tokenizer,
                    &LookupRequest {
                        sentence: verb_sentence.to_string(),
                        char_offset: offset,
                        mode: DictLangMode::En,
                        max_examples: 1,
                        include_kanji: true,
                    },
                )
                .expect("verb lookup")
                .expect("some verb response");
            assert_eq!(vresp.matched_surface, "食べさせられなかった");
            assert_eq!(vresp.in_context_reading, "たべさせられなかった");
            assert!(
                vresp.entries.iter().any(|e| e.expression == "食べる"),
                "Expected entry '食べる' at offset {offset}, got: {:?}",
                vresp.entries.iter().map(|e| &e.expression).collect::<Vec<_>>()
            );
        }

        // Verify NHK News Easy example: 自転車が盗まれた。 -> every char of 盗まれた resolves to 盗む (ぬすまれた)
        let nhk = "自転車が盗まれた。";
        for offset in 4..8 {
            let nresp = dict
                .lookup_in_context(
                    &tokenizer,
                    &LookupRequest {
                        sentence: nhk.to_string(),
                        char_offset: offset,
                        mode: DictLangMode::En,
                        max_examples: 0,
                        include_kanji: false,
                    },
                )
                .expect("nhk lookup")
                .expect("some nhk response");
            assert_eq!(nresp.matched_surface, "盗まれた");
            assert_eq!(nresp.in_context_reading, "ぬすまれた");
            assert!(
                nresp.entries.iter().any(|e| e.expression == "盗む"),
                "Expected entry '盗む' at offset {offset}, got: {:?}",
                nresp.entries.iter().map(|e| &e.expression).collect::<Vec<_>>()
            );
        }

        // Verify multi-kanji proper noun 神日本磐余彦 in 神日本磐余彦天皇 keeps the full surface & reading
        // rather than shrinking to 1-char "神" while keeping the 6-kanji reading.
        let jinmu = "神日本磐余彦天皇";
        for offset in 0..6 {
            let jresp = dict
                .lookup_in_context(
                    &tokenizer,
                    &LookupRequest {
                        sentence: jinmu.to_string(),
                        char_offset: offset,
                        mode: DictLangMode::Both,
                        max_examples: 0,
                        include_kanji: true,
                    },
                )
                .expect("jinmu lookup")
                .expect("some jinmu response");
            assert_eq!(jresp.matched_surface, "神日本磐余彦");
            assert_eq!(jresp.in_context_reading, "かんやまといわれひこの");
            assert_eq!(jresp.match_char_start, 0);
            assert_eq!(jresp.match_char_end, 6);
            assert_eq!(jresp.kanji_breakdown.len(), 6);
        }
    }
}
