// SPDX-License-Identifier: LicenseRef-Unknown
//! Display catalogue for every widget kind: names, blurbs, variant faces
//! and option descriptors, mirroring Lucid's `Widgets.qml` catalogue.
//! Storage sizes stay in `config.rs`; this module is presentation metadata
//! for the widget menu and panel.

use super::*;

/// One face of a widget kind (Lucid `variants[]` entry).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VariantInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub blurb: &'static str,
}

/// A `choice` option's pickable value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChoiceInfo {
    pub key: &'static str,
    pub label: &'static str,
}

/// One editable option of a widget (Lucid `options[]` entry, `tone` handled
/// separately by the menu's Colour section and `hidden` options omitted).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionInfo {
    pub key: &'static str,
    pub label: &'static str,
    pub choices: Option<&'static [ChoiceInfo]>,
    /// Variants honouring this option; `None` means every variant.
    pub variants: Option<&'static [&'static str]>,
}

impl OptionInfo {
    pub fn is_bool(&self) -> bool {
        self.choices.is_none()
    }

    pub fn applies_to(&self, variant: &str) -> bool {
        self.variants
            .is_none_or(|allowed| allowed.contains(&variant))
    }
}

/// Current value of an option on an instance, for menu rendering.
#[derive(Clone, Debug, PartialEq)]
pub enum OptionValue {
    Bool(bool),
    Choice(String),
}

impl WidgetInstance {
    /// Reads `key` through the Lucid option vocabulary (`hourMode`, `tint`,
    /// `span`, ...). Returns `None` for keys the kind does not honour.
    /// `showDate` is shared by clock and photo faces, whose stored fields
    /// differ, so that key resolves through the instance kind.
    pub fn option_value(&self, key: &str) -> Option<OptionValue> {
        let opts = &self.opts;
        let choice = |text: &str| Some(OptionValue::Choice(text.to_string()));
        let boolean = |value: bool| Some(OptionValue::Bool(value));
        match key {
            "tone" => choice(opts.tone.as_str()),
            "showMonthName" => boolean(opts.show_month_name),
            "showCpu" => boolean(opts.show_cpu),
            "showRam" => boolean(opts.show_ram),
            "showDisk" => boolean(opts.show_disk),
            "showTemp" => boolean(opts.show_temp),
            "showGpu" => boolean(opts.show_gpu),
            "interval" => {
                let seconds = opts.interval_ms as f32 / 1000.0;
                if (seconds - seconds.round()).abs() < 1e-6 {
                    choice(&format!("{}", seconds.round() as i64))
                } else {
                    Some(OptionValue::Choice(format!("{seconds:.3}")))
                }
            }
            "artTint" => boolean(opts.art_tint),
            "showProgress" => boolean(opts.show_progress),
            "scroll" => boolean(opts.scroll),
            "density" => choice(opts.density.as_str()),
            "tint" => choice(opts.tint.as_str()),
            "frost" => boolean(opts.frost),
            "rounded" => boolean(opts.rounded),
            "flip" => boolean(opts.flip),
            "idleFade" => boolean(opts.idle_fade),
            "hourMode" => choice(opts.hour_mode.as_str()),
            "seconds" => boolean(opts.seconds),
            "dot" => boolean(opts.dot),
            "showDate" => boolean(if self.kind == WidgetKind::Photo {
                opts.photo_show_date
            } else {
                opts.show_date
            }),
            "shape" => choice(&opts.shape),
            "zones" => choice(&opts.zones),
            "months" => boolean(opts.months),
            "user" => choice(&opts.user),
            "span" => choice(opts.span.as_str()),
            "showTime" => boolean(opts.show_time),
            "warnLow" => boolean(opts.warn_low),
            "set" => choice(&opts.toggle_set),
            "showFans" => boolean(opts.show_fans),
            "showControls" => boolean(opts.show_controls),
            "units" => choice(if opts.units_bits { "bits" } else { "bytes" }),
            "showAddress" => boolean(opts.show_address),
            "card" => boolean(opts.lyrics_card),
            "outline" => boolean(opts.lyrics_outline),
            "lines" => choice(if opts.lyrics_two_lines { "two" } else { "one" }),
            "order" => choice(if opts.games_by_name { "name" } else { "recent" }),
            "gameModeOnLaunch" => boolean(opts.game_mode_on_launch),
            "start" => choice(&opts.shortcut_start.to_string()),
            "hideDone" => boolean(opts.hide_done),
            "showHex" => boolean(opts.show_hex),
            "showShare" => boolean(opts.show_share),
            "showRing" => boolean(opts.show_ring),
            "showClipboard" => boolean(opts.show_clipboard),
            "showBrowse" => boolean(opts.show_browse),
            "presets" => choice(&opts.presets),
            "source" => choice(&opts.photo_source),
            "every" => choice(&opts.photo_every_mins.to_string()),
            _ => None,
        }
    }
}

