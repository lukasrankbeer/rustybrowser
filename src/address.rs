//! Macht aus der Eingabe in der Adressleiste eine Adresse oder eine Suche.

use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchEngine {
    #[default]
    DuckDuckGo,
    Google,
    Bing,
    Startpage,
}

impl SearchEngine {
    fn search_url(self, query: &str) -> String {
        let (base, key) = match self {
            Self::DuckDuckGo => ("https://duckduckgo.com/", "q"),
            Self::Google => ("https://www.google.com/search", "q"),
            Self::Bing => ("https://www.bing.com/search", "q"),
            Self::Startpage => ("https://www.startpage.com/sp/search", "query"),
        };
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair(key, query)
            .finish();
        format!("{base}?{query}")
    }
}

pub fn parse(input: &str, engine: SearchEngine) -> Option<String> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    let address = match input.split_once("://") {
        Some((scheme, _)) if is_http_scheme(scheme) => Some(input.to_string()),
        Some(_) => None,
        None => guess_scheme(input).map(|scheme| format!("{scheme}://{input}")),
    };
    address
        .and_then(|a| Url::parse(&a).ok())
        .filter(Url::has_host)
        .map(String::from)
        .or_else(|| Some(engine.search_url(input)))
}

/// Unverschluesselte Seite?
pub fn is_insecure(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| u.scheme() == "http")
}

/// Rechnername einer Adresse, klein geschrieben.
pub fn host(url: &str) -> Option<String> {
    Some(Url::parse(url).ok()?.host_str()?.to_lowercase())
}

fn is_http_scheme(scheme: &str) -> bool {
    scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
}

/// Schema fuer eine Eingabe ohne `://`, oder `None`, wenn sie keine Adresse ist.
fn guess_scheme(input: &str) -> Option<&'static str> {
    if input.contains(char::is_whitespace) {
        return None;
    }
    let authority = input.split(['/', '?', '#']).next()?;
    let host = if authority.starts_with('[') {
        let end = authority.find(']')? + 1;
        let (host, rest) = authority.split_at(end);
        if !rest.is_empty() {
            valid_port(rest.strip_prefix(':')?)?;
        }
        host
    } else if let Some((host, port)) = authority.split_once(':') {
        valid_port(port)?;
        host
    } else {
        authority
    };
    let is_ipv6 = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .is_some_and(|h| h.parse::<std::net::Ipv6Addr>().is_ok());
    if host.eq_ignore_ascii_case("localhost")
        || is_ipv6
        || host.parse::<std::net::Ipv4Addr>().is_ok()
    {
        Some("http")
    } else if looks_like_domain(host) {
        Some("https")
    } else {
        None
    }
}

fn valid_port(port: &str) -> Option<u16> {
    port.parse().ok()
}

/// Uebliche Dateiendungen, die keine Internet-Endungen sind. `.rs`, `.md`, `.zip`
/// und `.mov` fehlen, weil es sie als Domain wirklich gibt.
const FILE_EXTENSIONS: &[&str] = &[
    "apk", "avi", "bak", "bat", "bmp", "cfg", "cmd", "cpp", "css", "csv", "dll", "doc", "docx",
    "exe", "gif", "gz", "htm", "html", "ini", "iso", "jar", "jpeg", "jpg", "js", "json", "jsx",
    "log", "mkv", "msi", "odt", "pdf", "png", "ppt", "pptx", "rar", "rtf", "sql", "svg", "tar",
    "toml", "ts", "tsx", "txt", "wav", "webm", "webp", "xls", "xlsx", "xml", "yaml", "yml",
];

fn looks_like_domain(host: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    let valid = |l: &&str| {
        !l.is_empty()
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.chars()
                .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
    };
    let Some(tld) = labels.last() else {
        return false;
    };
    let tld_ok = tld.to_ascii_lowercase().starts_with("xn--")
        || (tld.chars().count() >= 2 && tld.chars().all(char::is_alphabetic));
    let is_file = FILE_EXTENSIONS.contains(&tld.to_ascii_lowercase().as_str());
    labels.len() >= 2 && labels.iter().all(valid) && tld_ok && !is_file
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(input: &str) -> Option<String> {
        parse(input, SearchEngine::DuckDuckGo)
    }

    #[test]
    fn empty_input_does_nothing() {
        assert_eq!(p("   "), None);
    }

    #[test]
    fn opens_addresses() {
        for (input, expected) in [
            (" https://example.com/a ", "https://example.com/a"),
            ("HTTP://example.com", "http://example.com/"),
            ("localhost:3000/x", "http://localhost:3000/x"),
            ("192.168.0.1", "http://192.168.0.1/"),
            ("[::1]:8080", "http://[::1]:8080/"),
            ("example.com:8080/a?b=1", "https://example.com:8080/a?b=1"),
            ("münchen.de", "https://xn--mnchen-3ya.de/"),
        ] {
            assert_eq!(p(input).as_deref(), Some(expected), "{input}");
        }
    }

    #[test]
    fn everything_else_is_a_search() {
        assert_eq!(
            p("rust & c++").unwrap(),
            "https://duckduckgo.com/?q=rust+%26+c%2B%2B"
        );
        for input in [
            "3.14",
            "rechnung.pdf",
            "Setup.EXE",
            "node.js",
            "foto.jpg",
            "256.1.1.1",
            "javascript:alert(1)",
            "data:text/html,x",
            "file:///C:/x",
            "a@example.com",
            "http://",
            "rust",
            "example.com ist toll",
        ] {
            let url = p(input).unwrap();
            assert!(
                url.starts_with("https://duckduckgo.com/?q="),
                "{input}: {url}"
            );
        }
    }

    #[test]
    fn uses_the_chosen_search_engine() {
        for (engine, expected) in [
            (SearchEngine::Google, "https://www.google.com/search?q=a+b"),
            (SearchEngine::Bing, "https://www.bing.com/search?q=a+b"),
            (
                SearchEngine::Startpage,
                "https://www.startpage.com/sp/search?query=a+b",
            ),
        ] {
            assert_eq!(parse("a b", engine).unwrap(), expected);
        }
    }

    #[test]
    fn only_http_is_insecure() {
        assert!(is_insecure("http://example.com/"));
        assert!(!is_insecure("https://example.com/"));
    }

    #[test]
    fn host_ignores_user_info_and_case() {
        assert_eq!(
            host("http://a@RUSTY.localhost/x").as_deref(),
            Some("rusty.localhost")
        );
        assert_eq!(host("about:blank"), None);
    }
}
