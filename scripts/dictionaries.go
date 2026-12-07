package main

import (
	"archive/tar"
	"bufio"
	"compress/bzip2"
	"compress/gzip"
	"database/sql"
	"encoding/json"
	"encoding/xml"
	"flag"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"time"
	"unicode/utf8"

	_ "modernc.org/sqlite"
)

const (
	jmdictURL       = "http://ftp.edrdg.org/pub/Nihongo/JMdict_e.gz"
	kanjidicURL     = "http://ftp.edrdg.org/pub/Nihongo/kanjidic2.xml.gz"
	tatoebaJpnURL   = "https://downloads.tatoeba.org/exports/per_language/jpn/jpn_sentences.tsv.bz2"
	tatoebaEngURL   = "https://downloads.tatoeba.org/exports/per_language/eng/eng_sentences.tsv.bz2"
	tatoebaLinksURL = "https://downloads.tatoeba.org/exports/links.tar.bz2"
)

var jaWiktURLs = []string{
	"https://kaikki.org/jawiktionary/raw-wiktextract-data.jsonl.gz",
	"https://kaikki.org/dictionary/rawdata/ja/ja-extract.jsonl.gz",
	"https://kaikki.org/dictionary/downloads/ja/ja-extract.jsonl.gz",
}

const dictSchemaSQL = `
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
`

var entityDeclRe = regexp.MustCompile(`<!ENTITY\s+(\S+)\s+"([^"]*)"\s*>`)

func priorityScore(priTags []string) int {
	score := 0
	for _, tag := range priTags {
		switch tag {
		case "news1", "ichi1", "spec1", "gai1":
			score += 100
		case "news2", "ichi2", "spec2", "gai2":
			score += 50
		default:
			if strings.HasPrefix(tag, "nf") {
				if nf, err := strconv.Atoi(tag[2:]); err == nil && nf < 50 {
					score += 50 - nf
				}
			}
		}
	}
	return score
}

type jmdictEntry struct {
	KEles  []jmdictKEle  `xml:"k_ele"`
	REles  []jmdictREle  `xml:"r_ele"`
	Senses []jmdictSense `xml:"sense"`
}

type jmdictKEle struct {
	Keb   string   `xml:"keb"`
	KePri []string `xml:"ke_pri"`
}

type jmdictREle struct {
	Reb   string   `xml:"reb"`
	RePri []string `xml:"re_pri"`
}

type jmdictSense struct {
	Pos     []string `xml:"pos"`
	Glosses []string `xml:"gloss"`
}

func importJMdict(tx *sql.Tx, gzPath string) (map[string]struct{}, error) {
	fmt.Println("Importing JMdict_e...")
	knownTerms := make(map[string]struct{}, 200000)

	f, err := os.Open(gzPath)
	if err != nil {
		return nil, err
	}
	defer f.Close()

	gz, err := gzip.NewReader(f)
	if err != nil {
		return nil, err
	}
	defer gz.Close()

	stmt, err := tx.Prepare(`INSERT INTO entries (source, lang, expression, reading, alt_readings, pos, glosses, pitch, priority) VALUES (?, ?, ?, ?, ?, ?, ?, NULL, ?)`)
	if err != nil {
		return nil, err
	}
	defer stmt.Close()

	dec := xml.NewDecoder(gz)
	dec.Entity = make(map[string]string)

	count := 0
	for {
		tok, err := dec.Token()
		if err == io.EOF {
			break
		}
		if err != nil {
			return nil, fmt.Errorf("parse JMdict XML: %w", err)
		}

		switch t := tok.(type) {
		case xml.Directive:
			// Populate internal DTD entities (e.g. <!ENTITY n "noun (common)...">)
			for _, m := range entityDeclRe.FindAllSubmatch(t, -1) {
				dec.Entity[string(m[1])] = string(m[2])
			}
		case xml.StartElement:
			if t.Name.Local != "entry" {
				continue
			}
			var entry jmdictEntry
			if err := dec.DecodeElement(&entry, &t); err != nil {
				return nil, fmt.Errorf("decode JMdict entry: %w", err)
			}

			var kebList, rebList, priTags []string
			for _, k := range entry.KEles {
				if k.Keb != "" {
					kebList = append(kebList, k.Keb)
				}
				priTags = append(priTags, k.KePri...)
			}
			for _, r := range entry.REles {
				if r.Reb != "" {
					rebList = append(rebList, r.Reb)
				}
				priTags = append(priTags, r.RePri...)
			}
			if len(rebList) == 0 {
				continue
			}

			posList := make([]string, 0, 4)
			glosses := make([]string, 0, len(entry.Senses))
			for _, s := range entry.Senses {
				for _, p := range s.Pos {
					if p != "" && !slices.Contains(posList, p) {
						posList = append(posList, p)
					}
				}
				var senseGlosses []string
				for _, g := range s.Glosses {
					if g != "" {
						senseGlosses = append(senseGlosses, g)
					}
				}
				if len(senseGlosses) > 0 {
					glosses = append(glosses, strings.Join(senseGlosses, "; "))
				}
			}
			if len(glosses) == 0 {
				continue
			}

			pri := priorityScore(priTags)
			primaryReading := katakanaToHiragana(rebList[0])
			altReadings := make([]string, 0, len(rebList))
			seenAlt := map[string]struct{}{primaryReading: {}}
			for _, r := range rebList[1:] {
				hr := katakanaToHiragana(r)
				if _, ok := seenAlt[hr]; !ok {
					seenAlt[hr] = struct{}{}
					altReadings = append(altReadings, hr)
				}
			}

			posJSON := marshalJSONCompact(posList)
			glossJSON := marshalJSONCompact(glosses)
			altJSON := marshalJSONCompact(altReadings)

			expressions := kebList
			if len(expressions) == 0 {
				expressions = []string{rebList[0]}
			}
			for _, expr := range expressions {
				if _, err := stmt.Exec("jmdict", "en", expr, primaryReading, altJSON, posJSON, glossJSON, pri); err != nil {
					return nil, err
				}
				if utf8.RuneCountInString(expr) <= 8 {
					knownTerms[expr] = struct{}{}
				}
				count++
			}
		}
	}

	fmt.Printf("  Imported %d JMdict entries.\n", count)
	return knownTerms, nil
}

