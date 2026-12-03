#!/usr/bin/env python3
"""Download and compile FOSS Japanese dictionaries into hirari_dict.db.

Sources (100% FOSS):
- JMdict_e (EDRDG, CC BY-SA 4.0) -> J-E definitions & alternative readings
- KANJIDIC2 (EDRDG, CC BY-SA 4.0) -> Kanji readings, meanings, stroke count, JLPT
- Japanese Wiktionary (kaikki.org ja-extract, CC BY-SA 4.0) -> J-J monolingual definitions
- Tatoeba JP-EN corpus (CC BY 2.0 FR) -> Offline example sentences + inverted term index
"""

from __future__ import annotations

import argparse
import bz2
import gzip
import json
import os
import shutil
import sqlite3
import tarfile
import urllib.request
import xml.etree.ElementTree as ET
from pathlib import Path

JMDICT_URL = "http://ftp.edrdg.org/pub/Nihongo/JMdict_e.gz"
KANJIDIC_URL = "http://ftp.edrdg.org/pub/Nihongo/kanjidic2.xml.gz"
JA_WIKT_URLS = [
    "https://kaikki.org/jawiktionary/raw-wiktextract-data.jsonl.gz",
    "https://kaikki.org/dictionary/rawdata/ja/ja-extract.jsonl.gz",
    "https://kaikki.org/dictionary/downloads/ja/ja-extract.jsonl.gz",
]
TATOEBA_JPN_URL = "https://downloads.tatoeba.org/exports/per_language/jpn/jpn_sentences.tsv.bz2"
TATOEBA_ENG_URL = "https://downloads.tatoeba.org/exports/per_language/eng/eng_sentences.tsv.bz2"
TATOEBA_LINKS_URL = "https://downloads.tatoeba.org/exports/links.tar.bz2"

USER_AGENT = "HirariDataBuilder/0.1 (+https://github.com/hirari-browser/hirari)"

SCHEMA_SQL = """
CREATE TABLE meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE entries (
    id INTEGER PRIMARY KEY,
    source TEXT NOT NULL,
    lang TEXT NOT NULL,
    expression TEXT NOT NULL,
    reading TEXT NOT NULL,
    alt_readings TEXT NOT NULL,
    pos TEXT NOT NULL,
    glosses TEXT NOT NULL,
    pitch TEXT,
    priority INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX idx_entries_expr ON entries(expression);
CREATE INDEX idx_entries_reading ON entries(reading);
CREATE INDEX idx_entries_lang_expr ON entries(lang, expression);

CREATE VIRTUAL TABLE entries_fts USING fts5(
    expression,
    reading,
    glosses,
    content='entries',
    content_rowid='id'
);

CREATE TABLE kanji (
    literal TEXT PRIMARY KEY,
    onyomi TEXT NOT NULL,
    kunyomi TEXT NOT NULL,
    meanings_en TEXT NOT NULL,
    stroke_count INTEGER,
    jlpt INTEGER,
    grade INTEGER,
    freq INTEGER
);

CREATE TABLE sentences (
    id INTEGER PRIMARY KEY,
    ja TEXT NOT NULL,
    en TEXT NOT NULL
);

CREATE TABLE sentence_terms (
    term TEXT NOT NULL,
    sentence_id INTEGER NOT NULL,
    PRIMARY KEY (term, sentence_id)
) WITHOUT ROWID;
"""


def default_out_dir() -> Path:
    local_app_data = os.environ.get("LOCALAPPDATA")
    if local_app_data:
        return Path(local_app_data) / "Hirari" / "data"
    return Path.home() / ".local" / "share" / "hirari" / "data"


def download_file(url: str, dest: Path) -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    print(f"Downloading {url} ...")
    with urllib.request.urlopen(req, timeout=180) as resp, open(dest, "wb") as out:
        shutil.copyfileobj(resp, out)
    print(f"  Saved {dest.name} ({dest.stat().st_size / (1024 * 1024):.1f} MB)")


def katakana_to_hiragana(text: str) -> str:
    out: list[str] = []
    for ch in text:
        code = ord(ch)
        if 0x30A1 <= code <= 0x30F6:
            out.append(chr(code - 0x60))
        else:
            out.append(ch)
    return "".join(out)


def priority_score(pri_tags: list[str]) -> int:
    score = 0
    for tag in pri_tags:
        if tag in ("news1", "ichi1", "spec1", "gai1"):
            score += 100
        elif tag in ("news2", "ichi2", "spec2", "gai2"):
            score += 50
        elif tag.startswith("nf"):
            try:
                nf = int(tag[2:])
                score += max(0, 50 - nf)
            except ValueError:
                pass
    return score


