// SPDX-License-Identifier: LicenseRef-Unknown
//! Unit tests for launcher modes, scoring, results and preferences.

use std::time::{SystemTime, UNIX_EPOCH};

use super::*;

fn entry(id: &str, name: &str, comment: &str) -> DesktopEntry {
    DesktopEntry {
        id: id.to_owned(),
        name: name.to_owned(),
        comment: comment.to_owned(),
        icon: String::new(),
        exec: vec![name.to_owned()],
        terminal: false,
        path: PathBuf::from(format!("/tmp/{id}")),
        try_exec: None,
        categories: Vec::new(),
        keywords: Vec::new(),
    }
}

fn index() -> AppIndex {
    AppIndex::from_entries(vec![
        entry("a.desktop", "Files", "Browse your files"),
        entry("b.desktop", "Firefox", "Web browser"),
        entry("c.desktop", "Terminal", "Run commands"),
    ])
}

fn actions(launcher: &Launcher) -> Vec<LauncherAction> {
    launcher
        .results
        .iter()
        .filter_map(|result| result.selectable.then(|| result.action.clone()).flatten())
        .collect()
}

#[test]
fn prefix_mode_table_matches_lucid() {
    assert_eq!(LauncherMode::for_query(""), LauncherMode::Apps);
    assert_eq!(
        LauncherMode::for_query(">wallpaper"),
        LauncherMode::Wallpapers
    );
    assert_eq!(LauncherMode::for_query(">live"), LauncherMode::Wallpapers);
    assert_eq!(LauncherMode::for_query(">theme nord"), LauncherMode::Themes);
    assert_eq!(
        LauncherMode::for_query(">clip thing"),
        LauncherMode::Clipboard
    );
    assert_eq!(LauncherMode::for_query(">power"), LauncherMode::Power);
    assert_eq!(LauncherMode::for_query(">"), LauncherMode::Commands);
    assert_eq!(LauncherMode::for_query("? rust"), LauncherMode::Web);
    assert_eq!(LauncherMode::for_query("$ ls"), LauncherMode::Run);
    assert_eq!(LauncherMode::for_query(":smile"), LauncherMode::Emoji);
    assert_eq!(query_for(">theme nord"), "nord");
    assert_eq!(query_for(">live foo"), "foo");
    assert_eq!(query_for("?  rust"), "rust");
    assert_eq!(query_for("plain"), "plain");
}

#[test]
fn typing_filters_and_resets_selection() {
    let mut launcher = Launcher::new();
    launcher.apply_index(index());
    assert_eq!(launcher.result_count(), 3);
    assert!(launcher.results.iter().any(|row| row.header));
    launcher.move_selection(2);
    launcher.insert_text("fi");
    assert_eq!(launcher.selected, 0);
    let app_actions = |launcher: &Launcher| {
        actions(launcher)
            .into_iter()
            .filter(|action| matches!(action, LauncherAction::App(_)))
            .count()
    };
    assert_eq!(app_actions(&launcher), 2);
    launcher.insert_text("re");
    let app_rows: Vec<_> = launcher
        .results
        .iter()
        .filter(|row| row.selectable && matches!(row.action, Some(LauncherAction::App(_))))
        .collect();
    assert_eq!(app_rows.len(), 1);
    assert_eq!(app_rows[0].title, "Firefox");
}

#[test]
fn backspace_handles_unicode_scalars() {
    let mut launcher = Launcher::new();
    launcher.apply_index(index());
    launcher.insert_text("dés");
    assert_eq!(launcher.query.chars().count(), 3);
    launcher.backspace();
    assert_eq!(launcher.query, "dé");
    launcher.backspace();
    assert_eq!(launcher.query, "d");
}

#[test]
fn control_text_and_length_are_bounded() {
    let mut launcher = Launcher::new();
    launcher.apply_index(index());
    launcher.insert_text("a\nb\tc\u{7f}");
    assert_eq!(launcher.query, "abc");
    launcher.insert_text(&"x".repeat(MAX_QUERY_CHARS + 50));
    assert_eq!(launcher.query.chars().count(), MAX_QUERY_CHARS);
}

#[test]
fn selection_wraps_skips_headers_and_scrolls_through_large_result_sets() {
    let entries = (0..20)
        .map(|n| entry(&format!("{n}.desktop"), &format!("App {n:02}"), ""))
        .collect();
    let mut launcher = Launcher::new();
    launcher.apply_index(AppIndex::from_entries(entries));
    assert!(launcher.results[launcher.selected].selectable);
    assert_eq!(launcher.row_indices().len(), VISIBLE_ROWS);
    launcher.move_selection(-1);
    let selected = launcher.results[launcher.selected].title.clone();
    assert_eq!(launcher.row_indices().len(), VISIBLE_ROWS);
    assert!(launcher.row_indices().contains(&launcher.selected));
    assert!(!launcher.results[launcher.selected].header);
    assert_eq!(launcher.results[launcher.selected].title, selected);
    launcher.move_selection(1);
    assert!(launcher.row_indices().contains(&launcher.selected));
}

#[test]
fn short_launcher_window_keeps_selected_row_visible() {
    let entries = (0..10)
        .map(|n| entry(&format!("{n}.desktop"), &format!("App {n:02}"), ""))
        .collect();
    let mut launcher = Launcher::new();
    launcher.apply_index(AppIndex::from_entries(entries));
    launcher.move_selection(8);
    for capacity in 1..=VISIBLE_ROWS {
        let rows = launcher.row_indices_for(capacity);
        assert_eq!(rows.len(), capacity);
        assert!(rows.contains(&launcher.selected));
    }
    assert!(launcher.row_indices_for(0).is_empty());
}