type kanjidicCharacter struct {
	Literal        string `xml:"literal"`
	ReadingMeaning struct {
		RMGroups []struct {
			Readings []struct {
				Type  string `xml:"r_type,attr"`
				Value string `xml:",chardata"`
			} `xml:"reading"`
			Meanings []struct {
				Lang  string `xml:"m_lang,attr"`
				Value string `xml:",chardata"`
			} `xml:"meaning"`
		} `xml:"rmgroup"`
	} `xml:"reading_meaning"`
	Misc struct {
		StrokeCount string `xml:"stroke_count"`
		JLPT        string `xml:"jlpt"`
		Grade       string `xml:"grade"`
		Freq        string `xml:"freq"`
	} `xml:"misc"`
}

func parseOptionalInt(s string) any {
	s = strings.TrimSpace(s)
	if s == "" {
		return nil
	}
	v, err := strconv.Atoi(s)
	if err != nil {
		return nil
	}
	return v
}

func importKanjidic(tx *sql.Tx, gzPath string) error {
	fmt.Println("Importing KANJIDIC2...")
	f, err := os.Open(gzPath)
	if err != nil {
		return err
	}
	defer f.Close()

	gz, err := gzip.NewReader(f)
	if err != nil {
		return err
	}
	defer gz.Close()

	stmt, err := tx.Prepare(`INSERT OR REPLACE INTO kanji (literal, onyomi, kunyomi, meanings_en, stroke_count, jlpt, grade, freq) VALUES (?, ?, ?, ?, ?, ?, ?, ?)`)
	if err != nil {
		return err
	}
	defer stmt.Close()

	dec := xml.NewDecoder(gz)
	count := 0
	for {
		tok, err := dec.Token()
		if err == io.EOF {
			break
		}
		if err != nil {
			return fmt.Errorf("parse KANJIDIC2 XML: %w", err)
		}
		start, ok := tok.(xml.StartElement)
		if !ok || start.Name.Local != "character" {
			continue
		}
		var ch kanjidicCharacter
		if err := dec.DecodeElement(&ch, &start); err != nil {
			return fmt.Errorf("decode KANJIDIC2 character: %w", err)
		}
		if ch.Literal == "" {
			continue
		}

		onyomi := make([]string, 0, 4)
		kunyomi := make([]string, 0, 4)
		meaningsEn := make([]string, 0, 4)
		for _, g := range ch.ReadingMeaning.RMGroups {
			for _, r := range g.Readings {
				if r.Value == "" {
					continue
				}
				switch r.Type {
				case "ja_on":
					onyomi = append(onyomi, r.Value)
				case "ja_kun":
					kunyomi = append(kunyomi, r.Value)
				}
			}
			for _, m := range g.Meanings {
				if m.Lang == "" && m.Value != "" {
					meaningsEn = append(meaningsEn, m.Value)
				}
			}
		}

		if _, err := stmt.Exec(
			ch.Literal,
			marshalJSONCompact(onyomi),
			marshalJSONCompact(kunyomi),
			marshalJSONCompact(meaningsEn),
			parseOptionalInt(ch.Misc.StrokeCount),
			parseOptionalInt(ch.Misc.JLPT),
			parseOptionalInt(ch.Misc.Grade),
			parseOptionalInt(ch.Misc.Freq),
		); err != nil {
			return err
		}
		count++
	}

	fmt.Printf("  Imported %d KANJIDIC2 characters.\n", count)
	return nil
}

