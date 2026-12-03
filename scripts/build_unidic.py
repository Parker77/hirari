#!/usr/bin/env python3
"""Download and extract precompiled UniDic-CWJ 3.1.1 for Vibrato (BSD-3-Clause)."""

from __future__ import annotations

import argparse
import os
import shutil
import tarfile
import urllib.request
from pathlib import Path

UNIDIC_URL = (
    "https://github.com/daac-tools/vibrato/releases/download/"
    "v0.5.0/bccwj-suw+unidic-cwj-3_1_1.tar.xz"
)
USER_AGENT = "HirariDataBuilder/0.1 (+https://github.com/hirari-browser/hirari)"


def default_out_dir() -> Path:
    local_app_data = os.environ.get("LOCALAPPDATA")
    if local_app_data:
        return Path(local_app_data) / "Hirari" / "data"
    return Path.home() / ".local" / "share" / "hirari" / "data"


def download_file(url: str, dest: Path) -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    print(f"Downloading {url} ...")
    with urllib.request.urlopen(req, timeout=120) as resp, open(dest, "wb") as out:
        shutil.copyfileobj(resp, out)
    print(f"Saved {dest} ({dest.stat().st_size / (1024 * 1024):.1f} MB)")


def main() -> None:
    parser = argparse.ArgumentParser(description="Build Hirari UniDic tokenizer lexicon.")
    parser.add_argument("--out-dir", type=Path, default=default_out_dir())
    parser.add_argument("--cache-dir", type=Path, default=None)
    parser.add_argument("--force", action="store_true")
    args = parser.parse_args()

    out_dir: Path = args.out_dir
    cache_dir: Path = args.cache_dir or (out_dir / "_cache")
    out_dir.mkdir(parents=True, exist_ok=True)
    cache_dir.mkdir(parents=True, exist_ok=True)

    target_dic = out_dir / "unidic.dic.zst"
    if target_dic.exists() and not args.force:
        print(f"Already exists: {target_dic} ({target_dic.stat().st_size / (1024 * 1024):.1f} MB)")
        return

    archive_path = cache_dir / "bccwj-suw+unidic-cwj-3_1_1.tar.xz"
    if not archive_path.exists() or args.force:
        download_file(UNIDIC_URL, archive_path)

    print(f"Extracting system.dic.zst from {archive_path} ...")
    with tarfile.open(archive_path, mode="r:xz") as tf:
        member = next((m for m in tf.getmembers() if m.name.endswith("system.dic.zst")), None)
        if member is None:
            raise RuntimeError("system.dic.zst not found inside UniDic archive")
        src = tf.extractfile(member)
        if src is None:
            raise RuntimeError("Failed to read system.dic.zst from archive")
        with src, open(target_dic, "wb") as dst:
            shutil.copyfileobj(src, dst)

    size_mb = target_dic.stat().st_size / (1024 * 1024)
    if size_mb < 1.0:
        raise RuntimeError(f"Extracted {target_dic} is unexpectedly small ({size_mb:.2f} MB)")
    print(f"Built {target_dic} ({size_mb:.1f} MB)")


if __name__ == "__main__":
    main()
