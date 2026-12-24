// SPDX-License-Identifier: LicenseRef-Unknown
//! Ranked launcher result-row builders for every search mode.

use super::*;

impl Launcher {
    pub(super) fn build_results(&self) -> Vec<LauncherResult> {
        let mode = self.mode();
        let q_lower = self.filter_query().to_lowercase();
        let q_raw = self.filter_query();
        match mode {
            LauncherMode::Apps => self.app_results(q_raw, &q_lower),
            LauncherMode::Commands => self.command_results(&q_lower),
            LauncherMode::Clipboard => self.clipboard_results(&q_lower),
            LauncherMode::Wallpapers => self.wallpaper_results(&q_lower),
            LauncherMode::Themes => self.theme_results(&q_lower),
            LauncherMode::Power => self.power_results(&q_lower),
            LauncherMode::Web => self.web_results(q_raw),
            LauncherMode::Run => self.run_results(q_raw),
            LauncherMode::Emoji => self.emoji_results(&q_lower),
            LauncherMode::Windows => self.window_mode_results(q_raw, &q_lower),
        }
    }

    pub(super) fn app_row(&self, entry_index: usize) -> LauncherResult {
        let Some(entry) = self.index.as_ref().and_then(|index| index.get(entry_index)) else {
            return LauncherResult::header("");
        };
        LauncherResult {
            title: entry.name.clone(),
            subtitle: entry.comment.clone(),
            glyph: None,
            emoji: None,
            trailing: None,
            header: false,
            selectable: true,
            app_entry: Some(entry_index),
            action: Some(LauncherAction::App(entry_index)),
            kind: LauncherResultKind::App,
            settings_page: None,
            settings_key: None,
            window_id: None,
            copy_text: None,
        }
    }

    pub(super) fn entry_for_window_app(&self, app: &str) -> Option<usize> {
        let wanted = app.trim().to_ascii_lowercase();
        if wanted.is_empty() {
            return None;
        }
        let index = self.index.as_ref()?;
        index
            .entries
            .iter()
            .enumerate()
            .find_map(|(entry_index, entry)| {
                let id = entry.id.to_ascii_lowercase();
                let base = normalize_desktop_base(&entry.id);
                (id == wanted || base == wanted || entry.name.to_ascii_lowercase() == wanted)
                    .then_some(entry_index)
            })
    }

    pub(super) fn window_score(&self, window: &LauncherWindow, q_lower: &str) -> i32 {
        let app = window.app.trim();
        let best_app = if let Some(entry_index) = self.entry_for_window_app(app) {
            let Some(entry) = self.index.as_ref().and_then(|index| index.get(entry_index)) else {
                return -1;
            };
            let score = match_score(entry, q_lower);
            (score >= 50).then_some(score).unwrap_or(-1)
        } else if app.is_empty() {
            -1
        } else {
            text_score(&app.to_ascii_lowercase(), q_lower).max(-1)
        };
        let mut best = best_app;
        if q_lower.chars().count() >= 2 {
            let title = window.title.to_ascii_lowercase();
            let by_title = text_score(&title, q_lower);
            if by_title >= 0 {
                best = best.max(by_title - 15);
            } else if q_lower.chars().count() >= 3 && words_in(&title, q_lower) {
                best = best.max(55);
            }
        }
        if best >= 0 && window.focused {
            best -= 25;
        }
        best
    }

    pub(super) fn window_row(&self, window: &LauncherWindow) -> LauncherResult {
        let title = if window.title.trim().is_empty() {
            if window.app.trim().is_empty() {
                "Window".to_owned()
            } else {
                window.app.trim().to_owned()
            }
        } else {
            window.title.trim().to_owned()
        };
        let mut row = LauncherResult::row_kind(
            LauncherResultKind::Window,
            title,
            window.display_subtitle(),
            Some("select_window"),
            LauncherAction::FocusWindow(window.id.clone()),
        )
        .with_hint("Switch");
        row.window_id = Some(window.id.clone());
        row
    }