type wiktEntry struct {
	LangCode string `json:"lang_code"`
	Word     string `json:"word"`
	Pos      string `json:"pos"`
	Senses   []struct {
		Glosses []string `json:"glosses"`
	} `json:"senses"`
	Forms []struct {
		Form    string   `json:"form"`
		Tags    []string `json:"tags"`
		RawTags []string `json:"raw_tags"`
	} `json:"forms"`
}

func importJaWiktionary(tx *sql.Tx, gzPath string) error {
	fmt.Println("Importing Japanese Wiktionary (J-J)...")
	f, err := os.Open(gzPath)
	if err != nil {
		return err
	}
	defer f.Close()

	gz, err := gzip.NewReader(f)
	if err != nil {
		return err
	}
	defer gz.Close()

	stmt, err := tx.Prepare(`INSERT INTO entries (source, lang, expression, reading, alt_readings, pos, glosses, pitch, priority) VALUES (?, ?, ?, ?, ?, ?, ?, NULL, ?)`)
	if err != nil {
		return err
	}
	defer stmt.Close()

	sc := bufio.NewScanner(gz)
	sc.Buffer(make([]byte, 256*1024), 16*1024*1024)

	count := 0
	for sc.Scan() {
		line := strings.TrimSpace(sc.Text())
		if line == "" {
			continue
		}
		var obj wiktEntry
		if err := json.Unmarshal([]byte(line), &obj); err != nil {
			continue
		}
		if obj.LangCode != "ja" || obj.Word == "" {
			continue
		}

		glosses := make([]string, 0, 8)
		for _, s := range obj.Senses {
			for _, g := range s.Glosses {
				if g != "" && !slices.Contains(glosses, g) {
					glosses = append(glosses, g)
				}
			}
		}
		if len(glosses) == 0 {
			continue
		}

		var readings []string
		for _, form := range obj.Forms {
			if slices.Contains(form.RawTags, "歴史的仮名遣い") {
				continue
			}
			if form.Form != "" && isKanaStr(form.Form) && hasReadingTag(form.Tags) {
				readings = append(readings, katakanaToHiragana(form.Form))
			}
		}
		if len(readings) == 0 {
			readings = append(readings, katakanaToHiragana(obj.Word))
		}

		primaryReading := readings[0]
		altReadings := make([]string, 0, len(readings))
		seenAlt := map[string]struct{}{primaryReading: {}}
		for _, r := range readings[1:] {
			if _, ok := seenAlt[r]; !ok {
				seenAlt[r] = struct{}{}
				altReadings = append(altReadings, r)
			}
		}

		pos := []string{}
		if obj.Pos != "" {
			pos = []string{obj.Pos}
		}
		if len(glosses) > 10 {
			glosses = glosses[:10]
		}

		if _, err := stmt.Exec(
			"ja_wiktionary",
			"ja",
			obj.Word,
			primaryReading,
			marshalJSONCompact(altReadings),
			marshalJSONCompact(pos),
			marshalJSONCompact(glosses),
			10,
		); err != nil {
			return err
		}
		count++
	}
	if err := sc.Err(); err != nil {
		return err
	}

	fmt.Printf("  Imported %d Japanese Wiktionary (J-J) entries.\n", count)
	return nil
}

func hasReadingTag(tags []string) bool {
	for _, t := range tags {
		switch t {
		case "transliteration", "hiragana", "katakana", "kana", "reading":
			return true
		}
	}
	return false
}

func readTatoebaTSV(bz2Path string) (map[int]string, error) {
	f, err := os.Open(bz2Path)
	if err != nil {
		return nil, err
	}
	defer f.Close()

	res := make(map[int]string, 200000)
	sc := bufio.NewScanner(bzip2.NewReader(f))
	sc.Buffer(make([]byte, 64*1024), 4*1024*1024)
	for sc.Scan() {
		parts := strings.SplitN(sc.Text(), "\t", 4)
		if len(parts) < 3 {
			continue
		}
		id, err := strconv.Atoi(parts[0])
		if err != nil {
			continue
		}
		res[id] = parts[2]
	}
	return res, sc.Err()
}

