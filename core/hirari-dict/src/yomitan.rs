//! Offline local Yomitan `.zip` dictionary importer.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use hirari_nlp::kana::katakana_to_hiragana;
use rusqlite::params;
use serde::Deserialize;
use serde_json::Value;
use zip::ZipArchive;

use crate::DictError;
use crate::schema::open_writable_with_schema;

#[derive(Debug, Deserialize)]
struct YomitanIndex {
    title: String,
}

fn extract_gloss_text(val: &Value) -> Vec<String> {
    let mut out = Vec::new();
    match val {
        Value::String(s) => {
            let t = s.trim();
            if !t.is_empty() {
                out.push(t.to_string());
            }
        }
        Value::Array(arr) => {
            for item in arr {
                out.extend(extract_gloss_text(item));
            }
        }
        Value::Object(map) => {
            if let Some(content) = map.get("content") {
                out.extend(extract_gloss_text(content));
            }
        }
        _ => {}
    }
    out
}

/// Imports a local Yomitan `.zip` dictionary (`index.json` + `term_bank_*.json`) into `target_db`.
/// Returns `(dictionary_title, imported_entry_count)`.
pub fn import_yomitan_zip(
    zip_path: &Path,
    target_db: &Path,
    lang: &str,
) -> Result<(String, usize), DictError> {
    let file = File::open(zip_path)?;
    let mut archive = ZipArchive::new(file)?;

    let title = {
        let mut idx_file = archive
            .by_name("index.json")
            .map_err(|_| DictError::InvalidYomitan("missing index.json".into()))?;
        let mut buf = String::new();
        idx_file.read_to_string(&mut buf)?;
        let parsed: YomitanIndex = serde_json::from_str(&buf)?;
        parsed.title
    };

    let source = format!("yomitan:{title}");
    let mut conn = open_writable_with_schema(target_db)?;
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM entries WHERE source = ?1", params![&source])?;

    let mut count = 0usize;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO entries (source, lang, expression, reading, alt_readings, pos, glosses, pitch, priority) \
             VALUES (?1, ?2, ?3, ?4, '[]', ?5, ?6, NULL, ?7)",
        )?;

        for i in 0..archive.len() {
            let mut entry = archive.by_index(i)?;
            let name = entry.name().to_string();
            if !name.starts_with("term_bank_") || !name.ends_with(".json") {
                continue;
            }
            let mut buf = String::new();
            entry.read_to_string(&mut buf)?;
            let rows: Vec<Value> = serde_json::from_str(&buf)?;

            for row in rows {
                let Some(arr) = row.as_array() else {
                    continue;
                };
                if arr.len() < 6 {
                    continue;
                }
                let expr = arr[0].as_str().unwrap_or("").trim();
                if expr.is_empty() {
                    continue;
                }
                let raw_reading = arr[1].as_str().unwrap_or("").trim();
                let reading = if raw_reading.is_empty() {
                    katakana_to_hiragana(expr)
                } else {
                    katakana_to_hiragana(raw_reading)
                };
                let pos_tag = arr[2].as_str().unwrap_or("").trim();
                let pos_json = if pos_tag.is_empty() {
                    "[]".to_string()
                } else {
                    serde_json::to_string(&[pos_tag])?
                };
                let score = arr[4].as_i64().unwrap_or(0) as i32;
                let glosses = extract_gloss_text(&arr[5]);
                if glosses.is_empty() {
                    continue;
                }
                let gloss_json = serde_json::to_string(&glosses)?;

                stmt.execute(params![
                    &source, lang, expr, reading, pos_json, gloss_json, score
                ])?;
                count += 1;
            }
        }
    }

    tx.commit()?;
    Ok((title, count))
}
