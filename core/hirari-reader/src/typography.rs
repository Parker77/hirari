//! Japanese horizontal and vertical typography CSS + vertical scroll script for Reader Mode.
//! Directly modeled on `bunko-tategaki` (`.tg-stage` -> `.tg-manuscript` -> `.tg-article`),
//! tuned to WCAG AAA contrast for Kinari (light) and Yodoku (dark).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WritingMode {
    #[default]
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FontPreset {
    #[default]
    BizUdpMincho,
    BizUdpGothic,
    NotoSerifJp,
    NotoSansJp,
    ShipporiMincho,
}

impl FontPreset {
    pub fn css_font_family(self) -> &'static str {
        match self {
            FontPreset::BizUdpMincho => {
                r#""BIZ UDPMincho", "Shippori Mincho", "Yu Mincho", "Hiragino Mincho ProN", "Noto Serif JP", serif"#
            }
            FontPreset::BizUdpGothic => {
                r#""BIZ UDPGothic", "Yu Gothic UI", "Hiragino Kaku Gothic ProN", "Noto Sans JP", sans-serif"#
            }
            FontPreset::NotoSerifJp => {
                r#""Noto Serif JP", "BIZ UDPMincho", "Yu Mincho", serif"#
            }
            FontPreset::NotoSansJp => {
                r#""Noto Sans JP", "BIZ UDPGothic", "Yu Gothic UI", sans-serif"#
            }
            FontPreset::ShipporiMincho => {
                r#""Shippori Mincho", "BIZ UDPMincho", "Yu Mincho", serif"#
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReaderOptions {
    pub writing_mode: WritingMode,
    pub font: FontPreset,
    pub font_size_px: u16,
    pub dark_theme: bool,
}

impl Default for ReaderOptions {
    fn default() -> Self {
        Self {
            writing_mode: WritingMode::Horizontal,
            font: FontPreset::BizUdpMincho,
            font_size_px: 19,
            dark_theme: false,
        }
    }
}

pub fn generate_css(opts: &ReaderOptions) -> String {
    // Verified WCAG AAA (>= 7:1 normal text) Showa Editorial palettes:
    // Light = 生成り (Kinari), Dark = 夜読 (Yodoku)
    let (bg, fg, muted, accent, rule) = if opts.dark_theme {
        ("#16181C", "#EFECE6", "#B8B2A6", "#F5A482", "rgba(239, 236, 230, 0.20)")
    } else {
        ("#F4EFE6", "#1A1714", "#453F38", "#8B2013", "rgba(26, 23, 20, 0.18)")
    };

    let mode_css = match opts.writing_mode {
        WritingMode::Horizontal => {
            r#"
            html, body {
                margin: 0;
                padding: 0;
                min-height: 100%;
                background: var(--tg-bg);
                color: var(--tg-ink);
                font-family: var(--tg-font);
                font-size: var(--tg-size);
                line-height: 2.0;
                letter-spacing: 0.04em;
                font-feature-settings: "palt" 1;
                line-break: strict;
                hanging-punctuation: allow-end;
                overflow-wrap: anywhere;
                text-rendering: optimizeLegibility;
                -webkit-font-smoothing: antialiased;
            }
            .tg-stage {
                width: 100%;
                min-height: 100vh;
            }
            .tg-manuscript {
                max-width: 42em;
                margin: 2.5rem auto;
                padding: 0 1.5rem 4rem;
            }
            .tg-title-block {
                border-bottom: 1px solid var(--tg-rule);
                padding-bottom: 0.8em;
                margin-bottom: 1.6em;
            }
            h1.hirari-title {
                font-size: 1.6em;
                font-weight: 600;
                line-height: 1.45;
                margin: 0;
            }
            p { text-indent: 1em; margin: 0 0 1em 0; text-align: justify; text-justify: inter-ideograph; }
            p.tg-no-indent { text-indent: 0; }
            a { margin-inline: 0.15em; }
            "#
        }
        WritingMode::Vertical => {
            // Exact bunko-tategaki 3-layer stage architecture:
            // html/body (overflow:hidden) -> .tg-stage (vertical-rl, overflow-x:auto)
            // -> .tg-manuscript (flex column, width:max-content) -> .tg-article (constrained gyo-cho)
            r#"
            html, body {
                margin: 0;
                padding: 0;
                width: 100%;
                height: 100%;
                overflow: hidden;
                background: var(--tg-bg);
                color: var(--tg-ink);
            }
            .tg-stage {
                position: relative;
                width: 100vw;
                height: 100vh;
                overflow-x: auto;
                overflow-y: hidden;
                writing-mode: vertical-rl;
                -webkit-writing-mode: vertical-rl;
                text-orientation: mixed;
                background: var(--tg-bg);
                color: var(--tg-ink);
                font-family: var(--tg-font);
                font-size: var(--tg-size);
                line-height: 1.98;
                letter-spacing: 0.04em;
                line-break: strict;
                word-break: normal;
                overflow-wrap: break-word;
                hanging-punctuation: allow-end;
                font-feature-settings: "vpal" 1, "vkrn" 1, "pkna" 1;
                font-kerning: normal;
                text-rendering: optimizeLegibility;
                -webkit-font-smoothing: antialiased;
                scrollbar-width: thin;
                scrollbar-color: var(--tg-rule) transparent;
            }
            .tg-stage::-webkit-scrollbar { height: 6px; }
            .tg-stage::-webkit-scrollbar-track { background: transparent; }
            .tg-stage::-webkit-scrollbar-thumb { background: var(--tg-rule); border-radius: 3px; }
            .tg-manuscript {
                display: flex;
                flex-direction: column;
                box-sizing: border-box;
                height: 100%;
                width: max-content;
                min-width: 100%;
                padding-inline: clamp(2.2rem, 6vh, 4.5rem);
                padding-block: clamp(3rem, 7vw, 6.5rem);
            }
            .tg-manuscript > * { flex-shrink: 0; }
            .tg-article {
                max-inline-size: min(36em, calc(100vh - 8rem));
                margin-inline: auto;
            }
            .tg-title-block {
                display: flex;
                flex-direction: column;
                justify-content: flex-start;
                padding-block-end: 2.5em;
                margin-block-end: 2.2em;
                border-block-end: 1px solid var(--tg-rule);
            }
            h1.hirari-title {
                font-size: 1.7em;
                font-weight: 600;
                line-height: 1.5;
                letter-spacing: 0.1em;
                margin: 0;
            }
            h2 {
                font-size: 1.25em;
                font-weight: 600;
                letter-spacing: 0.08em;
                margin-block: 2em 1em;
                margin-inline-start: 1.5em;
            }
            h3 {
                font-size: 1.05em;
                font-weight: 600;
                margin-block: 1.4em 0.8em;
                margin-inline-start: 1.5em;
                color: var(--tg-muted);
            }
            p {
                margin: 0 0 0 0.6em;
                text-indent: 1em;
                text-align: justify;
                text-justify: inter-ideograph;
            }
            p.tg-no-indent { text-indent: 0; }
            a {
                display: inline-block;
                margin-block: 0.35em;
                margin-inline: 0.25em;
                text-underline-offset: 0.25em;
            }
            .tg-tcy {
                text-combine-upright: all;
                font-feature-settings: "hwid" 1;
            }
            "#
        }
    };

    format!(
        r#"
        :root {{
            color-scheme: {scheme};
            --tg-bg: {bg};
            --tg-ink: {fg};
            --tg-muted: {muted};
            --tg-accent: {accent};
            --tg-rule: {rule};
            --tg-font: {font};
            --tg-size: {size}px;
        }}
        *, *::before, *::after {{ box-sizing: border-box; }}
        {mode_css}
        a {{
            color: var(--tg-accent);
            text-decoration: underline;
            text-decoration-thickness: 1px;
        }}
        a:focus-visible {{
            outline: 2px solid var(--tg-accent);
            outline-offset: 2px;
        }}
        ruby {{
            ruby-position: over;
            ruby-align: center;
        }}
        ruby rt {{
            font-size: 0.5em;
            line-height: 1;
            letter-spacing: 0.05em;
            color: var(--tg-muted);
            font-weight: 400;
            user-select: none;
        }}
        img {{
            max-width: 100%;
            max-height: 75vh;
            height: auto;
        }}
        ul, ol {{
            margin-block: 0.8em;
            padding-inline-start: 1.6em;
        }}
        li {{ margin-block: 0.35em; }}
        blockquote {{
            margin-block: 1.2em;
            margin-inline: 1.5em 0.8em;
            padding-block-start: 0.8em;
            border-block-start: 2px solid var(--tg-rule);
            color: var(--tg-muted);
            font-size: 0.94em;
        }}
        "#,
        scheme = if opts.dark_theme { "dark" } else { "light" },
        bg = bg,
        fg = fg,
        muted = muted,
        accent = accent,
        rule = rule,
        font = opts.font.css_font_family(),
        size = opts.font_size_px,
        mode_css = mode_css,
    )
}

/// Exact `bunko-tategaki` `Tategaki.mount(stageEl)` wheel-to-horizontal scroll & keyboard nav engine.
pub const VERTICAL_SCROLL_JS: &str = r#"
(() => {
  const stageEl = document.getElementById("hirariStage");
  if (!stageEl) return;

  let targetScrollLeft = stageEl.scrollLeft;
  let rafId = null;
  let isAnimating = false;

  const getMaxScroll = () => Math.max(0, stageEl.scrollWidth - stageEl.clientWidth);
  const prefersReducedMotion = () =>
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  function cancelMomentum() {
    if (rafId !== null) {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
    isAnimating = false;
  }

  function stepMomentum() {
    const diff = targetScrollLeft - stageEl.scrollLeft;
    if (Math.abs(diff) < 0.6) {
      stageEl.scrollLeft = targetScrollLeft;
      cancelMomentum();
      return;
    }
    stageEl.scrollLeft += diff * 0.22;
    rafId = requestAnimationFrame(stepMomentum);
  }

  function scrollByReadingDelta(px) {
    // Positive px = advance forward (right-to-left, i.e., decrease scrollLeft)
    const max = getMaxScroll();
    if (max <= 0) return;
    if (prefersReducedMotion()) {
      cancelMomentum();
      const next = Math.max(-max, Math.min(0, stageEl.scrollLeft - px));
      stageEl.scrollLeft = next;
      targetScrollLeft = next;
      return;
    }
    if (!isAnimating) targetScrollLeft = stageEl.scrollLeft;
    targetScrollLeft = Math.max(-max, Math.min(0, targetScrollLeft - px));
    if (!isAnimating) {
      isAnimating = true;
      rafId = requestAnimationFrame(stepMomentum);
    }
  }

  stageEl.addEventListener("wheel", (e) => {
    if (e.ctrlKey) return;
    const absY = Math.abs(e.deltaY);
    const absX = Math.abs(e.deltaX);
    const mult = e.deltaMode === 1 ? 36 : e.deltaMode === 2 ? stageEl.clientWidth * 0.8 : 1;
    if (absY >= absX && absY > 0) {
      e.preventDefault();
      scrollByReadingDelta(e.deltaY * mult * 1.15);
    } else if (absX > 0) {
      cancelMomentum();
    }
  }, { passive: false });

  window.addEventListener("keydown", (e) => {
    const active = document.activeElement;
    const tag = active && active.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || (active && active.isContentEditable)) return;
    const isInteractive = tag === "A" || tag === "BUTTON";
    const pageStep = Math.max(240, stageEl.clientWidth * 0.82);

    if (e.key === "ArrowLeft") { e.preventDefault(); scrollByReadingDelta(140); }
    else if (e.key === "ArrowRight") { e.preventDefault(); scrollByReadingDelta(-140); }
    else if (e.key === "PageDown" || (e.key === " " && !isInteractive && !e.shiftKey)) {
      e.preventDefault(); scrollByReadingDelta(pageStep);
    } else if (e.key === "PageUp" || (e.key === " " && !isInteractive && e.shiftKey)) {
      e.preventDefault(); scrollByReadingDelta(-pageStep);
    } else if (e.key === "Home") {
      e.preventDefault(); cancelMomentum(); stageEl.scrollLeft = 0; targetScrollLeft = 0;
    } else if (e.key === "End") {
      e.preventDefault(); cancelMomentum();
      const endPos = -getMaxScroll();
      stageEl.scrollLeft = endPos; targetScrollLeft = endPos;
    }
  });
})();
"#;
