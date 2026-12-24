// SPDX-License-Identifier: LicenseRef-Unknown
//! Web search engines and URL helpers.

#[allow(unused_imports)]
use super::*;

/// Web search engines offered by the launcher, matching Lucid's
/// `launcherSearchEngine` values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchEngine {
    #[default]
    DuckDuckGo,
    Google,
    Brave,
    Startpage,
    Kagi,
}

impl SearchEngine {
    #[must_use]
    pub fn from_id(id: &str) -> Self {
        match id.trim().to_ascii_lowercase().as_str() {
            "google" => Self::Google,
            "brave" => Self::Brave,
            "startpage" => Self::Startpage,
            "kagi" => Self::Kagi,
            _ => Self::DuckDuckGo,
        }
    }

    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "duckduckgo",
            Self::Google => "google",
            Self::Brave => "brave",
            Self::Startpage => "startpage",
            Self::Kagi => "kagi",
        }
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Google => "Google",
            Self::Brave => "Brave",
            Self::Startpage => "Startpage",
            Self::Kagi => "Kagi",
        }
    }

    #[must_use]
    pub fn query_url(self, query: &str) -> String {
        let base = match self {
            Self::DuckDuckGo => "https://duckduckgo.com/?q=",
            Self::Google => "https://www.google.com/search?q=",
            Self::Brave => "https://search.brave.com/search?q=",
            Self::Startpage => "https://www.startpage.com/sp/search?query=",
            Self::Kagi => "https://kagi.com/search?q=",
        };
        format!("{base}{}", percent_encode(query.trim()))
    }
}

#[must_use]
pub fn looks_url(q: &str) -> bool {
    let trimmed = q.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let (explicit, rest) = if let Some(rest) = lower.strip_prefix("https://") {
        (true, &trimmed[trimmed.len() - rest.len()..])
    } else if let Some(rest) = lower.strip_prefix("http://") {
        (true, &trimmed[trimmed.len() - rest.len()..])
    } else {
        if trimmed.contains("://") {
            return false;
        }
        (false, trimmed)
    };
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..host_end];
    if authority.is_empty() {
        return false;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => {
            if port.is_empty() || !port.chars().all(|ch| ch.is_ascii_digit()) {
                return false;
            }
            (host, Some(port))
        }
        None => (authority, None),
    };
    let _ = port;
    let localhost_allowed = explicit && host.eq_ignore_ascii_case("localhost");
    if host.is_empty()
        || host.starts_with('.')
        || host.ends_with('.')
        || host.contains("..")
        || (!host.contains('.') && !localhost_allowed)
    {
        return false;
    }
    let labels_ok = host.split('.').all(|label| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    });
    if !labels_ok {
        return false;
    }
    let suffix = &rest[host_end..];
    if suffix.chars().any(char::is_whitespace) {
        return false;
    }
    true
}

#[must_use]
pub fn normalise_url(q: &str) -> String {
    let trimmed = q.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("https://") {
        format!("https://{}", &trimmed["https://".len()..])
    } else if lower.starts_with("http://") {
        format!("http://{}", &trimmed["http://".len()..])
    } else {
        format!("https://{trimmed}")
    }
}

/// RFC 3986 / JS `encodeURIComponent` compatible UTF-8 percent encoding.
#[must_use]
pub fn percent_encode(text: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(text.len());
    for &byte in text.as_bytes() {
        let ch = byte as char;
        if ch.is_ascii_alphanumeric()
            || matches!(ch, '-' | '_' | '.' | '~' | '!' | '*' | '\'' | '(' | ')')
        {
            out.push(ch);
        } else {
            out.push('%');
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0f) as usize] as char);
        }
    }
    out
}
