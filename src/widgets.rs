// SPDX-License-Identifier: LicenseRef-Unknown
//! Native Lucid desktop widget model.

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;

mod board;
mod catalogue;
mod config;
mod data;
mod datetime;
mod edit;
mod extra;
mod system;
mod weather;

pub use board::*;
pub use catalogue::*;
pub use config::*;
pub use data::*;
pub use datetime::*;
pub use edit::*;
pub use extra::*;
pub use system::*;
pub use weather::*;

pub const DEFAULT_LAID_SCALE: f32 = 0.85;
pub const DESIGN_RADIUS_XL: f32 = 28.0;
pub const MAX_CONFIG_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_WEATHER_BYTES: u64 = 1024 * 1024;
pub const MAX_GITHUB_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_GITHUB_DAYS: usize = 800;
pub const MAX_OPTION_TEXT: usize = 64;
pub const MAX_USERNAME_LEN: usize = 39;
pub const VISUALISER_MIN_BANDS: usize = 6;
pub const VISUALISER_MAX_BANDS: usize = 320;
pub const MIN_WIDGET_W: f32 = 32.0;
pub const MAX_WIDGET_W: f32 = 7680.0;
pub const MIN_WIDGET_H: f32 = 24.0;
pub const MAX_WIDGET_H: f32 = 4320.0;
pub const MIN_ZOOM: f32 = 0.25;
pub const MAX_ZOOM: f32 = 4.0;
pub const MIN_LAID_SCALE: f32 = 0.5;
pub const MAX_LAID_SCALE: f32 = 2.0;
pub const MIN_POS: f32 = -10000.0;
pub const MAX_POS: f32 = 10000.0;

/// The reference canvas Lucid presets and saved widget boards are laid out on.
pub const LAYOUT_REF_W: f32 = 1920.0;
pub const LAYOUT_REF_H: f32 = 1080.0;
/// Lucid's widget-layer mask has twenty slots per output.
pub const MAX_WIDGETS: usize = 20;
pub const EDIT_MIN_ZOOM: f32 = 0.75;
pub const EDIT_MAX_ZOOM: f32 = 1.75;
pub const SNAP_MARGIN: f32 = 20.0;
pub const SNAP_GAP: f32 = 16.0;
pub const SNAP_THRESHOLD: f32 = 9.0;
pub const EDIT_GRIP_SIZE: f32 = 12.0;

#[cfg(test)]
mod tests {
    use super::*;

