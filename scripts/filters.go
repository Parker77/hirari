package main

import (
	"bufio"
	"flag"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"time"
)

type filterSource struct {
	filename string
	url      string
}

// Strictly FOSS filter lists only (NO 280blocker — proprietary/all-rights-reserved).
var filterSources = []filterSource{
	{filename: "easylist.txt", url: "https://easylist.to/easylist/easylist.txt"},
	{filename: "easyprivacy.txt", url: "https://easylist.to/easylist/easyprivacy.txt"},
	{filename: "adguard_japanese.txt", url: "https://filters.adtidy.org/extension/ublock/filters/6.txt"},
}

func runFilters(args []string) error {
	fs := flag.NewFlagSet("filters", flag.ExitOnError)
	outDir := fs.String("out-dir", defaultOutDir(), "Output directory for hirari_filters.dat")
	cacheDir := fs.String("cache-dir", "", "Download cache directory (default: <out-dir>/_cache)")
	force := fs.Bool("force", false, "Re-download filter lists even if cached")
	noCompile := fs.Bool("no-compile", false, "Only write combined raw rules txt")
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

	combinedTxt := filepath.Join(cache, "hirari_filters_combined.txt")
	outDat := filepath.Join(*outDir, "hirari_filters.dat")

	var allLines []string
	for _, src := range filterSources {
		cached := filepath.Join(cache, src.filename)
		var text string
		if !fileExists(cached) || *force {
			var err error
			text, err = downloadText(src.url, 60*time.Second)
			if err != nil {
				return err
			}
			if err := os.WriteFile(cached, []byte(text), 0o644); err != nil {
				return err
			}
		} else {
			data, err := os.ReadFile(cached)
			if err != nil {
				return err
			}
			text = string(data)
		}

		active := 0
		sc := bufio.NewScanner(strings.NewReader(text))
		sc.Buffer(make([]byte, 64*1024), 4*1024*1024)
		for sc.Scan() {
			ln := sc.Text()
			trimmed := strings.TrimSpace(ln)
			if trimmed == "" || strings.HasPrefix(trimmed, "!") {
				continue
			}
			allLines = append(allLines, ln)
			active++
		}
		if err := sc.Err(); err != nil {
			return err
		}
		fmt.Printf("  %s: %d active rules\n", src.filename, active)
	}

	combinedData := strings.Join(allLines, "\n") + "\n"
	if err := os.WriteFile(combinedTxt, []byte(combinedData), 0o644); err != nil {
		return err
	}
	fmt.Printf("Combined %d rules -> %s\n", len(allLines), combinedTxt)

	if *noCompile {
		return nil
	}

	root, err := repoRoot()
	if err != nil {
		return err
	}
	fmt.Println("Compiling adblock-rust binary cache...")
	if err := runCommand(root, "cargo",
		"run", "--release", "-p", "hirari-adblock", "--bin", "compile_filters",
		"--", combinedTxt, outDat,
	); err != nil {
		return err
	}

	info, err := os.Stat(outDat)
	if err != nil {
		return err
	}
	fmt.Printf("Built %s (%.2f MB)\n", outDat, float64(info.Size())/(1024*1024))
	return nil
}