type sentencePair struct {
	id int
	ja string
	en string
}

func importTatoeba(tx *sql.Tx, jpnBz2, engBz2, linksTarBz2 string, knownTerms map[string]struct{}, maxSentences int) error {
	fmt.Println("Importing Tatoeba JP-EN example sentences...")
	jpn, err := readTatoebaTSV(jpnBz2)
	if err != nil {
		return err
	}
	eng, err := readTatoebaTSV(engBz2)
	if err != nil {
		return err
	}

	f, err := os.Open(linksTarBz2)
	if err != nil {
		return err
	}
	defer f.Close()

	tr := tar.NewReader(bzip2.NewReader(f))
	pairs := make([]sentencePair, 0, maxSentences)
	seenJpn := make(map[int]struct{}, maxSentences)
	foundLinks := false

	for {
		hdr, err := tr.Next()
		if err == io.EOF {
			break
		}
		if err != nil {
			return fmt.Errorf("read links.tar.bz2: %w", err)
		}
		if !strings.HasSuffix(hdr.Name, "links.csv") {
			continue
		}
		foundLinks = true
		sc := bufio.NewScanner(tr)
		sc.Buffer(make([]byte, 64*1024), 1024*1024)
		for sc.Scan() {
			parts := strings.SplitN(strings.TrimSpace(sc.Text()), "\t", 3)
			if len(parts) < 2 {
				continue
			}
			a, err1 := strconv.Atoi(parts[0])
			b, err2 := strconv.Atoi(parts[1])
			if err1 != nil || err2 != nil {
				continue
			}
			jaText, okJa := jpn[a]
			enText, okEn := eng[b]
			if okJa && okEn {
				if _, dup := seenJpn[a]; !dup {
					seenJpn[a] = struct{}{}
					pairs = append(pairs, sentencePair{id: a, ja: jaText, en: enText})
					if len(pairs) >= maxSentences {
						break
					}
				}
			}
		}
		if err := sc.Err(); err != nil {
			return err
		}
		break
	}
	if !foundLinks {
		return fmt.Errorf("links.csv not found in Tatoeba links.tar.bz2")
	}

	sentStmt, err := tx.Prepare(`INSERT OR IGNORE INTO sentences (id, ja, en) VALUES (?, ?, ?)`)
	if err != nil {
		return err
	}
	defer sentStmt.Close()

	for _, p := range pairs {
		if _, err := sentStmt.Exec(p.id, p.ja, p.en); err != nil {
			return err
		}
	}
	fmt.Printf("  Imported %d Tatoeba JP-EN pairs. Indexing sentence_terms...\n", len(pairs))

	termStmt, err := tx.Prepare(`INSERT OR IGNORE INTO sentence_terms (term, sentence_id) VALUES (?, ?)`)
	if err != nil {
		return err
	}
	defer termStmt.Close()

	termCounts := make(map[string]int, 50000)
	for _, p := range pairs {
		runes := []rune(p.ja)
		n := len(runes)
		seenInSentence := make(map[string]struct{}, 16)
		for i := 0; i < n; i++ {
			maxLen := 8
			if n-i < maxLen {
				maxLen = n - i
			}
			for length := 1; length <= maxLen; length++ {
				sub := string(runes[i : i+length])
				if _, known := knownTerms[sub]; !known {
					continue
				}
				if _, dup := seenInSentence[sub]; dup {
					continue
				}
				if termCounts[sub] < 20 {
					seenInSentence[sub] = struct{}{}
					termCounts[sub]++
					if _, err := termStmt.Exec(sub, p.id); err != nil {
						return err
					}
				}
			}
		}
	}

	fmt.Printf("  Indexed %d unique terms across Tatoeba sentences.\n", len(termCounts))
	return nil
}

