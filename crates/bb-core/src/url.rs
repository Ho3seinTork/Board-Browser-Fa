//! Turning what the user typed in a card's address bar into a URL.

use serde::{Deserialize, Serialize};

/// A search engine: an id and a URL template where `%s` is the query.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchEngine {
    pub id: String,
    pub name: String,
    pub template: String,
}

/// The engines offered in Settings. "custom" uses the user's own template.
pub fn builtin_engines() -> Vec<SearchEngine> {
    [
        ("google", "Google", "https://www.google.com/search?q=%s"),
        ("duckduckgo", "DuckDuckGo", "https://duckduckgo.com/?q=%s"),
        ("bing", "Bing", "https://www.bing.com/search?q=%s"),
        (
            "brave",
            "Brave Search",
            "https://search.brave.com/search?q=%s",
        ),
        (
            "startpage",
            "Startpage",
            "https://www.startpage.com/do/search?q=%s",
        ),
        ("yahoo", "Yahoo", "https://search.yahoo.com/search?p=%s"),
    ]
    .into_iter()
    .map(|(id, name, t)| SearchEngine {
        id: id.into(),
        name: name.into(),
        template: t.into(),
    })
    .collect()
}

/// The template for an engine id; `custom` is used when id is "custom" and
/// it is a valid template. Unknown ids fall back to Google.
pub fn engine_template(id: &str, custom: &str) -> String {
    if id == "custom" && is_valid_template(custom) {
        return custom.trim().to_string();
    }
    builtin_engines()
        .into_iter()
        .find(|e| e.id == id)
        .map(|e| e.template)
        .unwrap_or_else(|| "https://www.google.com/search?q=%s".into())
}

/// A custom template must be an http(s) URL that contains `%s`.
pub fn is_valid_template(t: &str) -> bool {
    let t = t.trim();
    (t.starts_with("https://") || t.starts_with("http://")) && t.contains("%s") && !t.contains(' ')
}

/// Percent-encode a search query (UTF-8), keeping unreserved characters.
pub fn encode_query(q: &str) -> String {
    let mut out = String::with_capacity(q.len() * 3);
    for b in q.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The search URL for `query` with the given template.
pub fn search_url(query: &str, template: &str) -> String {
    template.replacen("%s", &encode_query(query.trim()), 1)
}

const ALLOWED_SCHEMES: &[&str] = &["http", "https", "file", "about", "data", "view-source"];

fn scheme_of(s: &str) -> Option<&str> {
    let idx = s.find(':')?;
    let scheme = &s[..idx];
    let mut chars = scheme.chars();
    let first = chars.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    if chars.all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.') {
        Some(scheme)
    } else {
        None
    }
}

fn is_ipv4(host: &str) -> bool {
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4
        && parts.iter().all(|p| {
            !p.is_empty() && p.len() <= 3 && p.parse::<u16>().map(|n| n <= 255).unwrap_or(false)
        })
}

/// Split "host[:port][/path...]" and return the host part.
fn host_part(s: &str) -> &str {
    let end = s.find(['/', '?', '#']).unwrap_or(s.len());
    let hostport = &s[..end];
    // Strip user info.
    let hostport = hostport.rsplit('@').next().unwrap_or(hostport);
    match hostport.rfind(':') {
        Some(i) if hostport[i + 1..].chars().all(|c| c.is_ascii_digit()) => &hostport[..i],
        _ => hostport,
    }
}

fn port_ok(s: &str) -> bool {
    let end = s.find(['/', '?', '#']).unwrap_or(s.len());
    let hostport = &s[..end];
    match hostport.rfind(':') {
        Some(i) => {
            let p = &hostport[i + 1..];
            !p.is_empty()
                && p.chars().all(|c| c.is_ascii_digit())
                && p.parse::<u32>().map(|n| n <= 65535).unwrap_or(false)
        }
        None => true,
    }
}