def import_jmdict(conn: sqlite3.Connection, gz_path: Path) -> set[str]:
    print("Importing JMdict_e...")
    known_terms: set[str] = set()
    batch: list[tuple] = []
    count = 0

    with gzip.open(gz_path, "rb") as f:
        context = ET.iterparse(f, events=("end",))
        for _event, elem in context:
            if elem.tag != "entry":
                continue

            keb_list: list[str] = []
            pri_tags: list[str] = []
            for k_ele in elem.findall("k_ele"):
                keb = k_ele.findtext("keb")
                if keb:
                    keb_list.append(keb)
                pri_tags.extend(p.text for p in k_ele.findall("ke_pri") if p.text)

            reb_list: list[str] = []
            for r_ele in elem.findall("r_ele"):
                reb = r_ele.findtext("reb")
                if reb:
                    reb_list.append(reb)
                pri_tags.extend(p.text for p in r_ele.findall("re_pri") if p.text)

            if not reb_list:
                elem.clear()
                continue

            pos_list: list[str] = []
            glosses: list[str] = []
            for sense in elem.findall("sense"):
                for p in sense.findall("pos"):
                    if p.text and p.text not in pos_list:
                        pos_list.append(p.text)
                sense_glosses = [g.text for g in sense.findall("gloss") if g.text]
                if sense_glosses:
                    glosses.append("; ".join(sense_glosses))

            if not glosses:
                elem.clear()
                continue

            pri = priority_score(pri_tags)
            primary_reading = katakana_to_hiragana(reb_list[0])
            alt_readings = [
                r for r in dict.fromkeys(katakana_to_hiragana(x) for x in reb_list[1:])
                if r != primary_reading
            ]
            pos_json = json.dumps(pos_list, ensure_ascii=False)
            gloss_json = json.dumps(glosses, ensure_ascii=False)
            alt_json = json.dumps(alt_readings, ensure_ascii=False)

            expressions = keb_list if keb_list else [reb_list[0]]
            for expr in expressions:
                batch.append((
                    "jmdict",
                    "en",
                    expr,
                    primary_reading,
                    alt_json,
                    pos_json,
                    gloss_json,
                    None,
                    pri,
                ))
                if len(expr) <= 8:
                    known_terms.add(expr)
                count += 1

            if len(batch) >= 5000:
                conn.executemany(
                    "INSERT INTO entries (source, lang, expression, reading, alt_readings, pos, glosses, pitch, priority) "
                    "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    batch,
                )
                batch.clear()
            elem.clear()

    if batch:
        conn.executemany(
            "INSERT INTO entries (source, lang, expression, reading, alt_readings, pos, glosses, pitch, priority) "
            "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            batch,
        )
    print(f"  Imported {count} JMdict entries.")
    return known_terms


def import_kanjidic(conn: sqlite3.Connection, gz_path: Path) -> None:
    print("Importing KANJIDIC2...")
    batch: list[tuple] = []
    count = 0

    with gzip.open(gz_path, "rb") as f:
        context = ET.iterparse(f, events=("end",))
        for _event, elem in context:
            if elem.tag != "character":
                continue

            literal = elem.findtext("literal")
            if not literal:
                elem.clear()
                continue

            onyomi: list[str] = []
            kunyomi: list[str] = []
            meanings_en: list[str] = []

            rm = elem.find("reading_meaning")
            if rm is not None:
                for rmgroup in rm.findall("rmgroup"):
                    for r in rmgroup.findall("reading"):
                        r_type = r.attrib.get("r_type")
                        if r.text:
                            if r_type == "ja_on":
                                onyomi.append(r.text)
                            elif r_type == "ja_kun":
                                kunyomi.append(r.text)
                    for m in rmgroup.findall("meaning"):
                        if "m_lang" not in m.attrib and m.text:
                            meanings_en.append(m.text)

            misc = elem.find("misc")
            stroke_count = int(misc.findtext("stroke_count")) if (misc is not None and misc.findtext("stroke_count")) else None
            jlpt = int(misc.findtext("jlpt")) if (misc is not None and misc.findtext("jlpt")) else None
            grade = int(misc.findtext("grade")) if (misc is not None and misc.findtext("grade")) else None
            freq = int(misc.findtext("freq")) if (misc is not None and misc.findtext("freq")) else None

            batch.append((
                literal,
                json.dumps(onyomi, ensure_ascii=False),
                json.dumps(kunyomi, ensure_ascii=False),
                json.dumps(meanings_en, ensure_ascii=False),
                stroke_count,
                jlpt,
                grade,
                freq,
            ))
            count += 1
            if len(batch) >= 2000:
                conn.executemany(
                    "INSERT OR REPLACE INTO kanji (literal, onyomi, kunyomi, meanings_en, stroke_count, jlpt, grade, freq) "
                    "VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
                    batch,
                )
                batch.clear()
            elem.clear()

    if batch:
        conn.executemany(
            "INSERT OR REPLACE INTO kanji (literal, onyomi, kunyomi, meanings_en, stroke_count, jlpt, grade, freq) "
            "VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            batch,
        )
    print(f"  Imported {count} KANJIDIC2 characters.")