func runDictionaries(args []string) error {
	fs := flag.NewFlagSet("dictionaries", flag.ExitOnError)
	outDir := fs.String("out-dir", defaultOutDir(), "Output directory for hirari_dict.db")
	cacheDir := fs.String("cache-dir", "", "Download cache directory (default: <out-dir>/_cache)")
	force := fs.Bool("force", false, "Re-download source archives even if cached")
	skipWiktionary := fs.Bool("skip-wiktionary", false, "Skip Japanese Wiktionary (J-J) import")
	maxSentences := fs.Int("max-sentences", 100000, "Maximum Tatoeba JP-EN example sentence pairs to import")
	if err := fs.Parse(args); err != nil {
		return err
	}

	cache := *cacheDir
	if cache == "" {
		cache = filepath.Join(*outDir, "_cache")
	}
	if err := os.MkdirAll(*outDir, 0o755); err != nil {
		return err
	}
	if err := os.MkdirAll(cache, 0o755); err != nil {
		return err
	}

	jmdictGz := filepath.Join(cache, "JMdict_e.gz")
	kanjidicGz := filepath.Join(cache, "kanjidic2.xml.gz")
	jaWiktGz := filepath.Join(cache, "ja-extract.jsonl.gz")
	jpnBz2 := filepath.Join(cache, "jpn_sentences.tsv.bz2")
	engBz2 := filepath.Join(cache, "eng_sentences.tsv.bz2")
	linksBz2 := filepath.Join(cache, "links.tar.bz2")

	downloads := []struct{ url, path string }{
		{jmdictURL, jmdictGz},
		{kanjidicURL, kanjidicGz},
		{tatoebaJpnURL, jpnBz2},
		{tatoebaEngURL, engBz2},
		{tatoebaLinksURL, linksBz2},
	}
	for _, dl := range downloads {
		if !fileExists(dl.path) || *force {
			if err := downloadFile(dl.url, dl.path, 5*time.Minute); err != nil {
				return err
			}
		}
	}

	if !*skipWiktionary && (!fileExists(jaWiktGz) || *force) {
		var lastErr error
		for _, url := range jaWiktURLs {
			if err := downloadFile(url, jaWiktGz, 10*time.Minute); err != nil {
				fmt.Printf("  Mirror failed (%s): %v\n", url, err)
				lastErr = err
				continue
			}
			lastErr = nil
			break
		}
		if lastErr != nil {
			return lastErr
		}
	}

	dbPath := filepath.Join(*outDir, "hirari_dict.db")
	tmpDB := filepath.Join(*outDir, "hirari_dict.db.tmp")
	_ = os.Remove(tmpDB)

	db, err := sql.Open("sqlite", tmpDB)
	if err != nil {
		return err
	}
	db.SetMaxOpenConns(1)

	cleanup := func() {
		_ = db.Close()
		_ = os.Remove(tmpDB)
	}

	if _, err := db.Exec(`PRAGMA synchronous = OFF; PRAGMA journal_mode = MEMORY;`); err != nil {
		cleanup()
		return err
	}
	if _, err := db.Exec(dictSchemaSQL); err != nil {
		cleanup()
		return err
	}

	tx, err := db.Begin()
	if err != nil {
		cleanup()
		return err
	}

	if _, err := tx.Exec(`INSERT INTO meta (key, value) VALUES ('schema_version', '1')`); err != nil {
		_ = tx.Rollback()
		cleanup()
		return err
	}

	knownTerms, err := importJMdict(tx, jmdictGz)
	if err != nil {
		_ = tx.Rollback()
		cleanup()
		return err
	}

	if err := importKanjidic(tx, kanjidicGz); err != nil {
		_ = tx.Rollback()
		cleanup()
		return err
	}

	if !*skipWiktionary && fileExists(jaWiktGz) {
		if err := importJaWiktionary(tx, jaWiktGz); err != nil {
			_ = tx.Rollback()
			cleanup()
			return err
		}
	}

	if err := importTatoeba(tx, jpnBz2, engBz2, linksBz2, knownTerms, *maxSentences); err != nil {
		_ = tx.Rollback()
		cleanup()
		return err
	}

	fmt.Println("Populating FTS5 index (entries_fts)...")
	if _, err := tx.Exec(`INSERT INTO entries_fts(entries_fts) VALUES('rebuild');`); err != nil {
		_ = tx.Rollback()
		cleanup()
		return err
	}

	if err := tx.Commit(); err != nil {
		cleanup()
		return err
	}

	if _, err := db.Exec(`VACUUM;`); err != nil {
		cleanup()
		return err
	}
	if err := db.Close(); err != nil {
		_ = os.Remove(tmpDB)
		return err
	}

	_ = os.Remove(dbPath)
	if err := os.Rename(tmpDB, dbPath); err != nil {
		return err
	}
	info, err := os.Stat(dbPath)
	if err != nil {
		return err
	}
	fmt.Printf("Built %s (%.1f MB)\n", dbPath, float64(info.Size())/(1024*1024))
	return nil
}