    const LIVE_CONFIG: &str = r#"{
      "nextId": 19, "boardFull": true, "laidScale": 0.85, "preset": "", "saved": [], "last": [], "stash": [],
      "instances": [
        {"uid":"w3","type":"calendar","variant":"month","wx":20,"wy":199,"bw":300,"bh":306,"pinned":false,"zoom":1,"zOrder":135,"screenName":"","opts":{"showMonthName":true,"tone":"auto"}},
        {"uid":"w4","type":"system","variant":"tiles","wx":240,"wy":517,"bw":280,"bh":220,"pinned":false,"zoom":1,"zOrder":133,"screenName":"","opts":{"showCpu":true,"showRam":true,"showDisk":true,"showTemp":false,"showGpu":false,"interval":"2","tone":"auto"}},
        {"uid":"w9","type":"media","variant":"shape","wx":20,"wy":483,"bw":236,"bh":300,"pinned":false,"zoom":1,"zOrder":138,"screenName":"","opts":{"artTint":true,"showProgress":true,"scroll":true,"tone":"auto"}},
        {"uid":"w11","type":"visualiser","variant":"bars","wx":0,"wy":987,"bw":1920,"bh":88,"pinned":false,"zoom":1,"zOrder":139,"screenName":"","opts":{"density":"wide","tint":"gradient","frost":false,"rounded":true,"flip":false,"idleFade":true,"tone":"auto"}},
        {"uid":"w14","type":"glance","variant":"line","wx":20,"wy":79,"bw":460,"bh":96,"pinned":false,"zoom":1,"zOrder":126,"screenName":"","opts":{"tone":"auto"}},
        {"uid":"w15","type":"github","variant":"year","wx":20,"wy":748,"bw":448,"bh":179,"pinned":false,"zoom":1,"zOrder":131,"screenName":"","opts":{"months":true,"user":"buwryme","tone":"auto"}},
        {"uid":"w18","type":"clock","variant":"stack","wx":291,"wy":229,"bw":220,"bh":236,"pinned":false,"zoom":1,"zOrder":128,"screenName":"","opts":{"hourMode":"auto","seconds":false,"dot":true,"showDate":true,"shape":"cookie9","zones":"eu","tone":"auto"}}
      ]
    }"#;

    const LIVE_WEATHER: &str = r#"{"key":"51.508,-0.128","at":1797606549469,"report":{"code":0,"tempC":10,"tempF":50,"feelsC":8,"feelsF":46,"humidity":79,"windKmph":9,"windMph":6,"uv":0,"isDay":true,"windDir":"SW","precip":0,"pressure":992,"pop":100,"sunrise":"2026-12-18T08:01","sunset":"2026-12-18T15:52","hours":[],"days":[]}}"#;

    fn live_board() -> WidgetBoard {
        WidgetBoard::parse(LIVE_CONFIG.as_bytes()).expect("live config parses")
    }

    #[test]
    fn parses_live_board_schema_and_options() {
        let board = live_board();
        assert!(board.board_full);
        assert!((board.laid_scale - 0.85).abs() < 1e-6);
        assert_eq!(board.instances.len(), 7);
        let ids: Vec<&str> = board.instances.iter().map(|i| i.uid.as_str()).collect();
        assert_eq!(ids, ["w3", "w4", "w9", "w11", "w14", "w15", "w18"]);
        let calendar = board.instance("w3").unwrap();
        assert_eq!(calendar.kind, WidgetKind::Calendar);
        assert_eq!(calendar.variant, "month");
        assert!(calendar.opts.show_month_name);
        assert_eq!(calendar.opts.tone, Tone::Auto);
        let system = board.instance("w4").unwrap();
        assert_eq!(system.opts.interval_ms, 2000);
        assert!(system.opts.show_cpu && system.opts.show_ram && system.opts.show_disk);
        assert!(!system.opts.show_temp && !system.opts.show_gpu);
        let media = board.instance("w9").unwrap();
        assert!(media.opts.art_tint && media.opts.show_progress && media.opts.scroll);
        let visualiser = board.instance("w11").unwrap();
        assert_eq!(visualiser.opts.density, Density::Wide);
        assert_eq!(visualiser.opts.tint, VisualiserTint::Gradient);
        assert!(!visualiser.opts.frost);
        assert!(visualiser.opts.rounded && !visualiser.opts.flip && visualiser.opts.idle_fade);
        let github = board.instance("w15").unwrap();
        assert_eq!(github.opts.user, "buwryme");
        assert!(github.opts.months);
        let clock = board.instance("w18").unwrap();
        assert_eq!(clock.opts.hour_mode, HourMode::Auto);
        assert_eq!(clock.opts.shape, "cookie9");
        assert_eq!(clock.opts.zones, "eu");
        assert!(clock.opts.show_date && clock.opts.dot && !clock.opts.seconds);
    }

    #[test]
    fn layouts_match_live_lucid_geometry() {
        let board = live_board();
        let layouts = board.layouts(1920.0, 1080.0, 1.0);
        let by_id = |uid: &str| layouts.iter().find(|l| l.uid == uid).unwrap();
        let calendar = by_id("w3");
        assert_eq!(
            (calendar.x, calendar.y, calendar.w, calendar.h),
            (20.0, 199.0, 255.0, 260.0)
        );
        assert_eq!(calendar.radius, 24.0);
        let system = by_id("w4");
        assert_eq!(
            (system.x, system.y, system.w, system.h),
            (240.0, 517.0, 238.0, 187.0)
        );
        let media = by_id("w9");
        assert_eq!(
            (media.x, media.y, media.w, media.h),
            (20.0, 483.0, 201.0, 255.0)
        );
        assert!(media.bare);
        // The visualiser is hand-resizable, so laidScale does not shrink its stored box.
        let visualiser = by_id("w11");
        assert_eq!(
            (visualiser.x, visualiser.y, visualiser.w, visualiser.h),
            (0.0, 987.0, 1920.0, 88.0)
        );
        let glance = by_id("w14");
        assert_eq!(
            (glance.x, glance.y, glance.w, glance.h),
            (20.0, 79.0, 391.0, 82.0)
        );
        assert!(glance.bare);
        let github = by_id("w15");
        assert_eq!(
            (github.x, github.y, github.w, github.h),
            (20.0, 748.0, 381.0, 152.0)
        );
        let clock = by_id("w18");
        assert_eq!(
            (clock.x, clock.y, clock.w, clock.h),
            (291.0, 229.0, 187.0, 201.0)
        );
        // zOrder ordering for painting: 126,128,131,133,135,138,139.
        let order: Vec<&str> = layouts.iter().map(|l| l.uid.as_str()).collect();
        assert_eq!(order, ["w14", "w18", "w15", "w4", "w3", "w9", "w11"]);
    }

    #[test]
    fn layout_clamps_offscreen_and_applies_zoom() {
        let board = live_board();
        let mut inst = board.instance("w3").unwrap().clone();
        inst.wx = 5000.0;
        inst.wy = -400.0;
        inst.zoom = 1.25;
        let layout = board.layout_of(&inst, 1920.0, 1080.0, 1.0);
        // 255 * 1.25 = 318.75 -> 319; 260 * 1.25 = 325
        assert_eq!((layout.w, layout.h), (319.0, 325.0));
        assert_eq!(layout.x, 1920.0 - 319.0);
        assert_eq!(layout.y, 0.0);
        // A card wider than the screen pins to the top-left rather than going negative.
        inst.wx = 50.0;
        inst.wy = 50.0;
        inst.zoom = 4.0;
        let huge = board.layout_of(&inst, 320.0, 200.0, 1.0);
        assert_eq!((huge.x, huge.y), (0.0, 0.0));
    }

    #[test]
    fn config_is_tolerant_and_bounded() {
        let json = r#"{
          "laidScale": 9, "instances": [
            {"uid":"a","type":"unknown","wx":0,"wy":0,"bw":100,"bh":100},
            {"uid":"a","type":"clock","variant":"stack","wx":1,"wy":2,"bw":220,"bh":236},
            {"uid":"a","type":"clock","variant":"stack","wx":1,"wy":2,"bw":220,"bh":236},
            {"uid":"b","type":"visualiser","variant":"bogus","wx":-50,"wy":-99999,"bw":1,"bh":1,"zoom":99,"opts":{"density":"wide","tint":"gradient"}},
            {"uid":"","type":"glance"},
            {"uid":"c","type":"github","opts":{"user":"  buwryme!! x "}},
            {"uid":"d","type":"clock","opts":{"hourMode":"24","tone":"tertiary"}},
            null
          ]
        }"#;
        let board = WidgetBoard::parse(json.as_bytes()).unwrap();
        assert_eq!(board.laid_scale, MAX_LAID_SCALE);
        // duplicate uid skipped, empty uid skipped, unknown skipped, null skipped
        let ids: Vec<&str> = board.instances.iter().map(|i| i.uid.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c", "d"]);
        let clock = board.instance("a").unwrap();
        assert_eq!(clock.variant, "stack");
        let vis = board.instance("b").unwrap();
        assert_eq!(vis.variant, "bars");
        assert_eq!(vis.bw, MIN_WIDGET_W);
        assert_eq!(vis.bh, MIN_WIDGET_H);
        assert_eq!(vis.wx, -50.0);
        assert_eq!(vis.wy, MIN_POS);
        assert_eq!(vis.zoom, MAX_ZOOM);
        assert_eq!(vis.opts.density, Density::Wide);
        assert_eq!(vis.opts.tint, VisualiserTint::Gradient);
        let github = board.instance("c").unwrap();
        assert_eq!(github.opts.user, "buwrymex");
        let clock_d = board.instance("d").unwrap();
        assert_eq!(clock_d.opts.hour_mode, HourMode::TwentyFour);
        assert_eq!(clock_d.opts.tone, Tone::Tertiary);
        assert!(WidgetBoard::parse(b"not json").is_err());
        assert!(WidgetBoard::parse(b"[]").is_err());
    }

    #[test]
    fn parses_weather_cache_and_formats() {
        let weather = WeatherInfo::parse_cache(LIVE_WEATHER.as_bytes()).unwrap();
        assert_eq!(weather.temp_c, 10);
        assert_eq!(weather.temp_f, 50);
        assert_eq!(weather.code, 0);
        assert!(weather.is_day);
        assert_eq!(weather.sunrise_minute, Some(8 * 60 + 1));
        assert_eq!(weather.sunset_minute, Some(15 * 60 + 52));
        assert_eq!(weather.pop, 100);
        assert_eq!(weather.temp_text(true), "10°");
        assert_eq!(weather.temp_text(false), "50°");
        assert_eq!(weather.icon_name(false), "wb_sunny");
        assert_eq!(weather.icon_name(true), "bedtime");
        assert_eq!(format_clock_minute(15 * 60 + 52, false), "3:52 PM");
        assert_eq!(format_clock_minute(15 * 60 + 52, true), "15:52");
        let f_only = WeatherInfo::parse_cache(br#"{"report":{"tempF":50}}"#).unwrap();
        assert_eq!(f_only.temp_c, 10);
        let c_only = WeatherInfo::parse_cache(br#"{"tempC":0,"code":71,"isDay":false}"#).unwrap();
        assert_eq!(c_only.temp_f, 32);
        assert_eq!(c_only.icon_name(true), "weather_snowy");
        assert!(WeatherInfo::parse_cache(b"{}").is_err());
    }

    #[test]
    fn weather_kinds_match_lucid_kindfor_bands() {
        // Day/night variants for the clear and partly bands.
        assert_eq!(weather_kind(0).icon_name(false), "wb_sunny");
        assert_eq!(weather_kind(0).icon_name(true), "bedtime");
        for code in 1..=3 {
            assert_eq!(weather_kind(code).icon_name(false), "partly_cloudy_day");
            assert_eq!(weather_kind(code).icon_name(true), "partly_cloudy_night");
        }
        // Sequential Lucid thresholds, including codes the old WMO
        // ranges left to the cloud fallback.
        assert_eq!(weather_kind(4).icon_name(false), "foggy");
        assert_eq!(weather_kind(45).icon_name(false), "foggy");
        assert_eq!(weather_kind(48).icon_name(false), "foggy");
        assert_eq!(weather_kind(49).icon_name(false), "rainy");
        assert_eq!(weather_kind(53).icon_name(false), "rainy");
        assert_eq!(weather_kind(67).icon_name(false), "rainy");
        assert_eq!(weather_kind(68).icon_name(false), "weather_snowy");
        assert_eq!(weather_kind(75).icon_name(false), "weather_snowy");
        assert_eq!(weather_kind(80).icon_name(false), "rainy");
        assert_eq!(weather_kind(85).icon_name(false), "weather_snowy");
        assert_eq!(weather_kind(87).icon_name(false), "thunderstorm");
        assert_eq!(weather_kind(96).icon_name(false), "thunderstorm");
        assert_eq!(weather_kind(100).icon_name(false), "cloud");
        assert_eq!(weather_kind(999).icon_name(false), "cloud");
    }

    #[test]
    fn date_math_known_dates() {
        let dec18 = DateTime::new(2026, 12, 18, 15, 9, 0).unwrap();
        assert_eq!(dec18.weekday(), 4); // Friday, Monday = 0
        assert_eq!(dec18.weekday_name(), "Friday");
        assert_eq!(dec18.month_name(), "December");
        assert_eq!(dec18.short_weekday_name(), "Fri");
        // 2026-12-18T15:09:00Z round trip
        let unix = dec18.naive_unix_seconds();
        assert_eq!(DateTime::from_unix(unix, 0), dec18);
        assert_eq!(
            DateTime::from_unix(unix, 60),
            DateTime::new(2026, 12, 18, 16, 9, 0).unwrap()
        );
        assert_eq!(
            DateTime::from_unix(0, 0),
            DateTime::new(1970, 1, 1, 0, 0, 0).unwrap()
        );
        assert_eq!(DateTime::new(1970, 1, 1, 0, 0, 0).unwrap().weekday(), 3);
        assert!(DateTime::new(2026, 2, 29, 0, 0, 0).is_none());
        assert!(DateTime::new(2024, 2, 29, 0, 0, 0).is_some());
        let feb28 = DateTime::new(2024, 2, 28, 0, 0, 0).unwrap();
        assert_eq!(feb28.add_days(1).day, 29);
        assert_eq!(feb28.add_days(2).month, 3);
    }

    #[test]
    fn calendar_month_grid_matches_december_2026() {
        let today = DateTime::new(2026, 12, 18, 9, 0, 0).unwrap();
        let marks = [DateMark {
            year: 2026,
            month: 12,
            day: 20,
        }];
        let cells = month_cells(2026, 12, today, true, &marks);
        assert_eq!(cells.len(), 42);
        // Monday-first: Nov 30 leads, Dec 1 is index 1, Dec 18 is index 18.
        assert_eq!((cells[0].month, cells[0].day), (11, 30));
        assert!(cells[0].other_month);
        assert_eq!((cells[1].month, cells[1].day), (12, 1));
        assert_eq!((cells[18].month, cells[18].day), (12, 18));
        assert!(cells[18].today && !cells[18].other_month);
        assert!(cells[20].marked);
        assert_eq!(cells.iter().filter(|c| c.today).count(), 1);
        // Sunday-first starts on Nov 29.
        let sunday = month_cells(2026, 12, today, false, &[]);
        assert_eq!((sunday[0].month, sunday[0].day), (11, 29));
        assert_eq!(sunday.iter().position(|c| c.today).unwrap(), 19);
    }

    #[test]
    fn week_and_clock_helpers() {
        let today = DateTime::new(2026, 12, 18, 15, 9, 0).unwrap();
        let week = week_cells(today, true, &[]);
        assert_eq!(week.len(), 7);
        assert_eq!((week[0].month, week[0].day), (12, 14));
        assert_eq!((week[4].day, week[4].today), (18, true));
        assert_eq!((week[6].month, week[6].day), (12, 20));
        let sunday_week = week_cells(today, false, &[]);
        assert_eq!(sunday_week[0].day, 13);
        assert_eq!(clock_hour_text(today, false), "3");
        assert_eq!(clock_hour_text(today, true), "15");
        assert_eq!(clock_minute_text(today), "09");
        assert!(clock_use_24h(HourMode::Auto, false) == false);
        assert!(clock_use_24h(HourMode::Auto, true));
        assert!(clock_use_24h(HourMode::Twelve, true) == false);
        assert!(clock_use_24h(HourMode::TwentyFour, false));
    }

    #[test]
    fn glance_context_priority_matches_lucid() {
        let mut data = WidgetData::at(DateTime::new(2026, 12, 18, 15, 9, 0).unwrap());
        data.weather = Some(WeatherInfo::parse_cache(LIVE_WEATHER.as_bytes()).unwrap());
        data.use_24h = false;
        assert_eq!(data.glance_context().unwrap().1, "Sunset 3:52 PM");
        // Playing media wins over sunset.
        data.media = Some(MediaInfo {
            title: "yes, and?".to_string(),
            artist: "Ariana Grande".to_string(),
            playing: true,
            ..MediaInfo::default()
        });
        assert_eq!(
            data.glance_context().unwrap(),
            ("music_note", "yes, and? · Ariana Grande".to_string())
        );
        // Paused media falls through to sunset.
        data.media.as_mut().unwrap().playing = false;
        assert_eq!(data.glance_context().unwrap().1, "Sunset 3:52 PM");
        // Low battery wins over weather.
        data.battery = Some(BatteryInfo {
            percent: 15,
            charging: false,
            present: true,
            state: BatteryState::Discharging,
            ..Default::default()
        });
        assert_eq!(
            data.glance_context().unwrap(),
            ("battery_alert", "15% battery left".to_string())
        );
        data.battery.as_mut().unwrap().charging = true;
        data.battery.as_mut().unwrap().state = BatteryState::Charging;
        assert_eq!(data.glance_context().unwrap().1, "Sunset 3:52 PM");
        // Upcoming event wins over everything.
        data.agenda_next = Some(AgendaEvent {
            title: "Team call".to_string(),
            when: DateTime::new(2026, 12, 18, 15, 34, 0).unwrap(),
            time_label: String::new(),
        });
        assert_eq!(
            data.glance_context().unwrap(),
            ("event", "Team call · in 25 min".to_string())
        );
        // Rain after sunset when sunset has passed.
        data.agenda_next = None;
        data.battery = None;
        data.use_24h = true;
        data.now = DateTime::new(2026, 12, 18, 18, 0, 0).unwrap();
        assert_eq!(
            data.glance_context().unwrap(),
            ("umbrella", "100% chance of rain today".to_string())
        );
    }

    #[test]
    fn parses_github_answer_and_errors() {
        let answer = r#"{"ok":true,"user":"buwryme","total":42,"streak":3,"longest":11,"days":[["2026-12-16",0,0],["2026-12-17",5,2],["2026-12-18",12,4]],"stale":false}"#;
        let status = GithubStatus::from_answer(answer.as_bytes(), "buwryme");
        let GithubStatus::Ready(report) = status else {
            panic!("expected ready")
        };
        assert_eq!(report.user, "buwryme");
        assert_eq!(report.total, 42);
        assert_eq!(report.days.len(), 3);
        assert_eq!(report.days[1].month, 12);
        assert_eq!(report.days[2].level, 4);
        // User mismatch keeps the previous answer hidden behind Loading.
        assert_eq!(
            GithubStatus::from_answer(answer.as_bytes(), "someone"),
            GithubStatus::Loading
        );
        assert_eq!(
            GithubStatus::from_answer(br#"{"ok":false,"error":"notfound","user":"x"}"#, "x"),
            GithubStatus::Error(GithubError::NotFound)
        );
        assert_eq!(
            GithubStatus::from_answer(br#"{"ok":false,"error":"invalid"}"#, "x"),
            GithubStatus::Error(GithubError::Invalid)
        );
        assert_eq!(
            GithubStatus::from_answer(br#"{"ok":false,"error":"offline"}"#, "x"),
            GithubStatus::Error(GithubError::Offline)
        );
        assert_eq!(
            GithubStatus::from_answer(b"nope", "x"),
            GithubStatus::Error(GithubError::Parse)
        );
        assert_eq!(
            GithubError::NotFound.message("buwryme"),
            "No GitHub user called buwryme"
        );
        // Missing level is derived from count.
        let derived =
            GithubReport::parse_answer(br#"{"ok":true,"user":"u","days":[["2026-01-01",7]]}"#)
                .unwrap();
        assert_eq!(derived.days[0].level, 3);
        assert_eq!(derived.total, 7);
    }

    #[test]
    fn visualiser_folding_and_counts() {
        assert_eq!(visualiser_bar_count(1920.0, Density::Wide), 107);
        assert_eq!(visualiser_bar_count(1920.0, Density::Normal), 213);
        assert_eq!(visualiser_bar_count(1920.0, Density::Fine), 320);
        assert_eq!(visualiser_bar_count(10.0, Density::Wide), 6);
        let folded = fold_visualiser_levels(&[0.1, 0.9, 0.3, 0.4], 2);
        assert_eq!(folded.len(), 2);
        assert!((folded[0] - 0.9).abs() < 1e-6);
        assert!((folded[1] - 0.4).abs() < 1e-6);
        assert_eq!(fold_visualiser_levels(&[], 3), vec![0.0, 0.0, 0.0]);
        assert_eq!(fold_visualiser_levels(&[f32::NAN, 2.0], 2), vec![0.0, 1.0]);
    }

    #[test]
    fn system_parsers_are_pure() {
        let prev = CpuTimes::parse_proc_stat("cpu  100 0 100 800 0 0 0 0\ncpu0 1 2 3 4\n").unwrap();
        let curr = CpuTimes::parse_proc_stat("cpu  150 0 150 900 0 0 0 0\n").unwrap();
        assert_eq!(
            prev,
            CpuTimes {
                idle: 800,
                total: 1000
            }
        );
        assert_eq!(
            curr,
            CpuTimes {
                idle: 900,
                total: 1200
            }
        );
        let pct = prev.percent_since(curr).unwrap();
        assert!((pct - 0.5).abs() < 1e-6);
        assert!(prev.percent_since(prev).is_none());
        let mem = parse_meminfo(
            "MemTotal:       16384 kB\nMemFree:         1000 kB\nMemAvailable:    8192 kB\n",
        );
        assert_eq!(mem, Some((16384, 8192)));
        let mem_fallback =
            parse_meminfo("MemTotal: 1000 kB\nMemFree: 200 kB\nBuffers: 100 kB\nCached: 100 kB\n");
        assert_eq!(mem_fallback, Some((1000, 400)));
        let df = parse_df_pk("Filesystem     1024-blocks     Used Available Capacity Mounted on\n/dev/nvme0n1p2    460000000 220000000 240000000      48% /\n");
        assert_eq!(df, Some((220_000_000, 240_000_000, 460_000_000)));
    }

    #[test]
    fn media_progress_and_plural() {
        let media = MediaInfo {
            position_secs: 30.0,
            duration_secs: 120.0,
            ..MediaInfo::default()
        };
        assert!((media.progress() - 0.25).abs() < 1e-6);
        assert_eq!(MediaInfo::default().progress(), 0.0);
        assert_eq!(plural(1, "contribution", "contributions"), "1 contribution");
        assert_eq!(
            plural(5, "contribution", "contributions"),
            "5 contributions"
        );
        assert_eq!(Tone::parse("bogus").resolve(Tone::Primary), Tone::Primary);
    }

    #[test]
    fn layouts_scale_to_small_and_large_outputs_without_overlap() {
        let board = live_board();
        // 1280x800 previously clamped GitHub (y 748) up under Media (y 483..738).
        for (sw, sh) in [
            (1280.0_f32, 800.0_f32),
            (1024.0, 768.0),
            (1366.0, 768.0),
            (800.0, 600.0),
            (1920.0, 1080.0),
            (2560.0, 1440.0),
            (3840.0, 2160.0),
        ] {
            let layouts = board.layouts(sw, sh, 1.0);
            assert_eq!(layouts.len(), 7);
            for layout in &layouts {
                assert!(
                    layout.x >= -0.01
                        && layout.y >= -0.01
                        && layout.x + layout.w <= sw + 0.01
                        && layout.y + layout.h <= sh + 0.01,
                    "{sw}x{sh}: {} out of bounds {:?}",
                    layout.uid,
                    (layout.x, layout.y, layout.w, layout.h)
                );
                assert!(layout.radius > 0.0);
            }
            for i in 0..layouts.len() {
                for j in i + 1..layouts.len() {
                    let a = &layouts[i];
                    let b = &layouts[j];
                    let overlap_x = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
                    let overlap_y = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
                    assert!(
                        !(overlap_x > 0.01 && overlap_y > 0.01),
                        "{sw}x{sh}: {} {:?} overlaps {} {:?}",
                        a.uid,
                        (a.x, a.y, a.w, a.h),
                        b.uid,
                        (b.x, b.y, b.w, b.h)
                    );
                }
            }
            let media = layouts.iter().find(|l| l.uid == "w9").unwrap();
            let github = layouts.iter().find(|l| l.uid == "w15").unwrap();
            assert!(
                github.y >= media.y + media.h - 0.01 || github.x >= media.x + media.w - 0.01,
                "{sw}x{sh}: GitHub overlaps Media"
            );
        }
        assert!((screen_fit_scale(1920.0, 1080.0) - 1.0).abs() < 1e-6);
        assert!((screen_fit_scale(1280.0, 800.0) - (1280.0 / 1920.0)).abs() < 1e-6);
    }

    #[test]
    fn board_roundtrips_and_persists_atomically() {
        let board = live_board();
        let text = board.to_json_string().unwrap();
        assert!(text.contains("\"nextId\""));
        assert!(text.contains("\"boardFull\""));
        assert!(text.contains("\"instances\""));
        let parsed = WidgetBoard::parse(text.as_bytes()).unwrap();
        assert_eq!(parsed.instances, board.instances);
        assert_eq!(parsed.laid_scale, board.laid_scale);
        assert_eq!(parsed.next_id, board.next_id);
        assert_eq!(parsed.board_full, board.board_full);

        let seq = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("bwliss-widget-test-{}-{seq}", std::process::id()));
        let path = dir.join("widgets.json");
        board.save_to(&path).unwrap();
        let loaded = WidgetBoard::load_from(&path).unwrap();
        assert_eq!(loaded.instances, board.instances);
        let raw = std::fs::read_to_string(&path).unwrap();
        let value: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(value["boardFull"], Value::Bool(true));
        assert_eq!(value["instances"].as_array().unwrap().len(), 7);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn board_edit_operations_match_lucid_rules() {
        let mut board = WidgetBoard::default();
        let uid = board
            .add_widget(WidgetKind::Clock, "digital", 40.0, 60.0, "")
            .unwrap();
        assert_eq!(uid, "w1");
        assert_eq!(board.instance(&uid).unwrap().variant, "digital");
        assert_eq!(board.instance(&uid).unwrap().bw, 280.0);
        // Invalid variant falls back to the kind default.
        let vis = board
            .add_widget(WidgetKind::Visualiser, "bogus", 0.0, 800.0, "HDMI-A-1")
            .unwrap();
        assert_eq!(board.instance(&vis).unwrap().variant, "bars");
        assert!(board.set_size(&vis, 10.0, 99999.0));
        let vis_inst = board.instance(&vis).unwrap();
        assert_eq!(vis_inst.bw, 120.0);
        assert_eq!(vis_inst.bh, 900.0);
        assert!(board.set_position(&vis, -50000.0, 123.4));
        assert_eq!(board.instance(&vis).unwrap().wx, MIN_POS);
        assert_eq!(board.instance(&vis).unwrap().wy, 123.0);
        assert!(board.set_variant(&uid, "analog"));
        assert_eq!(board.instance(&uid).unwrap().variant, "analog");
        assert!(board.set_variant(&uid, "nonsense") == false);
        assert!(board.cycle_variant(&uid));
        assert_ne!(board.instance(&uid).unwrap().variant, "analog");
        assert!(board.set_zoom(&vis, 9.0));
        assert_eq!(board.instance(&vis).unwrap().zoom, EDIT_MAX_ZOOM);
        assert!(board.set_zoom(&vis, 0.0));
        assert_eq!(board.instance(&vis).unwrap().zoom, EDIT_MIN_ZOOM);
        assert!(board.toggle_pinned(&uid));
        assert!(board.instance(&uid).unwrap().pinned);
        assert!(board.set_option(&uid, "seconds", "true"));
        assert!(board.instance(&uid).unwrap().opts.seconds);
        assert!(board.set_option(&uid, "hourMode", "24"));
        assert_eq!(
            board.instance(&uid).unwrap().opts.hour_mode,
            HourMode::TwentyFour
        );
        assert!(board.raise_widget(&uid));
        let z = board.instance(&uid).unwrap().z_order;
        assert!(z > board.instance(&vis).unwrap().z_order);
        assert!(board.remove_widget(&vis));
        assert!(board.instance(&vis).is_none());
        // Capacity is Lucid's 20 cards.
        while board.instances.len() < MAX_WIDGETS {
            assert!(board
                .add_widget(WidgetKind::Glance, "line", 0.0, 0.0, "")
                .is_some());
        }
        assert!(board
            .add_widget(WidgetKind::Glance, "line", 0.0, 0.0, "")
            .is_none());
    }

    #[test]
    fn snapping_matches_lucid_candidates_and_gap() {
        let other = (400.0, 300.0, 200.0, 100.0);
        // Left edge snaps to the other card's right edge + 16px gap.
        let s = snap_widget_position(1920.0, 1080.0, 100.0, 80.0, 617.0, 500.0, &[other], true);
        assert!((s.x - 616.0).abs() < 1e-3);
        assert_eq!(s.guide_x, None);
        // Right edge aligns with other card's right edge and shows a guide.
        let s = snap_widget_position(1920.0, 1080.0, 100.0, 80.0, 497.0, 500.0, &[other], true);
        assert!((s.x - 500.0).abs() < 1e-3);
        assert_eq!(s.guide_x, Some(600.0));
        // Screen margin and centre candidates.
        let s = snap_widget_position(1920.0, 1080.0, 100.0, 80.0, 23.0, 495.0, &[], true);
        assert_eq!(s.x, 20.0);
        assert_eq!(s.guide_x, Some(20.0));
        assert!((s.y - 500.0).abs() < 1e-3);
        assert_eq!(s.guide_y, Some(540.0));
        // Clamps to the board even with snapping disabled.
        let off = snap_widget_position(800.0, 600.0, 100.0, 80.0, -50.0, 900.0, &[], false);
        assert_eq!((off.x, off.y), (0.0, 520.0));
        assert_eq!((off.guide_x, off.guide_y), (None, None));
    }

    #[test]
    fn edit_state_hit_tests_drags_resizes_and_persists() {
        let mut board = WidgetBoard::parse(
            br#"{"laidScale":0.85,"instances":[
                {"uid":"v","type":"visualiser","variant":"bars","wx":100,"wy":100,"bw":400,"bh":100,"zOrder":1},
                {"uid":"c","type":"clock","variant":"stack","wx":700,"wy":100,"bw":220,"bh":236,"zOrder":2}
            ]}"#,
        )
        .unwrap();
        let mut edit = WidgetEditState::new();
        assert_eq!(
            edit.hit_test(&board, 120.0, 120.0, 1920.0, 1080.0, 1.0),
            EditHit::Widget {
                uid: "v".to_string(),
                locked: false
            }
        );
        edit.enter(&board, 1920.0, 1080.0);
        assert!(edit.is_active());
        let hit = edit.begin_pointer(&mut board, 120.0, 120.0, 1920.0, 1080.0, 1.0);
        assert!(matches!(hit, EditHit::Widget { uid, .. } if uid == "v"));
        assert_eq!(edit.drag_uid(), Some("v"));
        assert_eq!(edit.selected.as_deref(), Some("v"));
        assert!(edit.pointer_motion(&mut board, 220.0, 180.0));
        assert_eq!(board.instance("v").unwrap().wx, 200.0);
        assert_eq!(board.instance("v").unwrap().wy, 160.0);
        assert!(edit.pointer_release(&board));
        assert!(edit.guide_x.is_none());

        // Bottom-right grip resize on the selected visualiser.
        let hit = edit.begin_pointer(&mut board, 600.0, 260.0, 1920.0, 1080.0, 1.0);
        assert_eq!(
            hit,
            EditHit::Resize {
                uid: "v".to_string(),
                handle: ResizeHandle::BottomRight
            }
        );
        assert!(edit.pointer_motion(&mut board, 700.0, 300.0));
        let v = board.instance("v").unwrap();
        assert_eq!((v.bw, v.bh), (500.0, 140.0));
        assert_eq!((v.wx, v.wy), (200.0, 160.0));
        edit.pointer_release(&board);

        // Locked cards ignore drags.
        assert!(board.set_pinned("c", true));
        let locked = edit.begin_pointer(&mut board, 720.0, 120.0, 1920.0, 1080.0, 1.0);
        assert!(matches!(locked, EditHit::Widget { locked: true, .. }));
        assert!(!edit.is_dragging());
        assert_eq!(board.instance("c").unwrap().wx, 700.0);

        // Add/remove/configure and revert restore the entry snapshot.
        let d = edit
            .add_widget(&mut board, WidgetKind::Glance, "line", 40.0, 40.0, "")
            .unwrap();
        assert_eq!(edit.selected.as_deref(), Some(d.as_str()));
        assert!(edit.configure(Some(&d)));
        assert!(edit.remove_selected(&mut board));
        assert!(board.instance(&d).is_none());
        assert!(edit.revert(&mut board));
        assert_eq!(board.instances.len(), 2);
        assert_eq!(board.instance("v").unwrap().bw, 400.0);

        // Save/load through a temp path, then exit clears transient state.
        let seq = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("bwliss-edit-test-{}-{seq}", std::process::id()));
        let path = dir.join("widgets.json");
        edit.save_to(&board, &path).unwrap();
        assert_eq!(
            WidgetBoard::load_from(&path).unwrap().instances,
            board.instances
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert!(edit.exit());
        assert!(!edit.is_active());
        assert!(edit.selected.is_none());
    }

    #[test]
    fn visualiser_data_accepts_external_bars_bounded() {
        let mut data = WidgetData::default();
        assert!(data.set_visualiser_levels(&[0.2, 1.5, f32::NAN], true));
        assert_eq!(data.visualiser.levels, vec![0.2, 1.0, 0.0]);
        assert!(data.visualiser.active);
        assert!(!data.set_visualiser_levels(&[0.2, 1.0, 0.0], true));
        assert!(data.set_visualiser_levels(&[0.0; 4], false));
        assert!(!data.visualiser.active);
        let many = vec![0.5; VISUALISER_MAX_BANDS + 20];
        assert!(data.set_visualiser_levels(&many, true));
        assert_eq!(data.visualiser.levels.len(), VISUALISER_MAX_BANDS);
        let next = VisualiserData {
            levels: vec![0.9],
            active: true,
            fresh: true,
        };
        assert!(data.apply_visualiser(next.clone()));
        assert_eq!(data.visualiser, next);
        assert!(!data.apply_visualiser(next));
    }

    #[test]
    fn catalogue_is_complete_lucid_parity() {
        assert_eq!(WidgetKind::ALL.len(), 25);
        let expected: &[(WidgetKind, &[&str])] = &[
            (
                WidgetKind::Clock,
                &[
                    "digital", "stack", "analog", "shape", "minimal", "world", "oval", "dial",
                    "poster",
                ],
            ),
            (WidgetKind::Calendar, &["month", "week", "today", "agenda"]),
            (WidgetKind::Progress, &["ring", "bars", "dots"]),
            (
                WidgetKind::System,
                &["rings", "bars", "graph", "tiles", "network", "compact"],
            ),
            (WidgetKind::Thermal, &["detail", "rings", "compact"]),
            (WidgetKind::Network, &["graph", "detail", "compact"]),
            (WidgetKind::Battery, &["ring", "bar", "detail", "devices"]),
            (WidgetKind::Toggles, &["shapes", "row", "tiles"]),
            (
                WidgetKind::Media,
                &[
                    "card", "row", "art", "disc", "pill", "orbit", "shape", "capsule",
                ],
            ),
            (WidgetKind::Visualiser, &["bars", "mirror", "wave"]),
            (WidgetKind::Lyrics, &["words", "karaoke", "classic"]),
            (WidgetKind::Games, &["shelf", "hero", "list"]),
            (WidgetKind::Shortcuts, &["shapes", "row", "folder"]),
            (WidgetKind::Search, &["pill", "bar"]),
            (WidgetKind::Github, &["year", "streak"]),
            (
                WidgetKind::Weather,
                &["current", "forecast", "compact", "hourly", "detail"],
            ),
            (WidgetKind::Sun, &["arc", "times", "compact"]),
            (WidgetKind::Notes, &["sticky", "lined", "headline"]),
            (WidgetKind::Todo, &["list", "focus"]),
            (WidgetKind::Palette, &["swatches", "ramp", "scheme"]),
            (WidgetKind::KdeConnect, &["card", "compact", "remote"]),
            (WidgetKind::Timer, &["ring", "pomodoro", "stopwatch"]),
            (WidgetKind::Glance, &["line", "card"]),
            (WidgetKind::Photo, &["frame", "shape", "polaroid"]),
            (WidgetKind::Fetch, &["card", "terminal"]),
        ];
        let mut total = 0usize;
        for (kind, variants) in expected {
            assert_eq!(kind.variant_ids(), *variants, "{kind:?}");
            assert!(kind.supports_variant(kind.default_variant()));
            total += variants.len();
        }
        assert_eq!(total, 88);
    }

    #[test]
    fn new_kinds_roundtrip_and_preserve_user_data() {
        let json = r#"{
          "nextId": 30, "boardFull": true, "laidScale": 0.85, "preset": "mine",
          "saved": [{"name": "old", "instances": []}],
          "last": [{"uid": "zz"}],
          "stash": [],
          "instances": [
            {"uid":"n1","type":"notes","variant":"sticky","wx":40,"wy":50,"bw":244,"bh":244,"zoom":1,"zOrder":5,"screenName":"","opts":{"tint":"tertiary","edited":1797600000000,"text":"Buy milk\nCall Ana","tone":"auto"}},
            {"uid":"t1","type":"todo","variant":"list","wx":300,"wy":50,"bw":290,"bh":300,"zoom":1,"zOrder":6,"screenName":"","opts":{"hideDone":true,"items":"[{\"t\":\"One\",\"d\":false},{\"t\":\"Two\",\"d\":true}]","tone":"auto"}},
            {"uid":"p1","type":"photo","variant":"shape","wx":600,"wy":50,"bw":220,"bh":220,"zoom":1,"zOrder":7,"screenName":"","opts":{"source":"screenshots","every":"60","shape":"arch","showDate":false,"tone":"auto"}},
            {"uid":"c1","type":"clock","variant":"stack","wx":850,"wy":50,"bw":220,"bh":236,"zoom":1,"zOrder":8,"screenName":"","opts":{"hourMode":"24","futureBrandKey":{"nested":[1,2,3]},"tone":"primary"}},
            {"uid":"u1","type":"hologram","variant":"x","wx":1,"wy":2,"bw":100,"bh":100,"zoom":1,"zOrder":9,"screenName":"","opts":{"mystery":true}}
          ]
        }"#;
        let board = WidgetBoard::parse(json.as_bytes()).unwrap();
        assert_eq!(board.instances.len(), 4);
        assert_eq!(board.unknown_instances.len(), 1);
        let notes = board.instance("n1").unwrap();
        assert_eq!(notes.opts.note_text, "Buy milk\nCall Ana");
        assert_eq!(notes.opts.note_tint, "tertiary");
        assert_eq!(notes.opts.note_edited_ms, 1_797_600_000_000);
        assert_eq!(
            notes.kind.default_tone_for("sticky", &notes.opts),
            Tone::Tertiary
        );
        assert!(
            notes
                .kind
                .default_tone_for("sticky", &WidgetOptions::default())
                == Tone::Secondary
        );
        let todo = board.instance("t1").unwrap();
        assert!(todo.opts.hide_done);
        assert_eq!(todo.opts.todo_items.len(), 2);
        assert!(todo.opts.todo_items[1].done);
        let photo = board.instance("p1").unwrap();
        assert_eq!(photo.opts.photo_source, "screenshots");
        assert_eq!(photo.opts.photo_every_mins, 60);
        assert_eq!(photo.opts.shape, "arch");
        assert!(!photo.opts.photo_show_date);
        assert!(photo.kind.bare_variant("shape"));

        let text = board.to_json_string().unwrap();
        // Unknown instance and unknown clock opt survive verbatim.
        assert!(text.contains("hologram"), "unknown instance preserved");
        assert!(text.contains("futureBrandKey"), "unknown opt preserved");
        assert!(text.contains("Buy milk"), "note text preserved");
        assert!(text.contains("Call Ana"));
        let again = WidgetBoard::parse(text.as_bytes()).unwrap();
        assert_eq!(again.instances, board.instances);
        assert_eq!(again.unknown_instances, board.unknown_instances);
        assert_eq!(again.saved, board.saved);
        assert_eq!(again.last, board.last);
        assert_eq!(again.preset, "mine");
        // Todo serialises back to Lucid's string format exactly.
        let todo2 = again.instance("t1").unwrap();
        assert_eq!(
            todo_items_to_opt(&todo2.opts.todo_items),
            "[{\"t\":\"One\",\"d\":false},{\"t\":\"Two\",\"d\":true}]"
        );
    }

    #[test]
    fn progress_and_sun_math() {
        // Friday 18 Dec 2026, 15:00.
        let now = DateTime::new(2026, 12, 18, 15, 0, 0).unwrap();
        assert!((progress_fraction(now, ProgressSpan::Day, true) - 0.625).abs() < 1e-6);
        assert!((progress_fraction(now, ProgressSpan::Week, true) - (4.625 / 7.0)).abs() < 1e-6);
        assert!((progress_fraction(now, ProgressSpan::Week, false) - (5.625 / 7.0)).abs() < 1e-6);
        assert!((progress_fraction(now, ProgressSpan::Month, true) - (17.625 / 31.0)).abs() < 1e-6);
        let (doy, total) = year_day_index(now);
        assert_eq!((doy, total), (351, 365));
        let year_frac = progress_fraction(now, ProgressSpan::Year, true);
        assert!((year_frac - (351.625 / 365.0)).abs() < 1e-6, "{year_frac}");
        // Bounds at span edges.
        let midnight = DateTime::new(2026, 1, 1, 0, 0, 0).unwrap();
        assert_eq!(progress_fraction(midnight, ProgressSpan::Day, true), 0.0);
        assert!((progress_fraction(midnight, ProgressSpan::Year, true)).abs() < 1e-6);

        // Sun: rise 08:01, set 15:52.
        let morning = sun_position(9 * 60, 481, 952, 482);
        assert!(morning.up && !morning.next_is_sunset || morning.next_is_sunset);
        assert!(morning.next_is_sunset);
        assert_eq!(morning.next_at, 952);
        assert_eq!(morning.next_in_min, 952 - 540);
        let evening = sun_position(18 * 60, 481, 952, 482);
        assert!(!evening.up);
        assert!(!evening.next_is_sunset);
        assert_eq!(evening.next_at, 482);
        assert_eq!(evening.next_in_min, 1440 - 1080 + 482);
        let before_dawn = sun_position(60, 481, 952, 482);
        assert!(!before_dawn.up);
        assert_eq!(before_dawn.next_at, 481);
        assert_eq!(sun_countdown(125), "2 h 5 m");
        assert_eq!(sun_countdown(25), "25 m");
    }

    #[test]
    fn todo_notes_timer_and_network_helpers() {
        let items = parse_todo_items(
            "[{\"t\":\" One \",\"d\":true},{\"t\":\"\",\"d\":false},{\"t\":\"Two\"},42]",
        );
        assert_eq!(items.len(), 2);
        assert!(items[0].done);
        assert_eq!(TodoItem::next_up(&items), Some((1, "Two")));
        let shown = TodoItem::shown(&items, true);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].0, 1);
        assert_eq!(parse_todo_items("not json").len(), 0);
        assert_eq!(todo_items_to_opt(&[]), "[]");

        assert_eq!(note_word_count(""), 0);
        assert_eq!(note_word_count("one"), 1);
        assert_eq!(note_word_count("  a  b\n c "), 3);
        assert_eq!(note_edited_ago(0, 100_000), "");
        assert_eq!(note_edited_ago(1_000_000, 1_030_000), "edited just now");
        assert_eq!(note_edited_ago(0, 5_000_000), "");
        assert_eq!(
            note_edited_ago(1_000_000, 1_000_000 + 5 * 60_000),
            "edited 5 min ago"
        );
        assert_eq!(
            note_edited_ago(1_000_000, 1_000_000 + 3 * 3_600_000),
            "edited 3 h ago"
        );

        assert_eq!(parse_timer_presets("1,5,10,25"), vec![1, 5, 10, 25]);
        assert_eq!(parse_timer_presets("5,5,15"), vec![5, 15]);
        assert_eq!(parse_timer_presets("bogus"), vec![1, 5, 10, 25]);
        assert_eq!(format_countdown_ms(65_000), "1:05");
        assert_eq!(format_countdown_ms(0), "0:00");
        assert_eq!(format_stopwatch_ms(83_450), "1:23.45");

        assert_eq!(format_network_rate(1_468_006.0, false), "1.4 MB/s");
        assert_eq!(format_network_rate(1_468_006.0, true), "12 Mb/s"); // Lucid rounds at >=10
        assert_eq!(format_network_rate(512.0, false), "512 B/s");
        assert_eq!(format_network_rate(0.0, false), "0 B/s");

        assert_eq!(battery_level_glyph(0.0, false, false), "battery_0_bar");
        assert_eq!(battery_level_glyph(0.95, false, false), "battery_full");
        assert_eq!(
            battery_level_glyph(0.5, true, false),
            "battery_charging_full"
        );
        assert_eq!(battery_time_text(Some(95), false), "1 h 35 m left");
        assert_eq!(battery_time_text(Some(25), true), "25 m to full");
        assert_eq!(battery_time_text(None, false), "estimating…");
    }

    #[test]
    fn battery_info_stats_and_low_rule() {
        let low = BatteryInfo {
            percent: 15,
            charging: false,
            state: BatteryState::Discharging,
            minutes_left: Some(95),
            rate_w: 12.5,
            health_percent: Some(91.0),
            capacity_wh: 56.0,
            present: true,
            ..BatteryInfo::default()
        };
        assert!(low.is_low(true));
        assert!(!low.is_low(false));
        let stats = low.stats(true);
        assert_eq!(stats.len(), 3);
        assert_eq!(stats[0], ("REMAINING", "1 h 35 m".to_string()));
        assert_eq!(stats[1], ("DRAWING", "12.5 W".to_string()));
        assert_eq!(stats[2], ("CAPACITY", "56.0 Wh".to_string()));
        let bare = BatteryInfo::default();
        assert_eq!(bare.stats(true), vec![("STATE", "On battery".to_string())]);
        assert_eq!(bare.time_text(true), "");
    }

    #[test]
    fn weather_extended_cache_parses() {
        let raw = br#"{"report":{"code":2,"tempC":19,"tempF":66,"feelsC":18,"feelsF":64,"humidity":58,"windKmph":11,"windMph":7,"windDir":"W","uv":4,"isDay":true,"pop":20,"pressure":1013,"precip":1,"place":"London, UK","sunrise":"2026-12-18T08:01","sunset":"2026-12-18T15:52","days":[{"date":"2026-12-18","code":61,"maxC":21,"maxF":70,"minC":12,"minF":54,"pop":70}],"hours":[{"time":"2026-12-18T15:00","code":0,"tempC":20,"tempF":68,"pop":10,"day":true},{"time":"2026-12-18T18:00","code":2,"tempC":17,"pop":20,"day":false}]}}"#;
        let w = WeatherInfo::parse_cache(raw).unwrap();
        assert_eq!(w.feels_c, 18);
        assert_eq!(w.humidity, 58);
        assert_eq!(w.wind_dir, "W");
        assert_eq!(w.wind_text(true), "11 km/h");
        assert_eq!(w.wind_text(false), "7 mph");
        assert_eq!(w.place_short(), "London");
        assert_eq!(w.days.len(), 1);
        assert_eq!(w.days[0].pop, 70);
        assert_eq!(w.days[0].max_f, 70);
        assert_eq!(w.hours.len(), 2);
        assert_eq!(w.hours[1].temp_f, 63); // derived from C
        assert!(!w.hours[1].is_day);
        assert_eq!(w.sampled_hours().len(), 1);
        assert_eq!(w.feels_text(false), "64°");
    }

    #[test]
    fn games_vdf_and_photo_helpers() {
        let acf =
            "\"AppState\"\n{\n\"appid\" \"570\"\n\"name\" \"Dota 2\"\n\"stateflags\" \"4\"\n}\n";
        let game = parse_appmanifest(acf).unwrap();
        assert_eq!(game.id, "570");
        assert_eq!(game.name, "Dota 2");
        assert!(parse_appmanifest(
            "\"AppState\" { \"appid\" \"1\" \"name\" \"Proton 9\" \"stateflags\" \"4\" }"
        )
        .is_none());
        assert!(parse_appmanifest(
            "\"AppState\" { \"appid\" \"2\" \"name\" \"Half downloading\" \"stateflags\" \"2\" }"
        )
        .is_none());
        assert!(steam_is_tool("Steam Linux Runtime 3.0"));
        assert!(!steam_is_tool("Dota 2"));

        let mut g1 = GameInfo {
            id: "1".into(),
            name: "Beta".into(),
            last_played: 100,
            ..GameInfo::default()
        };
        let g2 = GameInfo {
            id: "2".into(),
            name: "alpha".into(),
            last_played: 200,
            ..GameInfo::default()
        };
        g1.last_played = 200;
        let recent = games_ordered(&[g1.clone(), g2.clone()], false);
        assert_eq!(recent[0].name, "alpha"); // tie: name order
        let named = games_ordered(&[g1, g2], true);
        assert_eq!(named[0].name, "alpha");
        assert_eq!(named[1].name, "Beta");

        assert_eq!(photo_pick(0, 1_000_000, 15), 0);
        assert_eq!(photo_pick(5, 1_000_000, 0), 0);
        assert_eq!(photo_pick(5, 0, 15), 0);
        assert_eq!(photo_pick(5, 900, 15), 1);
        assert_eq!(photo_pick(5, 900 * 7, 15), 2);
        assert_eq!(photo_date_label(0), "");

        // scan_photos filters by extension and sorts by mtime.
        let seq = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("bwliss-photo-test-{}-{seq}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("b.PNG"), b"x").unwrap();
        std::fs::write(dir.join("a.jpg"), b"x").unwrap();
        std::fs::write(dir.join("c.txt"), b"x").unwrap();
        let found = scan_photos(&dir);
        assert_eq!(found.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(scan_photos(Path::new("/nonexistent-bwliss-dir")).len(), 0);
    }

    #[test]
    fn fetch_parsers_and_rows() {
        let fields = parse_os_release("NAME=\"Arch Linux\"\nPRETTY_NAME=\"Arch Linux\"\nID=arch\n");
        assert_eq!(fields.get("NAME").map(|s| s.as_str()), Some("Arch Linux"));
        assert_eq!(parse_uptime_secs("186000.50 123.4"), Some(186_000));
        assert_eq!(parse_uptime_secs("bogus"), None);
        let (model, cores) =
            parse_cpu_model("processor\t: 0\nmodel name\t: Fake CPU X\nprocessor\t: 1\n");
        assert_eq!(model, "Fake CPU X");
        assert_eq!(cores, "2");
        let rows = FetchInfo::sample().rows();
        assert_eq!(rows[0].1, "OS");
        assert!(rows.iter().any(|r| r.1 == "WM" && r.2 == "Bwliss"));
        assert!(rows
            .iter()
            .any(|r| r.1 == "Memory" && r.2 == "9.8 / 15.5 GB"));
        assert_eq!(format_duration_secs(186_000), "2d 3h 40m");
        assert_eq!(
            parse_fan_sample("Front Fan=1450"),
            Some(FanInfo {
                name: "Front Fan".into(),
                rpm: 1450.0,
                peak_rpm: 0.0
            })
        );
        assert_eq!(parse_fan_sample("bogus"), None);
    }

    #[test]
    fn set_option_covers_new_kinds() {
        let mut board = WidgetBoard::default();
        let uid = board
            .add_widget(WidgetKind::Todo, "list", 0.0, 0.0, "")
            .unwrap();
        assert!(board.set_option(&uid, "items", "[{\"t\":\"X\",\"d\":false}]"));
        assert_eq!(board.instance(&uid).unwrap().opts.todo_items.len(), 1);
        assert!(board.set_option(&uid, "hideDone", "true"));
        assert!(board.instance(&uid).unwrap().opts.hide_done);
        let notes = board
            .add_widget(WidgetKind::Notes, "sticky", 0.0, 0.0, "")
            .unwrap();
        assert!(board.set_option(&notes, "text", "hello world"));
        assert_eq!(
            board.instance(&notes).unwrap().opts.note_text,
            "hello world"
        );
        assert!(board.set_option(&notes, "tint", "accent"));
        assert_eq!(board.instance(&notes).unwrap().opts.note_tint, "accent");
        assert_eq!(
            board.instance(&notes).unwrap().opts.tint,
            VisualiserTint::Accent,
            "notes tint must not clobber visualiser tint field default either way"
        );
        let batt = board
            .add_widget(WidgetKind::Battery, "ring", 0.0, 0.0, "")
            .unwrap();
        assert!(board.set_option(&batt, "warnLow", "false"));
        assert!(!board.instance(&batt).unwrap().opts.warn_low);
        assert!(!board.set_option(&batt, "nonsenseKey", "1"));
        // Variant cycling walks every catalogue face.
        let mut seen = Vec::new();
        for _ in 0..4 {
            assert!(board.cycle_variant(&batt));
            seen.push(board.instance(&batt).unwrap().variant.clone());
        }
        assert_eq!(seen, vec!["bar", "detail", "devices", "ring"]);
    }

    #[test]
    fn toggle_sets_match_lucid() {
        assert_eq!(
            toggle_set_keys("connect"),
            &["wifi", "bluetooth", "dnd", "awake"]
        );
        assert_eq!(
            toggle_set_keys("evening"),
            &["dark", "nightlight", "dnd", "awake"]
        );
        assert_eq!(
            toggle_set_keys("sound"),
            &["sound", "mic", "bluetooth", "dnd"]
        );
        assert_eq!(toggle_set_keys("bogus"), toggle_set_keys("connect"));
        assert_eq!(toggle_label("nightlight"), "Night light");
    }

    #[test]
    fn resize_grips_are_edge_strips_like_lucid() {
        use ResizeHandle::*;
        // Card at (100,100) 400x200, grip 12.
        assert!(Right.hit(498.0, 200.0, 100.0, 100.0, 400.0, 200.0, 12.0));
        assert!(Top.hit(300.0, 104.0, 100.0, 100.0, 400.0, 200.0, 12.0));
        assert!(BottomRight.hit(498.0, 298.0, 100.0, 100.0, 400.0, 200.0, 12.0));
        assert!(BottomLeft.hit(104.0, 298.0, 100.0, 100.0, 400.0, 200.0, 12.0));
        // Centre belongs to no grip; mid-edge strips stop at the corners.
        assert!(!Right.hit(300.0, 200.0, 100.0, 100.0, 400.0, 200.0, 12.0));
        assert!(!Top.hit(104.0, 104.0, 100.0, 100.0, 400.0, 200.0, 12.0));
        assert!(!Right.hit(498.0, 104.0, 100.0, 100.0, 400.0, 200.0, 12.0));
    }

    #[test]
    fn marquee_group_drag_and_undo_steps() {
        let mut board = WidgetBoard::default();
        let a = board
            .add_widget(WidgetKind::Clock, "stack", 100.0, 100.0, "")
            .unwrap();
        let b = board
            .add_widget(WidgetKind::Glance, "card", 600.0, 100.0, "")
            .unwrap();
        let mut edit = WidgetEditState::new();
        edit.enter(&board, 1920.0, 1080.0);
        assert!(edit.apply_marquee(&board, (50.0, 50.0, 1200.0, 400.0), 1920.0, 1080.0, 1.0));
        assert!(edit.is_selected(&a) && edit.is_selected(&b));
        // Locked cards never join the set.
        board.set_pinned(&b, true);
        edit.apply_marquee(&board, (50.0, 50.0, 1200.0, 400.0), 1920.0, 1080.0, 1.0);
        assert!(!edit.is_selected(&b));
        board.set_pinned(&b, false);
        edit.apply_marquee(&board, (50.0, 50.0, 1200.0, 400.0), 1920.0, 1080.0, 1.0);

        let before = board.clone();
        let layout = WidgetEditState::layout_screen(&board, &a, 1920.0, 1080.0).unwrap();
        let hit = edit.begin_pointer(
            &mut board,
            layout.x + 10.0,
            layout.y + 10.0,
            1920.0,
            1080.0,
            1.0,
        );
        assert!(matches!(hit, EditHit::Widget { .. }));
        assert!(matches!(edit.drag, Some(EditDrag::Move { ref crew, .. }) if crew.len() == 1));
        assert!(edit.pointer_motion(&mut board, layout.x + 70.0, layout.y + 50.0));
        let moved_a = board.instance(&a).unwrap().wx;
        let moved_b = board.instance(&b).unwrap().wx;
        assert!(moved_a > before.instance(&a).unwrap().wx);
        assert_eq!(
            moved_b - before.instance(&b).unwrap().wx,
            moved_a - before.instance(&a).unwrap().wx
        );
        edit.pointer_release(&board);
        edit.record_undo(&before);
        assert!(edit.can_undo());
        assert!(edit.undo(&mut board));
        assert_eq!(
            board.instance(&a).unwrap().wx,
            before.instance(&a).unwrap().wx
        );
        // Revert still restores the entry snapshot and clears the stack.
        board.set_position(&a, 999.0, 999.0);
        assert!(edit.revert(&mut board));
        assert!(!edit.can_undo());
        assert_eq!(
            board.instance(&a).unwrap().wx,
            before.instance(&a).unwrap().wx
        );
    }

    #[test]
    fn free_spot_avoids_cards_and_the_panel_sheet() {
        let mut board = WidgetBoard::default();
        board
            .add_widget(WidgetKind::Clock, "stack", 28.0, 28.0, "")
            .unwrap();
        let (x, y) = free_spot(&board, 187.0, 201.0, 1920.0, 1080.0, 0.0, 0.0, None);
        // First card occupies the corner; the spot must clear it by 18px.
        assert!(x >= 28.0 + 187.0 + 18.0 - 24.0, "x={x}");
        let _ = y;
        let (ax, ay) = free_spot(
            &board,
            187.0,
            201.0,
            1920.0,
            1080.0,
            0.0,
            0.0,
            Some((0.0, 0.0, 480.0, 1080.0)),
        );
        assert!(ax >= 480.0 + 28.0 - 24.0, "avoid x={ax}");
        let _ = ay;
    }

    #[test]
    fn fill_width_stretches_resizable_only() {
        let mut board = WidgetBoard::default();
        let vis = board
            .add_widget(WidgetKind::Visualiser, "bars", 0.0, 900.0, "")
            .unwrap();
        let clock = board
            .add_widget(WidgetKind::Clock, "stack", 0.0, 0.0, "")
            .unwrap();
        let mut edit = WidgetEditState::new();
        edit.enter(&board, 1920.0, 1080.0);
        assert!(edit.fill_width(&mut board, &vis));
        assert_eq!(board.instance(&vis).unwrap().bw, 1920.0);
        assert!(!edit.fill_width(&mut board, &clock));
    }

    #[test]
    fn remove_badge_pulls_inside_screen_edges() {
        assert_eq!(remove_badge_rect(100.0, 100.0), (91.0, 91.0, 26.0));
        assert_eq!(remove_badge_rect(0.0, 0.0), (4.0, 4.0, 26.0));
        let (x, y, _) = remove_badge_rect(2.0, 2.0);
        assert_eq!((x, y), (4.0, 4.0));
    }
}
