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

fn sanitize_element(el_ref: ElementRef<'_>, base: Option<&Url>, out: &mut String) {
    let el = el_ref.value();
    let tag = el.name();
    // Strip noisy/unsafe tags completely
    if matches!(
        tag,
        "script"
            | "style"
            | "iframe"
            | "noscript"
            | "nav"
            | "footer"
            | "aside"
            | "form"
            | "button"
            | "svg"
    ) {
        return;
    }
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

/// Extracts the primary article body and title from raw webpage HTML.
pub fn extract_article(raw_html: &str, source_url: &str) -> Result<ReaderDocument, ReaderError> {
    let base = if source_url.is_empty() {
        None
    } else {
        Some(Url::parse(source_url)?)
    };

    let doc = Html::parse_document(raw_html);

    let title_sel = Selector::parse("title").expect("valid selector");
    let title = doc
        .select(&title_sel)
        .next()
        .map(|el| el.text().collect::<String>().trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Hirari Reader".to_string());

    // Prefer <article>, then <main>, then <body>.
    let candidate_selectors = ["article", "main", "body"];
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

/// Renders a `ReaderDocument` into a self-contained HTML5 page with Japanese typography CSS.
pub fn render_reader_html(doc: &ReaderDocument, opts: &ReaderOptions) -> String {
    let css = typography::generate_css(opts);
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
<main class="hirari-reader">
<h1 class="hirari-title">{title}</h1>
{body}
</main>
</body>
</html>"#,
        title = escape_html(&doc.title),
        css = css,
        body = doc.body_html,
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
                    <nav>Menu</nav>
                    <article>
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

        let html = render_reader_html(
            &doc,
            &ReaderOptions {
                writing_mode: WritingMode::Vertical,
                ..Default::default()
            },
        );
        assert!(html.contains("writing-mode: vertical-rl;"));
        assert!(html.contains("line-break: strict;"));
    }
}
