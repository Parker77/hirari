//! Hirari network & cosmetic content blocker powered by `adblock-rust`.

use std::fs;
use std::path::Path;

use adblock::Engine;
use adblock::request::Request;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AdblockError {
    #[error("I/O error reading filter cache: {0}")]
    Io(#[from] std::io::Error),
    #[error("Failed to deserialize adblock filter cache: {0}")]
    Deserialize(String),
}

pub struct AdblockEngine {
    engine: Engine,
}

impl AdblockEngine {
    /// Loads a pre-compiled `hirari_filters.dat` binary cache produced by `scripts/build_filters.py`.
    pub fn from_dat_path(path: &Path) -> Result<Self, AdblockError> {
        let bytes = fs::read(path)?;
        let mut engine = Engine::default();
        engine
            .deserialize(&bytes)
            .map_err(|e| AdblockError::Deserialize(format!("{e:?}")))?;
        Ok(Self { engine })
    }

    /// Builds an engine directly from raw filter list text (useful for tests or custom user lists).
    pub fn from_rules_text(rules: impl Into<String>) -> Self {
        Self {
            engine: Engine::new_with_list_text(rules),
        }
    }

    /// Returns `true` if the network request should be blocked.
    pub fn check_request(&self, url: &str, source_url: &str, resource_type: &str) -> bool {
        let Ok(req) = Request::new(url, source_url, resource_type, source_url) else {
            return false;
        };
        let res = self.engine.check_network_request(&req);
        res.filter.is_some() && res.exception.is_none()
    }

    /// Returns a CSS stylesheet hiding cosmetic ad elements for `url`.
    pub fn cosmetic_css(&self, url: &str) -> String {
        let res = self.engine.url_cosmetic_resources(url);
        if res.hide_selectors.is_empty() {
            return String::new();
        }
        let selectors: Vec<&str> = res.hide_selectors.iter().map(String::as_str).collect();
        format!("{} {{ display: none !important; }}", selectors.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn default_filters_path() -> Option<PathBuf> {
        let local = std::env::var_os("LOCALAPPDATA")?;
        let p = PathBuf::from(local)
            .join("Hirari")
            .join("data")
            .join("hirari_filters.dat");
        if p.exists() { Some(p) } else { None }
    }

    #[test]
    fn test_adblock_inline_rules() {
        let engine = AdblockEngine::from_rules_text("||doubleclick.net^\nexample.com##.ad-banner\n");
        assert!(engine.check_request(
            "https://stats.doubleclick.net/pixel.js",
            "https://example.com/",
            "script"
        ));
        assert!(!engine.check_request(
            "https://ja.wikipedia.org/wiki/日本語",
            "https://ja.wikipedia.org/",
            "document"
        ));
        let css = engine.cosmetic_css("https://example.com/article");
        assert!(css.contains(".ad-banner"));
    }

    #[test]
    fn test_milestone4_compiled_filters_acceptance() {
        let Some(path) = default_filters_path() else {
            eprintln!("Skipping compiled filter test: hirari_filters.dat not found");
            return;
        };
        let engine = AdblockEngine::from_dat_path(&path).expect("load hirari_filters.dat");
        assert!(
            engine.check_request(
                "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
                "https://example.jp/",
                "script"
            ),
            "Expected Google Ads script to be blocked"
        );
        assert!(
            !engine.check_request(
                "https://ja.wikipedia.org/wiki/%E6%97%A5%E6%9C%AC%E8%AA%9E",
                "https://ja.wikipedia.org/",
                "document"
            ),
            "Expected Japanese Wikipedia document to be allowed"
        );
    }
}