const fn v(id: &'static str, name: &'static str, blurb: &'static str) -> VariantInfo {
    VariantInfo { id, name, blurb }
}

const CLOCK_VARIANTS: &[VariantInfo] = &[
    v(
        "digital",
        "Digital",
        "Time over the date, weighted like a headline.",
    ),
    v(
        "stack",
        "Stacked",
        "Hour above minute, the way the bar draws it.",
    ),
    v(
        "analog",
        "Analog",
        "Hands and ticks. Turn on seconds for a sweep.",
    ),
    v(
        "shape",
        "Shape",
        "The time set inside one big expressive shape.",
    ),
    v(
        "minimal",
        "Minimal",
        "One line of time, no container behind it.",
    ),
    v(
        "world",
        "World",
        "Three cities at once, with their offsets.",
    ),
    v(
        "oval",
        "Oval",
        "The time on a band across a round face, the day over it.",
    ),
    v(
        "dial",
        "Dial",
        "Bold hands on a scalloped face, the seconds as a dot.",
    ),
    v(
        "poster",
        "Poster",
        "Hour over minute in huge figures, no container behind it.",
    ),
];

const CALENDAR_VARIANTS: &[VariantInfo] = &[
    v("month", "Month", "The full grid, today marked."),
    v("week", "Week", "Seven days on a strip."),
    v("today", "Today", "One enormous date and its weekday."),
    v(
        "agenda",
        "Agenda",
        "Today's date beside your next reminders.",
    ),
];

const PROGRESS_VARIANTS: &[VariantInfo] = &[
    v("ring", "Ring", "One wavy ring for the stretch you pick."),
    v("bars", "Bars", "Day, week, month and year, a bar each."),
    v(
        "dots",
        "Year",
        "Every day of the year as a dot, the ones gone filled in.",
    ),
];

const SYSTEM_VARIANTS: &[VariantInfo] = &[
    v(
        "rings",
        "Rings",
        "A thick ring per reading, its icon inside.",
    ),
    v("bars", "Meters", "Labelled bars stacked in a column."),
    v("graph", "Graph", "Two minutes of the processor, drawn."),
    v(
        "tiles",
        "Tiles",
        "Each reading in its own tile, filling as it climbs.",
    ),
    v(
        "network",
        "Network",
        "What is coming in and going out, live.",
    ),
    v("compact", "Compact", "Just the numbers, in a row."),
];

const THERMAL_VARIANTS: &[VariantInfo] = &[
    v(
        "detail",
        "Detail",
        "The graphics card in full, each fan, and the power profile.",
    ),
    v(
        "rings",
        "Rings",
        "GPU heat and load, CPU heat and the fans as arc gauges.",
    ),
    v(
        "compact",
        "Compact",
        "Two temperatures and a fan speed, in a row.",
    ),
];

const NETWORK_VARIANTS: &[VariantInfo] = &[
    v("graph", "Graph", "A minute of download and upload, drawn."),
    v(
        "detail",
        "Detail",
        "Address, signal, VPN and whether the internet answers.",
    ),
    v("compact", "Compact", "Down and up, as two numbers."),
];

const BATTERY_VARIANTS: &[VariantInfo] = &[
    v(
        "ring",
        "Ring",
        "A thick ring, turning a shape while it charges.",
    ),
    v("bar", "Bar", "The cell itself, filling side on."),
    v("detail", "Detail", "Charge, state, time left and draw."),
    v(
        "devices",
        "Devices",
        "This computer and every wireless battery beside it.",
    ),
];

const TOGGLES_VARIANTS: &[VariantInfo] = &[
    v(
        "shapes",
        "Shapes",
        "Round switches that turn into shapes as they come on.",
    ),
    v("row", "Row", "A pill of buttons that square up when on."),
    v(
        "tiles",
        "Tiles",
        "Quick Settings tiles, with each one's state spelled out.",
    ),
];

const MEDIA_VARIANTS: &[VariantInfo] = &[
    v("card", "Card", "Artwork above the title and controls."),
    v("row", "Row", "Artwork beside the title and controls."),
    v("art", "Artwork", "The cover edge to edge, the track over it."),
    v("disc", "Disc", "The cover as a record that turns while it plays."),
    v("pill", "Pill", "A capsule, the cover round at one end with the track's progress circling it."),
    v("orbit", "Orbit", "A round face: the cover at its heart, a wavy ring of progress, the controls along its foot."),
    v("shape", "Shape", "The cover cut to a shape of its own, a new one easing in with every track."),
    v("capsule", "Capsule", "A tall pill: the cover on top, the track turned on its side."),
];