def is_kana_str(text: str) -> bool:
    if not text:
        return False
    return all(
        (0x3040 <= ord(ch) <= 0x309F)
        or (0x30A0 <= ord(ch) <= 0x30FF)
        or ch in ("ー", "・", " ", "　", "・", "・")
        for ch in text
    )


def import_ja_wiktionary(conn: sqlite3.Connection, gz_path: Path) -> None:
    print("Importing Japanese Wiktionary (J-J)...")
    batch: list[tuple] = []
    count = 0

    with gzip.open(gz_path, "rt", encoding="utf-8", errors="replace") as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            try:
                obj = json.loads(line)
            except json.JSONDecodeError:
                continue

            if obj.get("lang_code") != "ja":
                continue

            word = obj.get("word")
            if not word:
                continue

            glosses: list[str] = []
            for sense in obj.get("senses") or []:
                for g in sense.get("glosses") or []:
                    if g and g not in glosses:
                        glosses.append(g)
            if not glosses:
                continue

            # Extract modern kana readings from forms (jawiktionary tags them 'transliteration')
            readings: list[str] = []
            for form in obj.get("forms") or []:
                tags = form.get("tags") or []
                raw_tags = form.get("raw_tags") or []
                if "歴史的仮名遣い" in raw_tags:
                    continue
                f_str = form.get("form")
                if (
                    f_str
                    and is_kana_str(f_str)
                    and any(t in tags for t in ("transliteration", "hiragana", "katakana", "kana", "reading"))
                ):
                    readings.append(katakana_to_hiragana(f_str))
            if not readings:
                readings.append(katakana_to_hiragana(word))

            primary_reading = readings[0]
            alt_readings = [r for r in dict.fromkeys(readings[1:]) if r != primary_reading]
            pos = [obj["pos"]] if obj.get("pos") else []

            batch.append((
                "ja_wiktionary",
                "ja",
                word,
                primary_reading,
                json.dumps(alt_readings, ensure_ascii=False),
                json.dumps(pos, ensure_ascii=False),
                json.dumps(glosses[:10], ensure_ascii=False),
                None,
                10,
            ))
            count += 1
            if len(batch) >= 5000:
                conn.executemany(
                    "INSERT INTO entries (source, lang, expression, reading, alt_readings, pos, glosses, pitch, priority) "
                    "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    batch,
                )
                batch.clear()

    if batch:
        conn.executemany(
            "INSERT INTO entries (source, lang, expression, reading, alt_readings, pos, glosses, pitch, priority) "
            "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            batch,
        )
    print(f"  Imported {count} Japanese Wiktionary (J-J) entries.")


def import_tatoeba(
    conn: sqlite3.Connection,
    jpn_bz2: Path,
    eng_bz2: Path,
    links_tar_bz2: Path,
    known_terms: set[str],
    max_sentences: int,
) -> None:
    print("Importing Tatoeba JP-EN example sentences...")
    jpn: dict[int, str] = {}
    with bz2.open(jpn_bz2, "rt", encoding="utf-8", errors="replace") as f:
        for line in f:
            parts = line.rstrip("\n").split("\t")
            if len(parts) >= 3:
                jpn[int(parts[0])] = parts[2]

    eng: dict[int, str] = {}
    with bz2.open(eng_bz2, "rt", encoding="utf-8", errors="replace") as f:
        for line in f:
            parts = line.rstrip("\n").split("\t")
            if len(parts) >= 3:
                eng[int(parts[0])] = parts[2]

    pairs: list[tuple[int, str, str]] = []
    seen_jpn: set[int] = set()
    with tarfile.open(links_tar_bz2, "r:bz2") as tf:
        member = next((m for m in tf.getmembers() if m.name.endswith("links.csv")), None)
        if member is None:
            raise RuntimeError("links.csv not found in Tatoeba links.tar.bz2")
        src = tf.extractfile(member)
        assert src is not None
        for raw_line in src:
            parts = raw_line.decode("utf-8", errors="replace").strip().split("\t")
            if len(parts) < 2:
                continue
            a, b = int(parts[0]), int(parts[1])
            if a in jpn and b in eng and a not in seen_jpn:
                seen_jpn.add(a)
                pairs.append((a, jpn[a], eng[b]))
                if len(pairs) >= max_sentences:
                    break

    conn.executemany("INSERT OR IGNORE INTO sentences (id, ja, en) VALUES (?, ?, ?)", pairs)
    print(f"  Imported {len(pairs)} Tatoeba JP-EN pairs. Indexing sentence_terms...")

    # Build inverted index: cap at 20 example sentences per term to keep DB compact.
    term_counts: dict[str, int] = {}
    term_rows: list[tuple[str, int]] = []
    for sid, ja_text, _en_text in pairs:
        n = len(ja_text)
        seen_in_sentence: set[str] = set()
        for i in range(n):
            max_len = min(8, n - i)
            for length in range(1, max_len + 1):
                sub = ja_text[i : i + length]
                if sub in known_terms and sub not in seen_in_sentence:
                    c = term_counts.get(sub, 0)
                    if c < 20:
                        seen_in_sentence.add(sub)
                        term_counts[sub] = c + 1
                        term_rows.append((sub, sid))
        if len(term_rows) >= 20000:
            conn.executemany("INSERT OR IGNORE INTO sentence_terms (term, sentence_id) VALUES (?, ?)", term_rows)
            term_rows.clear()

    if term_rows:
        conn.executemany("INSERT OR IGNORE INTO sentence_terms (term, sentence_id) VALUES (?, ?)", term_rows)
    print(f"  Indexed {len(term_counts)} unique terms across Tatoeba sentences.")


