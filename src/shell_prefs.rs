// SPDX-License-Identifier: MPL-2.0
//! Bar and dock preferences the shell adds on top of the shared schema.
//!
//! `configure-system` owns the common pages. The rows here extend its bar page,
//! and the helpers wrap its lookups so callers see one combined schema.

use serde_json::{Map, Value};

use crate::look::LookConfig;
use crate::preferences::Preferences;
use crate::prefs_schema::{
    self as schema, CurrentValue, PrefChoice, PrefControl, PrefGate, PrefPage, PrefRow,
    PrefSearchHit, PrefSection,
};

pub const BAR_RADIUS_KEY: &str = "barRadius";
pub const BAR_RADIUS_DEFAULT: f32 = 18.0;
pub const BAR_RADIUS_MAX: f32 = 26.0;

pub const BAR_APPS_STYLE_KEY: &str = "barAppsStyle";
pub const BAR_APPS_ICONS: &str = "icons";
pub const BAR_APPS_BUTTON: &str = "button";

const BAR_APPS_STYLES: &[PrefChoice] = &[
    PrefChoice {
        value: BAR_APPS_ICONS,
        label: "App icons",
    },
    PrefChoice {
        value: BAR_APPS_BUTTON,
        label: "Launcher button",
    },
];

/// Options for the Apps module, also shown in its edit-mode panel.
pub const BAR_APPS_ROWS: &[PrefRow] = &[PrefRow {
    title: "Apps style",
    description: "Show your pinned and running apps, or one button that opens the launcher.",
    control: PrefControl::Choice {
        key: BAR_APPS_STYLE_KEY,
        options: BAR_APPS_STYLES,
    },
    gate: Some(PrefGate::On { key: "showApps" }),
}];

const BAR_EXTRA_MODULE_ROWS: &[PrefRow] = &[
    PrefRow {
        title: "Apps",
        description: "The dock's apps, inside the bar.",
        control: PrefControl::Toggle { key: "showApps" },
        gate: None,
    },
    BAR_APPS_ROWS[0],
    PrefRow {
        title: "Power button",
        description: "",
        control: PrefControl::Toggle { key: "showPower" },
        gate: None,
    },
    PrefRow {
        title: "Privacy indicator",
        description: "Appears while the screen is being captured.",
        control: PrefControl::Toggle { key: "showPrivacy" },
        gate: None,
    },
];

const BAR_SHAPE_ROWS: &[PrefRow] = &[
    PrefRow {
        title: "Corner radius",
        description: "How round the bar's islands and notches are.",
        control: PrefControl::Number {
            key: BAR_RADIUS_KEY,
            min: 0.0,
            max: BAR_RADIUS_MAX,
            step: 1.0,
            suffix: " px",
            decimals: 0,
        },
        gate: Some(PrefGate::IsNot {
            key: "barStyle",
            value: "full",
        }),
    },
    PrefRow {
        title: "Meet the screen sides",
        description: "Outer notches run into the edges of the screen.",
        control: PrefControl::Toggle {
            key: "barNotchEdge",
        },
        gate: Some(PrefGate::Is {
            key: "barStyle",
            value: "notch",
        }),
    },
    PrefRow {
        title: "Lines between joined modules",
        description: "",
        control: PrefControl::Toggle {
            key: "barJoinDividers",
        },
        gate: Some(PrefGate::IsNot {
            key: "barStyle",
            value: "full",
        }),
    },
];

const EXTRA_BAR_SECTIONS: [PrefSection; 2] = [
    PrefSection::list("Extra modules", BAR_EXTRA_MODULE_ROWS),
    PrefSection::list("Shape", BAR_SHAPE_ROWS),
];

const BASE_BAR_SECTIONS: &[PrefSection] = schema::BAR_PAGE.sections;
const BAR_SECTION_COUNT: usize = BASE_BAR_SECTIONS.len() + EXTRA_BAR_SECTIONS.len();

