<div align="center">
  <img src="apps/windows/assets/hirari-logo.svg" alt="Hirari (ひらり) Logo" width="88" height="88" />
  <h1>Hirari—ひらり</h1>
  <p><strong>A lightweight, privacy-first, open-source web browser with built-in offline dictionaries for Japanese-language immersion learning.</strong></p>
  <p>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0--only-8B2013.svg" alt="License: AGPL-3.0-only" /></a>
    <img src="https://img.shields.io/badge/rust-2024%20edition-1A1714.svg" alt="Rust 2024" />
    <img src="https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20Android-1A1714.svg" alt="Platform: Windows | Linux | Android" />
    <img src="https://img.shields.io/badge/telemetry-zero%20dial--home-453F38.svg" alt="Zero Telemetry" />
  </p>
</div>

---

## Why Hirari?

*Hirari* (**ひらり**) is the Japanese onomatopoeia for something light fluttering or gliding effortlessly—like turning a page or skimming across text.

Modern web browsers are heavy, noisy, and require fragile extension stacks to study Japanese. **Hirari** is a clean-slate, lightweight (~6.2 MB on Windows) browser engineered from the ground up for distraction-free Japanese reading:

- **Zero Bloat, Fast Startup**: Pure Rust + Win32 + Windows' built-in Edge WebView2 Runtime (no 150 MB+ Electron/Chromium bundle, no frontend frameworks or `node_modules`). The browser window opens immediately while UniDic initializes asynchronously in the background.
- **100% Local Linguistic Core**: Morphological analysis, J-E & J-J dictionaries, kanji breakdowns, and example sentences all run locally on your machine with no external dictionary APIs.
- **Zero Dial-Home Privacy**: No telemetry, no analytics, no crash-reporting servers, no auto-updater phoning home. Hirari never initiates an outbound network request except for the URLs you explicitly visit.
- **Aggressive Content Blocking**: Built-in [`adblock-rust`](https://github.com/brave/adblock-rust) network filtering (EasyList, EasyPrivacy, AdGuard Japanese), WebView2 Strict Tracking Prevention, and per-tab or default **JS: ON/OFF** switching.

---

## Core Features

### Japanese Immersion Lookup
- **In-Context Kana Pronunciations**: Powered by [Vibrato](https://github.com/daac-tools/vibrato) + **UniDic-CWJ 3.1.1**, resolving context-dependent readings (e.g., `今日` → *きょう* in `今日はいい天気`, `曲がり角` → *まがりかど*)—always displayed in **kana**, never romaji.
- **Full Conjugated Verb Grouping & Deinflection**: Hovering anywhere inside a complex verb phrase like `食べさせられなかった` recognizes the entire chain and resolves to `食べる` with its inflection breakdown.
- **Zero-DOM-Mutation Hover Popup & Highlight**: Rendered inside a closed Shadow DOM so site CSS/JS can never corrupt it, with an optional gentle rounded word highlight.
- **Side-Panel Dictionary Inspector**: Click any word to pin it to the sidebar with:
  - Aligned `<ruby>` furigana over kanji runs (skipping okurigana)
  - Alternative kana readings
  - Instant 0 ms switching between **EN (JMdict)**, **日本語 (Japanese Wiktionary J-J)**, and **両方 (Both)**
  - **KANJIDIC2** character breakdown (on'yomi, kun'yomi, meanings, stroke count)
  - **Tatoeba** example sentences with furigana
  - Core support in `hirari-dict` for importing local **Yomitan `.zip`** dictionaries *(UI picker on roadmap)*

### Japanese Typography & Reader Mode
- **Horizontal (`横`) & Vertical (`縦` / `vertical-rl`) Reader Mode**: Strips navigation, ads, and pre-content boilerplate (such as Wikipedia language lists and toolbars) into a serene reading canvas.
- **Authentic Vertical Typesetting**: Inspired by Showa *bunko* bookmaking—constrained vertical line length (*gyo-cho*), strict JIS X 4051 *kinsoku shori* (`line-break: strict`), automatic *jisage* (omitting 1em indentation on dialogue brackets `「』『（【`), OpenType vertical metrics (`vpal`, `vkrn`, `pkna`), and automatic **mouse-wheel-to-horizontal scrolling** (`←`/`→`/`Space`/`PageUp`/`PageDown`/`Home`/`End`).

### Design, Accessibility & Ergonomics
- **Showa Editorial UI**: Curated **生成り (Kinari Light)** and **夜読 (Yodoku Dark)** themes tuned to **WCAG AAA (≥ 7:1)** text contrast, with zero-flash theme loading and `prefers-reduced-motion` support.
- **Accessible by Default**: Full ARIA landmarks/live regions for screen readers (NVDA / JAWS / Narrator), high-contrast `:focus-visible` rings, and keyboard shortcuts (`Ctrl+T`, `Ctrl+W`, `Ctrl+Tab`/`Ctrl+Shift+Tab`, `Ctrl+L`, `Ctrl+R`/`F5`, `Alt+←`/`→`, `F6` pane focus cycling).
- **Familiar Browser Feel**: Frameless custom title bar with native-style window controls, middle-click tab to close, middle-click link to open in background tab, drag-and-drop tab reordering, pruned right-click context menu, and built-in **設定・情報 (`hirari://settings`)**.

---

## New to Japanese? Start with Kana First!

Because Hirari is designed for authentic Japanese immersion, **all pronunciations are given strictly in kana (hiragana and katakana), never romaji**. Reading romaji slows down pattern recognition and creates habits that are hard to unlearn later.

If you are brand new to Japanese, **spend a few days learning hiragana and katakana first** before diving into native web immersion—it pays off enormously and unlocks everything Hirari offers:

- **Tofugu's Mnemonic Guides** *(highly recommended)*:
  - [Learn Hiragana: The Ultimate Guide](https://www.tofugu.com/japanese/learn-hiragana/)
  - [Learn Katakana: The Ultimate Guide](https://www.tofugu.com/japanese/learn-katakana/)
- **Quick Recognition Drilling**: [RealKana](https://realkana.com/) or [Kana Pro](https://kana.pro/)
- **Foundational Grammar Alongside Immersion**: [Tae Kim's Guide to Learning Japanese](https://guidetojapanese.org/learn/)

Once you can sound out kana (even slowly!), open Hirari, visit [NHK NEWS WEB EASY](https://www3.nhk.or.jp/news/easy/), [Wikipedia 日本語](https://ja.wikipedia.org/wiki/%E6%97%A5%E6%9C%AC%E8%AA%9E), or [青空文庫 (Aozora Bunko)](https://www.aozora.gr.jp/), and start reading with instant hover lookups.

---

## Architecture & Workspace Layout

Hirari separates its **100% platform-independent Rust core** from the thin native OS shells so the exact same NLP, dictionary, adblock, and reader engines power both the Windows desktop browser and the native Android Kotlin app via **UniFFI**:

```text
hirari/
├── Cargo.toml                  # Rust workspace root (pinned compatible crate versions)
├── LICENSE                     # GNU AGPL-3.0-only
├── deny.toml                   # cargo-deny license & advisory enforcement
├── core/                       # Platform-independent Rust core
│   ├── hirari-nlp/             # Vibrato + UniDic-CWJ 3.1.1, kana/ruby aligner, deinflector
│   ├── hirari-dict/            # Read-only SQLite FTS5 dictionary engine & Yomitan .zip importer
│   ├── hirari-adblock/         # adblock-rust wrapper & filter compiler
│   ├── hirari-reader/          # Boilerplate stripper + horizontal/vertical JP typography engine
│   └── hirari-uniffi/          # UniFFI Rust-to-Kotlin FFI bridge & bindgen binary
├── apps/
│   ├── windows/                # Windows Desktop (Pure Rust + Win32 + webview2-com, no framework)
│   │   ├── src/                # Win32 frameless window, multi-tab WebView2 host, hardened IPC
│   │   ├── chrome/             # Shared vanilla HTML/CSS/JS chrome, panel, settings, content_inject.js
│   │   └── assets/             # Original Hirari SVG logo & multi-res hirari.ico
│   ├── linux/                  # Linux Desktop (Pure Rust + GTK4 + WebKitGTK 6.0, XDG-compliant)
│   └── android/                # Native Android Kotlin + Jetpack Compose + System WebView app
└── scripts/                    # Reproducible pure-Go helper CLI (go run -C scripts . <cmd>)
    ├── unidic.go               # Downloads precompiled UniDic-CWJ 3.1.1 -> unidic.dic.zst
    ├── dictionaries.go         # Compiles JMdict, KANJIDIC2, Ja-Wiktionary, Tatoeba -> hirari_dict.db
    ├── filters.go              # Compiles EasyList, EasyPrivacy, AdGuard JP -> hirari_filters.dat
    ├── icon.go                 # Generates multi-resolution apps/windows/assets/hirari.ico
    └── android_rust.go         # Builds Android libhirari_uniffi.so & Kotlin UniFFI bindings
```

> **Repository Hygiene**: Large compiled data files (`.dic.zst`, `.db`, `.dat`) are never committed to Git. They are generated reproducibly by `scripts/` into `%LOCALAPPDATA%\Hirari\data\` (or `./data/` for portable builds).

---

## Quick Start (Pre-Built Releases)

Pre-built binaries (`hirari.exe` for Windows, `hirari-android-v*.apk` for Android) and the pre-built offline data pack (`hirari-data-pack-v*.zip`) are available on the **GitHub Releases** page.

### Using the Pre-Built Offline Data Pack (`hirari-data-pack-v*.zip`)
The ZIP contains `unidic.dic.zst`, `hirari_dict.db`, and `hirari_filters.dat`:
- **Windows**: Extract the three files into `%LOCALAPPDATA%\Hirari\data\` (or into a `data\` folder next to `hirari.exe` for a portable setup), then launch `hirari.exe`.
- **Linux**: Extract the three files into `~/.local/share/hirari/data/` (or `./data/` next to the `hirari` binary).
- **Android**: Extract the three files onto your phone (e.g., `Downloads`), open Hirari, and tap **データファイルを選択 / Import Data Pack** in **設定** (or when prompted on your first kanji tap) to select and import them.

*(Prefer to build the offline data pack yourself from upstream FOSS sources? Use `go run -C scripts . unidic`, `dictionaries`, and `filters` as shown below.)*

---

## Building from Source (Windows)

### Prerequisites
- **Windows 10 / 11** (Microsoft Edge WebView2 Runtime is pre-installed on modern Windows)
- **Rust** (`stable-x86_64-pc-windows-msvc` toolchain + Visual Studio C++ Build Tools)
- **Go 1.24+** (pure Go, no CGO—used to run the offline data pack and build helper scripts)

### 1. Build the Offline Data Pack
```powershell
go run -C scripts . unidic
go run -C scripts . dictionaries
go run -C scripts . filters
```
This populates `%LOCALAPPDATA%\Hirari\data\` with `unidic.dic.zst`, `hirari_dict.db`, and `hirari_filters.dat`.

### 2. Run Tests & Build `hirari.exe`
```powershell
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --release
cargo build --release -p hirari-win
```
Launch the browser:
```powershell
.\target\release\hirari.exe
```

---

## Building from Source (Linux)

### Prerequisites
- **GTK4 & WebKitGTK 6.0** development libraries:
  - Debian / Ubuntu: `sudo apt install pkg-config libgtk-4-dev libwebkitgtk-6.0-dev`
  - Fedora: `sudo dnf install pkgconf-pkg-config gtk4-devel webkitgtk6.0-devel`
  - Arch: `sudo pacman -S pkgconf gtk4 webkitgtk-6.0`
- **Rust** (stable toolchain) & **Go 1.24+** (for the offline data pack helper)

### 1. Build the Offline Data Pack
```bash
go run -C scripts . unidic
go run -C scripts . dictionaries
go run -C scripts . filters
```
This populates `~/.local/share/hirari/data/` with `unidic.dic.zst`, `hirari_dict.db`, and `hirari_filters.dat`.

### 2. Build & Install
```bash
cargo build --release -p hirari-linux
./target/release/hirari
# Optional: install binary, SVG icon, and .desktop launcher into ~/.local/
./apps/linux/install-desktop.sh
```

---

## Building from Source (Android)

### Prerequisites
- **Android SDK & Android NDK** (via Android Studio or `sdkmanager`)
- **JDK 17+**
- **Rust Android targets & `cargo-ndk`**:
  ```powershell
  rustup target add aarch64-linux-android x86_64-linux-android
  cargo install cargo-ndk
  ```
- **Go 1.24+** (for the helper CLI)

### 1. Cross-Compile the Rust Core & Generate Kotlin Bindings
```powershell
go run -C scripts . android-rust
```
This builds `libhirari_uniffi.so` into `apps/android/app/src/main/jniLibs/` and generates the Kotlin UniFFI bindings in `apps/android/app/src/main/java/uniffi/hirari_uniffi/`. (To regenerate Kotlin bindings without the Android NDK, pass `--bindings-only`.)

### 2. Build the Android APK
```powershell
cd apps\android
.\gradlew.bat assembleDebug
```
This outputs `apps\android\app\build\outputs\apk\debug\app-debug.apk`. Copy the offline data pack (`unidic.dic.zst`, `hirari_dict.db`, `hirari_filters.dat`) into the app's files directory (`files/data/`).

---

## Roadmap

- **Windows Desktop (`apps/windows/`)** *(implemented)*: Multi-tab frameless WebView2 browser, local UniDic + JMdict/KANJIDIC2/Ja-Wiktionary/Tatoeba engine, horizontal & vertical Reader Mode, `adblock-rust` + JS toggle, Showa AAA Light/Dark themes.
- **Linux Desktop (`apps/linux/`)** *(implemented, CI-ready)*: Pure Rust + GTK4 + WebKitGTK 6.0 browser reusing `core/` and the desktop vanilla HTML/CSS/JS chrome, XDG data/config paths, and FreeDesktop launcher integration.
- **Android Edition (`apps/android/` + `core/hirari-uniffi/`)** *(implemented)*: Native Jetpack Compose browser chrome + Android System WebView (`shouldInterceptRequest` + `@JavascriptInterface`) sharing 100% of `core/` via `cargo-ndk` + Mozilla **UniFFI**, with tap/long-press lookup bottom sheets, in-app offline data-pack import, R8-shrunk release builds, and Showa Light/Dark themes.
- **Immersion Power Features**: In-app Yomitan `.zip` dictionary import UI, page-wide on-demand furigana toggle, local vocabulary familiarity highlighting (known/learning/new), pitch accent visual graphs, and optional local CSV / AnkiConnect export.

---

## Disclaimer

Hirari (ひらり) is an independent open-source project and has no affiliation with any external websites linked on its Start Page (such as Wikipedia, Aozora Bunko, or NHK) or in this README.

---

## License & Third-Party Notices

Hirari is licensed under the **GNU Affero General Public License v3.0 (`AGPL-3.0-only`)**. See [LICENSE](LICENSE) for the full text.

### Runtime Linguistic & Content Data (External Data Packs)
- **UniDic (`unidic-cwj-3.1.1`)**—National Institute for Japanese Language and Linguistics (NINJAL). Triple-licensed under GPLv2 / LGPLv2.1 / BSD-3-Clause; used under the **BSD-3-Clause** option.
- **JMdict & KANJIDIC2**—Electronic Dictionary Research and Development Group (EDRDG). Licensed under **CC BY-SA 4.0** (<https://www.edrdg.org/edrdg/licence.html>).
- **Japanese Wiktionary (`ja.wiktionary.org` via Kaikki/wiktextract)**—Wiktionary contributors. Licensed under **CC BY-SA 4.0**.
- **Tatoeba Corpus**—Tatoeba contributors. Licensed under **CC BY 2.0 FR** (<https://tatoeba.org/en/terms_of_use>).
- **Adblock Filter Lists**:
  - EasyList & EasyPrivacy—**GPLv3 / CC BY-SA 3.0**.
  - AdGuard Japanese Filter—**GPLv3**.
- **Japanese Typography Fonts** *(optional/system)*:
  - BIZ UDPGothic & BIZ UDPMincho (Morisawa)—**SIL OFL 1.1**.
  - Noto Sans JP & Noto Serif JP (Google)—**SIL OFL 1.1**.
  - Shippori Mincho—**SIL OFL 1.1**.

### Core Rust Libraries & Build Helpers
- `vibrato`—MIT / Apache-2.0
- `adblock` (`adblock-rust`, Brave Software)—MPL-2.0
- `windows` / `windows-core` / `webview2-com`—MIT / Apache-2.0
- `gtk4` / `webkit6` (`gtk-rs`, Linux)—MIT
- `rusqlite` / SQLite—MIT / Public Domain
- `uniffi`—MPL-2.0
- `modernc.org/sqlite` & `github.com/ulikunitz/xz` (Go build helpers)—BSD-3-Clause