fn looks_like_domain(host: &str) -> bool {
    if host.is_empty() || host.starts_with('.') || host.ends_with('.') || host.contains("..") {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    let valid_label = |l: &str| {
        !l.is_empty()
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.chars().all(|c| c.is_alphanumeric() || c == '-')
    };
    if !labels.iter().all(|l| valid_label(l)) {
        return false;
    }
    let tld = labels[labels.len() - 1];
    // A TLD is letters (any script, e.g. ".ایران") or punycode, at least 2 long.
    (tld.chars().count() >= 2 && tld.chars().all(|c| c.is_alphabetic())) || tld.starts_with("xn--")
}

/// What to load for an address-bar entry: a URL as typed, `https://` added
/// to something that looks like a domain, `http://` for localhost and IP
/// addresses, or a search with `template`. Empty input gives `None`.
pub fn normalize_input(input: &str, template: &str) -> Option<String> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(scheme) = scheme_of(s) {
        let lower = scheme.to_ascii_lowercase();
        if ALLOWED_SCHEMES.contains(&lower.as_str()) {
            // "about:blank", "https://x", "file:///C:/x" ... as typed.
            if lower == "http" || lower == "https" {
                if s.len() > lower.len() + 3 && s[lower.len()..].starts_with("://") {
                    return Some(s.to_string());
                }
            } else {
                return Some(s.to_string());
            }
        }
        // "localhost:3000" or "example.com:8080" parse as a scheme; fall through.
    }
    if s.chars().any(char::is_whitespace) {
        return Some(search_url(s, template));
    }
    let host = host_part(s);
    let lower_host = host.to_lowercase();
    if lower_host == "localhost" || is_ipv4(&lower_host) || lower_host.starts_with('[') {
        if port_ok(s) {
            return Some(format!("http://{s}"));
        }
    }
    if looks_like_domain(host) && port_ok(s) {
        return Some(format!("https://{s}"));
    }
    Some(search_url(s, template))
}

#[cfg(test)]
mod tests {
    use super::*;
    const G: &str = "https://www.google.com/search?q=%s";

    #[test]
    fn full_urls_are_kept() {
        assert_eq!(
            normalize_input("https://github.com", G).unwrap(),
            "https://github.com"
        );
        assert_eq!(
            normalize_input("  http://a.b/c?d=1 ", G).unwrap(),
            "http://a.b/c?d=1"
        );
        assert_eq!(normalize_input("about:blank", G).unwrap(), "about:blank");
        assert_eq!(
            normalize_input("file:///C:/x.html", G).unwrap(),
            "file:///C:/x.html"
        );
    }

    #[test]
    fn domains_get_https() {
        assert_eq!(
            normalize_input("github.com", G).unwrap(),
            "https://github.com"
        );
        assert_eq!(
            normalize_input("www.youtube.com/watch?v=1", G).unwrap(),
            "https://www.youtube.com/watch?v=1"
        );
        assert_eq!(
            normalize_input("example.com:8443/x", G).unwrap(),
            "https://example.com:8443/x"
        );
        assert_eq!(
            normalize_input("xn--mgba3a4f16a.ir", G).unwrap(),
            "https://xn--mgba3a4f16a.ir"
        );
        assert_eq!(normalize_input("ایران.ir", G).unwrap(), "https://ایران.ir");
    }

    #[test]
    fn local_hosts_get_http() {
        assert_eq!(
            normalize_input("localhost:3000", G).unwrap(),
            "http://localhost:3000"
        );
        assert_eq!(normalize_input("localhost", G).unwrap(), "http://localhost");
        assert_eq!(
            normalize_input("192.168.1.1/admin", G).unwrap(),
            "http://192.168.1.1/admin"
        );
    }

    #[test]
    fn everything_else_is_a_search() {
        assert_eq!(
            normalize_input("rust lang", G).unwrap(),
            "https://www.google.com/search?q=rust+lang"
        );
        assert_eq!(
            normalize_input("hello", G).unwrap(),
            "https://www.google.com/search?q=hello"
        );
        assert_eq!(
            normalize_input("c++", G).unwrap(),
            "https://www.google.com/search?q=c%2B%2B"
        );
        assert_eq!(
            normalize_input("1.5", G).unwrap(),
            "https://www.google.com/search?q=1.5"
        );
        assert_eq!(
            normalize_input("what is a.b", G).unwrap(),
            "https://www.google.com/search?q=what+is+a.b"
        );
        assert_eq!(
            normalize_input("سلام دنیا", G).unwrap(),
            "https://www.google.com/search?q=%D8%B3%D9%84%D8%A7%D9%85+%D8%AF%D9%86%DB%8C%D8%A7"
        );
        assert_eq!(
            normalize_input("javascript:alert(1)", G).unwrap(),
            "https://www.google.com/search?q=javascript%3Aalert%281%29"
        );
        assert_eq!(
            normalize_input("example.com:99999", G).unwrap(),
            "https://www.google.com/search?q=example.com%3A99999"
        );
        assert!(normalize_input("   ", G).is_none());
    }

    #[test]
    fn engines() {
        assert_eq!(
            engine_template("duckduckgo", ""),
            "https://duckduckgo.com/?q=%s"
        );
        assert_eq!(engine_template("nope", ""), G);
        assert_eq!(
            engine_template("custom", "https://s.example/?k=%s"),
            "https://s.example/?k=%s"
        );
        assert_eq!(engine_template("custom", "ftp://bad/%s"), G);
        assert_eq!(engine_template("custom", "https://no-placeholder/"), G);
        let t = engine_template("bing", "");
        assert_eq!(
            normalize_input("a b", &t).unwrap(),
            "https://www.bing.com/search?q=a+b"
        );
    }
}
