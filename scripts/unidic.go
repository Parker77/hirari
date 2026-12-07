package main

import (
	"archive/tar"
	"flag"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"
	"time"

	"github.com/ulikunitz/xz"
)

const unidicURL = "https://github.com/daac-tools/vibrato/releases/download/v0.5.0/bccwj-suw+unidic-cwj-3_1_1.tar.xz"

func runUnidic(args []string) error {
	fs := flag.NewFlagSet("unidic", flag.ExitOnError)
	outDir := fs.String("out-dir", defaultOutDir(), "Output directory for unidic.dic.zst")
	cacheDir := fs.String("cache-dir", "", "Download cache directory (default: <out-dir>/_cache)")
	force := fs.Bool("force", false, "Re-download and rebuild even if output already exists")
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

	targetDic := filepath.Join(*outDir, "unidic.dic.zst")
	if info, err := os.Stat(targetDic); err == nil && !*force {
		fmt.Printf("Already exists: %s (%.1f MB)\n", targetDic, float64(info.Size())/(1024*1024))
		return nil
	}

	archivePath := filepath.Join(cache, "bccwj-suw+unidic-cwj-3_1_1.tar.xz")
	if !fileExists(archivePath) || *force {
		if err := downloadFile(unidicURL, archivePath, 5*time.Minute); err != nil {
			return err
		}
	}

	fmt.Printf("Extracting system.dic.zst from %s ...\n", archivePath)
	f, err := os.Open(archivePath)
	if err != nil {
		return err
	}
	defer f.Close()

	xzr, err := xz.NewReader(f)
	if err != nil {
		return fmt.Errorf("open xz stream: %w", err)
	}
	tr := tar.NewReader(xzr)

	found := false
	for {
		hdr, err := tr.Next()
		if err == io.EOF {
			break
		}
		if err != nil {
			return fmt.Errorf("read tar entry: %w", err)
		}
		if strings.HasSuffix(hdr.Name, "system.dic.zst") {
			tmp := targetDic + ".tmp"
			dst, err := os.Create(tmp)
			if err != nil {
				return err
			}
			n, copyErr := io.Copy(dst, tr)
			closeErr := dst.Close()
			if copyErr != nil {
				_ = os.Remove(tmp)
				return copyErr
			}
			if closeErr != nil {
				_ = os.Remove(tmp)
				return closeErr
			}
			sizeMB := float64(n) / (1024 * 1024)
			if sizeMB < 1.0 {
				_ = os.Remove(tmp)
				return fmt.Errorf("extracted %s is unexpectedly small (%.2f MB)", targetDic, sizeMB)
			}
			if err := os.Rename(tmp, targetDic); err != nil {
				_ = os.Remove(tmp)
				return err
			}
			fmt.Printf("Built %s (%.1f MB)\n", targetDic, sizeMB)
			found = true
			break
		}
	}

	if !found {
		return fmt.Errorf("system.dic.zst not found inside UniDic archive")
	}
	return nil
}
