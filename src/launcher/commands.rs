// SPDX-License-Identifier: LicenseRef-Unknown
//! Built-in launcher commands and `.desktop` action parsing.

use super::*;

/// One `Desktop Action` parsed from a `.desktop` file's `Actions=` sections.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopAction {
    pub id: String,
    pub name: String,
    /// Shell-quoted, field-code-resolved command line ready for `sh -c`.
    pub command: String,
    pub terminal: bool,
}

pub fn unescape_desktop_value(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\\' && index + 1 < bytes.len() {
            match bytes[index + 1] {
                b's' => out.push(b' '),
                b'n' => out.push(b'\n'),
                b't' => out.push(b'\t'),
                b'r' => out.push(b'\r'),
                b'\\' => out.push(b'\\'),
                other => out.push(other),
            }
            index += 2;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn parse_action_exec_tokens(value: &str) -> Vec<String> {
    let bytes = value.as_bytes();
    let mut tokens = Vec::new();
    let mut current: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut started = false;
    let mut in_quote = false;
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' if index + 1 < bytes.len() => {
                started = true;
                match bytes[index + 1] {
                    b's' => current.push(b' '),
                    b'n' => current.push(b'\n'),
                    b't' => current.push(b'\t'),
                    b'r' => current.push(b'\r'),
                    b'\\' => current.push(b'\\'),
                    other => current.push(other),
                }
                index += 2;
            }
            b'"' => {
                started = true;
                in_quote = !in_quote;
                index += 1;
            }
            byte if byte.is_ascii_whitespace() && !in_quote => {
                if started {
                    tokens.push(String::from_utf8_lossy(&current).into_owned());
                    current.clear();
                    started = false;
                }
                index += 1;
            }
            byte => {
                started = true;
                current.push(byte);
                index += 1;
            }
        }
    }
    if started {
        tokens.push(String::from_utf8_lossy(&current).into_owned());
    }
    tokens
}

pub fn expand_action_field_codes(token: &str, host: &DesktopEntry, out: &mut Vec<String>) {
    let mut current = String::new();
    let mut chars = token.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '%' {
            current.push(ch);
            continue;
        }
        match chars.next() {
            Some('%') => current.push('%'),
            Some('f') | Some('F') | Some('u') | Some('U') => {}
            Some('i') => {
                if !host.icon.is_empty() {
                    if !current.is_empty() {
                        out.push(std::mem::take(&mut current));
                    }
                    out.push("--icon".to_owned());
                    out.push(host.icon.clone());
                }
            }
            Some('c') => current.push_str(&host.name),
            Some('k') => current.push_str(&host.path.to_string_lossy()),
            Some(_) | None => {}
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
}

pub fn shell_quote_arg(arg: &str) -> String {
    if !arg.is_empty()
        && arg
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "-_./:=@%+,".contains(ch))
    {
        return arg.to_owned();
    }
    let mut quoted = String::with_capacity(arg.len() + 2);
    quoted.push('\'');
    for ch in arg.chars() {
        if ch == '\'' {
            quoted.push_str("'\\''");
        } else {
            quoted.push(ch);
        }
    }
    quoted.push('\'');
    quoted
}

pub fn shell_join_argv(argv: &[String]) -> String {
    argv.iter()
        .map(|arg| shell_quote_arg(arg))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Parse `[Desktop Action <id>]` sections listed in `[Desktop Entry]`
/// `Actions=`. Field codes are resolved against the host entry.
#[must_use]
pub fn parse_desktop_actions(text: &str, host: &DesktopEntry) -> Vec<DesktopAction> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut actions_order: Vec<String> = Vec::new();
    let mut sections: Vec<(String, String, String, Option<bool>)> = Vec::new();
    let mut section = String::new();
    let mut current_name = String::new();
    let mut current_exec = String::new();
    let mut current_terminal = None;
    let flush = |sections: &mut Vec<(String, String, String, Option<bool>)>,
                 section: &str,
                 name: &mut String,
                 exec: &mut String,
                 terminal: &mut Option<bool>| {
        if let Some(id) = section.strip_prefix("action:") {
            sections.push((
                id.to_owned(),
                std::mem::take(name),
                std::mem::take(exec),
                terminal.take(),
            ));
        }
    };

    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            flush(
                &mut sections,
                &section,
                &mut current_name,
                &mut current_exec,
                &mut current_terminal,
            );
            let header = &trimmed[1..trimmed.len() - 1];
            if header == "Desktop Entry" {
                section = "entry".to_owned();
            } else if let Some(rest) = header.strip_prefix("Desktop Action ") {
                section = format!("action:{}", rest.trim());
                current_name.clear();
                current_exec.clear();
                current_terminal = None;
            } else {
                section.clear();
            }
            continue;
        }
        let Some((key, raw_value)) = trimmed.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if section == "entry" {
            if key == "Actions" {
                let value = unescape_desktop_value(raw_value.trim());
                actions_order = value
                    .split(';')
                    .map(str::trim)
                    .filter(|item| !item.is_empty())
                    .map(str::to_owned)
                    .collect();
            }
        } else if section.starts_with("action:") {
            match key {
                "Name" => current_name = unescape_desktop_value(raw_value.trim()),
                "Exec" => current_exec = raw_value.trim().to_owned(),
                "Terminal" => {
                    current_terminal = Some(matches!(
                        raw_value.trim().to_ascii_lowercase().as_str(),
                        "true" | "1" | "yes"
                    ))
                }
                _ => {}
            }
        }
    }
    flush(
        &mut sections,
        &section,
        &mut current_name,
        &mut current_exec,
        &mut current_terminal,
    );

    let mut out = Vec::new();
    for id in actions_order {
        let Some((_, name, exec_raw, terminal)) = sections
            .iter()
            .find(|(candidate, _, _, _)| candidate.eq_ignore_ascii_case(&id))
        else {
            continue;
        };
        if exec_raw.trim().is_empty() {
            continue;
        }
        let mut argv = Vec::new();
        for token in parse_action_exec_tokens(exec_raw) {
            expand_action_field_codes(&token, host, &mut argv);
        }
        if argv.first().is_none_or(String::is_empty) {
            continue;
        }
        let name = if name.trim().is_empty() {
            id.clone()
        } else {
            name.trim().to_owned()
        };
        out.push(DesktopAction {
            id: id.to_ascii_lowercase(),
            name,
            command: shell_join_argv(&argv),
            terminal: terminal.unwrap_or(host.terminal),
        });
    }
    out
}