/// The shared sections with ours placed before the last one (Outline).
static BAR_SECTIONS: [PrefSection; BAR_SECTION_COUNT] = {
    let mut out = [EXTRA_BAR_SECTIONS[0]; BAR_SECTION_COUNT];
    let split = BASE_BAR_SECTIONS.len() - 1;
    let mut i = 0;
    while i < BAR_SECTION_COUNT {
        out[i] = if i < split {
            BASE_BAR_SECTIONS[i]
        } else if i < split + EXTRA_BAR_SECTIONS.len() {
            EXTRA_BAR_SECTIONS[i - split]
        } else {
            BASE_BAR_SECTIONS[i - EXTRA_BAR_SECTIONS.len()]
        };
        i += 1;
    }
    out
};

pub static BAR_PAGE: PrefPage = PrefPage {
    slug: schema::BAR_PAGE.slug,
    title: schema::BAR_PAGE.title,
    blurb: schema::BAR_PAGE.blurb,
    group: schema::BAR_PAGE.group,
    icon: schema::BAR_PAGE.icon,
    sections: &BAR_SECTIONS,
};

pub static DOCK_PAGE: PrefPage = schema::DOCK_PAGE;

fn extra_rows() -> impl Iterator<Item = &'static PrefRow> {
    EXTRA_BAR_SECTIONS.iter().flat_map(|section| section.rows)
}

/// Finds a control on any shared page, or among the rows added here.
pub fn control_for_key(key: &str) -> Option<PrefControl> {
    schema::PAGES
        .iter()
        .flat_map(|page| page.sections)
        .flat_map(|section| section.rows)
        .chain(extra_rows())
        .map(|row| row.control)
        .find(|control| control.key() == key)
}

pub fn current_number_with(
    look: &LookConfig,
    extra: &Map<String, Value>,
    key: &str,
) -> Option<f32> {
    if key == BAR_RADIUS_KEY {
        return Some(bar_radius(extra));
    }
    schema::current_number_with(look, extra, key)
}

pub fn current_choice_with(
    look: &LookConfig,
    extra: &Map<String, Value>,
    key: &str,
) -> Option<String> {
    if key == BAR_APPS_STYLE_KEY {
        return Some(bar_apps_style(extra).to_owned());
    }
    schema::current_choice_with(look, extra, key)
}

pub fn current_value(
    control: PrefControl,
    look: &LookConfig,
    extra: &Map<String, Value>,
) -> CurrentValue {
    match control.key() {
        BAR_RADIUS_KEY => CurrentValue::Number(bar_radius(extra)),
        BAR_APPS_STYLE_KEY => CurrentValue::Choice(bar_apps_style(extra).to_owned()),
        _ => control.current_with(look, extra),
    }
}

/// Corner radius of the bar's modules, before UI and corner scaling.
pub fn bar_radius(extra: &Map<String, Value>) -> f32 {
    extra
        .get(BAR_RADIUS_KEY)
        .and_then(Value::as_f64)
        .map(|value| value as f32)
        .filter(|value| value.is_finite())
        .unwrap_or(BAR_RADIUS_DEFAULT)
        .clamp(0.0, BAR_RADIUS_MAX)
}

pub fn bar_apps_style(extra: &Map<String, Value>) -> &'static str {
    match extra.get(BAR_APPS_STYLE_KEY).and_then(Value::as_str) {
        Some(BAR_APPS_BUTTON) => BAR_APPS_BUTTON,
        _ => BAR_APPS_ICONS,
    }
}

/// Why a gated row is disabled, naming our own switches by title.
pub fn gate_reason_with(
    look: &LookConfig,
    extra: &Map<String, Value>,
    gate: Option<PrefGate>,
) -> Option<String> {
    let reason = schema::gate_reason_with(look, extra, gate)?;
    let Some(PrefGate::On { key }) = gate else {
        return Some(reason);
    };
    let title = extra_rows()
        .find(|row| row.control.key() == key)
        .map_or(key, |row| row.title);
    Some(reason.replace(key, title))
}

pub fn reset_page_preferences(prefs: &mut Preferences, slug: &str) -> bool {
    let mut changed = schema::reset_page_preferences(prefs, slug);
    if matches!(slug, "bar" | "bar-layout") {
        let keys: Vec<&str> = extra_rows().map(|row| row.control.key()).collect();
        changed |= prefs.clear_extra_keys(&keys);
    }
    changed
}

