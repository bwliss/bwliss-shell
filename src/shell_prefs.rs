// SPDX-License-Identifier: MPL-2.0
//! Preferences and pages the shell adds on top of the shared schema.
//!
//! `configure-system` owns the common pages. The rows here extend some of them,
//! and the helpers wrap its lookups so callers see one combined schema.

use serde_json::{Map, Value};
use std::sync::{PoisonError, RwLock};

use crate::display;
use crate::look::{BarZones, LookConfig};
use crate::preferences::Preferences;
use crate::prefs_schema::{
    self as schema, extra_pages, CurrentValue, PrefChoice, PrefControl, PrefGate, PrefPage, PrefRow,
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

/// Whether the bar shows the dock's apps, and where. Stands for `showApps` and
/// the app module's place in `barLayout`.
pub const BAR_APPS_POSITION_KEY: &str = "barAppsPosition";
/// Opens on-screen edit mode, where modules are dragged.
pub const BAR_ARRANGE_KEY: &str = "barArrange";
const SHOW_APPS_KEY: &str = "showApps";
const BAR_LAYOUT_KEY: &str = "barLayout";

const BAR_APPS_POSITIONS: &[PrefChoice] = &[
    PrefChoice { value: "off", label: "Off" },
    PrefChoice { value: "left", label: "Left" },
    PrefChoice { value: "before-clock", label: "Before clock" },
    PrefChoice { value: "after-clock", label: "After clock" },
    PrefChoice { value: "right", label: "Right" },
];

const BAR_SIDES: &[PrefChoice] = &[
    PrefChoice { value: "left", label: "Left" },
    PrefChoice { value: "center", label: "Centre" },
    PrefChoice { value: "right", label: "Right" },
];

const fn side_row(title: &'static str, key: &'static str) -> PrefRow {
    PrefRow {
        title,
        description: "",
        control: PrefControl::Choice { key, options: BAR_SIDES },
        gate: None,
    }
}

const SIDE_PREFIX: &str = "barSide:";

const BAR_LAYOUT_ROWS: &[PrefRow] = &[
    PrefRow {
        title: "Apps in the bar",
        description: "Your pinned and running apps, for example next to the clock.",
        control: PrefControl::Choice {
            key: BAR_APPS_POSITION_KEY,
            options: BAR_APPS_POSITIONS,
        },
        gate: None,
    },
    PrefRow {
        title: "Arrange on screen",
        description: "Drag modules on the bar itself to move, reorder or remove them.",
        control: PrefControl::Action {
            key: BAR_ARRANGE_KEY,
            label: "Edit layout",
        },
        gate: None,
    },
];

const BAR_SIDE_ROWS: &[PrefRow] = &[
    side_row("Launcher", "barSide:start"),
    side_row("Workspaces", "barSide:workspaces"),
    side_row("Active window", "barSide:window"),
    side_row("Media", "barSide:media"),
    side_row("System tray", "barSide:tray"),
    side_row("Clock", "barSide:clock"),
    side_row("Notifications", "barSide:notifications"),
    side_row("System controls", "barSide:system"),
    side_row("Privacy indicator", "barSide:privacy"),
    side_row("Power button", "barSide:power"),
];

const BAR_EXTRA_MODULE_ROWS: &[PrefRow] = &[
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

const EXTRA_BAR_SECTIONS: [PrefSection; 4] = [
    PrefSection::list("Layout", BAR_LAYOUT_ROWS),
    PrefSection::collapsible("Module positions", BAR_SIDE_ROWS),
    PrefSection::list("Extra modules", BAR_EXTRA_MODULE_ROWS),
    PrefSection::list("Shape", BAR_SHAPE_ROWS),
];

const BASE_BAR_SECTIONS: &[PrefSection] = schema::BAR_PAGE.sections;
const BAR_SECTION_COUNT: usize = BASE_BAR_SECTIONS.len() + EXTRA_BAR_SECTIONS.len();

/// Ours that lead the page; the rest go before the last shared one (Outline).
const LEADING: usize = 2;

static BAR_SECTIONS: [PrefSection; BAR_SECTION_COUNT] = {
    let mut out = [EXTRA_BAR_SECTIONS[0]; BAR_SECTION_COUNT];
    let split = LEADING + BASE_BAR_SECTIONS.len() - 1;
    let mut i = 0;
    while i < BAR_SECTION_COUNT {
        out[i] = if i < LEADING {
            EXTRA_BAR_SECTIONS[i]
        } else if i < split {
            BASE_BAR_SECTIONS[i - LEADING]
        } else if i < BAR_SECTION_COUNT - 1 {
            EXTRA_BAR_SECTIONS[i - split + LEADING]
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

/// Set on the monitor itself, so never stored with the preferences.
pub const MONITOR_BRIGHTNESS_KEY: &str = "monitorBrightness";
pub const MONITOR_CONTRAST_KEY: &str = "monitorContrast";
/// Present in the values shown by Settings when the monitor allows the control.
pub const HAS_BRIGHTNESS_KEY: &str = "monitorHasBrightness";
pub const HAS_CONTRAST_KEY: &str = "monitorHasContrast";
/// Present while the monitor is still being asked.
pub const MONITOR_BUSY_KEY: &str = "monitorBusy";

const fn number(
    key: &'static str,
    min: f32,
    max: f32,
    step: f32,
    suffix: &'static str,
) -> PrefControl {
    PrefControl::Number { key, min, max, step, suffix, decimals: 0 }
}

const NIGHT_ON: Option<PrefGate> = Some(PrefGate::On {
    key: display::NIGHT_LIGHT_KEY,
});

const MONITOR_ROWS: &[PrefRow] = &[
    PrefRow {
        title: "Brightness",
        description: "Set on the monitor itself.",
        control: number(MONITOR_BRIGHTNESS_KEY, 0.0, 100.0, 1.0, "%"),
        gate: Some(PrefGate::On { key: HAS_BRIGHTNESS_KEY }),
    },
    PrefRow {
        title: "Contrast",
        description: "Set on the monitor itself.",
        control: number(MONITOR_CONTRAST_KEY, 0.0, 100.0, 1.0, "%"),
        gate: Some(PrefGate::On { key: HAS_CONTRAST_KEY }),
    },
    extra_pages::MONITORS_PAGE.sections[0].rows[0],
];

const NIGHT_ROWS: &[PrefRow] = &[
    PrefRow {
        title: "Night light",
        description: "Warmer colours that are easier on the eyes in the dark.",
        control: PrefControl::Toggle { key: display::NIGHT_LIGHT_KEY },
        gate: None,
    },
    PrefRow {
        title: "Colour temperature",
        description: "Lower is warmer.",
        control: number(
            display::NIGHT_TEMPERATURE_KEY,
            display::NIGHT_TEMPERATURE_MIN,
            display::NIGHT_TEMPERATURE_MAX,
            100.0,
            " K",
        ),
        gate: NIGHT_ON,
    },
    PrefRow {
        title: "When it is on",
        description: "",
        control: PrefControl::Choice {
            key: display::NIGHT_SCHEDULE_KEY,
            options: &[
                PrefChoice { value: "always", label: "Always" },
                PrefChoice { value: "sun", label: "After sunset" },
                PrefChoice { value: "hours", label: "Set hours" },
            ],
        },
        gate: NIGHT_ON,
    },
    PrefRow {
        title: "Starts at",
        description: "",
        control: number(display::NIGHT_FROM_KEY, 0.0, 23.0, 1.0, ":00"),
        gate: Some(PrefGate::Is {
            key: display::NIGHT_SCHEDULE_KEY,
            value: "hours",
        }),
    },
    PrefRow {
        title: "Ends at",
        description: "",
        control: number(display::NIGHT_TO_KEY, 0.0, 23.0, 1.0, ":00"),
        gate: Some(PrefGate::Is {
            key: display::NIGHT_SCHEDULE_KEY,
            value: "hours",
        }),
    },
];

const COMFORT_ROWS: &[PrefRow] = &[
    PrefRow {
        title: "Calm mode",
        description: "Softer contrast, slightly warmer and dimmer.",
        control: PrefControl::Toggle { key: display::CALM_MODE_KEY },
        gate: None,
    },
    PrefRow {
        title: "Extra dimming",
        description: "Darkens the picture beyond the monitor's own brightness.",
        control: number(display::SCREEN_DIM_KEY, 0.0, display::SCREEN_DIM_MAX, 5.0, "%"),
        gate: None,
    },
];

pub static DISPLAYS_PAGE: PrefPage = PrefPage {
    slug: "displays",
    title: "Displays",
    blurb: "Refresh rate, brightness, contrast, night light and scaling.",
    group: "DEVICES",
    icon: "desktop_windows",
    sections: &[
        PrefSection::list("Monitor", MONITOR_ROWS),
        PrefSection::list("Night light", NIGHT_ROWS),
        PrefSection::list("Comfort", COMFORT_ROWS),
    ],
};

/// Starts the key of a screen's refresh rate row, before the output's name.
pub const REFRESH_PREFIX: &str = "refreshRate:";
const CAN_SET_REFRESH_KEY: &str = "canSetRefreshRate";

/// The refresh rates of one screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefreshRow {
    output: String,
    rates: Vec<(i32, String)>,
    /// Whether the compositor can switch.
    adjustable: bool,
}

impl RefreshRow {
    pub fn new(
        output: &str,
        current: display::ScreenMode,
        modes: &[display::ScreenMode],
        adjustable: bool,
    ) -> Self {
        Self {
            output: output.to_owned(),
            rates: display::refresh_rates(current, modes),
            adjustable,
        }
    }
}

type PublishedDisplays = (Vec<RefreshRow>, &'static PrefPage);

/// Displays pages built so far, the one in use last. Pages must be `'static`,
/// so each distinct set of screens is built once and kept.
static PUBLISHED_DISPLAYS: RwLock<Vec<PublishedDisplays>> = RwLock::new(Vec::new());

fn displays_page() -> &'static PrefPage {
    PUBLISHED_DISPLAYS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .last()
        .map_or(&DISPLAYS_PAGE, |(_, page)| *page)
}

/// Shows these screens' refresh rates on the Displays page. Returns whether
/// the page changed.
pub fn set_refresh_rows(rows: Vec<RefreshRow>) -> bool {
    let mut published = PUBLISHED_DISPLAYS
        .write()
        .unwrap_or_else(PoisonError::into_inner);
    if published.last().is_some_and(|(shown, _)| *shown == rows) {
        return false;
    }
    let entry = match published.iter().position(|(known, _)| *known == rows) {
        Some(index) => published.remove(index),
        None => {
            let page = displays_page_with(&rows);
            (rows, page)
        }
    };
    published.push(entry);
    true
}

fn displays_page_with(rows: &[RefreshRow]) -> &'static PrefPage {
    let leak = |text: String| -> &'static str { Box::leak(text.into_boxed_str()) };
    let mut monitor: Vec<PrefRow> = rows
        .iter()
        .map(|row| {
            let options: Vec<PrefChoice> = row
                .rates
                .iter()
                .map(|(rate, label)| PrefChoice {
                    value: leak(rate.to_string()),
                    label: leak(label.clone()),
                })
                .collect();
            PrefRow {
                title: if rows.len() > 1 {
                    leak(format!("Refresh rate on {}", row.output))
                } else {
                    "Refresh rate"
                },
                description: if row.rates.len() > 1 {
                    "You'll be asked to keep a new rate, or the old one comes back."
                } else {
                    "The only rate this screen offers at its current size."
                },
                control: PrefControl::Choice {
                    key: leak(format!("{REFRESH_PREFIX}{}", row.output)),
                    options: Box::leak(options.into_boxed_slice()),
                },
                gate: (!row.adjustable).then_some(PrefGate::On { key: CAN_SET_REFRESH_KEY }),
            }
        })
        .collect();
    monitor.extend_from_slice(MONITOR_ROWS);
    let mut sections = DISPLAYS_PAGE.sections.to_vec();
    sections[0] = PrefSection::list("Monitor", Box::leak(monitor.into_boxed_slice()));
    Box::leak(Box::new(PrefPage {
        sections: Box::leak(sections.into_boxed_slice()),
        ..DISPLAYS_PAGE
    }))
}

/// The shortcut list below the heading is drawn separately.
pub static KEYBINDS_PAGE: PrefPage = PrefPage {
    slug: "keybinds",
    title: "Keybinds",
    blurb: "Every shortcut: change one, switch it off or add your own.",
    group: "DESKTOP",
    icon: "keyboard",
    sections: &[],
};

const SUPER_LAUNCHER_KEY: &str = "keybindsSuperLauncher";

/// The shared input page without its shortcut switch, now on the Keybinds page.
static INPUT_PAGE: std::sync::LazyLock<PrefPage> = std::sync::LazyLock::new(|| {
    let page = &extra_pages::INPUT_PAGE;
    let first = page
        .sections
        .iter()
        .position(|section| {
            section
                .rows
                .iter()
                .all(|row| row.control.key() != SUPER_LAUNCHER_KEY)
        })
        .unwrap_or(0);
    PrefPage {
        slug: page.slug,
        title: page.title,
        blurb: "Keyboard repeat, mouse and touchpad.",
        group: page.group,
        icon: page.icon,
        sections: &page.sections[first..],
    }
});

/// The page to show for a slug, preferring ours over the shared one.
pub fn page_for_slug(slug: &str) -> Option<&'static PrefPage> {
    match slug {
        "bar" | "bar-layout" => Some(&BAR_PAGE),
        "dock" => Some(&DOCK_PAGE),
        "displays" => Some(displays_page()),
        "keybinds" => Some(&KEYBINDS_PAGE),
        "input" => Some(&INPUT_PAGE),
        _ => schema::PAGES.iter().copied().find(|page| page.slug == slug),
    }
}

/// Rows the shared schema does not know, with the page they are on.
fn extra_rows() -> impl Iterator<Item = (&'static PrefPage, &'static PrefRow)> {
    let bar = EXTRA_BAR_SECTIONS.iter().map(|section| (&BAR_PAGE, section));
    let page = displays_page();
    let displays = page.sections.iter().map(move |section| (page, section));
    bar.chain(displays)
        .flat_map(|(page, section)| section.rows.iter().map(move |row| (page, row)))
        .filter(|(_, row)| row.control.key() != "displayScale")
}

/// Moves a module to `side`, next to `neighbour` if given and present there.
pub fn place_module(
    zones: &mut BarZones,
    id: &str,
    side: &str,
    neighbour: Option<(&str, bool)>,
) {
    for zone in [&mut zones.left, &mut zones.center, &mut zones.right] {
        zone.retain(|other| other != id);
    }
    let zone = match side {
        "left" => &mut zones.left,
        "center" => &mut zones.center,
        _ => &mut zones.right,
    };
    let index = neighbour
        .and_then(|(other, after)| {
            let at = zone.iter().position(|id| id == other)?;
            Some(at + usize::from(after))
        })
        .unwrap_or(zone.len());
    zone.insert(index, id.to_owned());
}

fn module_place(zones: &BarZones, id: &str) -> Option<(&'static str, usize)> {
    [
        ("left", &zones.left),
        ("center", &zones.center),
        ("right", &zones.right),
    ]
    .into_iter()
    .find_map(|(side, zone)| Some((side, zone.iter().position(|other| other == id)?)))
}

/// `barLayout` as it is stored.
pub fn layout_value(zones: &BarZones) -> Value {
    serde_json::json!({ "left": zones.left, "center": zones.center, "right": zones.right })
        .to_string()
        .into()
}

fn apps_position(look: &LookConfig) -> &'static str {
    let zones = &look.bar.layout;
    if !look.bar.show_apps {
        return "off";
    }
    match (module_place(zones, "apps"), module_place(zones, "clock")) {
        (Some((side, at)), Some((clock_side, clock))) if side == clock_side && look.bar.show_clock => {
            if at < clock {
                "before-clock"
            } else {
                "after-clock"
            }
        }
        (Some((side, _)), _) => side,
        _ => "off",
    }
}

/// Values worked out from other settings or from outside the preferences.
fn derived_choice(look: &LookConfig, extra: &Map<String, Value>, key: &str) -> Option<String> {
    Some(match key {
        BAR_APPS_STYLE_KEY => bar_apps_style(extra).to_owned(),
        BAR_APPS_POSITION_KEY => apps_position(look).to_owned(),
        display::NIGHT_SCHEDULE_KEY => display::NightSchedule::from_prefs(extra).key().to_owned(),
        _ if key.starts_with(REFRESH_PREFIX) => extra.get(key)?.as_str()?.to_owned(),
        _ => module_place(&look.bar.layout, key.strip_prefix(SIDE_PREFIX)?)?.0.to_owned(),
    })
}

fn derived_number(extra: &Map<String, Value>, key: &str) -> Option<f32> {
    match key {
        BAR_RADIUS_KEY => Some(bar_radius(extra)),
        MONITOR_BRIGHTNESS_KEY | MONITOR_CONTRAST_KEY => {
            Some(extra.get(key).and_then(Value::as_f64).unwrap_or(0.0) as f32)
        }
        _ => display::number_pref(extra, key),
    }
}

/// Stores a choice that stands for other settings. Returns `false` when `key`
/// is an ordinary preference and nothing was done.
pub fn apply_derived_choice(
    look: &LookConfig,
    prefs: &mut Preferences,
    key: &str,
    choice: &str,
) -> bool {
    let mut zones = look.bar.layout.clone();
    if key == BAR_APPS_POSITION_KEY {
        prefs
            .extra
            .insert(SHOW_APPS_KEY.to_owned(), (choice != "off").into());
        match choice {
            "off" => return true,
            "before-clock" | "after-clock" => {
                // "By the clock" only means something if the clock is there.
                prefs.extra.insert("showClock".to_owned(), true.into());
                let side = module_place(&zones, "clock").map_or("center", |(side, _)| side);
                let after = choice == "after-clock";
                place_module(&mut zones, "apps", side, Some(("clock", after)));
            }
            side => place_module(&mut zones, "apps", side, None),
        }
    } else if let Some(id) = key.strip_prefix(SIDE_PREFIX) {
        if module_place(&zones, id).is_some_and(|(side, _)| side == choice) {
            return true;
        }
        place_module(&mut zones, id, choice, None);
    } else {
        return false;
    }
    prefs
        .extra
        .insert(BAR_LAYOUT_KEY.to_owned(), layout_value(&zones));
    true
}

/// Finds a control on any shared page, or among the rows added here.
pub fn control_for_key(key: &str) -> Option<PrefControl> {
    schema::PAGES
        .iter()
        .flat_map(|page| page.sections)
        .flat_map(|section| section.rows)
        .chain(extra_rows().map(|(_, row)| row))
        .map(|row| row.control)
        .find(|control| control.key() == key)
}

pub fn current_number_with(
    look: &LookConfig,
    extra: &Map<String, Value>,
    key: &str,
) -> Option<f32> {
    derived_number(extra, key).or_else(|| schema::current_number_with(look, extra, key))
}

pub fn current_choice_with(
    look: &LookConfig,
    extra: &Map<String, Value>,
    key: &str,
) -> Option<String> {
    derived_choice(look, extra, key).or_else(|| schema::current_choice_with(look, extra, key))
}

pub fn current_value(
    control: PrefControl,
    look: &LookConfig,
    extra: &Map<String, Value>,
) -> CurrentValue {
    let key = control.key();
    if let Some(number) = derived_number(extra, key) {
        CurrentValue::Number(number)
    } else if let Some(choice) = derived_choice(look, extra, key) {
        CurrentValue::Choice(choice)
    } else {
        control.current_with(look, extra)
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

/// Whether a row can be used, for gates on our own settings as well.
pub fn gate_open_with(
    look: &LookConfig,
    extra: &Map<String, Value>,
    gate: Option<PrefGate>,
) -> bool {
    match gate {
        Some(PrefGate::Is { key: display::NIGHT_SCHEDULE_KEY, value }) => {
            schema::gate_open_with(look, extra, NIGHT_ON)
                && display::NightSchedule::from_prefs(extra).key() == value
        }
        _ => schema::gate_open_with(look, extra, gate),
    }
}

/// Why a gated row is disabled, naming our own switches by title.
pub fn gate_reason_with(
    look: &LookConfig,
    extra: &Map<String, Value>,
    gate: Option<PrefGate>,
) -> Option<String> {
    if gate_open_with(look, extra, gate) {
        return None;
    }
    let (Some(PrefGate::On { key }) | Some(PrefGate::Is { key, .. })) = gate else {
        return schema::gate_reason_with(look, extra, gate);
    };
    if matches!(key, HAS_BRIGHTNESS_KEY | HAS_CONTRAST_KEY) {
        return Some(if extra.contains_key(MONITOR_BUSY_KEY) {
            "Asking your monitor…".to_owned()
        } else {
            "Your monitor doesn't offer this over its cable (DDC/CI).".to_owned()
        });
    }
    if key == CAN_SET_REFRESH_KEY {
        return Some("Your version of KitWM can't switch this yet.".to_owned());
    }
    if key == display::NIGHT_SCHEDULE_KEY {
        return Some("Choose Set hours first.".to_owned());
    }
    let reason = schema::gate_reason_with(look, extra, gate)?;
    let title = if key == SHOW_APPS_KEY {
        "Apps in the bar"
    } else {
        extra_rows()
            .find(|(_, row)| row.control.key() == key)
            .map_or(key, |(_, row)| row.title)
    };
    Some(reason.replace(key, title))
}

pub fn reset_page_preferences(prefs: &mut Preferences, slug: &str) -> bool {
    let mut changed = schema::reset_page_preferences(prefs, slug);
    if let Some(page) = page_for_slug(slug) {
        let keys: Vec<&str> = extra_rows()
            .filter(|(owner, _)| owner.slug == page.slug)
            .map(|(_, row)| row.control.key())
            .collect();
        changed |= prefs.clear_extra_keys(&keys);
        if page.slug == BAR_PAGE.slug {
            changed |= prefs.clear_extra_keys(&[SHOW_APPS_KEY, BAR_LAYOUT_KEY]);
        }
    }
    changed
}

pub fn search_settings(query: &str) -> Vec<PrefSearchHit> {
    let mut hits = schema::search_settings(query);
    for hit in &mut hits {
        if hit.key == SUPER_LAUNCHER_KEY {
            hit.page_slug = KEYBINDS_PAGE.slug;
        }
    }
    let query = schema::normalize_search(query);
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return hits;
    }
    for (page, row) in extra_rows() {
        let title = schema::normalize_search(row.title);
        let context = schema::normalize_search(&format!("{} {}", page.title, row.description));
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
                page_slug: page.slug,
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
    fn refresh_rates_join_the_displays_page() {
        let mode = |refresh| display::ScreenMode { width: 2560, height: 1440, refresh };
        let modes = [mode(59_951), mode(143_856)];
        let one = displays_page_with(&[RefreshRow::new("DP-3", modes[0], &modes, true)]);
        assert_eq!(one.sections.len(), DISPLAYS_PAGE.sections.len());
        let row = one.sections[0].rows[0];
        assert_eq!((row.title, row.control.key()), ("Refresh rate", "refreshRate:DP-3"));
        assert!(row.gate.is_none());
        let PrefControl::Choice { options, .. } = row.control else { panic!() };
        assert_eq!(options.iter().map(|o| o.value).collect::<Vec<_>>(), ["143856", "59951"]);

        let old = displays_page_with(&[RefreshRow::new("DP-3", modes[0], &[], false)]);
        let look = LookConfig::default();
        let reason = gate_reason_with(&look, &Map::new(), old.sections[0].rows[0].gate).unwrap();
        assert!(reason.contains("KitWM"), "{reason}");

        let key = "refreshRate:DP-3";
        assert_eq!(
            current_choice_with(&look, &extra(key, json!("143856")), key).as_deref(),
            Some("143856")
        );
    }

    #[test]
    fn apps_can_sit_beside_the_clock() {
        let mut prefs = Preferences::default();
        let look = |prefs: &Preferences| LookConfig::load_with_extra(&prefs.extra);
        for position in ["after-clock", "before-clock", "left", "right", "before-clock", "off"] {
            let current = look(&prefs);
            assert!(apply_derived_choice(&current, &mut prefs, BAR_APPS_POSITION_KEY, position));
            assert_eq!(apps_position(&look(&prefs)), position);
        }
        apply_derived_choice(&look(&prefs), &mut prefs, BAR_APPS_POSITION_KEY, "after-clock");
        let center = look(&prefs).bar.layout.center;
        let clock = center.iter().position(|id| id == "clock").unwrap();
        assert_eq!(center[clock + 1], "apps");
    }

    #[test]
    fn every_module_can_be_moved_from_settings() {
        for row in BAR_SIDE_ROWS {
            let key = row.control.key();
            let mut prefs = Preferences::default();
            for side in ["left", "center", "right"] {
                let look = LookConfig::load_with_extra(&prefs.extra);
                assert!(apply_derived_choice(&look, &mut prefs, key, side));
                let look = LookConfig::load_with_extra(&prefs.extra);
                assert_eq!(
                    current_choice_with(&look, &prefs.extra, key).as_deref(),
                    Some(side),
                    "{key}"
                );
            }
        }
        assert!(!apply_derived_choice(
            &LookConfig::default(),
            &mut Preferences::default(),
            "barStyle",
            "full"
        ));
    }

    #[test]
    fn night_light_hours_wait_for_their_schedule() {
        let look = LookConfig::default();
        let gate = NIGHT_ROWS.last().unwrap().gate;
        let mut extra = extra(display::NIGHT_LIGHT_KEY, json!(true));
        assert!(!gate_open_with(&look, &extra, gate));
        let reason = gate_reason_with(&look, &extra, gate).unwrap();
        assert!(!reason.contains(display::NIGHT_SCHEDULE_KEY), "{reason}");
        extra.insert(display::NIGHT_SCHEDULE_KEY.into(), json!("hours"));
        assert!(gate_open_with(&look, &extra, gate));
    }

    #[test]
    fn the_input_page_only_loses_its_shortcut_switch() {
        assert_eq!(INPUT_PAGE.sections.len() + 1, extra_pages::INPUT_PAGE.sections.len());
        let hits = search_settings("super key opens launcher");
        assert!(hits.iter().any(|hit| hit.page_slug == "keybinds"));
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
        let hits = search_settings("night light");
        assert!(hits.iter().any(|hit| hit.page_slug == "displays"));
        assert!(control_for_key(BAR_RADIUS_KEY).is_some());
        assert!(control_for_key("dockRadius").is_some());
    }
}
