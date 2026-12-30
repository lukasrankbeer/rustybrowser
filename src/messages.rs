//! Nachrichten der eigenen Oberflaeche. Alles andere wird abgelehnt.

use crate::{address::SearchEngine, tabs::TabId};
use serde::Deserialize;
use url::Url;

/// Host der eigenen Seiten, siehe Protokoll `rusty` in `webview.rs`.
pub const UI_HOST: &str = "rusty.localhost";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiMessage {
    Ready,
    Navigate { input: String },
    NewTab,
    CloseTab { id: TabId },
    ActivateTab { id: TabId },
    Back,
    Forward,
    Reload,
    ToggleBookmark,
    OpenMenu,
    OpenDownloads,
    DismissNotice,
    DragWindow,
    Minimize,
    ToggleMaximize,
    CloseWindow,
    OpenUrl { url: String },
    RemoveBookmark { url: String },
    SearchHistory { query: String },
    DeleteVisit { id: i64 },
    ClearHistory,
    ShowDownload { id: i64 },
    SetSearchEngine { engine: SearchEngine },
    ClearBrowsingData,
}

/// `sender` ist die Adresse der Seite, die `body` geschickt hat.
pub fn parse_message(sender: &str, body: &str) -> Option<UiMessage> {
    let sender = Url::parse(sender).ok()?;
    if sender.scheme() != "http" || sender.host_str() != Some(UI_HOST) {
        return None;
    }
    let message = serde_json::from_str(body).ok()?;
    if let UiMessage::OpenUrl { url } = &message
        && !matches!(Url::parse(url).ok()?.scheme(), "http" | "https")
    {
        return None;
    }
    Some(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    const UI: &str = "http://rusty.localhost/chrome.html";

    #[test]
    fn reads_messages_from_the_own_ui() {
        assert_eq!(
            parse_message(UI, r#"{"type":"close_tab","id":7}"#),
            Some(UiMessage::CloseTab { id: TabId(7) })
        );
        assert_eq!(
            parse_message(UI, r#"{"type":"set_search_engine","engine":"startpage"}"#),
            Some(UiMessage::SetSearchEngine {
                engine: SearchEngine::Startpage
            })
        );
    }

    #[test]
    fn rejects_other_senders() {
        for sender in [
            "https://example.com/",
            "http://rusty.localhost.evil.com/",
            "http://evil.com/rusty.localhost",
            "http://rusty.localhost@evil.com/",
            "https://rusty.localhost/",
            "about:blank",
            "",
        ] {
            assert_eq!(
                parse_message(sender, r#"{"type":"ready"}"#),
                None,
                "{sender}"
            );
        }
    }

    #[test]
    fn rejects_unknown_and_broken_messages() {
        for body in [
            "",
            "{",
            r#"{"type":"format_disk"}"#,
            r#"{"type":"close_tab"}"#,
        ] {
            assert_eq!(parse_message(UI, body), None, "{body}");
        }
    }

    #[test]
    fn open_url_allows_only_web_addresses() {
        let open = |url: &str| {
            parse_message(
                UI,
                &serde_json::json!({"type": "open_url", "url": url}).to_string(),
            )
        };
        assert!(open("https://example.com/").is_some());
        assert!(open("http://example.com/").is_some());
        for url in [
            "javascript:alert(1)",
            "file:///C:/x",
            "data:text/html,x",
            "x",
        ] {
            assert_eq!(open(url), None, "{url}");
        }
    }
}