    pub(super) fn sorted_windows_for_query(&self, q_lower: &str) -> Vec<&LauncherWindow> {
        let filter_query = self.filter_query();
        let q = if q_lower.is_empty() {
            filter_query.trim().to_ascii_lowercase()
        } else {
            q_lower.to_owned()
        };
        let mut windows: Vec<&LauncherWindow> = self
            .windows
            .iter()
            .filter(|window| {
                if q.is_empty() {
                    return true;
                }
                let hay = format!(
                    "{} {} {}",
                    window.title.to_ascii_lowercase(),
                    window.app.to_ascii_lowercase(),
                    window.workspace.to_ascii_lowercase()
                );
                if words_in(&hay, &q) {
                    return true;
                }
                self.entry_for_window_app(&window.app)
                    .is_some_and(|entry_index| {
                        self.index.as_ref().is_some_and(|index| {
                            index
                                .get(entry_index)
                                .is_some_and(|entry| match_score(entry, &q) >= 50)
                        })
                    })
            })
            .collect();
        if q.is_empty() {
            windows.sort_by(|left, right| {
                right
                    .focused
                    .cmp(&left.focused)
                    .then_with(|| left.focus_order.cmp(&right.focus_order))
                    .then_with(|| {
                        left.title
                            .to_ascii_lowercase()
                            .cmp(&right.title.to_ascii_lowercase())
                    })
                    .then_with(|| left.id.cmp(&right.id))
            });
        } else {
            windows.sort_by(|left, right| {
                let left_score = self.window_score(left, &q);
                let right_score = self.window_score(right, &q);
                right_score
                    .cmp(&left_score)
                    .then_with(|| right.focused.cmp(&left.focused))
                    .then_with(|| left.focus_order.cmp(&right.focus_order))
                    .then_with(|| {
                        left.title
                            .to_ascii_lowercase()
                            .cmp(&right.title.to_ascii_lowercase())
                    })
            });
        }
        windows
    }

    pub(super) fn window_mode_results(&self, _q_raw: &str, q_lower: &str) -> Vec<LauncherResult> {
        self.sorted_windows_for_query(q_lower)
            .into_iter()
            .map(|window| self.window_row(window))
            .collect()
    }

    pub(super) fn app_action_row(
        &self,
        entry_index: usize,
        action: &DesktopAction,
        nested: bool,
    ) -> LauncherResult {
        let host_name = self
            .index
            .as_ref()
            .and_then(|index| index.get(entry_index))
            .map(|entry| entry.name.clone())
            .unwrap_or_default();
        let mut row = LauncherResult::row_kind(
            LauncherResultKind::Action,
            action.name.clone(),
            if nested { String::new() } else { host_name },
            Some(if nested {
                "chevron_right"
            } else {
                "open_in_new"
            }),
            LauncherAction::AppAction {
                entry_index,
                action_id: action.id.clone(),
                action_name: action.name.clone(),
                command: action.command.clone(),
                terminal: action.terminal,
            },
        )
        .with_hint("Open");
        row.app_entry = None;
        row
    }

