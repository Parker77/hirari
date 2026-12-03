//! Hardened JSON IPC message definitions (Channel A: untrusted webpages vs Channel B: trusted Chrome/Panel).

use hirari_dict::DictLangMode;
use hirari_reader::WritingMode;
use serde::{Deserialize, Serialize};
use url::Url;

/// Channel A: Messages accepted from untrusted external webpages (`content_inject.js`).
/// STRICTLY read-only linguistic queries.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentMessage {
    Lookup {
        #[serde(rename = "reqId")]
        req_id: u64,
        sentence: String,
        #[serde(rename = "charOffset")]
        char_offset: usize,
        #[serde(rename = "pinToPanel", default)]
        pin_to_panel: bool,
    },
}

/// Channel B: Messages accepted ONLY from trusted local Chrome & Side-Panel WebViews.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChromeMessage {
    ChromeReady,
    TabNew {
        #[serde(default)]
        url: String,
    },
    TabSwitch {
        #[serde(rename = "tabId")]
        tab_id: u32,
    },
    TabClose {
        #[serde(rename = "tabId")]
        tab_id: u32,
    },
    Navigate {
        input: String,
    },
    NavBack,
    NavForward,
    NavReload,
    ToggleJs {
        enabled: bool,
    },
    ToggleReader {
        #[serde(rename = "writingMode")]
        writing_mode: WritingMode,
    },
    TogglePanel,
    SetDictMode {
        mode: DictLangMode,
    },
    DictSearch {
        query: String,
    },
}

#[derive(Debug, Serialize)]
pub struct TabSummary {
    pub id: u32,
    pub title: String,
    pub url: String,
}

/// Classifies omnibox input as either a navigable URL or an offline Japanese dictionary query.
pub fn parse_omnibox_url(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.contains(' ') {
        return None;
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return Url::parse(trimmed).ok().map(|u| u.to_string());
    }
    if trimmed.contains('.') && trimmed.is_ascii() {
        let candidate = format!("https://{trimmed}");
        return Url::parse(&candidate).ok().map(|u| u.to_string());
    }
    None
}