#[test]
fn loading_error_and_cached_refresh_states_are_honest() {
    let mut launcher = Launcher::new();
    launcher.begin_refresh();
    assert!(launcher.loading);
    launcher.apply_error("discovery failed".to_owned());
    assert!(!launcher.loading);
    assert_eq!(launcher.error.as_deref(), Some("discovery failed"));
    launcher.apply_index(index());
    assert!(launcher.error.is_none());
    launcher.begin_refresh();
    launcher.apply_error("temporary".to_owned());
    assert!(launcher.error.is_none());
    assert_eq!(launcher.result_count(), 3);
}

#[test]
fn launch_argv_resolves_selected_entry() {
    let mut launcher = Launcher::new();
    launcher.apply_index(index());
    launcher.insert_text("firefox");
    assert_eq!(launcher.selected_action(), Some(LauncherAction::App(1)));
    assert_eq!(
        launcher.launch_argv_for(1).unwrap(),
        vec!["Firefox".to_owned()]
    );
    launcher.insert_text("zzzz");
    assert!(matches!(
        launcher.selected_action(),
        Some(LauncherAction::Web(_))
    ));
}

#[test]
fn recent_frequent_and_all_apps_group_when_empty() {
    let entries = AppIndex::from_entries(vec![
        entry("a.desktop", "Alpha", ""),
        entry("b.desktop", "Beta", ""),
        entry("c.desktop", "Gamma", ""),
        entry("d.desktop", "Delta", ""),
    ]);
    let mut usage = LauncherUsage::default();
    usage.counts.insert("b.desktop".to_owned(), 7);
    usage.counts.insert("c.desktop".to_owned(), 3);
    usage.counts.insert("d.desktop".to_owned(), 2);
    usage.recent = vec!["a.desktop".to_owned(), "b.desktop".to_owned()];
    let mut launcher = Launcher::with_usage(usage);
    launcher.apply_index(entries);
    let titles: Vec<_> = launcher
        .results
        .iter()
        .map(|row| row.title.as_str())
        .collect();
    let recent_at = titles.iter().position(|title| *title == "Recent").unwrap();
    let frequent_at = titles
        .iter()
        .position(|title| *title == "Frequent")
        .unwrap();
    let all_at = titles
        .iter()
        .position(|title| *title == "All apps")
        .unwrap();
    assert!(recent_at < frequent_at && frequent_at < all_at);
    let recent_titles: Vec<_> = launcher.results[recent_at + 1..frequent_at]
        .iter()
        .map(|row| row.title.as_str())
        .collect();
    assert_eq!(recent_titles, vec!["Alpha", "Beta"]);
    let frequent_titles: Vec<_> = launcher.results[frequent_at + 1..all_at]
        .iter()
        .map(|row| row.title.as_str())
        .collect();
    assert_eq!(frequent_titles, vec!["Gamma", "Delta"]);
    let all_titles: Vec<_> = launcher.results[all_at + 1..]
        .iter()
        .map(|row| row.title.as_str())
        .collect();
    assert_eq!(all_titles, vec!["Alpha", "Beta", "Delta", "Gamma"]);
}

#[test]
fn match_score_and_usage_break_ties() {
    let mut code = entry("code.desktop", "Visual Studio Code", "Editor");
    code.keywords = vec!["ide".to_owned()];
    assert_eq!(match_score(&code, "visual"), 100);
    assert_eq!(match_score(&code, "studio"), 90);
    assert_eq!(match_score(&code, "code"), 90);
    assert_eq!(match_score(&code, "sual"), 80);
    assert_eq!(match_score(&code, "ide"), 50);
    assert_eq!(match_score(&code, "vsc"), 70);
    assert_eq!(match_score(&code, "vscde"), 20);
    assert_eq!(match_score(&code, "zzz"), -1);

    let entries = || {
        AppIndex::from_entries(vec![
            entry("1.desktop", "Files", "Files"),
            entry("2.desktop", "Files Pro", "Archives"),
        ])
    };
    let mut launcher = Launcher::new();
    launcher.apply_index(entries());
    launcher.insert_text("file");
    assert_eq!(launcher.results[0].title, "Files");
    let mut usage = LauncherUsage::default();
    usage.counts.insert("2.desktop".to_owned(), 4);
    let mut launcher = Launcher::with_usage(usage);
    launcher.apply_index(entries());
    launcher.insert_text("file");
    assert_eq!(launcher.results[0].title, "Files Pro");
}

#[test]
fn tab_cycle_ctrl_digits_and_prefixes_switch_modes() {
    let mut launcher = Launcher::new();
    launcher.apply_index(index());
    launcher.cycle_mode(1);
    assert_eq!(launcher.mode(), LauncherMode::Commands);
    assert_eq!(launcher.query, ">");
    assert!(launcher
        .results
        .iter()
        .any(|row| row.title == "Choose Wallpaper"));
    launcher.cycle_mode(-1);
    assert_eq!(launcher.mode(), LauncherMode::Apps);
    assert_eq!(launcher.query, "");
    for (index, mode) in LauncherMode::TABS.iter().copied().enumerate() {
        let via_tab = LauncherMode::tab_at(index).unwrap();
        assert_eq!(via_tab, mode);
        launcher.set_mode(mode);
        assert_eq!(launcher.mode(), mode);
        assert_eq!(launcher.query, mode.prefix());
    }
    launcher.set_query(">theme nord");
    assert_eq!(launcher.mode(), LauncherMode::Themes);
    assert_eq!(launcher.filter_query(), "nord");
    assert_eq!(launcher.results.len(), 1);
    assert_eq!(launcher.results[0].title, "Nord");
    launcher.back_to_apps();
    assert_eq!(launcher.mode(), LauncherMode::Apps);
    assert_eq!(launcher.query, "");
}

