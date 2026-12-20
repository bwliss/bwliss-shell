// SPDX-License-Identifier: LicenseRef-Unknown
//! Fuzzy match and command scoring helpers.

use super::*;

pub fn initials(name: &str) -> String {
    name.split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .filter_map(|word| word.chars().next())
        .flat_map(char::to_lowercase)
        .collect()
}

pub fn search_haystack(entry: &DesktopEntry) -> String {
    let mut hay = String::new();
    hay.push_str(&entry.name);
    hay.push(' ');
    hay.push_str(&entry.comment);
    hay.push(' ');
    hay.push_str(&entry.id);
    for keyword in &entry.keywords {
        hay.push(' ');
        hay.push_str(keyword);
    }
    for category in &entry.categories {
        hay.push(' ');
        hay.push_str(category);
    }
    hay.to_lowercase()
}

/// Lucid `matchScore`: start, word start, contains, keywords/comment, initials
/// and subsequence, in that priority order. `q` must be lower-cased.
#[must_use]
pub fn match_score(entry: &DesktopEntry, q: &str) -> i32 {
    let name = entry.name.to_lowercase();
    if name.starts_with(q) {
        return 100;
    }
    if name.contains(&format!(" {q}")) {
        return 90;
    }
    if name.contains(q) {
        return 80;
    }
    if search_haystack(entry).contains(q) {
        return 50;
    }
    if initials(&entry.name).starts_with(q) {
        return 70;
    }
    let mut chars = name.chars();
    let matched = q.chars().all(|needle| {
        for ch in chars.by_ref() {
            if ch == needle {
                return true;
            }
        }
        false
    });
    if matched {
        20
    } else {
        -1
    }
}

pub fn text_score(text: &str, q: &str) -> i32 {
    let Some(at) = text.find(q) else {
        return -1;
    };
    if at == 0 {
        100
    } else if text.contains(&format!(" {q}")) {
        90
    } else {
        80
    }
}

pub fn words_in(text: &str, q: &str) -> bool {
    q.split_whitespace()
        .filter(|word| !word.is_empty())
        .all(|word| text.contains(word))
}

pub fn command_score(name: &str, desc: &str, keywords: &str, q: &str) -> i32 {
    if q.len() < 2 {
        return -1;
    }
    let mut score = text_score(&name.to_lowercase(), q);
    if score == 80 && q.len() < 3 {
        score = -1;
    }
    if score >= 0 {
        return score;
    }
    if q.len() < 3 {
        return -1;
    }
    let hay = format!(
        "{} {} {}",
        name.to_lowercase(),
        desc.to_lowercase(),
        keywords.to_lowercase()
    );
    if words_in(&hay, q) {
        60
    } else {
        -1
    }
}