def main() -> None:
    parser = argparse.ArgumentParser(description="Build Hirari offline SQLite dictionary database.")
    parser.add_argument("--out-dir", type=Path, default=default_out_dir())
    parser.add_argument("--cache-dir", type=Path, default=None)
    parser.add_argument("--force", action="store_true")
    parser.add_argument("--skip-wiktionary", action="store_true")
    parser.add_argument("--max-sentences", type=int, default=100_000)
    args = parser.parse_args()

    out_dir: Path = args.out_dir
    cache_dir: Path = args.cache_dir or (out_dir / "_cache")
    out_dir.mkdir(parents=True, exist_ok=True)
    cache_dir.mkdir(parents=True, exist_ok=True)

    jmdict_gz = cache_dir / "JMdict_e.gz"
    kanjidic_gz = cache_dir / "kanjidic2.xml.gz"
    ja_wikt_gz = cache_dir / "ja-extract.jsonl.gz"
    jpn_bz2 = cache_dir / "jpn_sentences.tsv.bz2"
    eng_bz2 = cache_dir / "eng_sentences.tsv.bz2"
    links_bz2 = cache_dir / "links.tar.bz2"

    downloads = [
        (JMDICT_URL, jmdict_gz),
        (KANJIDIC_URL, kanjidic_gz),
        (TATOEBA_JPN_URL, jpn_bz2),
        (TATOEBA_ENG_URL, eng_bz2),
        (TATOEBA_LINKS_URL, links_bz2),
    ]
    for url, path in downloads:
        if not path.exists() or args.force:
            download_file(url, path)

    if not args.skip_wiktionary and (not ja_wikt_gz.exists() or args.force):
        last_err: Exception | None = None
        for url in JA_WIKT_URLS:
            try:
                download_file(url, ja_wikt_gz)
                last_err = None
                break
            except Exception as exc:
                print(f"  Mirror failed ({url}): {exc}")
                last_err = exc
        if last_err is not None:
            raise last_err

    db_path = out_dir / "hirari_dict.db"
    tmp_db = out_dir / "hirari_dict.db.tmp"
    if tmp_db.exists():
        tmp_db.unlink()

    conn = sqlite3.connect(tmp_db)
    conn.execute("PRAGMA synchronous = OFF;")
    conn.execute("PRAGMA journal_mode = MEMORY;")
    conn.executescript(SCHEMA_SQL)

    with conn:
        conn.execute("INSERT INTO meta (key, value) VALUES ('schema_version', '1')")
        known_terms = import_jmdict(conn, jmdict_gz)
        import_kanjidic(conn, kanjidic_gz)
        if not args.skip_wiktionary and ja_wikt_gz.exists():
            import_ja_wiktionary(conn, ja_wikt_gz)
        import_tatoeba(conn, jpn_bz2, eng_bz2, links_bz2, known_terms, args.max_sentences)

        print("Populating FTS5 index (entries_fts)...")
        conn.execute("INSERT INTO entries_fts(entries_fts) VALUES('rebuild');")

    conn.execute("VACUUM;")
    conn.close()

    if db_path.exists():
        db_path.unlink()
    tmp_db.rename(db_path)
    print(f"Built {db_path} ({db_path.stat().st_size / (1024 * 1024):.1f} MB)")


if __name__ == "__main__":
    main()
