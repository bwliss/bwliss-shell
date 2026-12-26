// SPDX-License-Identifier: MPL-2.0
//! Control Centre state, enums and layout model types.

use super::*;

pub const PANEL_MAX_WIDTH: f32 = 400.0;
pub const TEXT_CHAR_WIDTH: f32 = 0.50;
pub const QUICK_ACTIONS: [QuickAction; 4] = [
    QuickAction::Configure,
    QuickAction::Lock,
    QuickAction::Suspend,
    QuickAction::PowerOff,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliderKind {
    Brightness,
    Volume,
}

impl SliderKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Brightness => "Brightness",
            Self::Volume => "Volume",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlTile {
    Wifi,
    Bluetooth,
    Dnd,
    Mic,
    Sound,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickAction {
    Edit,
    Configure,
    Lock,
    Suspend,
    PowerOff,
}

impl QuickAction {
    pub const ALL: [QuickAction; 5] = [
        Self::Edit,
        Self::Configure,
        Self::Lock,
        Self::Suspend,
        Self::PowerOff,
    ];

    pub const fn token(self) -> &'static str {
        match self {
            Self::Edit => "edit",
            Self::Configure => "settings",
            Self::Lock => "lock",
            Self::Suspend => "suspend",
            Self::PowerOff => "power",
        }
    }

    #[allow(dead_code)]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Edit => "Edit",
            Self::Configure => "Settings",
            Self::Lock => "Lock",
            Self::Suspend => "Suspend",
            Self::PowerOff => "Power off",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Self::Edit => "edit",
            Self::Configure => "settings",
            Self::Lock => "lock",
            Self::Suspend => "bedtime",
            Self::PowerOff => "power_settings_new",
        }
    }
}

/// Pointer target in control-centre coordinates. `Outside` is the modal
/// barrier that dismisses the panel; `Panel` swallows clicks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlCentreHit {
    Close,
    Outside,
    Panel,
    SliderIcon(SliderKind),
    Slider(SliderKind),
    Tile(ControlTile),
    MediaPrevious,
    MediaPlayPause,
    MediaNext,
    MediaSeek,
    MediaOpen,
    Quick(QuickAction),
}

impl ControlCentreHit {
    pub fn is_control(self) -> bool {
        matches!(
            self,
            Self::Close
                | Self::SliderIcon(_)
                | Self::Slider(_)
                | Self::Tile(_)
                | Self::MediaPrevious
                | Self::MediaPlayPause
                | Self::MediaNext
                | Self::MediaSeek
                | Self::MediaOpen
                | Self::Quick(_)
        )
    }
}