const VISUALISER_VARIANTS: &[VariantInfo] = &[
    v(
        "bars",
        "Bars",
        "Columns off the baseline. Stretch it the width of the screen.",
    ),
    v(
        "mirror",
        "Mirror",
        "The same bands, opened out from a centre line.",
    ),
    v("wave", "Wave", "One filled curve instead of separate bars."),
];

const LYRICS_VARIANTS: &[VariantInfo] = &[
    v(
        "words",
        "Word by word",
        "Words pop in as they're sung, like video captions.",
    ),
    v(
        "karaoke",
        "Karaoke",
        "The line fills letter by letter as it is sung.",
    ),
    v(
        "classic",
        "Classic",
        "The whole song scrolling by, the sung line lit.",
    ),
];

const GAMES_VARIANTS: &[VariantInfo] = &[
    v(
        "shelf",
        "Shelf",
        "Covers in a row, last played first. Drag an edge to fit more.",
    ),
    v(
        "hero",
        "Last played",
        "The game you played last, over its artwork.",
    ),
    v("list", "List", "One row per game."),
];

const SHORTCUTS_VARIANTS: &[VariantInfo] = &[
    v(
        "shapes",
        "Shapes",
        "Four apps on four shapes, straight on the wallpaper.",
    ),
    v("row", "Row", "A pill of apps that bloom under the pointer."),
    v(
        "folder",
        "Folder",
        "Four apps with their names, like a folder on a phone.",
    ),
];

const SEARCH_VARIANTS: &[VariantInfo] = &[
    v(
        "pill",
        "Pill",
        "A search bar like a phone's, emoji and the clipboard at its end.",
    ),
    v(
        "bar",
        "With modes",
        "The search bar over the launcher's modes, each on a shape.",
    ),
];

const GITHUB_VARIANTS: &[VariantInfo] = &[
    v(
        "year",
        "Year",
        "The contribution graph. Drag an edge to fit more weeks.",
    ),
    v(
        "streak",
        "Streak",
        "Days in a row, today and the year, over the last few days.",
    ),
];

const WEATHER_VARIANTS: &[VariantInfo] = &[
    v(
        "current",
        "Current",
        "Temperature, condition and the feel of it.",
    ),
    v("forecast", "Forecast", "Today plus the next three days."),
    v("compact", "Compact", "An icon and a number."),
    v(
        "hourly",
        "Hourly",
        "The next twelve hours as a temperature curve.",
    ),
    v(
        "detail",
        "Details",
        "Feels like, high and low, rain, humidity and wind beside the reading.",
    ),
];

const SUN_VARIANTS: &[VariantInfo] = &[
    v(
        "arc",
        "Arc",
        "The sun on its road across the sky, both ends of the day under it.",
    ),
    v(
        "times",
        "Times",
        "Sunrise over sunset, a wave between them.",
    ),
    v("compact", "Compact", "Whichever comes next, and when."),
];

const NOTES_VARIANTS: &[VariantInfo] = &[
    v("sticky", "Sticky", "A tinted square in soft, round type."),
    v("lined", "Lined", "A ruled sheet that counts your words."),
    v(
        "headline",
        "Headline",
        "One line in display type, sized to fill the card.",
    ),
];

const TODO_VARIANTS: &[VariantInfo] = &[
    v("list", "List", "Everything, with a checkbox each."),
    v(
        "focus",
        "Focus",
        "The next thing, big, with done and later.",
    ),
];

const PALETTE_VARIANTS: &[VariantInfo] = &[
    v(
        "swatches",
        "Roles",
        "Six roles, each in its own shape. Click to copy.",
    ),
    v("ramp", "Ramp", "The accent walked down its tonal scale."),
    v(
        "scheme",
        "Scheme",
        "Four key colours, each a column of tones.",
    ),
];

const KDEC_VARIANTS: &[VariantInfo] = &[
    v(
        "card",
        "Card",
        "Battery, signal and a row of quick actions.",
    ),
    v(
        "compact",
        "Compact",
        "One row: the phone, its charge, a ring button.",
    ),
    v(
        "remote",
        "Remote",
        "What the phone is playing, and the quick actions.",
    ),
];

const TIMER_VARIANTS: &[VariantInfo] = &[
    v(
        "ring",
        "Countdown",
        "The nearest timer in a ring, or one-tap lengths to start one.",
    ),
    v(
        "pomodoro",
        "Pomodoro",
        "Focus and break phases, a dot for every round.",
    ),
    v(
        "stopwatch",
        "Stopwatch",
        "Hundredths in the accent, lap and reset beside it.",
    ),
];

