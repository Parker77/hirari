//! Hirari Readability HTML extractor and Japanese horizontal/vertical typography engine.

pub mod typography;

use scraper::{ElementRef, Html, Node, Selector};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

pub use typography::{FontPreset, ReaderOptions, WritingMode};

#[derive(Debug, Error)]
pub enum ReaderError {
    #[error("Invalid base URL: {0}")]
    InvalidUrl(#[from] url::ParseError),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReaderDocument {
    pub title: String,
    pub source_url: String,
    pub body_html: String,
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Returns true if an element is navigation, chrome, skip-link, or pre-content boilerplate
/// (such as Wikipedia's language switcher, edit links, navboxes, and sidebars).
fn is_boilerplate_element(el: &scraper::node::Element) -> bool {
    let tag = el.name();
    if matches!(
        tag,
        "script"
            | "style"
            | "iframe"
            | "noscript"
            | "nav"
            | "footer"
            | "header"
            | "aside"
            | "form"
            | "button"
            | "svg"
            | "input"
            | "select"
    ) {
        return true;
    }

    if let Some(aria_hidden) = el.attr("aria-hidden")
        && aria_hidden.eq_ignore_ascii_case("true")
    {
        return true;
    }

    if let Some(role) = el.attr("role")
        && matches!(
            role,
            "navigation" | "banner" | "complementary" | "contentinfo" | "search" | "menu"
        )
    {
        return true;
    }

    if let Some(id) = el.attr("id")
        && matches!(
            id,
            "p-lang-btn"
                | "siteSub"
                | "contentSub"
                | "contentSub2"
                | "jump-to-nav"
                | "mw-navigation"
                | "toc"
                | "catlinks"
        )
    {
        return true;
    }

    if let Some(classes) = el.attr("class") {
        for cls in classes.split_whitespace() {
            if matches!(
                cls,
                "mw-jump-link"
                    | "vector-header"
                    | "vector-page-toolbar"
                    | "vector-dropdown"
                    | "vector-column-start"
                    | "vector-column-end"
                    | "vector-toc"
                    | "interlanguage-link"
                    | "noprint"
                    | "navbox"
                    | "mw-editsection"
                    | "mw-indicators"
                    | "mw-empty-elt"
                    | "sr-only"
                    | "skip-link"
            ) {
                return true;
            }
        }
    }

    false
}

fn sanitize_element(el_ref: ElementRef<'_>, base: Option<&Url>, out: &mut String) {
    let el = el_ref.value();
    if is_boilerplate_element(el) {
        return;
    }

    let tag = el.name();
    let allowed = matches!(
        tag,
        "p" | "br"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "ruby"
            | "rb"
            | "rt"
            | "rp"
            | "blockquote"
            | "ul"
            | "ol"
            | "li"
            | "strong"
            | "em"
            | "b"
            | "i"
            | "a"
            | "img"
            | "figure"
            | "figcaption"
    );

    if allowed {
        out.push('<');
        out.push_str(tag);
        // Automatic jisage: omit 1em indent on Japanese dialogue/bracketed paragraphs
        if tag == "p" {
            let first_non_ws = el_ref
                .text()
                .flat_map(|s| s.chars())
                .find(|c| !c.is_whitespace() && *c != '\u{3000}');
            if let Some(ch) = first_non_ws
                && matches!(ch, '「' | '『' | '（' | '【' | '〈' | '《' | '〔' | '［' | '"' | '‘')
            {
                out.push_str(" class=\"tg-no-indent\"");
            }
        }
        if tag == "a"
            && let Some(href) = el.attr("href")
        {
            let resolved = base
                .and_then(|b| b.join(href).ok())
                .map(|u| u.to_string())
                .unwrap_or_else(|| href.to_string());
            if resolved.starts_with("http://") || resolved.starts_with("https://") {
                out.push_str(" href=\"");
                out.push_str(&escape_html(&resolved));
                out.push('"');
            }
        } else if tag == "img"
            && let Some(src) = el.attr("src")
        {
            let resolved = base
                .and_then(|b| b.join(src).ok())
                .map(|u| u.to_string())
                .unwrap_or_else(|| src.to_string());
            if resolved.starts_with("http://") || resolved.starts_with("https://") {
                out.push_str(" src=\"");
                out.push_str(&escape_html(&resolved));
                out.push('"');
            }
        }
        out.push('>');
    }

    if !matches!(tag, "br" | "img") {
        for child in el_ref.children() {
            match child.value() {
                Node::Text(t) => out.push_str(&escape_html(&t.text)),
                Node::Element(_) => {
                    if let Some(child_el) = ElementRef::wrap(child) {
                        sanitize_element(child_el, base, out);
                    }
                }
                _ => {}
            }
        }
        if allowed {
            out.push_str("</");
            out.push_str(tag);
            out.push('>');
        }
    }
}

fn text_len(el: ElementRef<'_>) -> usize {
    el.text().map(|t| t.trim().chars().count()).sum()
}

/// Extracts the primary article body and title from raw webpage HTML,
/// stripping pre-content navigation (such as Wikipedia language lists & toolbars).
pub fn extract_article(raw_html: &str, source_url: &str) -> Result<ReaderDocument, ReaderError> {
    let base = if source_url.is_empty() || source_url == "about:blank" {
        None
    } else {
        Url::parse(source_url).ok()
    };

    let doc = Html::parse_document(raw_html);

    let title_sel = Selector::parse("h1#firstHeading, title").expect("valid selector");
    let title = doc
        .select(&title_sel)
        .next()
        .map(|el| el.text().collect::<String>().trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Hirari Reader".to_string());

    // Prefer MediaWiki main content, then semantic <article>, <main>, then <body>.
    let candidate_selectors = [
        "#mw-content-text .mw-parser-output",
        "#mw-content-text",
        "article",
        "main",
        "body",
    ];
    let mut best_el: Option<ElementRef<'_>> = None;
    for sel_str in candidate_selectors {
        let sel = Selector::parse(sel_str).expect("valid selector");
        if let Some(el) = doc.select(&sel).max_by_key(|e| text_len(*e))
            && text_len(el) > 0
        {
            best_el = Some(el);
            break;
        }
    }

    let mut body_html = String::new();
    if let Some(el) = best_el {
        for child in el.children() {
            match child.value() {
                Node::Text(t) => body_html.push_str(&escape_html(&t.text)),
                Node::Element(_) => {
                    if let Some(child_el) = ElementRef::wrap(child) {
                        // Avoid duplicating the main H1 title if it's already rendered as hirari-title
                        if child_el.value().name() == "h1" {
                            let h1_text = child_el.text().collect::<String>();
                            if h1_text.trim() == title {
                                continue;
                            }
                        }
                        sanitize_element(child_el, base.as_ref(), &mut body_html);
                    }
                }
                _ => {}
            }
        }
    }

    Ok(ReaderDocument {
        title,
        source_url: source_url.to_string(),
        body_html,
    })
}

/// Renders a `ReaderDocument` into a self-contained HTML5 page with Japanese typography CSS
/// and automatic mouse-wheel horizontal scrolling when in Vertical mode.
pub fn render_reader_html(doc: &ReaderDocument, opts: &ReaderOptions) -> String {
    let css = typography::generate_css(opts);
    let script_block = if opts.writing_mode == WritingMode::Vertical {
        format!("<script>{}</script>", typography::VERTICAL_SCROLL_JS)
    } else {
        String::new()
    };

    format!(
        r#"<!DOCTYPE html>
<html lang="ja">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<style>{css}</style>
</head>
<body>
<div id="hirariStage" class="tg-stage">
  <main class="tg-manuscript">
    <header class="tg-title-block tg-article">
      <h1 class="hirari-title">{title}</h1>
    </header>
    <article class="tg-article">
      {body}
    </article>
  </main>
</div>
{script_block}
</body>
</html>"#,
        title = escape_html(&doc.title),
        css = css,
        body = doc.body_html,
        script_block = script_block,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_milestone4_vertical_reader_acceptance() {
        let sample = r#"
            <html>
                <head><title>吾輩は猫である</title></head>
                <body>
                    <div id="p-lang-btn">English Français Deutsch</div>
                    <nav>Menu</nav>
                    <article>
                        <div class="mw-jump-link">Skip to content</div>
                        <p><ruby>吾輩<rt>わがはい</rt></ruby>は猫である。名前はまだ無い。</p>
                        <script>alert('xss')</script>
                    </article>
                </body>
            </html>
        "#;
        let doc = extract_article(sample, "https://www.aozora.gr.jp/cards/000148/files/789.html")
            .expect("extract article");
        assert_eq!(doc.title, "吾輩は猫である");
        assert!(doc.body_html.contains("<ruby>吾輩<rt>わがはい</rt></ruby>"));
        assert!(!doc.body_html.contains("alert('xss')"));
        assert!(!doc.body_html.contains("Menu"));
        assert!(!doc.body_html.contains("Skip to content"));
        assert!(!doc.body_html.contains("English"));

        let html = render_reader_html(
            &doc,
            &ReaderOptions {
                writing_mode: WritingMode::Vertical,
                ..Default::default()
            },
        );
        assert!(html.contains("writing-mode: vertical-rl;"));
        assert!(html.contains("line-break: strict;"));
        assert!(html.contains("scrollByReadingDelta"));
    }
}
