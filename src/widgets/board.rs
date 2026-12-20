// SPDX-License-Identifier: LicenseRef-Unknown
//! Widget board parsing, persistence, and layout clamping.

use super::*;

impl WidgetBoard {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let root: Value = serde_json::from_slice(bytes).map_err(|err| err.to_string())?;
        let Some(object) = root.as_object() else {
            return Err("widget config must be a JSON object".to_string());
        };
        let board_full = object
            .get("boardFull")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let laid_scale = clamp_f32(
            finite_f32(object.get("laidScale"), DEFAULT_LAID_SCALE),
            MIN_LAID_SCALE,
            MAX_LAID_SCALE,
        );
        let mut instances = Vec::new();
        let mut unknown_instances: Vec<Value> = Vec::new();
        let mut seen = HashSet::new();
        if let Some(list) = object.get("instances").and_then(Value::as_array) {
            for entry in list {
                let Some(entry) = entry.as_object() else {
                    continue;
                };
                let Some(uid) = entry.get("uid").and_then(Value::as_str) else {
                    continue;
                };
                let uid = bounded_text(uid, MAX_OPTION_TEXT);
                if uid.is_empty() {
                    continue;
                }
                let Some(kind) = entry
                    .get("type")
                    .and_then(Value::as_str)
                    .and_then(WidgetKind::parse)
                else {
                    // Unknown/future widget type: keep the entry verbatim
                    // so saving never deletes the user's saved widget.
                    if unknown_instances.len() < 64 {
                        unknown_instances.push(Value::Object(entry.clone()));
                    }
                    continue;
                };
                if !seen.insert(uid.clone()) {
                    continue;
                }
                let variant_raw = entry
                    .get("variant")
                    .and_then(Value::as_str)
                    .map(|s| bounded_text(s, 32).to_ascii_lowercase())
                    .unwrap_or_default();
                let variant = if kind.supports_variant(&variant_raw) {
                    variant_raw
                } else {
                    kind.default_variant().to_string()
                };
                let wx = clamp_f32(finite_f32(entry.get("wx"), 0.0), MIN_POS, MAX_POS);
                let wy = clamp_f32(finite_f32(entry.get("wy"), 0.0), MIN_POS, MAX_POS);
                let bw = clamp_f32(
                    finite_f32(entry.get("bw"), 240.0),
                    MIN_WIDGET_W,
                    MAX_WIDGET_W,
                );
                let bh = clamp_f32(
                    finite_f32(entry.get("bh"), 160.0),
                    MIN_WIDGET_H,
                    MAX_WIDGET_H,
                );
                let zoom = clamp_f32(finite_f32(entry.get("zoom"), 1.0), MIN_ZOOM, MAX_ZOOM);
                let z_order = entry
                    .get("zOrder")
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite())
                    .map(|v| v.clamp(i32::MIN as f64, i32::MAX as f64) as i32)
                    .unwrap_or(0);
                let pinned = entry
                    .get("pinned")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let screen_name = entry
                    .get("screenName")
                    .and_then(Value::as_str)
                    .map(|s| bounded_text(s, 64))
                    .unwrap_or_default();
                let opts = WidgetOptions::from_value(kind, entry.get("opts"));
                instances.push(WidgetInstance {
                    uid,
                    kind,
                    variant,
                    wx,
                    wy,
                    bw,
                    bh,
                    zoom,
                    z_order,
                    pinned,
                    screen_name,
                    opts,
                });
            }
        }
        let count_next = u32::try_from(instances.len())
            .unwrap_or(u32::MAX)
            .saturating_add(1);
        let next_id_raw = object
            .get("nextId")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(1.0, f64::from(u32::MAX)) as u32)
            .unwrap_or(count_next);
        let next_id = next_id_raw.max(count_next).max(1);
        let preset = object
            .get("preset")
            .and_then(Value::as_str)
            .map(|s| bounded_text(s, MAX_OPTION_TEXT))
            .unwrap_or_default();
        let read_list = |key: &str| -> Vec<Value> {
            object
                .get(key)
                .and_then(Value::as_array)
                .map(|list| list.iter().take(64).cloned().collect())
                .unwrap_or_default()
        };
        Ok(Self {
            board_full,
            laid_scale,
            instances,
            next_id,
            preset,
            saved: read_list("saved"),
            last: read_list("last"),
            stash: read_list("stash"),
            unknown_instances,
        })
    }

    pub fn load_from(path: &Path) -> Result<Self, String> {
        let bytes = read_bounded(path, MAX_CONFIG_BYTES)?;
        Self::parse(&bytes)
    }

    /// Reads the Bwliss copy if present, otherwise the read-only Lucid board.
    pub fn load_default() -> Result<Self, String> {
        let paths = widget_config_paths();
        if paths.is_empty() {
            return Err("no home directory for widget config".to_string());
        }
        let mut last_err = None;
        for path in &paths {
            if !path.exists() {
                continue;
            }
            match Self::load_from(path) {
                Ok(board) => return Ok(board),
                Err(err) => last_err = Some(err),
            }
        }
        if let Some(err) = last_err {
            return Err(err);
        }
        let path = default_config_path()
            .ok_or_else(|| "no home directory for widget config".to_string())?;
        Self::load_from(&path)
    }

    pub fn github_user(&self) -> Option<&str> {
        self.instances
            .iter()
            .find(|inst| inst.kind == WidgetKind::Github && !inst.opts.user.is_empty())
            .map(|inst| inst.opts.user.as_str())
    }

    pub fn wants_seconds(&self) -> bool {
        self.instances
            .iter()
            .any(|inst| inst.kind == WidgetKind::Clock && inst.opts.seconds)
    }

    pub fn to_value(&self) -> Value {
        let instances: Vec<Value> = self
            .instances
            .iter()
            .map(|inst| {
                serde_json::json!({
                    "uid": inst.uid,
                    "type": inst.kind.as_str(),
                    "variant": inst.variant,
                    "wx": inst.wx,
                    "wy": inst.wy,
                    "bw": inst.bw,
                    "bh": inst.bh,
                    "pinned": inst.pinned,
                    "zoom": inst.zoom,
                    "zOrder": inst.z_order,
                    "screenName": inst.screen_name,
                    "opts": inst.opts.to_value(inst.kind),
                })
            })
            .collect();
        let mut instances = instances;
        instances.extend(self.unknown_instances.iter().cloned());
        serde_json::json!({
            "nextId": self.next_id,
            "boardFull": self.board_full,
            "laidScale": self.laid_scale,
            "preset": self.preset,
            "saved": self.saved,
            "last": self.last,
            "stash": self.stash,
            "instances": instances,
        })
    }

    pub fn to_json_string(&self) -> Result<String, String> {
        let text = serde_json::to_string_pretty(&self.to_value())
            .map_err(|err| format!("could not serialise widget config: {err}"))?;
        if text.len() as u64 > MAX_CONFIG_BYTES {
            return Err("widget config exceeds the size limit".to_string());
        }
        Ok(text)
    }

    /// Writes the board atomically to `path`, creating parent directories.
    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        let text = self.to_json_string()?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .ok_or_else(|| format!("{} has no parent directory", path.display()))?;
        fs::create_dir_all(parent).map_err(|err| format!("{}: {err}", parent.display()))?;
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| format!("{} is not a file path", path.display()))?;
        let mut tmp = None;
        let mut file = None;
        for attempt in 0..100u32 {
            let candidate =
                parent.join(format!(".{file_name}.tmp-{}-{attempt}", std::process::id()));
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&candidate)
            {
                Ok(opened) => {
                    tmp = Some(candidate);
                    file = Some(opened);
                    break;
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(format!("{}: {err}", candidate.display())),
            }
        }
        let (Some(tmp_path), Some(mut file)) = (tmp, file) else {
            return Err(format!(
                "could not create a temporary file beside {}",
                path.display()
            ));
        };
        let write_result = file
            .write_all(text.as_bytes())
            .and_then(|_| file.sync_all());
        if let Err(err) = write_result {
            drop(file);
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("{}: {err}", tmp_path.display()));
        }
        drop(file);
        if let Err(err) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("{}: {err}", path.display()));
        }
        Ok(())
    }

    pub fn save(&self) -> Result<PathBuf, String> {
        self.save_default()
    }

    pub fn load() -> Result<Self, String> {
        Self::load_default()
    }

    /// Persists to Bwliss's config file (`$XDG_CONFIG_HOME/bwliss/widgets.json`
    /// or the `BWLISS_WIDGET_CONFIG` override), never to Lucid's read-only path.
    pub fn save_default(&self) -> Result<PathBuf, String> {
        let path = bwliss_config_path()
            .ok_or_else(|| "no home directory for widget config".to_string())?;
        self.save_to(&path)?;
        Ok(path)
    }

    pub fn next_uid(&mut self) -> String {
        loop {
            let n = self.next_id.max(1);
            self.next_id = self.next_id.saturating_add(1).max(1);
            let uid = format!("w{n}");
            if self.instance(&uid).is_none() {
                return uid;
            }
        }
    }

    pub fn top_z(&self) -> i32 {
        self.instances
            .iter()
            .map(|inst| inst.z_order)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }

    /// Adds a widget with Lucid's default variant/size/options. Returns its uid,
    /// or `None` when the board is at Lucid's 20-card capacity.
    pub fn add_widget(
        &mut self,
        kind: WidgetKind,
        variant: &str,
        wx: f32,
        wy: f32,
        screen_name: &str,
    ) -> Option<String> {
        if self.instances.len() >= MAX_WIDGETS {
            return None;
        }
        let requested = bounded_text(variant, 32).to_ascii_lowercase();
        let variant = if kind.supports_variant(&requested) {
            requested
        } else {
            kind.default_variant().to_string()
        };
        let uid = self.next_uid();
        let (bw, bh) = kind.fresh_size(&variant, self.laid_scale);
        let z_order = self.top_z();
        let wx = if wx.is_finite() { wx.round() } else { 0.0 };
        let wy = if wy.is_finite() { wy.round() } else { 0.0 };
        self.instances.push(WidgetInstance {
            uid: uid.clone(),
            kind,
            variant,
            wx: clamp_f32(wx, MIN_POS, MAX_POS),
            wy: clamp_f32(wy, MIN_POS, MAX_POS),
            bw,
            bh,
            zoom: 1.0,
            z_order,
            pinned: false,
            screen_name: bounded_text(screen_name, 64),
            opts: WidgetOptions::default(),
        });
        Some(uid)
    }

    pub fn remove_widget(&mut self, uid: &str) -> bool {
        let before = self.instances.len();
        self.instances.retain(|inst| inst.uid != uid);
        self.instances.len() != before
    }

    pub fn set_position(&mut self, uid: &str, wx: f32, wy: f32) -> bool {
        let Some(inst) = self.instances.iter_mut().find(|inst| inst.uid == uid) else {
            return false;
        };
        let wx = clamp_f32(
            if wx.is_finite() { wx.round() } else { inst.wx },
            MIN_POS,
            MAX_POS,
        );
        let wy = clamp_f32(
            if wy.is_finite() { wy.round() } else { inst.wy },
            MIN_POS,
            MAX_POS,
        );
        if inst.wx == wx && inst.wy == wy {
            return false;
        }
        inst.wx = wx;
        inst.wy = wy;
        true
    }

    pub fn set_size(&mut self, uid: &str, bw: f32, bh: f32) -> bool {
        let Some(inst) = self.instances.iter_mut().find(|inst| inst.uid == uid) else {
            return false;
        };
        let (min_w, min_h, max_w, max_h) = inst.kind.size_limits(&inst.variant);
        let bw = clamp_f32(
            if bw.is_finite() { bw.round() } else { inst.bw },
            min_w,
            max_w,
        );
        let bh = clamp_f32(
            if bh.is_finite() { bh.round() } else { inst.bh },
            min_h,
            max_h,
        );
        if inst.bw == bw && inst.bh == bh {
            return false;
        }
        inst.bw = bw;
        inst.bh = bh;
        true
    }

    pub fn reset_size(&mut self, uid: &str) -> bool {
        let laid = self.laid_scale;
        let Some(inst) = self.instances.iter_mut().find(|inst| inst.uid == uid) else {
            return false;
        };
        let (bw, bh) = inst.kind.fresh_size(&inst.variant, laid);
        if inst.bw == bw && inst.bh == bh {
            return false;
        }
        inst.bw = bw;
        inst.bh = bh;
        true
    }

    pub fn set_zoom(&mut self, uid: &str, zoom: f32) -> bool {
        let Some(inst) = self.instances.iter_mut().find(|inst| inst.uid == uid) else {
            return false;
        };
        let zoom = clamp_f32(
            if zoom.is_finite() { zoom } else { inst.zoom },
            EDIT_MIN_ZOOM,
            EDIT_MAX_ZOOM,
        );
        if (inst.zoom - zoom).abs() < 1e-6 {
            return false;
        }
        inst.zoom = zoom;
        true
    }

    pub fn set_variant(&mut self, uid: &str, variant: &str) -> bool {
        let laid = self.laid_scale;
        let Some(inst) = self.instances.iter_mut().find(|inst| inst.uid == uid) else {
            return false;
        };
        let variant = bounded_text(variant, 32).to_ascii_lowercase();
        if !inst.kind.supports_variant(&variant) || inst.variant == variant {
            return false;
        }
        let keep = inst.kind.is_resizable_variant(&inst.variant)
            && inst.kind.is_resizable_variant(&variant);
        let (min_w, min_h, max_w, max_h) = inst.kind.size_limits(&variant);
        let (fresh_w, fresh_h) = inst.kind.fresh_size(&variant, laid);
        inst.variant = variant;
        inst.bw = if keep {
            inst.bw.clamp(min_w, max_w)
        } else {
            fresh_w
        };
        inst.bh = if keep {
            inst.bh.clamp(min_h, max_h)
        } else {
            fresh_h
        };
        true
    }

    pub fn cycle_variant(&mut self, uid: &str) -> bool {
        let Some(inst) = self.instance(uid).cloned() else {
            return false;
        };
        let valid: Vec<&str> = inst.kind.variant_ids().to_vec();
        let index = valid.iter().position(|v| *v == inst.variant).unwrap_or(0);
        let next = valid[(index + 1) % valid.len()];
        self.set_variant(uid, next)
    }

    pub fn set_pinned(&mut self, uid: &str, pinned: bool) -> bool {
        let Some(inst) = self.instances.iter_mut().find(|inst| inst.uid == uid) else {
            return false;
        };
        if inst.pinned == pinned {
            return false;
        }
        inst.pinned = pinned;
        true
    }

    pub fn toggle_pinned(&mut self, uid: &str) -> bool {
        let Some(inst) = self.instance(uid) else {
            return false;
        };
        let next = !inst.pinned;
        self.set_pinned(uid, next)
    }

    pub fn set_option(&mut self, uid: &str, key: &str, value: &str) -> bool {
        let Some(inst) = self.instances.iter_mut().find(|inst| inst.uid == uid) else {
            return false;
        };
        let parse_bool = |raw: &str, fallback: bool| match raw.trim().to_ascii_lowercase().as_str()
        {
            "true" | "1" | "yes" | "on" => true,
            "false" | "0" | "no" | "off" => false,
            _ => fallback,
        };
        let is_notes = inst.kind == WidgetKind::Notes;
        let opts = &mut inst.opts;
        let before = opts.clone();
        match key {
            "tone" => opts.tone = Tone::parse(value),
            "showMonthName" | "show_month_name" => {
                opts.show_month_name = parse_bool(value, opts.show_month_name)
            }
            "showCpu" => opts.show_cpu = parse_bool(value, opts.show_cpu),
            "showRam" => opts.show_ram = parse_bool(value, opts.show_ram),
            "showDisk" => opts.show_disk = parse_bool(value, opts.show_disk),
            "showTemp" => opts.show_temp = parse_bool(value, opts.show_temp),
            "showGpu" => opts.show_gpu = parse_bool(value, opts.show_gpu),
            "interval" => {
                if let Ok(seconds) = value.trim().parse::<f32>() {
                    if seconds.is_finite() {
                        opts.interval_ms = (seconds.clamp(0.25, 60.0) * 1000.0).round() as u32;
                    }
                }
            }
            "artTint" => opts.art_tint = parse_bool(value, opts.art_tint),
            "showProgress" => opts.show_progress = parse_bool(value, opts.show_progress),
            "scroll" => opts.scroll = parse_bool(value, opts.scroll),
            "density" => {
                if let Some(density) = Density::parse(value) {
                    opts.density = density;
                }
            }
            // Shared key: visualiser tint vs the legacy notes tint.
            "tint" => {
                if is_notes {
                    opts.note_tint = bounded_text(value, 32);
                } else {
                    opts.tint = VisualiserTint::parse(value);
                }
            }
            "frost" => opts.frost = parse_bool(value, opts.frost),
            "rounded" => opts.rounded = parse_bool(value, opts.rounded),
            "flip" => opts.flip = parse_bool(value, opts.flip),
            "idleFade" => opts.idle_fade = parse_bool(value, opts.idle_fade),
            "hourMode" => opts.hour_mode = HourMode::parse(value),
            "seconds" => opts.seconds = parse_bool(value, opts.seconds),
            "dot" => opts.dot = parse_bool(value, opts.dot),
            "showDate" => {
                // Shared key: clock reads `show_date`, photo `photo_show_date`.
                let v = parse_bool(value, opts.show_date);
                opts.show_date = v;
                opts.photo_show_date = v;
            }
            "shape" => opts.shape = bounded_text(value, 32),
            "zones" => opts.zones = bounded_text(value, 16),
            "months" => opts.months = parse_bool(value, opts.months),
            "user" => opts.user = sanitize_github_user(value),
            "span" => opts.span = ProgressSpan::parse(value),
            "showTime" => opts.show_time = parse_bool(value, opts.show_time),
            "warnLow" => opts.warn_low = parse_bool(value, opts.warn_low),
            "set" => opts.toggle_set = bounded_text(value, 16),
            "showFans" => opts.show_fans = parse_bool(value, opts.show_fans),
            "showControls" => {
                opts.show_controls = parse_bool(value, opts.show_controls)
            }
            "units" => opts.units_bits = value.trim().eq_ignore_ascii_case("bits"),
            "showAddress" => {
                opts.show_address = parse_bool(value, opts.show_address)
            }
            "card" => opts.lyrics_card = parse_bool(value, opts.lyrics_card),
            "outline" => opts.lyrics_outline = parse_bool(value, opts.lyrics_outline),
            "lines" => opts.lyrics_two_lines = !value.trim().eq_ignore_ascii_case("one"),
            "order" => {
                opts.games_by_name = value.trim().eq_ignore_ascii_case("name")
            }
            "gameModeOnLaunch" => {
                opts.game_mode_on_launch =
                    parse_bool(value, opts.game_mode_on_launch)
            }
            "start" => {
                if let Ok(n) = value.trim().parse::<u32>() {
                    opts.shortcut_start = n.min(64);
                }
            }
            "hideDone" => opts.hide_done = parse_bool(value, opts.hide_done),
            "items" => opts.todo_items = parse_todo_items(value),
            "showHex" => opts.show_hex = parse_bool(value, opts.show_hex),
            "showShare" => opts.show_share = parse_bool(value, opts.show_share),
            "showRing" => opts.show_ring = parse_bool(value, opts.show_ring),
            "showClipboard" => {
                opts.show_clipboard = parse_bool(value, opts.show_clipboard)
            }
            "showBrowse" => opts.show_browse = parse_bool(value, opts.show_browse),
            "deviceId" => opts.device_id = bounded_text(value, 64),
            "presets" => opts.presets = bounded_text(value, 64),
            "source" => opts.photo_source = bounded_text(value, 16),
            "every" => {
                if let Ok(n) = value.trim().parse::<u32>() {
                    opts.photo_every_mins = n.min(24 * 60);
                }
            }
            "text" => opts.note_text = bounded_note_text(value, 16384),
            "edited" => {
                if let Ok(n) = value.trim().parse::<u64>() {
                    opts.note_edited_ms = n;
                }
            }
            _ => return false,
        }
        *opts != before
    }

    pub fn raise_widget(&mut self, uid: &str) -> bool {
        let top = self.top_z();
        let Some(inst) = self.instances.iter_mut().find(|inst| inst.uid == uid) else {
            return false;
        };
        if inst.z_order == top.saturating_sub(1) && top > 1 {
            // Already topmost.
            return false;
        }
        inst.z_order = top;
        true
    }

    pub fn set_screen_name(&mut self, uid: &str, name: &str) -> bool {
        let name = bounded_text(name, 64);
        let Some(inst) = self.instances.iter_mut().find(|inst| inst.uid == uid) else {
            return false;
        };
        if inst.screen_name == name {
            return false;
        }
        inst.screen_name = name;
        true
    }

    pub fn instance(&self, uid: &str) -> Option<&WidgetInstance> {
        self.instances.iter().find(|inst| inst.uid == uid)
    }

    pub fn layouts(&self, screen_w: f32, screen_h: f32, corner_scale: f32) -> Vec<WidgetLayout> {
        let mut out: Vec<WidgetLayout> = self
            .instances
            .iter()
            .map(|inst| self.layout_of(inst, screen_w, screen_h, corner_scale))
            .collect();
        out.sort_by_key(|layout| layout.z_order);
        out
    }

    pub fn layout_of(
        &self,
        instance: &WidgetInstance,
        screen_w: f32,
        screen_h: f32,
        corner_scale: f32,
    ) -> WidgetLayout {
        let laid = self.laid_scale;
        let zoom = if instance.zoom.is_finite() && instance.zoom > 0.0 {
            instance.zoom
        } else {
            1.0
        };
        let screen_w = if screen_w.is_finite() && screen_w > 0.0 {
            screen_w
        } else {
            LAYOUT_REF_W
        };
        let screen_h = if screen_h.is_finite() && screen_h > 0.0 {
            screen_h
        } else {
            LAYOUT_REF_H
        };
        // Boards are authored on Lucid's 1920x1080 canvas. Scaling the whole
        // arrangement with the output keeps spacing proportional and stops
        // lower cards (GitHub under Media) from being clamped into an overlap
        // on 1280x800 and similar smaller outputs.
        let fit = screen_fit_scale(screen_w, screen_h);
        let effective_zoom = zoom * fit;
        let size_scale = if instance.kind.is_resizable()
            || instance.kind.is_resizable_variant(&instance.variant)
        {
            1.0
        } else {
            laid
        };
        let body_w = (instance.bw * size_scale).round().max(1.0);
        let body_h = (instance.bh * size_scale).round().max(1.0);
        let w = (body_w * effective_zoom).round().max(1.0);
        let h = (body_h * effective_zoom).round().max(1.0);
        // Preserve the historical oversized-card clamp: a card at its stored
        // zoom larger than the output pins to the top-left.
        let oversized_w = body_w * zoom >= screen_w;
        let oversized_h = body_h * zoom >= screen_h;
        let x = if oversized_w {
            0.0
        } else {
            clamp_axis(instance.wx * fit, w, screen_w)
        };
        let y = if oversized_h {
            0.0
        } else {
            clamp_axis(instance.wy * fit, h, screen_h)
        };
        let corner = if corner_scale.is_finite() {
            corner_scale.clamp(0.0, 1.5)
        } else {
            1.0
        };
        let radius = if instance.kind.pill_variant(&instance.variant) {
            // Lucid draws pill faces with radius = half the short side.
            (w.min(h)) * 0.5
        } else {
            ((DESIGN_RADIUS_XL * laid * corner * effective_zoom).round())
                .clamp(0.0, (w.min(h)) * 0.5)
        };
        WidgetLayout {
            uid: instance.uid.clone(),
            kind: instance.kind,
            variant: instance.variant.clone(),
            x,
            y,
            w,
            h,
            body_w,
            body_h,
            zoom,
            screen_scale: fit,
            z_order: instance.z_order,
            screen_name: instance.screen_name.clone(),
            radius,
            bare: instance.kind.bare_variant(&instance.variant),
        }
    }
}

pub fn clamp_axis(value: f32, size: f32, screen: f32) -> f32 {
    let value = if value.is_finite() { value } else { 0.0 };
    if size >= screen {
        0.0
    } else {
        value.clamp(0.0, screen - size)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WidgetLayout {
    pub uid: String,
    pub kind: WidgetKind,
    pub variant: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub body_w: f32,
    pub body_h: f32,
    pub zoom: f32,
    /// Uniform scale from Lucid's 1920x1080 board to the current output.
    pub screen_scale: f32,
    pub z_order: i32,
    pub screen_name: String,
    pub radius: f32,
    pub bare: bool,
}

impl WidgetLayout {
    pub fn effective_zoom(&self) -> f32 {
        let scale = if self.screen_scale.is_finite() && self.screen_scale > 0.0 {
            self.screen_scale
        } else {
            1.0
        };
        let zoom = if self.zoom.is_finite() && self.zoom > 0.0 {
            self.zoom
        } else {
            1.0
        };
        zoom * scale
    }

    pub fn rect(&self) -> (f32, f32, f32, f32) {
        (self.x, self.y, self.w, self.h)
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