const GLANCE_VARIANTS: &[VariantInfo] = &[
    v(
        "line",
        "On the wallpaper",
        "White type straight on the wallpaper, no card.",
    ),
    v("card", "Card", "The same two lines on a tonal card."),
];

const PHOTO_VARIANTS: &[VariantInfo] = &[
    v(
        "frame",
        "Frame",
        "The photo filling the card, its date on a chip.",
    ),
    v(
        "shape",
        "Shape",
        "Cut to an expressive shape, straight on the wallpaper.",
    ),
    v(
        "polaroid",
        "Print",
        "A print with the day it was taken written under it.",
    ),
];

const FETCH_VARIANTS: &[VariantInfo] = &[
    v(
        "card",
        "Card",
        "The Lucida mark, who you are, and a labelled list.",
    ),
    v(
        "terminal",
        "Terminal",
        "A prompt and the fetch printed under it in mono.",
    ),
];

const fn b(key: &'static str, label: &'static str) -> OptionInfo {
    OptionInfo {
        key,
        label,
        choices: None,
        variants: None,
    }
}

const fn bv(
    key: &'static str,
    label: &'static str,
    variants: &'static [&'static str],
) -> OptionInfo {
    OptionInfo {
        key,
        label,
        choices: None,
        variants: Some(variants),
    }
}

const fn c(key: &'static str, label: &'static str, choices: &'static [ChoiceInfo]) -> OptionInfo {
    OptionInfo {
        key,
        label,
        choices: Some(choices),
        variants: None,
    }
}

const fn cv(
    key: &'static str,
    label: &'static str,
    choices: &'static [ChoiceInfo],
    variants: &'static [&'static str],
) -> OptionInfo {
    OptionInfo {
        key,
        label,
        choices: Some(choices),
        variants: Some(variants),
    }
}

const fn ch(key: &'static str, label: &'static str) -> ChoiceInfo {
    ChoiceInfo { key, label }
}

const CLOCK_OPTIONS: &[OptionInfo] = &[
    c(
        "hourMode",
        "Hours",
        &[ch("auto", "Shell"), ch("12", "12"), ch("24", "24")],
    ),
    bv(
        "seconds",
        "Show seconds",
        &[
            "digital", "stack", "analog", "shape", "minimal", "world", "oval",
        ],
    ),
    bv("dot", "Seconds dot", &["dial"]),
    bv(
        "showDate",
        "Show the date",
        &[
            "digital", "stack", "analog", "shape", "minimal", "world", "oval", "dial",
        ],
    ),
    cv(
        "shape",
        "Shape",
        &[
            ch("cookie9", "Cookie"),
            ch("sunny", "Sunny"),
            ch("clover8", "Clover"),
            ch("pentagon", "Pentagon"),
            ch("flower", "Flower"),
        ],
        &["shape"],
    ),
    cv(
        "zones",
        "Cities",
        &[
            ch("eu", "Europe"),
            ch("us", "Americas"),
            ch("asia", "Asia"),
            ch("mine", "Yours"),
        ],
        &["world"],
    ),
];

const CALENDAR_OPTIONS: &[OptionInfo] = &[b("showMonthName", "Show the month")];

const PROGRESS_OPTIONS: &[OptionInfo] = &[cv(
    "span",
    "Counts",
    &[
        ch("day", "Day"),
        ch("week", "Week"),
        ch("month", "Month"),
        ch("year", "Year"),
    ],
    &["ring"],
)];