/// State painted by one control-centre frame. The Wayland shell owns the live
/// optimistically-updated override fields; everything else comes from the
/// status, notification and system-info pipelines.
#[derive(Clone, Debug)]
pub struct ControlCentreModel {
    pub date: String,
    pub uptime: String,
    pub screen_w: f32,
    pub screen_h: f32,
    /// Screen-space rect of the System pill in the bar, when visible.
    pub anchor: Option<Rect>,
    pub volume_percent: u8,
    pub volume_muted: bool,
    pub volume_available: bool,
    pub mic_percent: u8,
    pub mic_muted: bool,
    pub mic_available: bool,
    pub wifi_enabled: Option<bool>,
    pub wifi_hide_name: bool,
    pub wifi_label: String,
    pub wifi_signal: u8,
    pub wifi_wired: bool,
    pub bluetooth_enabled: Option<bool>,
    pub bluetooth_connected: usize,
    pub dnd: bool,
    /// Lucid small-tile switches mirrored from preferences.
    pub keep_awake: bool,
    pub dark_mode: bool,
    pub airplane_mode: bool,
    pub gps_enabled: bool,
    pub recording_active: bool,
    pub media: Option<MediaStatus>,
    pub media_art: Option<Arc<IconAsset>>,
    pub media_palette: Option<ThemePalette>,
    pub system: SystemInfo,
    pub battery: Option<BatteryStatus>,
    pub hover: Option<ControlCentreHit>,
    pub pressed: Option<ControlCentreHit>,
    pub dragging: Option<SliderKind>,
    pub armed_power_off: bool,
    /// Active view (Main or one of the subviews/PanelStudio).
    pub view: ControlCentreView,
    /// Generic hover/pressed targets used by subviews, custom main layouts and
    /// the new target-based input API.
    pub hover_target: Option<ControlCentreTarget>,
    pub pressed_target: Option<ControlCentreTarget>,
    pub focus: Option<ControlCentreTarget>,
    pub dragging_ext: Option<ControlCentreSlider>,
    pub wifi_networks: Vec<WifiNetwork>,
    pub wifi_scanning: bool,
    /// A Wi-Fi query is in flight in the background worker.
    pub wifi_loading: bool,
    pub wifi_connecting: Option<String>,
    pub wifi_password: Option<WifiPasswordPrompt>,
    /// Blink phase for the focused password input (set by the shell each
    /// frame; defaults to visible for model-only paint tests).
    pub caret_visible: bool,
    pub wifi_error: Option<String>,
    pub bluetooth_devices: Vec<BluetoothDevice>,
    pub bluetooth_discovering: bool,
    /// A Bluetooth device query is in flight in the background worker.
    pub bluetooth_loading: bool,
    pub bluetooth_error: Option<String>,
    pub audio_outputs: Vec<AudioSink>,
    pub output_meter: Option<u8>,
    pub audio_streams: Vec<AudioStream>,
    /// An audio device/stream query is in flight in the background worker.
    pub audio_loading: bool,
    pub audio_error: Option<String>,
    /// A power-profile query is in flight in the background worker.
    pub power_loading: bool,
    pub brightness_percent: u8,
    pub brightness_available: bool,
    pub power_profile: PowerProfile,
    pub power_profiles: Vec<PowerProfile>,
    pub power_armed: Option<PowerActionKind>,
    pub power_degradation: Option<String>,
    pub power_holds: Vec<String>,
    pub power_game_mode: bool,
    pub power_error: Option<String>,
    pub night_light_available: bool,
    pub night_light_active: bool,
    pub night_light_temperature: u16,
    pub night_light_min_temp: u16,
    pub night_light_max_temp: u16,
    pub night_light_schedule: NightLightSchedule,
    pub night_light_from_min: u16,
    pub night_light_to_min: u16,
    pub night_light_error: Option<String>,
    pub weather: Option<WeatherReport>,
    pub weather_error: Option<String>,
    pub network_stats: Option<NetworkStats>,
    pub agenda: Vec<AgendaEntry>,
    pub panel: PanelConfig,
    pub scroll: f32,
    pub previous_scroll: f32,
    pub studio_selected: Option<usize>,
    pub studio_properties: Option<ControlCentreBlockKind>,
    pub studio_library: bool,
    pub studio_notice: Option<String>,
    pub studio_tab: StudioTab,
    pub studio_undo: Vec<PanelConfig>,
    pub studio_redo: Vec<PanelConfig>,
    pub studio_drag: Option<StudioDrag>,
    pub studio_tile_editor: Option<CustomTileEditorState>,
    pub studio_selected_tile: Option<usize>,
    pub studio_tile_scroll: usize,
    pub studio_tile_scroll_target: f32,
    pub studio_tile_scroll_px: f32,
    pub studio_scrollbar_hover: bool,
    pub studio_scrollbar_press: bool,
    pub custom_tile_states: Vec<bool>,
    pub system_header_buttons: String,
}

