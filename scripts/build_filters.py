#!/usr/bin/env python3
"""Download FOSS adblock filter lists (EasyList, EasyPrivacy, AdGuard JP) and compile hirari_filters.dat."""

from __future__ import annotations

import argparse
import os
import subprocess
import urllib.request
from pathlib import Path

# Strictly FOSS filter lists only (NO 280blocker — proprietary/all-rights-reserved).
FILTER_URLS = {
    "easylist.txt": "https://easylist.to/easylist/easylist.txt",
    "easyprivacy.txt": "https://easylist.to/easylist/easyprivacy.txt",
    "adguard_japanese.txt": "https://filters.adtidy.org/extension/ublock/filters/6.txt",
}
USER_AGENT = "HirariDataBuilder/0.1 (+https://github.com/hirari-browser/hirari)"


def default_out_dir() -> Path:
    local_app_data = os.environ.get("LOCALAPPDATA")
    if local_app_data:
        return Path(local_app_data) / "Hirari" / "data"
    return Path.home() / ".local" / "share" / "hirari" / "data"


def download_text(url: str) -> str:
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    print(f"Downloading {url} ...")
    with urllib.request.urlopen(req, timeout=60) as resp:
        return resp.read().decode("utf-8", errors="replace")


def main() -> None:
    parser = argparse.ArgumentParser(description="Build Hirari adblock filter cache.")
    parser.add_argument("--out-dir", type=Path, default=default_out_dir())
    parser.add_argument("--cache-dir", type=Path, default=None)
    parser.add_argument("--force", action="store_true")
    parser.add_argument("--no-compile", action="store_true", help="Only write combined raw rules txt.")
    args = parser.parse_args()

    out_dir: Path = args.out_dir
    cache_dir: Path = args.cache_dir or (out_dir / "_cache")
    out_dir.mkdir(parents=True, exist_ok=True)
    cache_dir.mkdir(parents=True, exist_ok=True)

    combined_txt = cache_dir / "hirari_filters_combined.txt"
    out_dat = out_dir / "hirari_filters.dat"

    all_lines: list[str] = []
    for filename, url in FILTER_URLS.items():
        cached = cache_dir / filename
        if not cached.exists() or args.force:
            text = download_text(url)
            cached.write_text(text, encoding="utf-8")
        else:
            text = cached.read_text(encoding="utf-8")
        lines = [ln for ln in text.splitlines() if ln.strip() and not ln.lstrip().startswith("!")]
        print(f"  {filename}: {len(lines)} active rules")
        all_lines.extend(lines)

    combined_txt.write_text("\n".join(all_lines) + "\n", encoding="utf-8")
    print(f"Combined {len(all_lines)} rules -> {combined_txt}")

    if args.no_compile:
        return

    repo_root = Path(__file__).resolve().parent.parent
    cmd = [
        "cargo",
        "run",
        "--release",
        "-p",
        "hirari-adblock",
        "--bin",
        "compile_filters",
        "--",
        str(combined_txt),
        str(out_dat),
    ]
    print("Compiling adblock-rust binary cache...")
    subprocess.run(cmd, cwd=repo_root, check=True)
    print(f"Built {out_dat} ({out_dat.stat().st_size / (1024 * 1024):.2f} MB)")


if __name__ == "__main__":
    main()