const SYSTEM_METERS: &[&'static str] = &["rings", "bars", "graph", "tiles", "compact"];

const SYSTEM_OPTIONS: &[OptionInfo] = &[
    bv("showCpu", "Processor", SYSTEM_METERS),
    bv("showRam", "Memory", SYSTEM_METERS),
    bv("showDisk", "Disk", SYSTEM_METERS),
    bv("showTemp", "Temperature", SYSTEM_METERS),
    bv(
        "showGpu",
        "Graphics, where the card reports it",
        SYSTEM_METERS,
    ),
    c(
        "interval",
        "Refresh",
        &[ch("1", "1s"), ch("2", "2s"), ch("5", "5s")],
    ),
];

const THERMAL_OPTIONS: &[OptionInfo] = &[
    b("showFans", "Fans"),
    bv("showControls", "Power profile and game mode", &["detail"]),
    c(
        "interval",
        "Refresh",
        &[ch("2", "2s"), ch("5", "5s"), ch("10", "10s")],
    ),
];

const NETWORK_OPTIONS: &[OptionInfo] = &[
    c(
        "units",
        "Units",
        &[ch("bytes", "MB/s"), ch("bits", "Mbit/s")],
    ),
    bv("showAddress", "Show addresses", &["detail"]),
    c(
        "interval",
        "Refresh",
        &[ch("1", "1s"), ch("2", "2s"), ch("5", "5s")],
    ),
];

const BATTERY_OPTIONS: &[OptionInfo] = &[
    b("showTime", "Time remaining"),
    b("warnLow", "Turn red under 20%"),
];

const TOGGLES_OPTIONS: &[OptionInfo] = &[c(
    "set",
    "Toggles",
    &[
        ch("connect", "Radios"),
        ch("evening", "Evening"),
        ch("sound", "Sound"),
    ],
)];

const MEDIA_OPTIONS: &[OptionInfo] = &[
    b("artTint", "Colours from the artwork"),
    b("showProgress", "Progress bar"),
    bv(
        "scroll",
        "Scroll long titles",
        &["card", "row", "pill", "capsule"],
    ),
];

const VISUALISER_OPTIONS: &[OptionInfo] = &[
    c(
        "density",
        "Detail",
        &[
            ch("wide", "Coarse"),
            ch("normal", "Normal"),
            ch("fine", "Fine"),
        ],
    ),
    c(
        "tint",
        "Bar colour",
        &[
            ch("accent", "Accent"),
            ch("gradient", "Gradient"),
            ch("mono", "White"),
        ],
    ),
    b("frost", "Frosted bars"),
    bv("rounded", "Rounded tips", &["bars", "mirror"]),
    bv("flip", "Hang from the top", &["bars", "wave"]),
    b("idleFade", "Hide when silent"),
];

const LYRICS_OPTIONS: &[OptionInfo] = &[
    b("card", "Card behind the words"),
    bv("outline", "Outline a word now and then", &["words"]),
    cv(
        "lines",
        "Lines",
        &[ch("one", "One"), ch("two", "Two")],
        &["words"],
    ),
    b("idleFade", "Hide without lyrics"),
];

const GAMES_OPTIONS: &[OptionInfo] = &[
    cv(
        "order",
        "Order",
        &[ch("recent", "Last played"), ch("name", "A–Z")],
        &["shelf", "list"],
    ),
    b("gameModeOnLaunch", "Game mode on launch"),
];

const SHORTCUTS_OPTIONS: &[OptionInfo] = &[c(
    "start",
    "Dock apps",
    &[ch("0", "1–4"), ch("4", "5–8"), ch("8", "9–12")],
)];

const GITHUB_OPTIONS: &[OptionInfo] = &[bv("months", "Month names", &["year"])];

const TODO_OPTIONS: &[OptionInfo] = &[b("hideDone", "Hide finished items")];

const PALETTE_OPTIONS: &[OptionInfo] = &[b("showHex", "Show hex values")];

const KDEC_OPTIONS: &[OptionInfo] = &[
    b("showShare", "Send file button"),
    b("showRing", "Ring button"),
    b("showClipboard", "Clipboard button"),
    bv("showBrowse", "Browse files button", &["card", "remote"]),
];

const TIMER_OPTIONS: &[OptionInfo] = &[cv(
    "presets",
    "Quick lengths",
    &[
        ch("1,5,10,25", "Short"),
        ch("5,15,30,60", "Long"),
        ch("3,4,8,12", "Kitchen"),
    ],
    &["ring"],
)];

const PHOTO_OPTIONS: &[OptionInfo] = &[
    c(
        "source",
        "Pictures from",
        &[
            ch("pictures", "Pictures"),
            ch("wallpapers", "Wallpapers"),
            ch("screenshots", "Screenshots"),
        ],
    ),
    c(
        "every",
        "Change every",
        &[
            ch("0", "Never"),
            ch("5", "5 min"),
            ch("15", "15 min"),
            ch("60", "Hour"),
        ],
    ),
    cv(
        "shape",
        "Shape",
        &[
            ch("cookie12", "Cookie"),
            ch("clover4", "Clover"),
            ch("arch", "Arch"),
            ch("circle", "Circle"),
        ],
        &["shape"],
    ),
    bv("showDate", "Show the date", &["frame"]),
];

impl WidgetKind {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Clock => "Clock",
            Self::Calendar => "Calendar",
            Self::Progress => "Progress",
            Self::System => "System",
            Self::Thermal => "Thermals",
            Self::Network => "Network",
            Self::Battery => "Battery",
            Self::Toggles => "Quick toggles",
            Self::Media => "Media",
            Self::Visualiser => "Visualiser",
            Self::Lyrics => "Lyrics",
            Self::Games => "Games",
            Self::Shortcuts => "Shortcuts",
            Self::Search => "Search",
            Self::Github => "GitHub",
            Self::Weather => "Weather",
            Self::Sun => "Sun",
            Self::Notes => "Notes",
            Self::Todo => "To-do",
            Self::Palette => "Palette",
            Self::KdeConnect => "Phone",
            Self::Timer => "Timer",
            Self::Glance => "At a Glance",
            Self::Photo => "Photo",
            Self::Fetch => "Fetch",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Self::Clock => "The time, in as much or as little detail as you want it.",
            Self::Calendar => "Where you are in the month, at a glance.",
            Self::Progress => "How much of the day, the week, the month and the year has gone.",
            Self::System => "Processor, memory and disk while you work.",
            Self::Thermal => "The graphics card, the fans, and how hot it is all running.",
            Self::Network => "Which connection you are on, and what is moving over it.",
            Self::Battery => "Charge, and how long it has left.",
            Self::Toggles => {
                "Wi-Fi, Bluetooth, Do not disturb and more, a tap away on the desktop."
            }
            Self::Media => "Whatever is playing, with its artwork.",
            Self::Visualiser => "Whatever is coming out of your speakers, drawn.",
            Self::Lyrics => {
                "The words of whatever is playing, in time with it. Looked up on lrclib.net."
            }
            Self::Games => "Your installed Steam games, one click from playing.",
            Self::Shortcuts => "Your dock's apps on shapes of their own, one tap from open.",
            Self::Search => "The launcher's search, kept on the desktop.",
            Self::Github => "Your contributions, the way your profile draws them.",
            Self::Weather => "Conditions now and over the next few days.",
            Self::Sun => "Sunrise, sunset and the daylight left, worked out where you are.",
            Self::Notes => "A scrap of paper that survives a reboot.",
            Self::Todo => "A short list you can tick off.",
            Self::Palette => "The colours the shell is currently built from.",
            Self::KdeConnect => "Phone status, battery, signal and quick controls via KDE Connect.",
            Self::Timer => "Countdowns, a pomodoro and a stopwatch, shared with the bar's clock.",
            Self::Glance => "The date and weather, and the one thing worth knowing now.",
            Self::Photo => "A frame that turns over your pictures on its own.",
            Self::Fetch => "Your machine, the way a fetch script prints it.",
        }
    }

    /// Material symbol drawn for this kind in menus and the panel list.
    /// GitHub has no Material symbol; the widget head uses `code` too.
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Clock => "schedule",
            Self::Calendar => "calendar_month",
            Self::Progress => "hourglass_top",
            Self::System => "speed",
            Self::Thermal => "thermostat",
            Self::Network => "swap_vert",
            Self::Battery => "battery_full",
            Self::Toggles => "tune",
            Self::Media => "music_note",
            Self::Visualiser => "equalizer",
            Self::Lyrics => "lyrics",
            Self::Games => "sports_esports",
            Self::Shortcuts => "apps",
            Self::Search => "search",
            Self::Github => "code",
            Self::Weather => "partly_cloudy_day",
            Self::Sun => "wb_sunny",
            Self::Notes => "sticky_note_2",
            Self::Todo => "checklist",
            Self::Palette => "palette",
            Self::KdeConnect => "smartphone",
            Self::Timer => "timer",
            Self::Glance => "wb_twilight",
            Self::Photo => "photo_library",
            Self::Fetch => "terminal",
        }
    }

    pub fn variants(self) -> &'static [VariantInfo] {
        match self {
            Self::Clock => CLOCK_VARIANTS,
            Self::Calendar => CALENDAR_VARIANTS,
            Self::Progress => PROGRESS_VARIANTS,
            Self::System => SYSTEM_VARIANTS,
            Self::Thermal => THERMAL_VARIANTS,
            Self::Network => NETWORK_VARIANTS,
            Self::Battery => BATTERY_VARIANTS,
            Self::Toggles => TOGGLES_VARIANTS,
            Self::Media => MEDIA_VARIANTS,
            Self::Visualiser => VISUALISER_VARIANTS,
            Self::Lyrics => LYRICS_VARIANTS,
            Self::Games => GAMES_VARIANTS,
            Self::Shortcuts => SHORTCUTS_VARIANTS,
            Self::Search => SEARCH_VARIANTS,
            Self::Github => GITHUB_VARIANTS,
            Self::Weather => WEATHER_VARIANTS,
            Self::Sun => SUN_VARIANTS,
            Self::Notes => NOTES_VARIANTS,
            Self::Todo => TODO_VARIANTS,
            Self::Palette => PALETTE_VARIANTS,
            Self::KdeConnect => KDEC_VARIANTS,
            Self::Timer => TIMER_VARIANTS,
            Self::Glance => GLANCE_VARIANTS,
            Self::Photo => PHOTO_VARIANTS,
            Self::Fetch => FETCH_VARIANTS,
        }
    }

    /// Variant metadata, falling back to the kind's first face.
    pub fn variant_info(self, variant: &str) -> VariantInfo {
        self.variants()
            .iter()
            .find(|info| info.id == variant)
            .copied()
            .unwrap_or_else(|| self.variants()[0])
    }

    /// Options the menu lists for a face: hidden entries omitted, `tone`
    /// excluded (the menu's Colour section owns it).
    pub fn options_for(self, variant: &str) -> Vec<OptionInfo> {
        let all: &[OptionInfo] = match self {
            Self::Clock => CLOCK_OPTIONS,
            Self::Calendar => CALENDAR_OPTIONS,
            Self::Progress => PROGRESS_OPTIONS,
            Self::System => SYSTEM_OPTIONS,
            Self::Thermal => THERMAL_OPTIONS,
            Self::Network => NETWORK_OPTIONS,
            Self::Battery => BATTERY_OPTIONS,
            Self::Toggles => TOGGLES_OPTIONS,
            Self::Media => MEDIA_OPTIONS,
            Self::Visualiser => VISUALISER_OPTIONS,
            Self::Lyrics => LYRICS_OPTIONS,
            Self::Games => GAMES_OPTIONS,
            Self::Shortcuts => SHORTCUTS_OPTIONS,
            Self::Search => &[],
            Self::Github => GITHUB_OPTIONS,
            Self::Weather => &[],
            Self::Sun => &[],
            Self::Notes => &[],
            Self::Todo => TODO_OPTIONS,
            Self::Palette => PALETTE_OPTIONS,
            Self::KdeConnect => KDEC_OPTIONS,
            Self::Timer => TIMER_OPTIONS,
            Self::Glance => &[],
            Self::Photo => PHOTO_OPTIONS,
            Self::Fetch => &[],
        };
        all.iter()
            .filter(|option| option.applies_to(variant))
            .cloned()
            .collect()
    }

    /// Search keywords beyond names and blurbs, for the panel search field.
    pub fn keywords(self) -> &'static str {
        match self {
            Self::Clock => "time watch hours",
            Self::Calendar => "date month week day agenda reminders",
            Self::Progress => "day week month year percent time left remaining countdown",
            Self::System => "cpu ram memory disk processor usage performance monitor",
            Self::Thermal => "temperature heat gpu fan cooling",
            Self::Network => "internet wifi ethernet speed download upload bandwidth",
            Self::Battery => "power charge laptop",
            Self::Toggles => "quick settings switches wifi bluetooth do not disturb dnd dark mode night light caffeine keep awake mute microphone",
            Self::Media => "music song player spotify mpris audio album",
            Self::Visualiser => "visualizer audio music sound cava spectrum bars",
            Self::Lyrics => "lyrics words karaoke song letra captions sing",
            Self::Games => "steam play gaming library",
            Self::Shortcuts => "apps launcher favourites favorites pinned dock icons open",
            Self::Search => "launcher find search bar web emoji clipboard wallpapers commands",
            Self::Github => "git contributions commits code streak heatmap",
            Self::Weather => "forecast temperature rain sun",
            Self::Sun => "sunrise sunset daylight dawn dusk day length",
            Self::Notes => "sticky memo text note write",
            Self::Todo => "tasks checklist list reminders",
            Self::Palette => "colours colors theme swatches material",
            Self::KdeConnect => "phone android mobile kde connect",
            Self::Timer => "pomodoro stopwatch countdown alarm focus",
            Self::Glance => "summary date weather next",
            Self::Photo => "pictures images gallery slideshow frame",
            Self::Fetch => "neofetch fastfetch system info terminal",
        }
    }

    /// Whether lowercase `query` turns up in this kind's searchable text.
    /// Every word must match somewhere; an empty query matches everything.
    pub fn matches_query(self, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        self.variants()
            .iter()
            .any(|variant| variant_matches_query(self, variant, query))
    }
}

