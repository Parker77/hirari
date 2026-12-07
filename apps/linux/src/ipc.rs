//! Hardened JSON IPC message definitions (Channel A: untrusted webpages vs Channel B: trusted Chrome/Panel).

use hirari_reader::WritingMode;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::settings::UserSettings;

/// Channel A: Messages accepted from untrusted external webpages (`content_inject.js`).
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
    OpenLinkBg {
        url: String,
    },
}

/// Channel B: Messages accepted ONLY from trusted local Chrome, Side-Panel, & Settings WebViews.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChromeMessage {
    ChromeReady,
    PanelReady,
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
    TabReorder {
        #[serde(rename = "fromId")]
        from_id: u32,
        #[serde(rename = "toId")]
        to_id: u32,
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
    OpenSettings,
    UpdateSettings {
        settings: UserSettings,
    },
    DictSearch {
        query: String,
    },
    WindowMinimize,
    WindowToggleMaximize,
    WindowClose,
    WindowDrag,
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
    if trimmed == "hirari://settings" || trimmed == "hirari://about" {
        return Some(trimmed.to_string());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_omnibox_url_japanese_and_internal() {
        assert_eq!(
            parse_omnibox_url("hirari://settings").as_deref(),
            Some("hirari://settings")
        );
        assert!(parse_omnibox_url("https://ja.wikipedia.org/wiki/日本語").is_some());
        assert_eq!(
            parse_omnibox_url("nhk.or.jp").as_deref(),
            Some("https://nhk.or.jp/")
        );
        assert_eq!(parse_omnibox_url("食べる"), None);
    }
}
