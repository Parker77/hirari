//! Dictionary query logic (word lookup, in-context ranking, kanji breakdown, Tatoeba examples, FTS5 search).

use std::collections::HashSet;

use hirari_nlp::kana::{is_kanji, katakana_to_hiragana};
use hirari_nlp::{HirariTokenizer, RubySegment};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::DictError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DictLangMode {
    #[default]
    En,
    Ja,
    Both,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DictEntry {
    pub id: i64,
    pub source: String,
    pub lang: String,
    pub expression: String,
    pub reading: String,
    pub alt_readings: Vec<String>,
    pub pos: Vec<String>,
    pub glosses: Vec<String>,
    pub pitch: Option<Vec<i32>>,
    pub priority: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KanjiInfo {
    pub literal: String,
    pub onyomi: Vec<String>,
    pub kunyomi: Vec<String>,
    pub meanings_en: Vec<String>,
    pub stroke_count: Option<i32>,
    pub jlpt: Option<i32>,
    pub grade: Option<i32>,
    pub freq: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExampleSentence {
    pub id: i64,
    pub ja: String,
    pub en: String,
    pub ruby_segments: Vec<RubySegment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LookupRequest {
    pub sentence: String,
    pub char_offset: usize,
    #[serde(default)]
    pub mode: DictLangMode,
    #[serde(default = "default_max_examples")]
    pub max_examples: usize,
    #[serde(default = "default_true")]
    pub include_kanji: bool,
}

fn default_max_examples() -> usize {
    3
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LookupResponse {
    pub matched_surface: String,
    pub match_char_start: usize,
    pub match_char_end: usize,
    pub in_context_reading: String,
    pub ruby_segments: Vec<RubySegment>,
    pub alternative_readings: Vec<String>,
    pub inflection_chain: Vec<String>,
    pub entries: Vec<DictEntry>,
    pub kanji_breakdown: Vec<KanjiInfo>,
    pub examples: Vec<ExampleSentence>,
}

fn parse_json_vec<T: for<'de> Deserialize<'de>>(raw: &str) -> Vec<T> {
    serde_json::from_str(raw).unwrap_or_default()
}

fn row_to_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<DictEntry> {
    let alt_raw: String = row.get(5)?;
    let pos_raw: String = row.get(6)?;
    let gloss_raw: String = row.get(7)?;
    let pitch_raw: Option<String> = row.get(8)?;

    Ok(DictEntry {
        id: row.get(0)?,
        source: row.get(1)?,
        lang: row.get(2)?,
        expression: row.get(3)?,
        reading: row.get(4)?,
        alt_readings: parse_json_vec(&alt_raw),
        pos: parse_json_vec(&pos_raw),
        glosses: parse_json_vec(&gloss_raw),
        pitch: pitch_raw.and_then(|s| serde_json::from_str(&s).ok()),
        priority: row.get(9)?,
    })
}

pub fn query_entries_exact(
    conn: &Connection,
    term: &str,
    mode: DictLangMode,
) -> Result<Vec<DictEntry>, DictError> {
    let hira = katakana_to_hiragana(term);
    // Use UNION so SQLite performs two O(log N) B-tree index seeks instead of a full table scan.
    let sql = match mode {
        DictLangMode::En => {
            "SELECT * FROM ( \
                SELECT id, source, lang, expression, reading, alt_readings, pos, glosses, pitch, priority \
                FROM entries WHERE lang = 'en' AND expression = ?1 \
                UNION \
                SELECT id, source, lang, expression, reading, alt_readings, pos, glosses, pitch, priority \
                FROM entries WHERE reading = ?2 AND lang = 'en' \
             ) ORDER BY priority DESC LIMIT 40"
        }
        DictLangMode::Ja => {
            "SELECT * FROM ( \
                SELECT id, source, lang, expression, reading, alt_readings, pos, glosses, pitch, priority \
                FROM entries WHERE lang = 'ja' AND expression = ?1 \
                UNION \
                SELECT id, source, lang, expression, reading, alt_readings, pos, glosses, pitch, priority \
                FROM entries WHERE reading = ?2 AND lang = 'ja' \
             ) ORDER BY priority DESC LIMIT 40"
        }
        DictLangMode::Both => {
            "SELECT * FROM ( \
                SELECT id, source, lang, expression, reading, alt_readings, pos, glosses, pitch, priority \
                FROM entries WHERE expression = ?1 \
                UNION \
                SELECT id, source, lang, expression, reading, alt_readings, pos, glosses, pitch, priority \
                FROM entries WHERE reading = ?2 \
             ) ORDER BY priority DESC LIMIT 60"
        }
    };

    let mut stmt = conn.prepare_cached(sql)?;
    let rows = stmt.query_map(params![term, hira], row_to_entry)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn query_kanji_for_text(conn: &Connection, text: &str) -> Result<Vec<KanjiInfo>, DictError> {
    let mut seen: HashSet<char> = HashSet::new();
    let mut out = Vec::new();
    let mut stmt = conn.prepare_cached(
        "SELECT literal, onyomi, kunyomi, meanings_en, stroke_count, jlpt, grade, freq FROM kanji WHERE literal = ?1",
    )?;

    for ch in text.chars() {
        if !is_kanji(ch) || !seen.insert(ch) {
            continue;
        }
        let lit = ch.to_string();
        let mut rows = stmt.query_map(params![lit], |row| {
            let on_raw: String = row.get(1)?;
            let kun_raw: String = row.get(2)?;
            let m_raw: String = row.get(3)?;
            Ok(KanjiInfo {
                literal: row.get(0)?,
                onyomi: parse_json_vec(&on_raw),
                kunyomi: parse_json_vec(&kun_raw),
                meanings_en: parse_json_vec(&m_raw),
                stroke_count: row.get(4)?,
                jlpt: row.get(5)?,
                grade: row.get(6)?,
                freq: row.get(7)?,
            })
        })?;
        if let Some(Ok(info)) = rows.next() {
            out.push(info);
        }
    }
    Ok(out)
}

pub fn query_examples(
    conn: &Connection,
    tokenizer: &HirariTokenizer,
    term: &str,
    limit: usize,
) -> Result<Vec<ExampleSentence>, DictError> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare_cached(
        "SELECT s.id, s.ja, s.en FROM sentence_terms st \
         JOIN sentences s ON s.id = st.sentence_id \
         WHERE st.term = ?1 LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![term, limit as i64], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?))
    })?;

    let mut out = Vec::new();
    for r in rows {
        let (id, ja, en) = r?;
        let ruby_segments: Vec<RubySegment> = tokenizer
            .tokenize(&ja)
            .into_iter()
            .flat_map(|t| t.ruby_segments)
            .collect();
        out.push(ExampleSentence {
            id,
            ja,
            en,
            ruby_segments,
        });
    }
    Ok(out)
}

pub fn lookup_in_context(
    conn: &Connection,
    tokenizer: &HirariTokenizer,
    req: &LookupRequest,
) -> Result<Option<LookupResponse>, DictError> {
    let Some(span) = tokenizer.analyze_at(&req.sentence, req.char_offset) else {
        return Ok(None);
    };

    let primary = &span.primary_token;
    let mut in_context_reading = primary.reading_kana.clone();

    // Find the first candidate that resolves to dictionary entries.
    let mut matched_term = primary.orth_base.clone();
    let mut matched_surface = primary.surface.clone();
    let mut inflection_chain = Vec::new();
    let mut entries = Vec::new();

    for cand in &span.candidates {
        let found = query_entries_exact(conn, &cand.term, req.mode)?;
        if !found.is_empty() {
            matched_term = cand.term.clone();
            matched_surface = cand.surface.clone();
            inflection_chain = cand.reasons.clone();
            entries = found;
            break;
        }
    }

    // If a longer multi-token compound matched, synchronize in_context_reading and ruby_segments
    // with the full matched_surface instead of leaving them truncated to primary_token.
    let ruby_segments = if matched_surface == primary.surface {
        primary.ruby_segments.clone()
    } else {
        if let Some(best_reading) = entries
            .iter()
            .find(|e| e.expression == matched_surface && !e.reading.is_empty())
            .or_else(|| entries.iter().find(|e| !e.reading.is_empty()))
            .map(|e| e.reading.clone())
        {
            in_context_reading = best_reading;
        } else {
            let joined: String = tokenizer
                .tokenize(&matched_surface)
                .into_iter()
                .map(|t| t.reading_kana)
                .collect();
            if !joined.is_empty() {
                in_context_reading = joined;
            }
        }
        hirari_nlp::ruby::align_ruby(&matched_surface, &in_context_reading)
    };

    // Sort: matching in-context reading first, then priority DESC.
    entries.sort_by(|a, b| {
        let a_match = a.reading == in_context_reading || a.reading == primary.base_reading_kana;
        let b_match = b.reading == in_context_reading || b.reading == primary.base_reading_kana;
        b_match
            .cmp(&a_match)
            .then_with(|| b.priority.cmp(&a.priority))
    });

    // Collect distinct alternative kana readings.
    let mut alt_seen: HashSet<String> = HashSet::new();
    alt_seen.insert(in_context_reading.clone());
    let mut alternative_readings = Vec::new();
    for e in &entries {
        if !e.reading.is_empty() && alt_seen.insert(e.reading.clone()) {
            alternative_readings.push(e.reading.clone());
        }
        for alt in &e.alt_readings {
            if !alt.is_empty() && alt_seen.insert(alt.clone()) {
                alternative_readings.push(alt.clone());
            }
        }
    }

    let kanji_breakdown = if req.include_kanji {
        query_kanji_for_text(conn, &matched_surface)?
    } else {
        Vec::new()
    };
    let examples = query_examples(conn, tokenizer, &matched_term, req.max_examples)?;

    let match_char_start = primary.char_start;
    let match_char_end = primary.char_start + matched_surface.chars().count();

    Ok(Some(LookupResponse {
        matched_surface,
        match_char_start,
        match_char_end,
        in_context_reading,
        ruby_segments,
        alternative_readings,
        inflection_chain,
        entries,
        kanji_breakdown,
        examples,
    }))
}

pub fn search_dictionary(
    conn: &Connection,
    query: &str,
    mode: DictLangMode,
    limit: usize,
) -> Result<Vec<DictEntry>, DictError> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let mut results = query_entries_exact(conn, trimmed, mode)?;
    if results.len() >= limit {
        results.truncate(limit);
        return Ok(results);
    }

    let mut seen_ids: HashSet<i64> = results.iter().map(|e| e.id).collect();
    let fts_query = format!("\"{}\"", trimmed.replace('"', "\"\""));
    // Bound FTS5 scan with a fast inner LIMIT so broad queries stay <10ms.
    let sql = match mode {
        DictLangMode::En => {
            "SELECT e.id, e.source, e.lang, e.expression, e.reading, e.alt_readings, e.pos, e.glosses, e.pitch, e.priority \
             FROM (SELECT rowid FROM entries_fts WHERE entries_fts MATCH ?1 LIMIT 200) f \
             JOIN entries e ON e.id = f.rowid \
             WHERE e.lang = 'en' ORDER BY e.priority DESC LIMIT ?2"
        }
        DictLangMode::Ja => {
            "SELECT e.id, e.source, e.lang, e.expression, e.reading, e.alt_readings, e.pos, e.glosses, e.pitch, e.priority \
             FROM (SELECT rowid FROM entries_fts WHERE entries_fts MATCH ?1 LIMIT 200) f \
             JOIN entries e ON e.id = f.rowid \
             WHERE e.lang = 'ja' ORDER BY e.priority DESC LIMIT ?2"
        }
        DictLangMode::Both => {
            "SELECT e.id, e.source, e.lang, e.expression, e.reading, e.alt_readings, e.pos, e.glosses, e.pitch, e.priority \
             FROM (SELECT rowid FROM entries_fts WHERE entries_fts MATCH ?1 LIMIT 250) f \
             JOIN entries e ON e.id = f.rowid \
             ORDER BY e.priority DESC LIMIT ?2"
        }
    };

    let mut stmt = conn.prepare_cached(sql)?;
    let rows = stmt.query_map(params![fts_query, limit as i64], row_to_entry)?;
    for r in rows {
        let entry = r?;
        if seen_ids.insert(entry.id) {
            results.push(entry);
            if results.len() >= limit {
                break;
            }
        }
    }

    Ok(results)
}
