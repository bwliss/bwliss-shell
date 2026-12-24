// SPDX-License-Identifier: LicenseRef-Unknown
//! Parsers re-exported from systematics for shell call sites.

pub use systematics::parse::{
    bluetooth_status_from, parse_backlight_dir, parse_battery_dir, parse_bluetooth_devices,
    parse_bluetooth_show, parse_brightnessctl, parse_connected_devices, parse_nmcli_devices,
    parse_nmcli_radio, parse_power_profile, parse_wifi_list, parse_wifi_signal, parse_wpctl,
    rank_of, read_battery, read_brightness, read_sysfs_u64, split_nmcli_fields,
};

#[allow(unused_imports)]
pub use systematics::media::{
    clean_art_url, clean_field, clean_field_bounded, parse_line_metadata, parse_marked_extras,
    parse_media_metadata_line, parse_playback_state, parse_player_summaries, parse_playerctl,
    parse_playerctl_metadata, parse_playerctl_players, parse_queue_output,
    parse_unmarked_extended_record, parse_us_raw, parse_us_to_ms, queue_from_mpris_metadata,
};