impl ControlCentreModel {
    pub fn new(screen_w: f32, screen_h: f32) -> Self {
        Self {
            date: String::new(),
            uptime: String::new(),
            screen_w,
            screen_h,
            anchor: None,
            volume_percent: 0,
            volume_muted: false,
            volume_available: false,
            mic_percent: 0,
            mic_muted: false,
            mic_available: false,
            wifi_enabled: Some(false),
            wifi_hide_name: true,
            wifi_label: String::new(),
            wifi_signal: 0,
            wifi_wired: false,
            bluetooth_enabled: Some(false),
            bluetooth_connected: 0,
            dnd: false,
            keep_awake: false,
            dark_mode: true,
            airplane_mode: false,
            gps_enabled: false,
            recording_active: false,
            media: None,
            media_art: None,
            media_palette: None,
            system: SystemInfo::default(),
            battery: None,
            hover: None,
            pressed: None,
            dragging: None,
            armed_power_off: false,
            view: ControlCentreView::Main,
            hover_target: None,
            pressed_target: None,
            focus: None,
            dragging_ext: None,
            wifi_networks: Vec::new(),
            wifi_scanning: false,
            wifi_loading: false,
            wifi_connecting: None,
            wifi_password: None,
            caret_visible: true,
            wifi_error: None,
            bluetooth_devices: Vec::new(),
            bluetooth_discovering: false,
            bluetooth_loading: false,
            bluetooth_error: None,
            audio_outputs: Vec::new(),
            output_meter: None,
            audio_streams: Vec::new(),
            audio_loading: false,
            audio_error: None,
            power_loading: false,
            brightness_percent: 0,
            brightness_available: false,
            power_profile: PowerProfile::Balanced,
            power_profiles: PowerProfile::default_profiles().to_vec(),
            power_armed: None,
            power_degradation: None,
            power_holds: Vec::new(),
            power_game_mode: false,
            power_error: None,
            night_light_available: false,
            night_light_active: false,
            night_light_temperature: 4000,
            night_light_min_temp: 2000,
            night_light_max_temp: 6000,
            night_light_schedule: NightLightSchedule::Off,
            night_light_from_min: 1260,
            night_light_to_min: 420,
            night_light_error: None,
            weather: None,
            weather_error: None,
            network_stats: None,
            agenda: Vec::new(),
            panel: PanelConfig::default(),
            scroll: 0.0,
            previous_scroll: 0.0,
            studio_selected: None,
            studio_properties: None,
            studio_library: false,
            studio_notice: None,
            studio_tab: StudioTab::Blocks,
            studio_undo: Vec::new(),
            studio_redo: Vec::new(),
            studio_drag: None,
            studio_tile_editor: None,
            studio_selected_tile: None,
            studio_tile_scroll: 0,
            studio_tile_scroll_target: 0.0,
            studio_tile_scroll_px: 0.0,
            studio_scrollbar_hover: false,
            studio_scrollbar_press: false,
            custom_tile_states: Vec::new(),
            system_header_buttons: "edit,settings,lock,power".to_owned(),
        }
    }

    pub fn wifi_checked(&self) -> bool {
        self.wifi_wired || self.wifi_enabled.unwrap_or(false)
    }

    pub fn bluetooth_checked(&self) -> bool {
        self.bluetooth_enabled.unwrap_or(false)
    }

    pub fn wifi_subtitle(&self) -> String {
        // Lucid WifiPanel.statusText: just the network name (or Ethernet /
        // Connecting... / Disconnected); no signal percentage. With the
        // hide-name option the name is replaced by the bare status.
        if self.wifi_hide_name {
            if self.wifi_connecting.is_some() {
                return "Connecting".to_owned();
            }
            if self.wifi_wired {
                return "Connected".to_owned();
            }
            return match self.wifi_enabled {
                Some(true) if !self.wifi_label.trim().is_empty() => "Connected".to_owned(),
                Some(true) => "Disconnected".to_owned(),
                Some(false) => "Off".to_owned(),
                None => "Unavailable".to_owned(),
            };
        }
        if self.wifi_wired {
            return "Ethernet".to_owned();
        }
        match self.wifi_enabled {
            Some(false) => "Off".to_owned(),
            _ if !self.wifi_label.trim().is_empty() => self.wifi_label.clone(),
            Some(true) => "Disconnected".to_owned(),
            None => "Unavailable".to_owned(),
        }
    }