#[test]
fn commands_wallpapers_themes_clipboard_and_power_are_real_rows() {
    let mut launcher = Launcher::new();
    launcher.apply_index(index());
    launcher.set_mode(LauncherMode::Wallpapers);
    launcher.set_wallpapers(vec![
        PathBuf::from("/tmp/Pictures/Wallpapers/forest.png"),
        PathBuf::from("/tmp/Pictures/Wallpapers/lake.jpg"),
    ]);
    launcher.set_environment(
        Some(PathBuf::from("/tmp/Pictures/Wallpapers/forest.png")),
        "nord".to_owned(),
    );
    assert_eq!(launcher.results.len(), 2);
    assert_eq!(launcher.results[0].trailing.as_deref(), Some("check"));
    launcher.insert_text("lake");
    assert_eq!(launcher.filter_query(), "lake");
    assert_eq!(launcher.results.len(), 1);
    assert_eq!(
        launcher.selected_action(),
        Some(LauncherAction::Wallpaper(PathBuf::from(
            "/tmp/Pictures/Wallpapers/lake.jpg"
        )))
    );

    launcher.set_mode(LauncherMode::Themes);
    assert!(launcher
        .results
        .iter()
        .any(|row| row.title == "Nord" && row.trailing.as_deref() == Some("check")));
    launcher.insert_text("nord");
    assert_eq!(
        launcher.selected_action(),
        Some(LauncherAction::Theme("nord".to_owned()))
    );

    launcher.set_mode(LauncherMode::Clipboard);
    assert_eq!(
        launcher.empty_label().as_deref(),
        Some("Loading clipboard history…")
    );
    launcher.set_clipboard(Ok(parse_cliphist_list(
        "12\t[[ binary data 4 KiB png 100x50 ]]\n13\thttps://example.com\n14\thello world",
    )));
    assert_eq!(launcher.results.len(), 3);
    assert_eq!(launcher.results[0].title, "Image");
    assert!(launcher.results[0].subtitle.contains("PNG"));
    assert_eq!(launcher.results[1].title, "https://example.com");
    assert_eq!(
        launcher.selected_action(),
        Some(LauncherAction::ClipboardCopy {
            id: "12".to_owned(),
            mime: Some("image/png".to_owned())
        })
    );
    assert_eq!(
        launcher.selected_clipboard_remove(),
        Some(LauncherAction::ClipboardRemove("12".to_owned()))
    );

    launcher.set_mode(LauncherMode::Power);
    assert_eq!(launcher.results.len(), 5);
    launcher.set_armed_power(Some(PowerAction::Reboot));
    let armed_subtitle = launcher
        .results
        .iter()
        .find(|row| row.title == "Restart")
        .unwrap()
        .subtitle
        .clone();
    assert!(armed_subtitle.contains("Press Return again"));
    launcher.set_armed_power(None);
    assert!(launcher
        .results
        .iter()
        .find(|row| row.title == "Restart")
        .unwrap()
        .subtitle
        .contains("Reboot"));
}

#[test]
fn web_run_and_emoji_modes_build_actions() {
    let mut launcher = Launcher::new();
    launcher.set_mode(LauncherMode::Web);
    launcher.insert_text("rust lang");
    assert_eq!(
        launcher.selected_action(),
        Some(LauncherAction::Web(
            "https://duckduckgo.com/?q=rust%20lang".to_owned()
        ))
    );
    launcher.set_mode(LauncherMode::Web);
    launcher.insert_text("example.com");
    assert_eq!(
        launcher.selected_action(),
        Some(LauncherAction::Web("https://example.com".to_owned()))
    );

    launcher.set_mode(LauncherMode::Run);
    launcher.insert_text("echo hi");
    assert_eq!(launcher.results.len(), 2);
    assert_eq!(
        launcher.results[0].action,
        Some(LauncherAction::Run {
            command: "echo hi".to_owned(),
            terminal: false
        })
    );
    assert_eq!(
        launcher.results[1].action,
        Some(LauncherAction::Run {
            command: "echo hi".to_owned(),
            terminal: true
        })
    );

    launcher.set_mode(LauncherMode::Emoji);
    assert!(!launcher.emoji_loaded);
    launcher.set_emoji(parse_emoji_json(
        r#"{"emoji":[{"e":"😀","n":"grinning face","k":"happy smile"},{"e":"😢","n":"crying face","k":"sad"}]}"#,
    ));
    launcher.insert_text("happy");
    assert_eq!(launcher.results.len(), 1);
    assert_eq!(
        launcher.selected_action(),
        Some(LauncherAction::Emoji("😀".to_owned()))
    );

    launcher.clear_query();
    launcher.set_mode(LauncherMode::Commands);
    launcher.insert_text("gif");
    let found = actions(&launcher);
    assert!(found.contains(&LauncherAction::OpenEmoji(Some("klipy".to_owned()))));
    assert!(found.contains(&LauncherAction::OpenEmoji(Some("tenor".to_owned()))));

    launcher.clear_query();
    launcher.set_mode(LauncherMode::Apps);
    launcher.apply_index(index());
    launcher.insert_text("klipy");
    assert!(actions(&launcher).contains(&LauncherAction::OpenEmoji(Some("klipy".to_owned()))));
}

