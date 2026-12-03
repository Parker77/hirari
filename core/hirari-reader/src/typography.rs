//! Japanese horizontal and vertical typography CSS generator for Reader Mode.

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
                r#""BIZ UDPMincho", "Yu Mincho", "Hiragino Mincho ProN", "Noto Serif JP", serif"#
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
    let (bg, fg, muted, border) = if opts.dark_theme {
        ("#18181b", "#f4f4f5", "#a1a1aa", "#27272a")
    } else {
        ("#faf8f5", "#1c1917", "#57534e", "#e7e5e4")
    };

    let mode_css = match opts.writing_mode {
        WritingMode::Horizontal => {
            r#"
            html, body {
                writing-mode: horizontal-tb;
                font-feature-settings: "palt" 1;
            }
            main.hirari-reader {
                max-width: 42em;
                margin: 2.5rem auto;
                padding: 0 1.5rem 4rem;
            }
            "#
        }
        WritingMode::Vertical => {
            r#"
            html, body {
                writing-mode: vertical-rl;
                text-orientation: mixed;
                font-feature-settings: "pkna" 1;
                height: 100vh;
                overflow-x: auto;
                overflow-y: hidden;
            }
            main.hirari-reader {
                height: calc(100vh - 4rem);
                margin: 2rem 3rem;
                padding: 0 2rem;
            }
            .tcy {
                text-combine-upright: digits 2;
            }
            "#
        }
    };

    format!(
        r#"
        :root {{
            color-scheme: {scheme};
        }}
        * {{ box-sizing: border-box; }}
        html, body {{
            margin: 0;
            padding: 0;
            background: {bg};
            color: {fg};
            font-family: {font};
            font-size: {size}px;
            line-height: 2.0;
            letter-spacing: 0.04em;
            line-break: strict;
            overflow-wrap: anywhere;
            -webkit-font-smoothing: antialiased;
        }}
        {mode_css}
        h1.hirari-title {{
            font-size: 1.5em;
            line-height: 1.5;
            margin: 0 0 1.2em 0;
            border-bottom: 1px solid {border};
            padding-bottom: 0.4em;
        }}
        p {{
            text-indent: 1em;
            margin: 0 0 1em 0;
        }}
        ruby rt {{
            font-size: 0.52em;
            line-height: 1;
            color: {muted};
        }}
        img {{
            max-width: 100%;
            height: auto;
        }}
        blockquote {{
            margin: 1em 0;
            padding: 0.5em 1em;
            border-inline-start: 3px solid {border};
            color: {muted};
        }}
        "#,
        scheme = if opts.dark_theme { "dark" } else { "light" },
        bg = bg,
        fg = fg,
        muted = muted,
        border = border,
        font = opts.font.css_font_family(),
        size = opts.font_size_px,
        mode_css = mode_css,
    )
}