pub fn load_desktop_actions_for_entry(entry: &DesktopEntry) -> Vec<DesktopAction> {
    if entry.path.as_os_str().is_empty() {
        return Vec::new();
    }
    let Ok(Some(bytes)) = read_bounded(&entry.path, MAX_DESKTOP_ACTION_BYTES) else {
        return Vec::new();
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return Vec::new();
    };
    parse_desktop_actions(&text, entry)
}

pub struct LauncherCommand {
    pub name: &'static str,
    pub description: &'static str,
    pub keywords: &'static str,
    pub glyph: &'static str,
    pub action: LauncherAction,
}

pub fn launcher_commands() -> Vec<LauncherCommand> {
    vec![
        LauncherCommand {
            name: "Choose Wallpaper",
            description: "Browse and set a new desktop wallpaper",
            keywords: "wallpaper background picture image theme",
            glyph: "wallpaper",
            action: LauncherAction::Mode(LauncherMode::Wallpapers),
        },
        LauncherCommand {
            name: "Next Wallpaper",
            description: "Cycle to the next wallpaper in this theme's folder",
            keywords: "wallpaper next cycle shuffle random",
            glyph: "wallpaper",
            action: LauncherAction::WallpaperCycle(1),
        },
        LauncherCommand {
            name: "Previous Wallpaper",
            description: "Cycle to the previous wallpaper in this theme's folder",
            keywords: "wallpaper previous prev cycle",
            glyph: "wallpaper",
            action: LauncherAction::WallpaperCycle(-1),
        },
        LauncherCommand {
            name: "Switch Theme",
            description: "Change the colour scheme",
            keywords: "theme colours colors palette appearance",
            glyph: "palette",
            action: LauncherAction::Mode(LauncherMode::Themes),
        },
        LauncherCommand {
            name: "Clipboard History",
            description: "Copy something you copied earlier",
            keywords: "clipboard clip copy paste history",
            glyph: "content_paste",
            action: LauncherAction::Mode(LauncherMode::Clipboard),
        },
        LauncherCommand {
            name: "Power",
            description: "Lock, sleep, log out, restart or shut down",
            keywords: "power session lock suspend logout reboot shutdown",
            glyph: "power_settings_new",
            action: LauncherAction::Mode(LauncherMode::Power),
        },
        LauncherCommand {
            name: "Run a Command",
            description: "Type $ and a command line",
            keywords: "run command terminal shell execute",
            glyph: "terminal_2",
            action: LauncherAction::Mode(LauncherMode::Run),
        },
        LauncherCommand {
            name: "Search the Web",
            description: "Type ? and what you are looking for",
            keywords: "web search browser internet duckduckgo",
            glyph: "travel_explore",
            action: LauncherAction::Mode(LauncherMode::Web),
        },
        LauncherCommand {
            name: "Emoji",
            description: "Type : and a word, Return copies it",
            keywords: "emoji emoticon smiley symbol copy",
            glyph: "mood",
            action: LauncherAction::Mode(LauncherMode::Emoji),
        },
        LauncherCommand {
            name: "Emoji Picker",
            description: "Open the standalone emoji, kaomoji and GIF picker",
            keywords: "emoji picker popup kaomoji smiley gif",
            glyph: "mood",
            action: LauncherAction::OpenEmoji(Some("emoji".to_owned())),
        },
        LauncherCommand {
            name: "GIFs",
            description: "Browse and search animated GIFs in Klipy or Tenor",
            keywords: "gif gifs animated reaction meme klipy tenor",
            glyph: "gif",
            action: LauncherAction::OpenEmoji(Some("klipy".to_owned())),
        },
        LauncherCommand {
            name: "Klipy GIFs",
            description: "Open the GIF picker on the Klipy tab",
            keywords: "klipy gif gifs animated reaction meme",
            glyph: "gif",
            action: LauncherAction::OpenEmoji(Some("klipy".to_owned())),
        },
        LauncherCommand {
            name: "Tenor GIFs",
            description: "Open the GIF picker on the Tenor tab",
            keywords: "tenor gif gifs animated reaction meme",
            glyph: "gif",
            action: LauncherAction::OpenEmoji(Some("tenor".to_owned())),
        },
        LauncherCommand {
            name: "Settings",
            description: "Open Bwliss Configure System",
            keywords: "settings configure preferences options",
            glyph: "settings",
            action: LauncherAction::OpenSettings,
        },
        LauncherCommand {
            name: "Open Windows",
            description: "Switch to an open window",
            keywords: "window windows switcher switch focus",
            glyph: "select_window",
            action: LauncherAction::Mode(LauncherMode::Windows),
        },
    ]
}
