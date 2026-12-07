#!/usr/bin/env python3
"""Build libhirari_uniffi.so for Android (via cargo-ndk) and generate Kotlin UniFFI bindings."""

from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
ANDROID_APP = REPO_ROOT / "apps" / "android" / "app" / "src" / "main"
JNILIBS_DIR = ANDROID_APP / "jniLibs"
KOTLIN_OUT_DIR = ANDROID_APP / "java"


def run(cmd: list[str], cwd: Path = REPO_ROOT) -> None:
    print("+", " ".join(cmd))
    subprocess.run(cmd, cwd=cwd, check=True)


def main() -> None:
    parser = argparse.ArgumentParser(description="Build Rust UniFFI shared libs & Kotlin bindings for Android.")
    parser.add_argument(
        "--targets",
        nargs="+",
        default=["arm64-v8a", "x86_64"],
        help="Android ABIs to build (default: arm64-v8a x86_64)",
    )
    parser.add_argument(
        "--bindings-only",
        action="store_true",
        help="Generate Kotlin bindings using the host library without cross-compiling Android .so files.",
    )
    args = parser.parse_args()

    if args.bindings_only:
        run(["cargo", "build", "--release", "-p", "hirari-uniffi"])
        host_lib = REPO_ROOT / "target" / "release" / (
            "hirari_uniffi.dll" if os.name == "nt" else "libhirari_uniffi.so"
        )
        run([
            "cargo", "run", "-p", "hirari-uniffi", "--bin", "uniffi-bindgen", "--",
            "generate", "--library", str(host_lib), "--language", "kotlin", "--out-dir", str(KOTLIN_OUT_DIR),
        ])
        print(f"Generated Kotlin UniFFI bindings -> {KOTLIN_OUT_DIR / 'uniffi' / 'hirari_uniffi'}")
        return

    if not shutil.which("cargo-ndk"):
        sys.exit(
            "cargo-ndk not found. Install it with:\n"
            "  cargo install cargo-ndk\n"
            "  rustup target add aarch64-linux-android x86_64-linux-android"
        )

    ndk_cmd = ["cargo", "ndk", "-o", str(JNILIBS_DIR)]
    for abi in args.targets:
        ndk_cmd.extend(["-t", abi])
    ndk_cmd.extend(["build", "--release", "-p", "hirari-uniffi"])
    run(ndk_cmd)

    # Generate Kotlin bindings from the compiled arm64-v8a (or first built) .so
    first_so = JNILIBS_DIR / args.targets[0] / "libhirari_uniffi.so"
    run([
        "cargo", "run", "-p", "hirari-uniffi", "--bin", "uniffi-bindgen", "--",
        "generate", "--library", str(first_so), "--language", "kotlin", "--out-dir", str(KOTLIN_OUT_DIR),
    ])
    print("Android Rust libraries and Kotlin bindings built successfully.")


if __name__ == "__main__":
    main()