fn kind_search_text(kind: WidgetKind) -> String {
    format!(
        "{} {} {} {}",
        kind.as_str(),
        kind.display_name(),
        kind.blurb(),
        kind.keywords()
    )
    .to_ascii_lowercase()
}

/// Whether every word of `query` turns up in one variant's searchable text.
pub fn variant_matches_query(kind: WidgetKind, variant: &VariantInfo, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let hay = format!(
        "{} {} {} {}",
        kind_search_text(kind),
        variant.id,
        variant.name,
        variant.blurb
    )
    .to_ascii_lowercase();
    query
        .split_whitespace()
        .all(|word| !word.is_empty() && hay.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_covers_every_kind_and_variant() {
        for kind in WidgetKind::ALL {
            assert!(!kind.variants().is_empty(), "{kind:?} has no variants");
            assert!(kind.supports_variant(kind.default_variant()));
            assert_eq!(kind.variants().len(), kind.variant_ids().len(), "{kind:?}");
            for (info, id) in kind.variants().iter().zip(kind.variant_ids()) {
                assert_eq!(info.id, *id, "{kind:?} variant order");
                assert!(kind.supports_variant(info.id));
                assert_eq!(kind.variant_info(info.id).id, info.id);
            }
            assert_eq!(kind.variant_info("bogus").id, kind.variants()[0].id);
            assert!(!kind.display_name().is_empty());
            assert!(!kind.blurb().is_empty());
            assert!(!kind.glyph().is_empty());
        }
    }

    #[test]
    fn options_filter_by_variant_like_lucid() {
        let clock_dial: Vec<&str> = WidgetKind::Clock
            .options_for("dial")
            .iter()
            .map(|option| option.key)
            .collect();
        assert!(clock_dial.contains(&"dot"));
        assert!(clock_dial.contains(&"showDate"));
        assert!(!clock_dial.contains(&"seconds"));
        assert!(!clock_dial.contains(&"shape"));
        assert!(!clock_dial.contains(&"tone"));

        let media_art: Vec<&str> = WidgetKind::Media
            .options_for("art")
            .iter()
            .map(|option| option.key)
            .collect();
        assert_eq!(media_art, vec!["artTint", "showProgress"]);

        assert!(WidgetKind::Glance.options_for("line").is_empty());
        assert!(WidgetKind::Notes.options_for("sticky").is_empty());
        assert!(WidgetKind::Fetch.options_for("card").is_empty());
        let vis_wave: Vec<&str> = WidgetKind::Visualiser
            .options_for("wave")
            .iter()
            .map(|option| option.key)
            .collect();
        assert!(vis_wave.contains(&"flip"));
        assert!(!vis_wave.contains(&"rounded"));
        let lyrics_words: Vec<&str> = WidgetKind::Lyrics
            .options_for("words")
            .iter()
            .map(|option| option.key)
            .collect();
        assert!(lyrics_words.contains(&"outline"));
        assert!(lyrics_words.contains(&"lines"));
        let lyrics_classic: Vec<&str> = WidgetKind::Lyrics
            .options_for("classic")
            .iter()
            .map(|option| option.key)
            .collect();
        assert!(!lyrics_classic.contains(&"outline"));
    }

    #[test]
    fn option_values_round_trip_through_setters() {
        let mut board = WidgetBoard::default();
        let uid = board
            .add_widget(WidgetKind::Clock, "digital", 0.0, 0.0, "")
            .unwrap();
        board.set_option(&uid, "hourMode", "24");
        board.set_option(&uid, "seconds", "true");
        board.set_option(&uid, "tone", "primary");
        let inst = board.instance(&uid).unwrap();
        assert_eq!(
            inst.option_value("hourMode"),
            Some(OptionValue::Choice("24".to_string()))
        );
        assert_eq!(inst.option_value("seconds"), Some(OptionValue::Bool(true)));
        assert_eq!(
            inst.option_value("tone"),
            Some(OptionValue::Choice("primary".to_string()))
        );
        assert_eq!(inst.option_value("bogus"), None);

        let photo = board
            .add_widget(WidgetKind::Photo, "frame", 0.0, 0.0, "")
            .unwrap();
        board.set_option(&photo, "source", "wallpapers");
        board.set_option(&photo, "showDate", "false");
        let photo_inst = board.instance(&photo).unwrap();
        assert_eq!(
            photo_inst.option_value("source"),
            Some(OptionValue::Choice("wallpapers".to_string()))
        );
        assert_eq!(
            photo_inst.option_value("showDate"),
            Some(OptionValue::Bool(false))
        );
    }

    #[test]
    fn panel_search_matches_names_blurbs_and_keywords() {
        assert!(WidgetKind::Clock.matches_query("time"));
        assert!(WidgetKind::Clock.matches_query("watch hours"));
        assert!(!WidgetKind::Clock.matches_query("banana"));
        assert!(WidgetKind::Media.matches_query("music"));
        assert!(WidgetKind::Visualiser.matches_query("cava"));
        assert!(WidgetKind::Github.matches_query("heatmap"));
        assert!(WidgetKind::Notes.matches_query("sticky memo"));
        assert!(WidgetKind::Fetch.matches_query("neofetch"));
        let wave = WidgetKind::Visualiser.variant_info("wave");
        assert!(variant_matches_query(
            WidgetKind::Visualiser,
            &wave,
            "curve"
        ));
        assert!(!variant_matches_query(
            WidgetKind::Visualiser,
            &wave,
            "banana"
        ));
    }
}