    pub fn bluetooth_subtitle(&self) -> String {
        match self.bluetooth_enabled {
            Some(false) => "Off".to_owned(),
            Some(true) => match self.bluetooth_connected {
                0 => "On".to_owned(),
                1 => "1 device".to_owned(),
                count => format!("{count} devices"),
            },
            None => "Unavailable".to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderLayout {
    pub row: Rect,
    pub icon: Rect,
    pub track: Rect,
    /// Inner bar geometry; the handle centre travels from left to right.
    pub bar: Rect,
    pub value: Rect,
    /// Trailing foot button (volume's output picker), when present.
    pub foot: Option<Rect>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BigTileLayout {
    pub rect: Rect,
    pub bubble: Rect,
    pub icon: Rect,
    pub text_x: f32,
    pub text_w: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SmallTileLayout {
    pub cell: Rect,
    pub shape_rect: Rect,
    pub icon: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MediaLayout {
    pub card: Rect,
    /// Card background rect; fills the grid box when the media card is
    /// centred in a taller one, otherwise equal to `card`.
    pub bg: Rect,
    pub art: Rect,
    pub art_radius: f32,
    pub text_x: f32,
    pub text_w: f32,
    pub previous: Rect,
    pub play: Rect,
    pub next: Rect,
    pub progress: Rect,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GaugeLayout {
    pub cell: Rect,
    pub ring: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuickActionLayout {
    pub action: QuickAction,
    pub rect: Rect,
}

/// Resolved control-centre geometry in output logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct ControlCentreLayout {
    pub panel: Rect,
    pub max_scroll: f32,
    pub radius: f32,
    pub pad: f32,
    pub header: Rect,
    pub title_x: f32,
    pub title_y: f32,
    pub close: Rect,
    pub sliders_card: Rect,
    pub brightness: SliderLayout,
    pub volume: SliderLayout,
    pub bigtiles: Rect,
    pub wifi: BigTileLayout,
    pub bluetooth: BigTileLayout,
    pub tiles: Rect,
    pub dnd: SmallTileLayout,
    pub mic_tile: SmallTileLayout,
    pub sound_tile: SmallTileLayout,
    pub media: MediaLayout,
    pub gauges: Rect,
    pub gauges_layout: [GaugeLayout; 4],
    /// Power-profile segmented block (main view, when >1 profile exists):
    /// head row rect plus one button rect per available profile.
    pub power_head: Option<Rect>,
    pub power_profile_buttons: Vec<(PowerProfile, Rect)>,
    pub actions: Rect,
    pub quick: Vec<QuickActionLayout>,
    /// Active view this layout was computed for.
    pub view: ControlCentreView,
    /// Geometry for the active subview (empty in the default main view).
    pub subview: SubviewLayout,
    /// Dynamic main-column layout used when PanelStudio config differs from
    /// the built-in default; `None` keeps the exact legacy layout.
    pub custom: Option<CustomMainLayout>,
}

impl ControlCentreLayout {
    pub fn active_media(&self) -> MediaLayout {
        self.custom
            .as_ref()
            .and_then(|c| c.blocks.iter().find_map(|b| b.media))
            .unwrap_or(self.media)
    }

    /// True when the panel is showing the configurable PanelStudio column.
    pub fn is_custom_layout(&self) -> bool {
        self.custom.is_some()
    }
}
impl ControlCentreModel {
    /// Updates a slider from a pointer position and returns the command to run.
    pub fn drag_slider_to(
        &mut self,
        layout: &ControlCentreLayout,
        slider: ControlCentreSlider,
        x: f32,
        y: f32,
    ) -> Option<ControlCentreCommand> {
        let percent = views::slider_value_at_point(layout, slider, x, y)?;
        self.set_slider_percent(slider, percent)
    }

    /// Convenience for the panel header power button: arms on the first press
    /// and returns the shutdown command on the confirming press.
    pub fn activate_main_quick(&mut self, action: QuickAction) -> Option<ControlCentreCommand> {
        self.activate_target(ControlCentreTarget::Main(ControlCentreHit::Quick(action)))
    }
}