pub fn search_settings(query: &str) -> Vec<PrefSearchHit> {
    let mut hits = schema::search_settings(query);
    let query = schema::normalize_search(query);
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return hits;
    }
    for row in extra_rows() {
        let title = schema::normalize_search(row.title);
        let context = schema::normalize_search(&format!("{} {}", BAR_PAGE.title, row.description));
        let score = words.iter().try_fold(0, |total, word| {
            if title.contains(word) {
                Some(total + 100)
            } else if context.contains(word) {
                Some(total + 30)
            } else {
                None
            }
        });
        if let Some(score) = score {
            hits.push(PrefSearchHit {
                page_slug: BAR_PAGE.slug,
                key: row.control.key(),
                title: row.title.to_owned(),
                description: row.description.to_owned(),
                score,
            });
        }
    }
    hits.sort_by_key(|hit| std::cmp::Reverse(hit.score));
    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn extra(key: &str, value: Value) -> Map<String, Value> {
        Map::from_iter([(key.to_owned(), value)])
    }

    #[test]
    fn bar_page_keeps_every_shared_section_and_adds_ours() {
        let titles: Vec<_> = BAR_PAGE.sections.iter().map(|s| s.title).collect();
        for section in BASE_BAR_SECTIONS.iter().chain(&EXTRA_BAR_SECTIONS) {
            assert_eq!(titles.iter().filter(|t| **t == section.title).count(), 1);
        }
        assert_eq!(titles.last(), BASE_BAR_SECTIONS.last().map(|s| &s.title));
    }

    #[test]
    fn no_row_is_declared_twice_on_the_bar_page() {
        let mut keys: Vec<_> = BAR_PAGE
            .sections
            .iter()
            .flat_map(|section| section.rows)
            .map(|row| row.control.key())
            .collect();
        let total = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), total);
    }

    #[test]
    fn values_default_and_reject_bad_input() {
        assert_eq!(bar_radius(&Map::new()), BAR_RADIUS_DEFAULT);
        assert_eq!(bar_radius(&extra(BAR_RADIUS_KEY, json!(4))), 4.0);
        assert_eq!(bar_radius(&extra(BAR_RADIUS_KEY, json!(-9))), 0.0);
        assert_eq!(bar_radius(&extra(BAR_RADIUS_KEY, json!(900))), BAR_RADIUS_MAX);
        assert_eq!(
            bar_radius(&extra(BAR_RADIUS_KEY, json!("round"))),
            BAR_RADIUS_DEFAULT
        );
        assert_eq!(bar_apps_style(&Map::new()), BAR_APPS_ICONS);
        assert_eq!(
            bar_apps_style(&extra(BAR_APPS_STYLE_KEY, json!("button"))),
            BAR_APPS_BUTTON
        );
    }

    #[test]
    fn disabled_rows_name_the_switch_to_turn_on() {
        let look = LookConfig::default();
        let reason = gate_reason_with(&look, &Map::new(), BAR_APPS_ROWS[0].gate).unwrap();
        assert!(reason.contains("Apps") && !reason.contains("showApps"), "{reason}");
    }

    #[test]
    fn resetting_the_bar_page_clears_our_keys_only_there() {
        let mut prefs = Preferences::default();
        prefs.extra.insert(BAR_RADIUS_KEY.into(), json!(3));
        reset_page_preferences(&mut prefs, "dock");
        assert!(prefs.extra.contains_key(BAR_RADIUS_KEY));
        assert!(reset_page_preferences(&mut prefs, "bar"));
        assert!(!prefs.extra.contains_key(BAR_RADIUS_KEY));
    }

    #[test]
    fn added_rows_are_searchable_and_resolvable() {
        let hits = search_settings("bar corner radius");
        assert!(hits.iter().any(|hit| hit.key == BAR_RADIUS_KEY));
        assert!(control_for_key(BAR_RADIUS_KEY).is_some());
        assert!(control_for_key("dockRadius").is_some());
    }
}