#[test]
fn usage_round_trips_and_records_recent_launches() {
    let mut launcher = Launcher::new();
    launcher.apply_index(index());
    launcher.record_launch(1);
    launcher.record_launch(0);
    assert_eq!(launcher.usage.count_for(&index().entries[1]), 1);
    assert_eq!(launcher.usage.recent[0], "a.desktop");

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("bwliss-launcher-{}-{stamp}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("usage.json");
    launcher.usage.save_to(&path).unwrap();
    let loaded = LauncherUsage::load_from(&path).unwrap();
    assert_eq!(loaded.counts.get("b.desktop"), Some(&1));
    assert_eq!(loaded.recent[0], "a.desktop");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn url_and_percent_encoding_helpers_are_bounded() {
    assert!(looks_url("example.com"));
    assert!(looks_url("https://example.com/path?q=1"));
    assert!(looks_url("HTTP://Example.com/x"));
    assert!(looks_url("http://example.com?q=1"));
    assert!(looks_url("https://localhost:8080/x"));
    assert!(looks_url("127.0.0.1"));
    assert!(!looks_url("hello world"));
    assert!(!looks_url("nodot"));
    assert!(!looks_url("http://"));
    assert_eq!(normalise_url("example.com/x"), "https://example.com/x");
    assert_eq!(
        normalise_url("HTTPS://Example.com/A"),
        "https://Example.com/A"
    );
    assert_eq!(percent_encode("a b&c"), "a%20b%26c");
    assert_eq!(percent_encode("~!*'()/é"), "~!*'()%2F%C3%A9");
}

#[test]
fn calculator_evaluates_safely_and_builds_copy_row() {
    assert_eq!(evaluate_calculator("2+2").as_deref(), Some("4"));
    assert_eq!(evaluate_calculator("2 * (3 + 4.5)").as_deref(), Some("15"));
    assert_eq!(evaluate_calculator("2^3^2").as_deref(), Some("512"));
    assert_eq!(evaluate_calculator("10 % 3").as_deref(), Some("1"));
    assert_eq!(evaluate_calculator("-5 + 2").as_deref(), Some("-3"));
    assert_eq!(evaluate_calculator("sqrt(16)").as_deref(), Some("4"));
    assert_eq!(evaluate_calculator("0.1 + 0.2").as_deref(), Some("0.3"));
    assert_eq!(
        evaluate_calculator("1 / 3").as_deref(),
        Some("0.3333333333")
    );
    assert_eq!(evaluate_calculator("=2").as_deref(), Some("2"));
    assert_eq!(evaluate_calculator("=pi").as_deref(), Some("3.1415926536"));
    assert_eq!(
        evaluate_calculator("=1000000000000000").as_deref(),
        Some("1.000000e+15")
    );
    assert_eq!(evaluate_calculator("1/0"), None);
    assert_eq!(evaluate_calculator("2+"), None);
    assert_eq!(evaluate_calculator("pi"), None);
    assert_eq!(evaluate_calculator("2..3"), None);
    assert_eq!(evaluate_calculator("unknown(2)"), None);
    assert_eq!(evaluate_calculator("2^1024"), None);

    let mut launcher = Launcher::new();
    launcher.apply_index(index());
    launcher.insert_text("2+2");
    let calc = launcher
        .results
        .iter()
        .find(|row| row.kind == LauncherResultKind::Calc)
        .expect("calculator row missing");
    assert_eq!(calc.title, "4");
    assert_eq!(calc.subtitle, "2+2");
    assert_eq!(calc.glyph.as_deref(), Some(CALC_GLYPH));
    assert_eq!(calc.trailing.as_deref(), Some("hint:Copy"));
    assert_eq!(calc.action, Some(LauncherAction::CopyText("4".to_owned())));
    assert_eq!(
        launcher.selected_action(),
        Some(LauncherAction::CopyText("4".to_owned()))
    );
    assert_eq!(launcher.selected_copy_text().as_deref(), Some("4"));

    let mut options = launcher.options.clone();
    options.calculator = false;
    launcher.set_options(options);
    assert!(launcher
        .results
        .iter()
        .all(|row| row.kind != LauncherResultKind::Calc));
}

#[test]
fn hidden_apps_filter_results_and_round_trip_csv() {
    let entries = AppIndex::from_entries(vec![
        entry("a.desktop", "Files", "Browse files"),
        entry("b.desktop", "Firefox", "Web browser"),
        entry("c.desktop", "Terminal", "Commands"),
    ]);
    let mut usage = LauncherUsage::default();
    usage.counts.insert("a.desktop".to_owned(), 5);
    usage.counts.insert("b.desktop".to_owned(), 4);
    usage.counts.insert("c.desktop".to_owned(), 3);
    usage.recent = vec!["a.desktop".to_owned(), "b.desktop".to_owned()];
    let mut launcher = Launcher::with_usage(usage);
    launcher.apply_index(entries);
    launcher.set_hidden_apps_csv("a.desktop, B");
    assert_eq!(launcher.hidden_apps(), &["a".to_owned(), "b".to_owned()]);
    assert_eq!(launcher.hidden_apps_csv(), "a,b");
    assert!(launcher
        .results
        .iter()
        .all(|row| row.title != "Files" && row.title != "Firefox"));
    assert!(actions(&launcher)
        .iter()
        .all(|action| *action != LauncherAction::App(0) && *action != LauncherAction::App(1)));
    launcher.insert_text("fire");
    assert!(launcher
        .results
        .iter()
        .all(|row| row.kind != LauncherResultKind::App));
    launcher.set_query("");
    assert_eq!(launcher.hide_app(2).as_deref(), Some("c"));
    assert_eq!(launcher.hidden_apps_csv(), "a,b,c");
    assert!(launcher.unhide_app("b.desktop"));
    assert_eq!(launcher.hidden_apps_csv(), "a,c");
    assert!(!launcher.unhide_app("missing"));

    let mut prefs = Preferences::default();
    prefs.extra.insert(
        "launcherHiddenApps".to_owned(),
        Value::String("b,c".to_owned()),
    );
    prefs.extra.insert(
        "launcherSearchEngine".to_owned(),
        Value::String("google".to_owned()),
    );
    let mut look = LookConfig::default();
    look.launcher.calculator = false;
    let options = LauncherOptions::from_config(&look, &prefs);
    assert!(!options.calculator);
    assert_eq!(options.hidden_apps, vec!["b".to_owned(), "c".to_owned()]);
    assert_eq!(options.search_engine, SearchEngine::Google);
    let mut applied = Launcher::new();
    applied.apply_index(AppIndex::from_entries(vec![
        entry("b.desktop", "Firefox", "Web browser"),
        entry("c.desktop", "Terminal", "Commands"),
    ]));
    applied.apply_preferences(&look, &prefs);
    assert!(applied
        .results
        .iter()
        .all(|row| row.header || row.kind != LauncherResultKind::App));
}

#[test]
fn settings_search_routes_pages_and_controls() {
    let mut launcher = Launcher::new();
    launcher.apply_index(index());
    launcher.set_query("wifi");
    let network = launcher
        .results
        .iter()
        .find(|row| row.action == Some(LauncherAction::OpenSettingsPage("network".to_owned())))
        .expect("network settings row missing");
    assert_eq!(network.kind, LauncherResultKind::Setting);
    assert_eq!(network.settings_page.as_deref(), Some("network"));
    assert_eq!(network.trailing.as_deref(), Some("hint:Settings"));

    launcher.set_query("calculator");
    let launcher_page = launcher
        .results
        .iter()
        .find(|row| row.action == Some(LauncherAction::OpenSettingsPage("launcher".to_owned())))
        .expect("launcher settings row missing");
    assert!(launcher_page.settings_page.as_deref() == Some("launcher"));
    assert!(
        launcher_page.title == "Launcher" || launcher_page.title == "Calculator",
        "unexpected title {}",
        launcher_page.title
    );
    let result_index = launcher
        .results
        .iter()
        .position(|row| row.settings_page.as_deref() == Some("launcher"))
        .unwrap();
    assert_eq!(
        launcher.settings_page_for_result(result_index),
        Some("launcher")
    );

    launcher.set_mode(LauncherMode::Commands);
    launcher.insert_text("bluetooth");
    assert!(launcher
        .results
        .iter()
        .any(|row| row.action == Some(LauncherAction::OpenSettingsPage("bluetooth".to_owned()))));

    let mut options = launcher.options.clone();
    options.settings_results = false;
    launcher.set_options(options);
    assert!(launcher
        .results
        .iter()
        .all(|row| row.kind != LauncherResultKind::Setting));
}

#[test]
fn web_ordering_address_first_and_search_engine_choices() {
    let mut launcher = Launcher::new();
    launcher.apply_index(index());
    launcher.set_query("example.com");
    assert_eq!(launcher.results[0].kind, LauncherResultKind::Web);
    assert_eq!(
        launcher.results[0].action,
        Some(LauncherAction::Web("https://example.com".to_owned()))
    );
    assert_eq!(launcher.results[0].title, "Open example.com");
    let web_header = launcher
        .results
        .iter()
        .position(|row| row.header && row.title == "Web")
        .expect("web header missing");
    assert_eq!(
        launcher.results[web_header + 1].kind,
        LauncherResultKind::Web
    );
    assert_eq!(
        launcher.results[web_header + 1].action,
        Some(LauncherAction::Web(
            "https://duckduckgo.com/?q=example.com".to_owned()
        ))
    );
    assert!(launcher.results[web_header + 1]
        .title
        .starts_with("Search DuckDuckGo for"));

    let mut options = launcher.options.clone();
    options.address_first = false;
    options.web_row = false;
    launcher.set_options(options);
    assert!(launcher
        .results
        .iter()
        .all(|row| row.kind != LauncherResultKind::Web));

    let mut options = launcher.options.clone();
    options.address_first = true;
    options.web_row = true;
    options.search_engine = SearchEngine::Google;
    launcher.set_options(options);
    launcher.set_query("rust lang");
    let web = launcher
        .results
        .iter()
        .find(|row| row.kind == LauncherResultKind::Web && row.action.is_some())
        .expect("web search row missing");
    assert_eq!(
        web.action,
        Some(LauncherAction::Web(
            "https://www.google.com/search?q=rust%20lang".to_owned()
        ))
    );
    assert_eq!(web.title, "Search Google for “rust lang”");
    assert_eq!(web.trailing.as_deref(), Some("hint:Browser"));

    launcher.set_mode(LauncherMode::Web);
    assert!(launcher
        .results
        .iter()
        .any(|row| row.header && row.title == "Type what to search Google for"));
}

#[test]
fn frequent_first_toggle_keeps_all_apps_and_deterministic_ties() {
    let entries = AppIndex::from_entries(vec![
        entry("a.desktop", "Alpha", ""),
        entry("b.desktop", "Beta", ""),
        entry("c.desktop", "Gamma", ""),
        entry("d.desktop", "Delta", ""),
    ]);
    let mut usage = LauncherUsage::default();
    usage.counts.insert("b.desktop".to_owned(), 4);
    usage.counts.insert("c.desktop".to_owned(), 4);
    usage.counts.insert("d.desktop".to_owned(), 1);
    usage.recent = vec!["a.desktop".to_owned()];
    let mut launcher = Launcher::with_usage(usage);
    launcher.apply_index(entries);
    let titles: Vec<&str> = launcher
        .results
        .iter()
        .map(|row| row.title.as_str())
        .collect();
    let frequent_at = titles
        .iter()
        .position(|title| *title == "Frequent")
        .unwrap();
    let all_at = titles
        .iter()
        .position(|title| *title == "All apps")
        .unwrap();
    let frequent: Vec<&str> = launcher.results[frequent_at + 1..all_at]
        .iter()
        .map(|row| row.title.as_str())
        .collect();
    assert_eq!(frequent, vec!["Beta", "Gamma", "Delta"]);
    let all: Vec<&str> = launcher.results[all_at + 1..]
        .iter()
        .map(|row| row.title.as_str())
        .collect();
    assert_eq!(all, vec!["Alpha", "Beta", "Delta", "Gamma"]);

    let mut options = launcher.options.clone();
    options.frequent_first = false;
    launcher.set_options(options);
    assert!(launcher
        .results
        .iter()
        .all(|row| !(row.header && row.title == "Frequent")));
    assert!(launcher
        .results
        .iter()
        .any(|row| row.header && row.title == "All apps"));
}

#[test]
fn desktop_actions_parse_and_appear_nested_and_standalone() {
    let host = entry("zen.desktop", "Zen Browser", "Web browser");
    let source = concat!(
        "[Desktop Entry]\n",
        "Type=Application\n",
        "Name=Zen Browser\n",
        "Exec=zen %u\n",
        "Actions=new-private;new-window;\n",
        "\n",
        "[Desktop Action new-private]\n",
        "Name=New Private Window\n",
        "Exec=zen --private-window %u\n",
        "\n",
        "[Desktop Action new-window]\n",
        "Name=New Window\n",
        "Exec=zen --new-window --class \"%c\"\n",
        "Terminal=false\n",
    );
    let parsed = parse_desktop_actions(source, &host);
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].id, "new-private");
    assert_eq!(parsed[0].name, "New Private Window");
    assert_eq!(parsed[0].command, "zen --private-window");
    assert!(!parsed[0].terminal);
    assert_eq!(parsed[1].command, "zen --new-window --class 'Zen Browser'");
    assert_eq!(
        parse_desktop_actions("[Desktop Entry]\nName=X\n", &host).len(),
        0
    );

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "bwliss-launcher-actions-{}-{stamp}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("zen.desktop");
    fs::write(&path, source).unwrap();
    let mut fixture = entry("zen.desktop", "Zen Browser", "Web browser");
    fixture.path = path;
    let mut launcher = Launcher::new();
    launcher.apply_index(AppIndex::from_entries(vec![fixture]));
    assert_eq!(launcher.actions_for_entry(0).len(), 2);

    launcher.insert_text("zen");
    let app_pos = launcher
        .results
        .iter()
        .position(|row| row.kind == LauncherResultKind::App)
        .expect("app row missing");
    assert_eq!(launcher.results[app_pos].title, "Zen Browser");
    assert_eq!(
        launcher.results[app_pos + 1].kind,
        LauncherResultKind::Action
    );
    assert_eq!(launcher.results[app_pos + 1].title, "New Private Window");
    assert!(launcher.results[app_pos + 1].subtitle.is_empty());
    assert!(matches!(
        launcher.results[app_pos + 1].action,
        Some(LauncherAction::AppAction { entry_index: 0, .. })
    ));

    launcher.set_query("");
    launcher.insert_text("new private");
    let standalone = launcher
        .results
        .iter()
        .find(|row| row.kind == LauncherResultKind::Action)
        .expect("standalone action row missing");
    assert_eq!(standalone.title, "New Private Window");
    assert_eq!(standalone.subtitle, "Zen Browser");
    assert_eq!(
        standalone.action,
        Some(LauncherAction::AppAction {
            entry_index: 0,
            action_id: "new-private".to_owned(),
            action_name: "New Private Window".to_owned(),
            command: "zen --private-window".to_owned(),
            terminal: false,
        })
    );
    // Hidden apps also drop their desktop actions from search.
    launcher.set_hidden_apps_csv("zen");
    launcher.set_query("");
    launcher.insert_text("zen");
    assert!(launcher
        .results
        .iter()
        .all(|row| row.kind != LauncherResultKind::Action && row.kind != LauncherResultKind::App));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn window_search_ranks_open_windows_and_windows_mode_filters() {
    let mut launcher = Launcher::new();
    let mut firefox = entry("firefox.desktop", "Firefox", "Web browser");
    firefox.path = PathBuf::from("/nonexistent/firefox.desktop");
    launcher.apply_index(AppIndex::from_entries(vec![firefox]));
    let mut focused = LauncherWindow::new("10", "Docs - Firefox", "firefox");
    focused.focused = true;
    focused.focus_order = 0;
    let mut unfocused = LauncherWindow::new("11", "Firefox Private", "firefox");
    unfocused.focus_order = 1;
    let mut terminal = LauncherWindow::new("12", "Terminal", "kitty");
    terminal.workspace = "Workspace 2".to_owned();
    terminal.focus_order = 2;
    launcher.set_windows(vec![focused, unfocused, terminal]);

    launcher.set_query("firefox");
    let first = &launcher.results[0];
    assert_eq!(first.kind, LauncherResultKind::Window);
    assert_eq!(
        first.action,
        Some(LauncherAction::FocusWindow("11".to_owned()))
    );
    assert_eq!(first.title, "Firefox Private");
    assert_eq!(first.subtitle, "firefox");
    assert_eq!(first.trailing.as_deref(), Some("hint:Switch"));
    assert!(launcher
        .results
        .iter()
        .any(|row| row.kind == LauncherResultKind::App));

    assert_eq!(LauncherMode::for_query(">windows"), LauncherMode::Windows);
    assert_eq!(query_for(">windows fire"), "fire");
    launcher.set_query(">windows");
    assert_eq!(launcher.mode(), LauncherMode::Windows);
    assert_eq!(launcher.results.len(), 3);
    launcher.insert_text("fire");
    assert!(launcher
        .results
        .iter()
        .all(|row| row.title.contains("Firefox")));
    launcher.set_query(">windows terminal");
    assert_eq!(launcher.results.len(), 1);
    assert_eq!(launcher.results[0].title, "Terminal");
    assert_eq!(launcher.results[0].subtitle, "kitty · Workspace 2");
    assert_eq!(
        launcher.selected_action(),
        Some(LauncherAction::FocusWindow("12".to_owned()))
    );
    launcher.set_query(">windows missing");
    assert!(launcher.results.is_empty());
    assert_eq!(launcher.empty_label().as_deref(), Some("No windows match"));

    let mut hidden_options = launcher.options.clone();
    hidden_options.hidden_apps = vec!["firefox".to_owned()];
    let mut hidden = Launcher::new();
    hidden.options = hidden_options;
    let mut firefox = entry("firefox.desktop", "Firefox", "Web browser");
    firefox.path = PathBuf::from("/nonexistent/firefox.desktop");
    hidden.apply_index(AppIndex::from_entries(vec![firefox]));
    hidden.set_windows(vec![LauncherWindow::new("20", "Secret", "firefox")]);
    hidden.set_query("firefox");
    // Hidden apps still match through their open windows.
    assert_eq!(
        hidden.selected_action(),
        Some(LauncherAction::FocusWindow("20".to_owned()))
    );
}

#[test]
fn power_search_covers_keywords_in_apps_and_power_mode() {
    let mut launcher = Launcher::new();
    launcher.apply_index(index());
    launcher.insert_text("sleep");
    assert!(actions(&launcher).contains(&LauncherAction::Power(PowerAction::Suspend)));
    launcher.set_query("");
    launcher.insert_text("power off");
    assert!(actions(&launcher).contains(&LauncherAction::Power(PowerAction::Shutdown)));
    launcher.set_query("");
    launcher.insert_text("lock");
    assert!(actions(&launcher).contains(&LauncherAction::Power(PowerAction::Lock)));

    launcher.set_mode(LauncherMode::Power);
    launcher.insert_text("restart");
    assert_eq!(
        launcher.results.first().and_then(|row| row.action.clone()),
        Some(LauncherAction::Power(PowerAction::Reboot))
    );
    launcher.set_query(">power");
    launcher.insert_text("sleep");
    assert_eq!(
        launcher.selected_action(),
        Some(LauncherAction::Power(PowerAction::Suspend))
    );
    launcher.set_query(">power");
    launcher.insert_text("zzzz");
    assert!(launcher.results.is_empty());
    assert_eq!(
        launcher.empty_label().as_deref(),
        Some("No power actions found")
    );

    let mut options = launcher.options.clone();
    options.power_search = false;
    launcher.set_options(options);
    launcher.set_query("");
    launcher.insert_text("shutdown");
    assert!(!actions(&launcher).contains(&LauncherAction::Power(PowerAction::Shutdown)));
}

#[test]
fn mixed_height_scroll_window_keeps_selection_visible() {
    let heights = [26.0, 67.0, 38.0, 50.0, 50.0, 38.0, 50.0, 26.0, 38.0];
    let indices: Vec<usize> = (0..heights.len()).collect();
    let window = launcher_scroll_window(&heights, &indices, 2.0, 8.0, 140.0, Some(6), 0.0, 0);
    assert!(window.offset > 0.0);
    assert!(window.indices.contains(&6));
    assert!(window.indices.contains(&5));
    let selected_top = window.row_tops[6] - window.offset;
    assert!(selected_top >= -0.001);
    assert!(selected_top + heights[6] <= 140.0 + 0.001);
    for index in &window.indices {
        let top = window.row_tops[*index] - window.offset;
        assert!(top >= -0.001, "row {index} clipped at top: {top}");
        assert!(
            top + heights[*index] <= 140.0 + 0.001,
            "row {index} clipped at bottom"
        );
    }
    let bars = window.scrollbar.expect("scrollbar missing");
    assert!(bars.offset > 0.0);
    assert!(bars.thumb_y >= 0.0);
    assert!(bars.thumb_y + bars.thumb_h <= bars.track_h + 0.001);
    assert!(window.max_offset > 0.0);

    let first = launcher_scroll_window(&heights, &indices, 2.0, 8.0, 140.0, Some(0), 500.0, 0);
    assert_eq!(first.offset, 0.0);
    assert_eq!(first.indices.first(), Some(&0));

    let last = launcher_scroll_window(&heights, &indices, 2.0, 8.0, 140.0, Some(8), 0.0, 0);
    assert!(last.offset > 0.0);
    assert_eq!(last.indices.last(), Some(&8));
    let last_bottom = last.row_tops[8] + heights[8] - last.offset;
    assert!((last_bottom - 140.0).abs() < 0.01);

    let mut launcher = Launcher::new();
    let mut options = launcher.options.clone();
    options.app_descriptions = true;
    launcher.options = options;
    let entries = AppIndex::from_entries(vec![
        entry("a.desktop", "Alpha", "First application"),
        entry("b.desktop", "Beta", "Second application"),
        entry("c.desktop", "Gamma", "Third application"),
        entry("d.desktop", "Delta", "Fourth application"),
    ]);
    launcher.apply_index(entries);
    let metrics = LauncherRowMetrics::default();
    let window = launcher.visible_window(&metrics, 110.0, 0);
    let selected = launcher.selected_result_index().unwrap();
    assert!(window.indices.contains(&selected));
    assert!(window.row_heights[selected] <= metrics.row_two + 0.001);
    let ensured = launcher.ensure_selected_visible(&metrics, 110.0);
    assert_eq!(launcher.scroll_offset, ensured.offset);
    launcher.move_selection(3);
    let moved = launcher.visible_window(&metrics, 110.0, 0);
    let moved_selected = launcher.selected_result_index().unwrap();
    assert!(moved.indices.contains(&moved_selected));
    let top = moved.row_tops[moved_selected] - moved.offset;
    assert!(top >= -0.001);
    assert!(top + moved.row_heights[moved_selected] <= 110.0 + 0.001);
    // Mixed heights exist because headers are shorter than two-line rows.
    assert!(moved
        .row_heights
        .iter()
        .any(|h| (*h - metrics.row_header).abs() < 0.01));
    assert!(moved
        .row_heights
        .iter()
        .any(|h| (*h - metrics.row_two).abs() < 0.01));
}

#[test]
fn kit_window_mapping_preserves_id_title_app_workspace_and_focus() {
    let client = KitClient {
        id: 42,
        app_id: Some("kitty".to_owned()),
        title: Some("Terminal".to_owned()),
        pid: None,
        minimized: false,
        focused: true,
        floating: false,
        fullscreen: false,
        monitor: Some("DP-1".to_owned()),
        tags: vec![3],
        x: 0,
        y: 0,
        width: 800,
        height: 600,
        z_order: None,
    };
    let mapped = LauncherWindow::from_kit_client(&client, 4);
    assert_eq!(mapped.id, "42");
    assert_eq!(mapped.title, "Terminal");
    assert_eq!(mapped.app, "kitty");
    assert_eq!(mapped.workspace, "Workspace 3");
    assert!(mapped.focused);
    assert_eq!(mapped.focus_order, 4);
    assert_eq!(mapped.display_subtitle(), "kitty · Workspace 3");

    let mut launcher = Launcher::new();
    launcher.set_kit_windows(&[client]);
    launcher.set_mode(LauncherMode::Windows);
    assert_eq!(
        launcher.selected_action(),
        Some(LauncherAction::FocusWindow("42".to_owned()))
    );
}

#[test]
fn wallpaper_picker_config_parses_extra_prefs() {
    let mut prefs = Preferences::default();
    prefs.extra.insert(
        "wallpaperPickerStyle".to_owned(),
        Value::String("bento".to_owned()),
    );
    prefs.extra.insert(
        "wallpaperPickerKeys".to_owned(),
        Value::String("updown".to_owned()),
    );
    prefs
        .extra
        .insert("wallpaperTilesRows".to_owned(), Value::Number(4.into()));
    prefs
        .extra
        .insert("wallpaperBentoPrev".to_owned(), Value::Bool(false));
    let config = WallpaperPickerConfig::from_preferences(&prefs);
    assert_eq!(config.style, "bento");
    assert!(config.keys_updown());
    assert_eq!(config.tiles_rows_clamped(), 4);
    assert!(!config.bento_prev);
    assert_eq!(config.bento_hero_share(), 0.34);

    // Unknown values fall back to Lucid's defaults.
    let mut bogus = Preferences::default();
    bogus.extra.insert(
        "wallpaperPickerStyle".to_owned(),
        Value::String("carousel".to_owned()),
    );
    let config = WallpaperPickerConfig::from_preferences(&bogus);
    assert_eq!(config.style, "strip");

    // Applying the preferences reaches the launcher options live.
    let mut launcher = Launcher::new();
    launcher.apply_preferences(&LookConfig::default(), &prefs);
    assert_eq!(launcher.options.wallpaper_picker.style, "bento");
}

#[test]
fn wallpaper_picker_steps_clamp_and_tiles_stay_in_column() {
    let mut launcher = Launcher::new();
    launcher.set_wallpapers(
        (0..6)
            .map(|index| PathBuf::from(format!("/tmp/wall{index}.png")))
            .collect(),
    );
    launcher.set_mode(LauncherMode::Wallpapers);
    assert_eq!(launcher.selectable_indices().len(), 6);
    // No wrap at the ends.
    assert!(!launcher.step_selection_clamped(-1));
    assert!(launcher.step_selection_clamped(1));
    for _ in 0..10 {
        launcher.step_selection_clamped(1);
    }
    assert_eq!(
        launcher.selected_action(),
        Some(LauncherAction::Wallpaper(PathBuf::from("/tmp/wall5.png")))
    );
    assert!(!launcher.step_selection_clamped(1));

    // Tiles grid (2 rows): vertical steps stay in the column.
    launcher.options.wallpaper_picker.style = "tiles".to_owned();
    launcher.options.wallpaper_picker.tiles_rows = 2;
    assert!(launcher.select_result_index(5));
    assert!(!launcher.step_selection_vertical(1)); // row 1 -> would leave column
    assert!(launcher.select_result_index(4));
    assert!(launcher.step_selection_vertical(1));
    assert_eq!(
        launcher.selected_action(),
        Some(LauncherAction::Wallpaper(PathBuf::from("/tmp/wall5.png")))
    );
}

#[test]
fn query_edit_preserves_caret_and_shared_editing_operations() {
    use glint::text_input::TextInputKey;
    let mut launcher = Launcher::new();
    launcher.insert_text("firefox");
    assert_eq!(launcher.query_edit().cursor(), launcher.query.len());
    // Ctrl+A selects all, typing replaces it and recomputes results.
    let mut edit = launcher.query_edit();
    let out = edit.apply_key(&TextInputKey::Insert("a".into()), false, true);
    assert!(out.handled);
    assert_eq!(edit.selected_text(), "firefox");
    let out = edit.apply_key(&TextInputKey::Insert("term".into()), false, false);
    assert!(out.changed);
    assert!(launcher.store_query_edit(edit));
    assert_eq!(launcher.query, "term");
    assert_eq!(launcher.query_edit().cursor(), 4);
    assert!(!launcher.query_edit().has_selection());
    // Cursor-only moves return false and keep the query/results intact.
    let mut edit = launcher.query_edit();
    edit.set_cursor(0, false);
    assert!(!launcher.store_query_edit(edit));
    assert_eq!(launcher.query_edit().cursor(), 0);
    // Mode/reset helpers keep cursor at the end/start respectively.
    launcher.set_mode(LauncherMode::Clipboard);
    assert_eq!(launcher.query_edit().cursor(), launcher.query.len());
    launcher.set_mode(LauncherMode::Apps);
    launcher.set_query("ab");
    let mut edit = launcher.query_edit();
    edit.select_all();
    assert!(launcher.store_query_edit(edit) == false);
    assert!(launcher.query_edit().has_selection());
    launcher.clear_query();
    assert_eq!(launcher.query_edit().cursor(), 0);
    assert!(!launcher.query_edit().has_selection());
}