    pub(super) fn expanded_app_actions(
        &self,
        entry_index: usize,
        limit: usize,
    ) -> Vec<LauncherResult> {
        self.actions
            .get(&entry_index)
            .map(|actions| {
                actions
                    .iter()
                    .take(limit)
                    .map(|action| self.app_action_row(entry_index, action, true))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(super) fn app_results(&self, q_raw: &str, q_lower: &str) -> Vec<LauncherResult> {
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        if q_lower.is_empty() {
            let mut visible: Vec<usize> = (0..index.len())
                .filter(|entry_index| !self.options.is_hidden(&index.entries[*entry_index]))
                .collect();
            let mut rows = Vec::new();
            let mut recent_ids: Vec<usize> = Vec::new();
            for key in &self.usage.recent {
                let Some(entry_index) = visible.iter().copied().find(|entry_index| {
                    self.usage.key_matches(&index.entries[*entry_index], key)
                        && !self.options.is_hidden(&index.entries[*entry_index])
                }) else {
                    continue;
                };
                if recent_ids.contains(&entry_index) {
                    continue;
                }
                recent_ids.push(entry_index);
                if recent_ids.len() >= MAX_RECENT_APPS {
                    break;
                }
            }
            if !recent_ids.is_empty() {
                rows.push(LauncherResult::header("Recent"));
                rows.extend(
                    recent_ids
                        .iter()
                        .map(|entry_index| self.app_row(*entry_index)),
                );
            }

            let mut frequent: Vec<(u32, usize)> = visible
                .iter()
                .copied()
                .filter_map(|entry_index| {
                    if recent_ids.contains(&entry_index) {
                        return None;
                    }
                    let entry = &index.entries[entry_index];
                    let uses = self.usage.count_for(entry);
                    (uses > 0).then_some((uses, entry_index))
                })
                .collect();
            frequent.sort_by(|(left_uses, left_index), (right_uses, right_index)| {
                right_uses
                    .cmp(left_uses)
                    .then_with(|| {
                        index.entries[*left_index]
                            .name
                            .to_lowercase()
                            .cmp(&index.entries[*right_index].name.to_lowercase())
                    })
                    .then_with(|| {
                        index.entries[*left_index]
                            .id
                            .cmp(&index.entries[*right_index].id)
                    })
            });
            if frequent.len() < 2 {
                frequent.clear();
            }
            frequent.truncate(MAX_FREQUENT_APPS);
            if !frequent.is_empty() && self.options.frequent_first {
                rows.push(LauncherResult::header("Frequent"));
                rows.extend(
                    frequent
                        .iter()
                        .map(|(_, entry_index)| self.app_row(*entry_index)),
                );
            }

            visible.sort_by(|left, right| {
                let left_entry = &index.entries[*left];
                let right_entry = &index.entries[*right];
                left_entry
                    .name
                    .to_lowercase()
                    .cmp(&right_entry.name.to_lowercase())
                    .then_with(|| left_entry.id.cmp(&right_entry.id))
            });
            if !visible.is_empty() {
                rows.push(LauncherResult::header("All apps"));
                rows.extend(visible.iter().map(|entry_index| self.app_row(*entry_index)));
            }
            return rows;
        }

        struct RankedItem {
            score: i32,
            kind: u8,
            tie: usize,
            row: LauncherResult,
            app_entry: Option<usize>,
        }

        let calc = self
            .options
            .calculator
            .then(|| evaluate_calculator(q_raw))
            .flatten();
        let mut ranked: Vec<RankedItem> = Vec::new();
        let mut scored_apps: Vec<(i32, u32, usize)> = index
            .entries
            .iter()
            .enumerate()
            .filter_map(|(entry_index, entry)| {
                if self.options.is_hidden(entry) {
                    return None;
                }
                let score = match_score(entry, q_lower);
                (score >= 0).then_some((score, self.usage.count_for(entry), entry_index))
            })
            .collect();
        scored_apps.sort_by(
            |(left_score, left_uses, left_index), (right_score, right_uses, right_index)| {
                right_score
                    .cmp(left_score)
                    .then_with(|| right_uses.cmp(left_uses))
                    .then_with(|| {
                        index.entries[*left_index]
                            .name
                            .to_lowercase()
                            .cmp(&index.entries[*right_index].name.to_lowercase())
                    })
                    .then_with(|| {
                        index.entries[*left_index]
                            .id
                            .cmp(&index.entries[*right_index].id)
                    })
            },
        );
        for (tie, (score, _, entry_index)) in scored_apps.into_iter().enumerate() {
            ranked.push(RankedItem {
                score,
                kind: 1,
                tie,
                row: self.app_row(entry_index),
                app_entry: Some(entry_index),
            });
        }
        if self.options.windows {
            let mut wins: Vec<RankedItem> = self
                .sorted_windows_for_query(q_lower)
                .into_iter()
                .filter_map(|window| {
                    let score = self.window_score(window, q_lower);
                    (score >= 0).then(|| RankedItem {
                        score,
                        kind: 0,
                        tie: window.focus_order as usize,
                        row: self.window_row(window),
                        app_entry: None,
                    })
                })
                .collect();
            wins.sort_by(|left, right| {
                right
                    .score
                    .cmp(&left.score)
                    .then_with(|| left.tie.cmp(&right.tie))
            });
            wins.truncate(6);
            ranked.extend(wins);
        }
        for (tie, command) in launcher_commands().iter().enumerate() {
            let score = command_score(command.name, command.description, command.keywords, q_lower);
            if score >= 0 {
                ranked.push(RankedItem {
                    score,
                    kind: 2,
                    tie,
                    row: LauncherResult::row_kind(
                        LauncherResultKind::Command,
                        command.name,
                        command.description,
                        Some(command.glyph),
                        command.action.clone(),
                    ),
                    app_entry: None,
                });
            }
        }
        if self.options.power_search && q_lower.chars().count() >= 3 {
            for (tie, power) in PowerAction::ALL.iter().copied().enumerate() {
                let score = command_score(
                    power.label(),
                    power.description(),
                    power.keywords(),
                    q_lower,
                );
                if score >= 0 {
                    ranked.push(RankedItem {
                        score,
                        kind: 3,
                        tie,
                        row: self.power_row(power),
                        app_entry: None,
                    });
                }
            }
        }
        ranked.sort_by(|left, right| {
            right
                .score
                .cmp(&left.score)
                .then_with(|| left.kind.cmp(&right.kind))
                .then_with(|| left.tie.cmp(&right.tie))
        });

        let expanded = if self.options.app_actions {
            ranked
                .iter()
                .find(|item| item.kind == 1 && item.score >= 90)
                .and_then(|item| item.app_entry)
                .filter(|entry_index| !self.actions_for_entry(*entry_index).is_empty())
        } else {
            None
        };

        if self.options.app_actions && q_lower.chars().count() >= 3 {
            let mut action_items = Vec::new();
            let mut action_tie = 0usize;
            for (entry_index, entry) in index.entries.iter().enumerate() {
                if self.options.is_hidden(entry) || expanded == Some(entry_index) {
                    continue;
                }
                for action in self.actions_for_entry(entry_index) {
                    let mut score = text_score(&action.name.to_lowercase(), q_lower);
                    if score < 0
                        && words_in(
                            &format!("{} {}", entry.name, action.name).to_lowercase(),
                            q_lower,
                        )
                    {
                        score = 65;
                    }
                    if score >= 0 {
                        action_items.push(RankedItem {
                            score: score - 20,
                            kind: 4,
                            tie: action_tie,
                            row: self.app_action_row(entry_index, action, false),
                            app_entry: None,
                        });
                        action_tie += 1;
                    }
                }
            }
            action_items.sort_by(|left, right| {
                right
                    .score
                    .cmp(&left.score)
                    .then_with(|| left.tie.cmp(&right.tie))
            });
            action_items.truncate(5);
            ranked.extend(action_items);
            ranked.sort_by(|left, right| {
                right
                    .score
                    .cmp(&left.score)
                    .then_with(|| left.kind.cmp(&right.kind))
                    .then_with(|| left.tie.cmp(&right.tie))
            });
        }

        let mut rows = Vec::new();
        if let Some(result) = &calc {
            let mut row = LauncherResult::row_kind(
                LauncherResultKind::Calc,
                result.clone(),
                q_raw.trim().to_owned(),
                Some(CALC_GLYPH),
                LauncherAction::CopyText(result.clone()),
            )
            .with_hint("Copy");
            row.copy_text = Some(result.clone());
            rows.push(row);
        }
        let address_up = self.options.address_first
            && looks_url(q_raw)
            && ranked.first().is_none_or(|item| item.score < 80);
        if address_up {
            rows.push(self.url_row(q_raw));
        }
        for item in ranked {
            let app_entry = item.app_entry;
            rows.push(item.row);
            if expanded.is_some() && app_entry == expanded {
                rows.extend(self.expanded_app_actions(expanded.unwrap(), 5));
            }
        }
        if self.options.settings_results {
            let pages = search_settings_results(q_raw, 3);
            if !pages.is_empty() {
                rows.push(LauncherResult::header("Settings"));
                rows.extend(pages);
            }
        }
        if self.options.web_row && calc.is_none() {
            rows.push(LauncherResult::header("Web"));
            rows.push(self.web_row_with_mode(q_raw, address_up));
        }
        rows
    }

    pub(super) fn command_results(&self, q_lower: &str) -> Vec<LauncherResult> {
        let mut rows: Vec<LauncherResult> = launcher_commands()
            .into_iter()
            .filter(|command| q_lower.is_empty() || command.name.to_lowercase().contains(q_lower))
            .map(|command| {
                LauncherResult::row_kind(
                    LauncherResultKind::Command,
                    command.name,
                    command.description,
                    Some(command.glyph),
                    command.action,
                )
            })
            .collect();
        if !q_lower.is_empty() && self.options.settings_results {
            let found = search_settings_results(q_lower, 6);
            if !found.is_empty() {
                rows.push(LauncherResult::header("Settings"));
                rows.extend(found);
            }
        }
        rows
    }

    pub(super) fn clipboard_results(&self, q_lower: &str) -> Vec<LauncherResult> {
        self.clipboard
            .iter()
            .filter(|entry| q_lower.is_empty() || entry.preview.to_lowercase().contains(q_lower))
            .map(|entry| {
                LauncherResult::row_kind(
                    LauncherResultKind::Clipboard,
                    &entry.preview,
                    &entry.subtitle,
                    Some(&entry.glyph),
                    LauncherAction::ClipboardCopy {
                        id: entry.id.clone(),
                        mime: entry.mime.clone(),
                    },
                )
                .with_hint("Copy")
            })
            .collect()
    }

    pub(super) fn wallpaper_results(&self, q_lower: &str) -> Vec<LauncherResult> {
        let mut rows = Vec::new();
        for path in &self.wallpapers {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            if !q_lower.is_empty() && !name.to_lowercase().contains(q_lower) {
                continue;
            }
            let current = self
                .current_wallpaper
                .as_ref()
                .is_some_and(|current| same_file(current, path));
            let parent = path
                .parent()
                .and_then(Path::file_name)
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let subtitle = if current {
                "Current wallpaper".to_owned()
            } else if parent.is_empty() {
                String::new()
            } else {
                parent
            };
            let mut row = LauncherResult::row_kind(
                LauncherResultKind::Wallpaper,
                name,
                subtitle,
                Some("wallpaper"),
                LauncherAction::Wallpaper(path.clone()),
            );
            if current {
                row.trailing = Some("check".to_owned());
            }
            rows.push(row);
        }
        rows
    }

    pub(super) fn theme_results(&self, q_lower: &str) -> Vec<LauncherResult> {
        self.themes
            .iter()
            .filter(|theme| {
                q_lower.is_empty()
                    || theme.name.to_lowercase().contains(q_lower)
                    || theme.id.to_lowercase().contains(q_lower)
            })
            .map(|theme| {
                let mut row = LauncherResult::row_kind(
                    LauncherResultKind::Theme,
                    &theme.name,
                    &theme.description,
                    Some("palette"),
                    LauncherAction::Theme(theme.id.clone()),
                );
                if theme.id == self.current_theme {
                    row.trailing = Some("check".to_owned());
                }
                row
            })
            .collect()
    }

    pub(super) fn power_row(&self, power: PowerAction) -> LauncherResult {
        let armed = self.armed_power == Some(power) && power.risky();
        let subtitle = if self.armed_power == Some(power) {
            power.confirm_label().map_or_else(
                || power.description().to_owned(),
                |confirm| format!("Press Return again to {confirm}"),
            )
        } else {
            power.description().to_owned()
        };
        LauncherResult::row_kind(
            LauncherResultKind::Power,
            power.label(),
            subtitle,
            Some(power.icon()),
            LauncherAction::Power(power),
        )
        .with_hint(if armed { "Confirm" } else { "Run" })
    }

    pub(super) fn power_results(&self, q_lower: &str) -> Vec<LauncherResult> {
        let mut scored: Vec<(i32, usize, PowerAction)> = PowerAction::ALL
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(order, power)| {
                if q_lower.is_empty() {
                    return Some((0, order, power));
                }
                let score = command_score(
                    power.label(),
                    power.description(),
                    power.keywords(),
                    q_lower,
                );
                if score >= 0 {
                    Some((score, order, power))
                } else if q_lower.chars().count() == 1
                    && power.label().to_lowercase().contains(q_lower)
                {
                    Some((10, order, power))
                } else {
                    None
                }
            })
            .collect();
        scored.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
        scored
            .into_iter()
            .map(|(_, _, power)| self.power_row(power))
            .collect()
    }

    pub(super) fn url_row(&self, q: &str) -> LauncherResult {
        let trimmed = q.trim();
        let url = normalise_url(trimmed);
        LauncherResult::row_kind(
            LauncherResultKind::Web,
            format!("Open {trimmed}"),
            "In your browser",
            Some("open_in_new"),
            LauncherAction::Web(url),
        )
        .with_hint("Browser")
    }

    pub(super) fn web_row(&self, q: &str) -> LauncherResult {
        self.web_row_with_mode(q, false)
    }

    pub(super) fn web_row_with_mode(&self, q: &str, search_only: bool) -> LauncherResult {
        let trimmed = q.trim();
        if looks_url(trimmed) && !search_only {
            return self.url_row(trimmed);
        }
        let engine = self.options.search_engine;
        let url = engine.query_url(trimmed);
        LauncherResult::row_kind(
            LauncherResultKind::Web,
            format!("Search {} for “{trimmed}”", engine.name()),
            "Opens in your browser",
            Some("travel_explore"),
            LauncherAction::Web(url),
        )
        .with_hint("Browser")
    }

    pub(super) fn web_results(&self, q_raw: &str) -> Vec<LauncherResult> {
        let trimmed = q_raw.trim();
        if trimmed.is_empty() {
            return vec![LauncherResult::header(&format!(
                "Type what to search {} for",
                self.options.search_engine.name()
            ))];
        }
        vec![self.web_row(trimmed)]
    }

    pub(super) fn run_results(&self, q_raw: &str) -> Vec<LauncherResult> {
        let line = q_raw.trim();
        if line.is_empty() {
            return vec![LauncherResult::header("Type a command line to run")];
        }
        vec![
            LauncherResult::row_kind(
                LauncherResultKind::Run,
                format!("Run  {line}"),
                "In the background",
                Some("play_arrow"),
                LauncherAction::Run {
                    command: line.to_owned(),
                    terminal: false,
                },
            )
            .with_hint("Run"),
            LauncherResult::row_kind(
                LauncherResultKind::RunTerminal,
                "Run in a terminal",
                "Keeps the window open to read the output",
                Some("terminal_2"),
                LauncherAction::Run {
                    command: line.to_owned(),
                    terminal: true,
                },
            )
            .with_hint("Terminal"),
        ]
    }

    pub(super) fn emoji_results(&self, q_lower: &str) -> Vec<LauncherResult> {
        if !self.emoji_loaded || self.emoji.is_empty() {
            return Vec::new();
        }
        let q_trim = q_lower.trim().trim_matches(':').trim();
        let q_slug = q_trim.replace(' ', "_");
        let words: Vec<&str> = q_trim
            .split_whitespace()
            .filter(|word| !word.is_empty())
            .collect();
        let mut ranked: Vec<((u8, usize, usize), &EmojiEntry)> = self
            .emoji
            .iter()
            .filter_map(|entry| {
                if words.is_empty() {
                    return Some(((0, 0, entry.name.len()), entry));
                }
                let name = entry.name.to_lowercase();
                let kw = entry.keywords.to_lowercase();
                let mut kw_tokens = kw.split_whitespace();
                let first_sc = kw_tokens.next().unwrap_or("");
                let score = if first_sc == q_trim || first_sc == q_slug {
                    (1, first_sc.len(), name.len())
                } else if kw.split_whitespace().any(|t| t == q_trim || t == q_slug) {
                    (2, name.len(), 0)
                } else if first_sc.starts_with(q_trim) || first_sc.starts_with(&q_slug) {
                    (3, first_sc.len(), name.len())
                } else if name.starts_with(q_trim) {
                    (4, name.len(), 0)
                } else {
                    let hay = format!("{name} {kw}");
                    if words.iter().all(|word| hay.contains(word)) {
                        (5, name.len(), 0)
                    } else {
                        return None;
                    }
                };
                Some((score, entry))
            })
            .collect();
        ranked.sort_by_key(|(score, _)| *score);
        ranked
            .into_iter()
            .take(MAX_EMOJI_ROWS)
            .map(|(_, entry)| {
                let sc = entry
                    .keywords
                    .split_whitespace()
                    .next()
                    .filter(|s| !s.is_empty())
                    .map(|s| format!(":{s}:"))
                    .unwrap_or_default();
                let mut row = LauncherResult {
                    title: entry.name.clone(),
                    subtitle: sc,
                    glyph: None,
                    emoji: Some(entry.glyph.clone()),
                    trailing: None,
                    header: false,
                    selectable: true,
                    app_entry: None,
                    action: Some(LauncherAction::Emoji(entry.glyph.clone())),
                    kind: LauncherResultKind::Emoji,
                    settings_page: None,
                    settings_key: None,
                    window_id: None,
                    copy_text: Some(entry.glyph.clone()),
                };
                row.trailing = hint_trailing("Copy");
                row
            })
            .collect()
    }
}
