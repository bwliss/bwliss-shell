// SPDX-License-Identifier: LicenseRef-Unknown
//! Dock layout, magnification and scene tests.

use super::paint_test_support::*;
use super::*;

#[test]
fn dock_layout_fits_many_items_at_supported_output_widths() {
    let entries = many_dock_entries();
    let look = LookConfig::default();
    assert_eq!(entries.len(), 15);
    assert_eq!(DOCK_SURFACE_HEIGHT, 112.0);
    assert!((75.0..=84.0).contains(&DOCK_EXCLUSIVE_ZONE));
    for width in [720.0_f32, 960.0, 1280.0, 1920.0] {
        let layout = dock_layout_look(width, DOCK_SURFACE_HEIGHT, &entries, &look);
        assert_eq!(layout.item_count, 15, "width {width}");
        assert_eq!(layout.slots.len(), 15, "width {width}");
        assert!(layout.panel.x >= 0.0);
        assert!(
            layout.panel.right() <= width + 0.001,
            "panel overflows {width}: {:?}",
            layout.panel
        );
        assert!((layout.panel.cx() - width * 0.5).abs() < 0.01);
        let shell_h = layout.icon_size + look.dp(20.0);
        assert_eq!(layout.panel.h, shell_h);
        assert_eq!(
            layout.panel.y,
            DOCK_SURFACE_HEIGHT - look.dock_bottom_margin_px() - shell_h
        );
        assert!(
            (layout.panel.bottom() - (DOCK_SURFACE_HEIGHT - look.dock_bottom_margin_px())).abs()
                < 0.001
        );
        assert_eq!(layout.separator_after, Some(13));
        assert!(layout.separator.is_some());
        assert!(layout.panel.w < width, "dock must stay a floating pill");
        for (index, slot) in layout.slots.iter().enumerate() {
            assert_eq!(slot.index, index);
            assert!(slot.icon.x >= layout.panel.x);
            assert!(slot.icon.right() <= layout.panel.right());
            assert!(slot.icon.y >= layout.panel.y);
            assert!(slot.icon.bottom() <= layout.panel.bottom());
            assert!((slot.icon.bottom() - layout.slot_bottom).abs() < 0.001);
            assert_eq!(
                dock_hit(&layout, slot.icon.cx(), slot.icon.cy()),
                Some(DockHit::Item(index))
            );
            assert_eq!(
                dock_hit(&layout, slot.icon.cx(), layout.headroom_top + 1.0),
                Some(DockHit::Item(index))
            );
        }
        for pair in layout.slots.windows(2) {
            assert!(
                pair[0].icon.right() < pair[1].icon.x,
                "slots overlap at width {width}"
            );
        }
        let input = dock_input_rects(&layout);
        assert_eq!(input[0], layout.panel);
        for rect in &input {
            assert!(rect.x >= 0.0 && rect.right() <= width + 0.001);
            assert!(rect.y >= 0.0 && rect.bottom() <= DOCK_SURFACE_HEIGHT + 0.001);
            assert!(rect.x >= layout.panel.x - 0.001);
            assert!(rect.right() <= layout.panel.right() + 0.001);
            assert!(!rect.contains(0.0, 0.0));
            assert!(!rect.contains(width - 1.0, 0.0));
        }
        // Transparent side margins and upper surface corners stay click-through.
        assert_eq!(dock_hit(&layout, 0.0, DOCK_SURFACE_HEIGHT * 0.5), None);
        assert_eq!(
            dock_hit(&layout, width - 1.0, DOCK_SURFACE_HEIGHT * 0.5),
            None
        );
    }

    let narrow = dock_layout_look(720.0, DOCK_SURFACE_HEIGHT, &entries, &look);
    assert!(narrow.icon_size < look.dock_slot_size());
    assert!(narrow.icon_size >= DOCK_MIN_ICON);
    assert!(narrow.spacing < look.dock_spacing_px());
    assert!(narrow.spacing >= DOCK_MIN_SPACING);
    let wide = dock_layout_look(1920.0, DOCK_SURFACE_HEIGHT, &entries, &look);
    assert_eq!(wide.icon_size, look.dock_slot_size());
    assert_eq!(wide.spacing, look.dock_spacing_px());

    let empty = dock_layout_look(1280.0, DOCK_SURFACE_HEIGHT, &[], &look);
    assert_eq!(empty.item_count, 0);
    assert!(empty.slots.is_empty());
    assert_eq!(empty.panel.w, 0.0);
    assert!(dock_input_rects(&empty).is_empty());
    assert_eq!(dock_hit(&empty, 640.0, 80.0), None);

    let many: Vec<DockEntry> = (0..120)
        .map(|index| DockEntry {
            key: format!("app-{index}"),
            name: format!("App {index}"),
            pinned: true,
            running: false,
            focused: false,
            window_count: 1,
            icon: None,
        })
        .collect();
    let cramped = dock_layout_look(320.0, DOCK_SURFACE_HEIGHT, &many, &look);
    assert!(cramped.item_count < many.len());
    assert!(cramped.panel.right() <= 320.0 + 0.001);
    assert!(cramped.slots.iter().all(|slot| {
        slot.icon.x >= cramped.panel.x && slot.icon.right() <= cramped.panel.right() + 0.001
    }));
}

#[test]
fn dock_surface_height_covers_peak_magnified_tooltip() {
    let look = LookConfig::default();
    let height = dock_surface_height(&look);
    assert!(height > DOCK_SURFACE_HEIGHT, "{height}");

    let entries = many_dock_entries();
    let rest = dock_layout_look(1280.0, height, &entries, &look);
    let pointer_x = rest.slots[1].icon.cx();
    let layout = dock_layout_animated(1280.0, height, &entries, &look, Some(pointer_x), 1.0);
    let slot = &layout.slots[1];

    let tip = glint::widgets::TooltipStyle::lucid(look.dp(1.0), look.fs(1.0));
    let tip_h = tip.pad_y * 2.0 + tip.label_size * 1.22 + tip.line_gap + tip.detail_size * 1.22;
    let tooltip_top =
        slot.icon.y - look.dock_hover_lift(true).max(0.0) - look.dp(6.0) - tip_h - look.dp(4.0);
    assert!(
        tooltip_top >= -0.01,
        "two-line tooltip at peak magnify crops by {}px (slot {:?}, tip_h {tip_h})",
        -tooltip_top,
        slot.icon
    );
}

#[test]
fn dock_live_layout_matches_lucid_geometry_and_notch_shell() {
    let look = live_look();
    assert_eq!(look.dock_slot_size(), 42.0);
    assert_eq!(look.dock_spacing_px(), 14.0);
    assert_eq!(look.dock_pitch(), 56.0);
    assert_eq!(look.dock_mag_width(), 94.5);
    assert_eq!(look.dock_shell_height(), 59.0);
    assert!((look.glass_alpha - 0.235).abs() < 1e-6);

    let entries = many_dock_entries();
    let layout = dock_layout_look(1280.0, DOCK_SURFACE_HEIGHT, &entries, &look);
    assert_eq!(layout.item_count, 15);
    assert_eq!(layout.slots.len(), 15);
    assert_eq!(layout.icon_size, 42.0);
    assert_eq!(layout.glyph_size, 42.0);
    assert_eq!(layout.spacing, 14.0);
    // 14 pinned + 1 running: 15*42 + 13*14 + (dp10 + dp21) = 839 row;
    // shell = row + dp24 = 859.
    assert!(
        (layout.rest_width - 839.0).abs() < 0.001,
        "{}",
        layout.rest_width
    );
    assert!((layout.panel.w - 859.0).abs() < 0.001, "{}", layout.panel.w);
    assert_eq!(layout.panel.h, 59.0);
    // Live dockStyle notch: flush bottom, square bottom corners, top 14.
    assert_eq!(layout.panel.y, 53.0);
    assert_eq!(layout.panel.bottom(), 112.0);
    assert_eq!(layout.panel.x, (1280.0 - 859.0) * 0.5);
    assert_eq!(layout.panel_radii, [14.0, 14.0, 0.0, 0.0]);
    assert_eq!(layout.separator_after, Some(13));
    let separator = layout.separator.expect("pinned/running separator");
    assert_eq!(separator.w, 3.0);
    assert_eq!(separator.h, 26.0);
    // dp12 = 10 left padding; icon centred vertically in the 59 shell.
    assert_eq!(layout.slot_bottom, 53.0 + (59.0 + 42.0) * 0.5);
    assert_eq!(layout.slots[0].icon.x, layout.panel.x + 10.0);
    assert_eq!(layout.slots[0].icon.y, layout.slot_bottom - 42.0);
    assert_eq!(layout.slots[13].icon.x, layout.panel.x + 10.0 + 13.0 * 56.0);
    assert_eq!(
        layout.slots[14].icon.x,
        layout.panel.x + 10.0 + 14.0 * 56.0 + (9.0 + 18.0 - 14.0)
    );
    assert_eq!(
        layout.slots[14].icon.x - layout.slots[13].icon.right(),
        27.0
    );
    assert_eq!(layout.panel.right() - layout.slots[14].icon.right(), 10.0);
    for (index, slot) in layout.slots.iter().enumerate() {
        assert_eq!(slot.scale, 1.0);
        assert!((slot.icon.bottom() - layout.slot_bottom).abs() < 1e-4);
        assert_eq!(
            dock_hit(&layout, slot.icon.cx(), slot.icon.cy()),
            Some(DockHit::Item(index))
        );
    }
    // All pinned: 15*42 + 14*14 = 826 row, +dp24 = 846 shell.
    let pinned: Vec<DockEntry> = entries
        .iter()
        .take(14)
        .cloned()
        .chain(std::iter::once(DockEntry {
            key: "pin-14".to_owned(),
            name: "Pinned 15".to_owned(),
            pinned: true,
            running: true,
            focused: false,
            window_count: 1,
            icon: None,
        }))
        .collect();
    let no_sep = dock_layout_look(1280.0, DOCK_SURFACE_HEIGHT, &pinned, &look);
    assert!(no_sep.separator.is_none());
    assert_eq!(no_sep.separator_after, None);
    assert!((no_sep.rest_width - 826.0).abs() < 1e-3);
    assert!((no_sep.panel.w - 846.0).abs() < 1e-3);
}

#[test]
fn dock_cosine_magnification_and_reflow_match_lucid_formula() {
    let look = live_look();
    let entries = many_dock_entries();
    let rest = dock_layout_look(1280.0, DOCK_SURFACE_HEIGHT, &entries, &look);
    let pointer_x = rest.slots[7].icon.cx();
    let energy = 1.0_f32;
    let layout = dock_layout_animated(
        1280.0,
        DOCK_SURFACE_HEIGHT,
        &entries,
        &look,
        Some(pointer_x),
        energy,
    );
    let slot_size = look.dock_slot_size();
    let pitch = look.dock_pitch();
    let peak = look.dock.magnify_scale;
    let mag_w = look.dock_mag_width();
    let pad_left = look.dp(12.0);
    let pad_total = look.dp(24.0);
    let row_spacing = look.dp(10.0);
    let lead = look.dp(21.0);
    let extra = row_spacing + lead - look.dock_spacing_px();
    assert_eq!(layout.mag_energy, 1.0);
    assert_eq!(layout.mag_width, mag_w);
    assert_eq!(layout.magnify_peak, peak);

    // Pure formula spot checks.
    assert_eq!(dock_cosine_falloff(mag_w, mag_w, 1.0), 0.0);
    assert_eq!(dock_cosine_falloff(0.0, mag_w, 0.0), 0.0);
    assert!((dock_cosine_falloff(0.0, mag_w, 1.0) - 1.0).abs() < 1e-6);
    assert!(
        (dock_cosine_falloff(mag_w * 0.5, mag_w, 1.0) - std::f32::consts::FRAC_1_SQRT_2).abs()
            < 1e-5
    );
    assert!(
        (dock_cosine_falloff(mag_w * 0.5, mag_w, 0.5) - 0.5 * std::f32::consts::FRAC_1_SQRT_2)
            .abs()
            < 1e-5
    );

    // Verify every slot's scale, width, centre shift and floor anchoring
    // against the cosine field on the recentred rest grid.
    let content_left = layout.panel.x + pad_left;
    let pointer_local = pointer_x - content_left;
    let split = 14_usize;
    let mut shift = 0.0_f32;
    let mut total_growth = 0.0_f32;
    for (index, slot) in layout.slots.iter().enumerate() {
        let rest_x = index as f32 * pitch + if index >= split { extra } else { 0.0 };
        let distance = (pointer_local - (rest_x + slot_size * 0.5)).abs();
        let expected_falloff = if distance < mag_w {
            (std::f32::consts::PI * distance / (2.0 * mag_w)).cos() * energy
        } else {
            0.0
        };
        let expected_scale = 1.0 + (peak - 1.0) * expected_falloff;
        assert!(
            (slot.scale - expected_scale).abs() < 1e-4,
            "slot {index}: scale {} expected {expected_scale}",
            slot.scale
        );
        assert!((slot.icon.w - slot_size * slot.scale).abs() < 1e-3);
        let expected_cx = content_left + rest_x + slot_size * 0.5 + shift;
        assert!(
            (slot.icon.cx() - expected_cx).abs() < 0.01,
            "slot {index}: cx {} expected {expected_cx}",
            slot.icon.cx()
        );
        // Bottom edge stays on the dock floor; y = floor - slot*scale.
        assert!((slot.icon.bottom() - layout.slot_bottom).abs() < 1e-3);
        assert!((slot.icon.y - (layout.slot_bottom - slot_size * slot.scale)).abs() < 1e-3);
        let growth = slot_size * (slot.scale - 1.0);
        shift += growth;
        total_growth += growth;
    }
    // Row width = restWidth + sum growth, shell recentred symmetrically.
    assert!(
        (layout.rest_width + total_growth - layout.panel.w + pad_total).abs() < 0.05,
        "panel {} rest {} growth {}",
        layout.panel.w,
        layout.rest_width,
        total_growth
    );
    assert!((layout.panel.cx() - 640.0).abs() < 1e-3);
    assert!(layout.panel.w > rest.panel.w + 20.0);
    assert!(layout.panel.x < rest.panel.x);
    assert!(layout.panel.right() > rest.panel.right());
    assert!(layout.slots[7].scale > 1.2, "pointer region magnifies");
    assert!(layout.slots[7].scale <= peak + 1e-5);
    assert_eq!(layout.slots[0].scale, 1.0, "far slots stay at rest");

    // Magnified icons are still clickable at their reflowed positions; the
    // rest-grid centres are no longer valid for shifted icons.
    for (index, slot) in layout.slots.iter().enumerate() {
        assert!(
            (dock_hit(&layout, slot.icon.cx(), slot.icon.cy()) == Some(DockHit::Item(index))),
            "reflowed hit failed for {index}"
        );
        assert_eq!(
            dock_hit(&layout, slot.icon.cx(), layout.headroom_top + 1.0),
            Some(DockHit::Item(index))
        );
    }
    assert!(layout.headroom_top < layout.panel.y);
    let input = dock_input_rects(&layout);
    assert!(
        input.len() > 1,
        "magnified headroom missing from input region"
    );
    assert_eq!(input[0], layout.panel);
    assert!(input.iter().any(|rect| rect.y < layout.panel.y));
    for rect in &input {
        assert!(rect.x >= 0.0 && rect.right() <= 1280.0 + 1e-3);
        assert!(rect.y >= 0.0 && rect.bottom() <= DOCK_SURFACE_HEIGHT + 1e-3);
    }

    // Energy scales the lobe continuously without changing the grid.
    let half = dock_layout_animated(
        1280.0,
        DOCK_SURFACE_HEIGHT,
        &entries,
        &look,
        Some(pointer_x),
        0.5,
    );
    assert!(half
        .slots
        .iter()
        .any(|slot| slot.scale > 1.1 && slot.scale < 1.4));
    assert!(half.panel.w > rest.panel.w && half.panel.w < layout.panel.w);
    // Pointer movement updates magnification immediately on the same frame.
    let moved = dock_layout_animated(
        1280.0,
        DOCK_SURFACE_HEIGHT,
        &entries,
        &look,
        Some(rest.slots[12].icon.cx()),
        1.0,
    );
    assert!(moved.slots[12].scale > 1.2);
    assert!((moved.slots[7].scale - 1.0).abs() < 0.05);
    // Magnify switched off in the look config yields a resting layout.
    let no_mag = LookConfig::from_json(
        br#"{"uiScale":0.85,"cornerScale":1.25,"dockIconSize":49,"dockSpacing":17,"dockRadius":13,"dockMagnify":false,"dockMagnifyScale":1.55,"dockMagnifyWidth":2.25,"dockStyle":"notch"}"#,
        None,
    );
    let disabled = dock_layout_animated(
        1280.0,
        DOCK_SURFACE_HEIGHT,
        &entries,
        &no_mag,
        Some(pointer_x),
        1.0,
    );
    assert_eq!(disabled.mag_energy, 0.0);
    assert!(disabled.slots.iter().all(|slot| slot.scale == 1.0));
}

#[test]
fn dock_split_rows_magnify_independently_without_crossing_separator() {
    let look = live_look();
    let entries = many_dock_entries();
    let rest = dock_layout_look(1280.0, DOCK_SURFACE_HEIGHT, &entries, &look);
    let pinned_pointer = rest.slots[13].icon.cx();
    let pinned = dock_layout_animated(
        1280.0,
        DOCK_SURFACE_HEIGHT,
        &entries,
        &look,
        Some(pinned_pointer),
        1.0,
    );
    assert!(pinned.slots[13].scale > 1.2);
    assert_eq!(
        pinned.slots[14].scale, 1.0,
        "running row must not inherit the pinned row's cosine field"
    );
    assert_eq!(pinned.rest_width, rest.rest_width);

    let running_pointer = rest.slots[14].icon.cx();
    let running = dock_layout_animated(
        1280.0,
        DOCK_SURFACE_HEIGHT,
        &entries,
        &look,
        Some(running_pointer),
        1.0,
    );
    assert!(running.slots[14].scale > 1.2);
    assert_eq!(
        running.slots[13].scale, 1.0,
        "pinned row must not inherit the running row's cosine field"
    );
    assert!((running.panel.cx() - 640.0).abs() < 1e-3);

    // Both rows keep independent widths when their energies differ during
    // a pinned <-> running handover.
    let both = dock_layout_animated_rows(
        1280.0,
        DOCK_SURFACE_HEIGHT,
        &entries,
        &look,
        Some(running_pointer),
        [0.25, 0.75],
    );
    assert!(both
        .slots
        .iter()
        .any(|slot| slot.index == 14 && slot.scale > 1.2));
    let pinned_rest = dock_row_width(look.dock_slot_size(), look.dock_spacing_px(), 14);
    let running_rest = dock_row_width(look.dock_slot_size(), look.dock_spacing_px(), 1);
    let pinned_local = running_pointer - (both.panel.x + look.dp(12.0));
    let running_local = running_pointer
        - (both.panel.x
            + look.dp(12.0)
            + pinned_rest
            + both.slots[0..14]
                .iter()
                .map(|slot| slot.icon.w - look.dock_slot_size())
                .sum::<f32>()
            + look.dp(10.0)
            + look.dp(21.0));
    let mut expected_pinned_growth = 0.0;
    for index in 0..14 {
        let center = index as f32 * look.dock_pitch() + look.dock_slot_size() * 0.5;
        let distance = (pinned_local - center).abs();
        let scale = 1.0
            + (look.dock.magnify_scale - 1.0)
                * dock_cosine_falloff(distance, look.dock_mag_width(), 0.25);
        assert!((both.slots[index].scale - scale).abs() < 1e-3);
        expected_pinned_growth += look.dock_slot_size() * (scale - 1.0);
    }
    let running_center = look.dock_slot_size() * 0.5;
    let running_scale = 1.0
        + (look.dock.magnify_scale - 1.0)
            * dock_cosine_falloff(
                (running_local - running_center).abs(),
                look.dock_mag_width(),
                0.75,
            );
    assert!((both.slots[14].scale - running_scale).abs() < 1e-3);
    let running_growth = look.dock_slot_size() * (running_scale - 1.0);
    let expected_panel_w = pinned_rest
        + running_rest
        + look.dp(10.0)
        + look.dp(21.0)
        + look.dp(24.0)
        + expected_pinned_growth
        + running_growth;
    assert!(
        (both.panel.w - expected_panel_w).abs() < 0.01,
        "panel {} expected {}",
        both.panel.w,
        expected_panel_w
    );
}

#[test]
fn dock_motion_tweens_pinned_and_running_row_energies_independently() {
    let look = live_look();
    let entries = many_dock_entries();
    let rest = dock_layout_look(1280.0, DOCK_SURFACE_HEIGHT, &entries, &look);
    let pinned_x = rest.slots[13].icon.cx();
    let running_x = rest.slots[14].icon.cx();
    let mut model = DockModel {
        width: 1280.0,
        height: DOCK_SURFACE_HEIGHT,
        entries,
        hover: Some(13),
        pressed: None,
        tip: None,
        pointer_x: Some(pinned_x),
    };
    let mut motion = DockMotion::new();
    motion.sync_with_look(&model, &look);
    motion.snap();
    assert_eq!(motion.row_energies(), [1.0, 0.0]);
    assert!((motion.energy() - 1.0).abs() < 1e-6);

    let duration = look.ms(DOCK_MAGNIFY_ENERGY_SECS * 1000.0) / 1000.0;
    model.hover = Some(14);
    model.pointer_x = Some(running_x);
    motion.sync_with_look(&model, &look);
    assert!(motion.is_animating());
    motion.advance(duration * 0.5);
    let half = motion.row_energies();
    assert!((half[0] - 0.5).abs() < 1e-3, "pinned fade {half:?}");
    assert!((half[1] - 0.5).abs() < 1e-3, "running rise {half:?}");
    motion.advance(duration * 0.5);
    assert!(motion.row_energies()[0].abs() < 1e-4);
    assert!((motion.row_energies()[1] - 1.0).abs() < 1e-4);
}

#[test]
fn dock_magnify_energy_is_theme_ms_140_out_cubic_with_anchored_leave() {
    let look = live_look();
    let asset = fixture_dock_icon();
    let entries: Vec<DockEntry> = (0..5)
        .map(|index| DockEntry {
            key: format!("app-{index}"),
            name: format!("App {index}"),
            pinned: true,
            running: index == 0,
            focused: index == 0,
            window_count: usize::from(index == 0),
            icon: (index == 0).then(|| Arc::clone(&asset)),
        })
        .collect();
    let rest = dock_layout_look(960.0, DOCK_SURFACE_HEIGHT, &entries, &look);
    let pointer_x = rest.slots[2].icon.cx();
    let mut model = DockModel {
        width: 960.0,
        height: DOCK_SURFACE_HEIGHT,
        entries: entries.clone(),
        hover: None,
        pressed: None,
        tip: None,
        pointer_x: None,
    };
    let mut motion = DockMotion::new();
    motion.sync_with_look(&model, &look);
    assert_eq!(motion.energy(), 0.0);
    assert!(!motion.is_animating());

    // Enter: energy tweens 0 -> 1 over Theme.ms(240) with smoothstep.
    let duration = look.ms(DOCK_MAGNIFY_ENERGY_SECS * 1000.0) / 1000.0;
    assert!(duration > 0.2);
    model.hover = Some(0);
    model.pointer_x = Some(pointer_x);
    motion.sync_with_look(&model, &look);
    assert!(motion.is_animating());
    motion.advance(duration * 0.5);
    assert!(
        (motion.energy() - 0.5).abs() < 1e-4,
        "half-way smoothstep should be 0.5, got {}",
        motion.energy()
    );
    motion.advance(duration * 0.5);
    assert!((motion.energy() - 1.0).abs() < 1e-4);
    // State layer spring also settles with the scheduler.
    let mut steps = 0;
    while motion.is_animating() && steps < 1200 {
        motion.advance(1.0 / 120.0);
        steps += 1;
    }
    assert!(!motion.is_animating());
    let settled = motion.snapshot();
    assert!((settled.energy - 1.0).abs() < 1e-4);
    assert_eq!(settled.items[0].layer, 0.);
    assert_eq!(settled.items[0].hover, 1.);
    let settled_layout = dock_layout_animated(
        960.0,
        DOCK_SURFACE_HEIGHT,
        &entries,
        &look,
        model.pointer_x,
        settled.energy,
    );
    assert!(settled_layout.slots.iter().any(|slot| slot.scale > 1.2));

    // Leave: hover clears but the last pointer x stays as the fade anchor,
    // and the scheduler keeps rendering ~120Hz until the tween settles.
    model.hover = None;
    motion.sync_with_look(&model, &look);
    assert_eq!(motion.pointer_x(), Some(pointer_x));
    assert!(motion.is_animating());
    motion.advance(duration * 0.5);
    assert!(
        (motion.energy() - 0.5).abs() < 1e-4,
        "fading half-way should be 0.5, got {}",
        motion.energy()
    );
    let fading = motion.snapshot();
    assert!(fading.energy > 0.0 && fading.energy < 1.0);
    motion.advance(duration * 0.5);
    assert!(motion.energy().abs() < 1e-4);
    let rest_again = dock_layout_animated(
        960.0,
        DOCK_SURFACE_HEIGHT,
        &entries,
        &look,
        model.pointer_x,
        0.0,
    );
    assert!(rest_again
        .slots
        .iter()
        .all(|slot| (slot.scale - 1.0).abs() < 1e-6));

    // Mid-flight reversal retargets from the current value.
    model.hover = Some(0);
    motion.sync_with_look(&model, &look);
    motion.advance(0.070);
    let mid = motion.energy();
    model.hover = None;
    motion.sync_with_look(&model, &look);
    motion.advance(0.010);
    let reversed = motion.energy();
    assert!(reversed < mid && reversed > 0.0);

    // Reduced motion snaps the energy to its target at once.
    model.hover = Some(0);
    motion.sync_with_look(&model, &look);
    motion.snap();
    assert!((motion.energy() - 1.0).abs() < 1e-5);
    assert!(!motion.is_animating());

    // Launch bounce still works alongside the energy curve.
    assert!(motion.bounce("app-0"));
    assert!(!motion.bounce("missing"));
    assert!(motion.is_animating());
    for _ in 0..4 {
        motion.advance(1.0 / 120.0);
    }
    let bounced = motion.snapshot().items[0].bounce;
    assert!(bounced < -1.0, "expected upward bounce, got {bounced}");
    let mut steps = 0;
    while motion.is_animating() && steps < 1200 {
        motion.advance(1.0 / 120.0);
        steps += 1;
    }
    assert!(!motion.is_animating());
    assert_eq!(motion.snapshot().items[0].bounce, 0.0);
}

#[test]
fn dock_scene_paints_lucid_glass_shell_icons_monograms_and_indicators() {
    let look = live_look();
    let asset = fixture_dock_icon();
    let entries = vec![
        DockEntry {
            key: "zen".to_owned(),
            name: "Zen".to_owned(),
            pinned: true,
            running: true,
            focused: true,
            window_count: 1,
            icon: Some(Arc::clone(&asset)),
        },
        DockEntry {
            key: "zed".to_owned(),
            name: "Zed".to_owned(),
            pinned: true,
            running: false,
            focused: false,
            window_count: 1,
            icon: None,
        },
        DockEntry {
            key: "editor".to_owned(),
            name: "editor".to_owned(),
            pinned: false,
            running: true,
            focused: false,
            window_count: 1,
            icon: None,
        },
    ];
    let model = DockModel {
        width: 1280.0,
        height: DOCK_SURFACE_HEIGHT,
        entries,
        hover: None,
        pressed: None,
        tip: None,
        pointer_x: None,
    };
    assert_eq!(dock_monogram("zen browser"), "Z");
    assert_eq!(dock_monogram("  discord"), "D");
    assert_eq!(dock_monogram("!!!"), "•");

    let theme = ThemePalette::default().overlay(&serde_json::json!({
        "surface_container": "#212223",
        "surface_container_high": "#313233",
        "container_highest": "#414243",
        "surface_container_highest": "#414243",
        "outline_variant": "#616263",
        "primary": "#a1b2c3",
        "on_surface": "#f0e0d0",
        "on_surface_variant": "#c0d0e0",
        "secondary_container": "#718293",
        "on_secondary_container": "#fafafa"
    }));
    let palette = Palette::from_theme_with_glass(&theme, look.glass_alpha);
    let layout = dock_layout_look(model.width, model.height, &model.entries, &look);
    let scene = dock_scene_animated_with_look(
        &model,
        &theme,
        &DockAnim::snap_with_look(&model, &look),
        &look,
    );

    assert_eq!(scene.clear, hex(0x000000, 0.0));
    // Frosted glass shell keeps an opaque-enough tint floor over dark wallpapers.
    let shell = &scene.rects[0];
    assert_eq!(
        shell.fill,
        [
            palette.container[0],
            palette.container[1],
            palette.container[2],
            0.84
        ]
    );
    assert!((shell.fill[3] - 0.84).abs() < 1e-6);
    assert!((shell.fill[0] - 0x21 as f32 / 255.0).abs() < 1e-6);
    assert_eq!(shell.radii, [14.0, 14.0, 0.0, 0.0]);
    assert_eq!(shell.border, None, "outline width 0 draws no border");
    assert_eq!(
        (shell.x, shell.y, shell.w, shell.h),
        (
            layout.panel.x,
            layout.panel.y,
            layout.panel.w,
            layout.panel.h
        )
    );

    // Separator: 3px capsule in outline variant at 0.65.
    let separator = layout.separator.expect("separator");
    let sep_drawn = scene
        .rects
        .iter()
        .find(|rect| (rect.x - separator.x).abs() < 1e-4 && (rect.h - separator.h).abs() < 1e-4)
        .expect("separator rect missing");
    assert_eq!(sep_drawn.fill, with_alpha(palette.outline_variant, 0.65));
    assert!((sep_drawn.w - 3.0).abs() < 1e-4);
    assert!((sep_drawn.radii[0] - 1.5).abs() < 1e-4);

    assert_eq!(scene.images.len(), 1);
    assert_eq!(scene.images[0].asset.key, asset.key);
    let slot0 = layout.slots[0];
    assert!((scene.images[0].x + scene.images[0].w * 0.5 - slot0.icon.cx()).abs() < 0.01);
    assert!((scene.images[0].y + scene.images[0].h * 0.5 - slot0.icon.cy()).abs() < 0.01);
    assert!((scene.images[0].w - layout.glyph_size).abs() < 0.01);

    // Monograms use bgHigh (highest container) and accent ink.
    let monogram_tile = scene
        .rects
        .iter()
        .find(|rect| rect.fill == palette.container_highest && rect.w > 20.0)
        .expect("monogram tile missing");
    assert!(monogram_tile.radii[0] > 0.0);
    assert!(scene
        .texts
        .iter()
        .any(|text| text.text == "Z" && text.color == palette.primary));
    assert!(scene
        .texts
        .iter()
        .any(|text| text.text == "E" && text.color == palette.primary));

    // No Lucid focused plate and no hover tile at rest.
    assert!(!scene
        .rects
        .iter()
        .any(|rect| rect.fill == with_alpha(palette.primary, 0.16)));

    // Indicators: focused active = 18-unit capsule, running = 6-unit, white.
    let unit = (layout.icon_size / 46.0) * look.dock.magnify_scale;
    let expected_focused_w = ((18.0 * unit + 0.5).floor()) / look.dock.magnify_scale;
    let expected_running_w = ((6.0 * unit + 0.5).floor()) / look.dock.magnify_scale;
    let expected_h = ((3.5 * unit + 0.5).floor()) / look.dock.magnify_scale;
    assert!(scene.rects.iter().any(|rect| {
        rect.fill == [1.0, 1.0, 1.0, 1.0]
            && (rect.w - expected_focused_w).abs() < 1e-3
            && (rect.h - expected_h).abs() < 1e-3
    }));
    assert!(scene.rects.iter().any(|rect| {
        rect.fill == [1.0, 1.0, 1.0, 1.0]
            && (rect.w - expected_running_w).abs() < 1e-3
            && (rect.h - expected_h).abs() < 1e-3
    }));
    for rect in scene
        .rects
        .iter()
        .filter(|rect| rect.fill == [1.0, 1.0, 1.0, 1.0] && rect.h < 4.0)
    {
        assert!(
            rect.y > layout.slot_bottom,
            "indicator sits below icon floor"
        );
        assert!(
            rect.y + rect.h < layout.panel.bottom(),
            "indicator stays inside shell padding"
        );
    }
}

#[test]
fn dock_hover_swell_lift_and_press_apply_after_magnify() {
    let look = live_look();
    let entries = vec![
        DockEntry {
            key: "active".to_owned(),
            name: "Active".to_owned(),
            pinned: true,
            running: true,
            focused: false,
            window_count: 1,
            icon: None,
        },
        DockEntry {
            key: "idle".to_owned(),
            name: "Idle".to_owned(),
            pinned: true,
            running: false,
            focused: false,
            window_count: 1,
            icon: None,
        },
    ];
    let theme = ThemePalette::default();
    let baseline = DockModel {
        width: 960.0,
        height: DOCK_SURFACE_HEIGHT,
        entries: entries.clone(),
        hover: None,
        pressed: None,
        tip: None,
        pointer_x: None,
    };
    let layout = dock_layout_look(960.0, DOCK_SURFACE_HEIGHT, &entries, &look);
    let base_scene = dock_scene_animated_with_look(
        &baseline,
        &theme,
        &DockAnim::snap_with_look(&baseline, &look),
        &look,
    );
    let base_tile = base_scene
        .rects
        .iter()
        .find(|rect| rect.w == layout.icon_size && rect.h == layout.icon_size)
        .expect("base monogram box");
    let base_rect = base_tile.clone();

    let hovered = DockModel {
        hover: Some(0),
        ..baseline.clone()
    };
    let scene = dock_scene_animated_with_look(
        &hovered,
        &theme,
        &DockAnim::snap_with_look(&hovered, &look),
        &look,
    );
    let swell = look.dock_hover_swell(true);
    let lift = look.dock_hover_lift(true);
    let hover_rect = scene
        .rects
        .iter()
        .find(|rect| {
            (rect.w - layout.icon_size * (1.0 + swell)).abs() < 0.01
                && (rect.h - layout.icon_size * (1.0 + swell)).abs() < 0.01
        })
        .expect("hover swell box missing");
    assert!((hover_rect.y + hover_rect.h - (base_rect.y + base_rect.h - lift)).abs() < 0.01);
    assert!((hover_rect.x + hover_rect.w * 0.5 - (base_rect.x + base_rect.w * 0.5)).abs() < 0.01);
    assert_eq!(
        layout.slots[0].scale, 1.0,
        "hover swell is separate from magnify"
    );

    let pressed = DockModel {
        hover: Some(0),
        pressed: Some(0),
        ..baseline.clone()
    };
    let scene = dock_scene_animated_with_look(
        &pressed,
        &theme,
        &DockAnim::snap_with_look(&pressed, &look),
        &look,
    );
    let press_rect = scene
        .rects
        .iter()
        .find(|rect| (rect.w - layout.icon_size * 0.94).abs() < 0.01)
        .expect("pressed box missing");
    assert!(
        (press_rect.y + press_rect.h - (base_rect.y + base_rect.h - look.dock_press_offset()))
            .abs()
            < 0.01
    );
}

#[test]
fn lucid_glass_alpha_reaches_bar_launcher_settings_chrome() {
    let look = live_look();
    let theme = ThemePalette::default();
    let palette = Palette::from_theme_with_glass(&theme, look.glass_alpha);

    let bar = sample_bar(1280.0, false);
    let bar_scene = bar_scene_animated_with_look(&bar, &theme, &BarAnim::snap(&bar), &look);
    let pill = &bar_scene.rects[0];
    assert_eq!(pill.fill, palette.container);
    assert!((pill.fill[3] - 0.235).abs() < 1e-6);
    assert_eq!(
        [pill.fill[0], pill.fill[1], pill.fill[2]],
        rgba(theme.surface_container, 1.0)[..3]
    );

    let launcher = LauncherModel {
        width: 960.0,
        height: 600.0,
        query: "app".to_owned(),
        mode: LauncherMode::Apps,
        rows: vec![LauncherRow {
            icon: None,
            thumb: None,
            result_index: 0,
            name: "Applications".to_owned(),
            comment: "Browse installed apps".to_owned(),
            glyph: None,
            emoji: None,
            trailing: None,
            header: false,
            selectable: true,
        }],
        selected_entry: Some(0),
        hover: None,
        pressed: None,
        loading: false,
        error: None,
        total_matches: 1,
        focused: true,
        empty_label: None,
        empty_hint: None,
        armed_power: None,
        wallpaper_picker: None,
        query_cursor: 0,
        query_anchor: 0,
        caret_visible: true,
    };
    let launcher_scene =
        launcher_scene_animated_with_look(&launcher, &theme, &LauncherAnim::snap(&launcher), &look);
    let panel = &launcher_scene.rects[0];
    assert_eq!(panel.fill, palette.container);
    assert!((panel.fill[3] - 0.235).abs() < 1e-6);
    // Search field uses withBlur(surfaceHigh) and stays text-readable.
    let search_fill = palette.with_blur(palette.container_high);
    assert!(launcher_scene
        .rects
        .iter()
        .any(|rect| rect.fill == search_fill && (rect.fill[3] - 0.235).abs() < 1e-6));

    let mut settings = SettingsModel::new("adapter".to_owned());
    let settings_scene =
        settings_scene_animated_with_look(&settings, &theme, &SettingsAnim::snap(&settings), &look);
    // The Settings underlay keeps a readable opacity even at Full glass.
    assert_eq!(settings_scene.clear, [0.0; 4]);
    let pane = &settings_scene.rects[0];
    assert_eq!(
        pane.fill,
        with_alpha(palette.container_low, 0.76 + 0.18 * look.glass_alpha)
    );
    // Setting rows are withBlur(bgTile); the preview card / about hero are
    // opaque bgTile.
    settings.page = SettingsPage::General;
    let general =
        settings_scene_animated_with_look(&settings, &theme, &SettingsAnim::snap(&settings), &look);
    assert!(general.rects.iter().any(|rect| rect.fill
        == palette.with_blur(palette.container_high)
        && (rect.fill[3] - 0.235).abs() < 1e-6));
    settings.page = SettingsPage::About;
    let about =
        settings_scene_animated_with_look(&settings, &theme, &SettingsAnim::snap(&settings), &look);
    assert!(about
        .rects
        .iter()
        .any(|rect| rect.fill == palette.container_high && rect.fill[3] == 1.0));
}

#[test]
fn dock_notch_flare_draws_side_curves_when_notch_is_flush() {
    let theme = ThemePalette::default();
    let entries: Vec<DockEntry> = many_dock_entries().into_iter().take(4).collect();
    let model = DockModel {
        width: 960.0,
        height: DOCK_SURFACE_HEIGHT,
        entries: entries.clone(),
        hover: None,
        pressed: None,
        tip: None,
        pointer_x: None,
    };
    let mut look = LookConfig::from_parts(Default::default(), 0.0);
    look.dock.style = "notch".to_owned();
    look.dock.bottom_margin = 0.0;
    look.dock.notch_flare = 0.0;
    let layout = dock_layout_look(960.0, DOCK_SURFACE_HEIGHT, &entries, &look);
    assert!(dock_notch_flares(&layout, &look).is_none());
    let flat_scene = dock_scene_animated_with_look(
        &model,
        &theme,
        &DockAnim::snap_with_look(&model, &look),
        &look,
    );

    look.dock.notch_flare = 18.0;
    let (left, right) = dock_notch_flares(&layout, &look).expect("flares active");
    assert_eq!(left.w, 18.0);
    assert_eq!(right.w, 18.0);
    assert!((left.right() - layout.panel.x).abs() < 0.01);
    assert!((right.x - layout.panel.right()).abs() < 0.01);
    assert!((left.bottom() - layout.panel.bottom()).abs() < 0.01);
    let flared_scene = dock_scene_animated_with_look(
        &model,
        &theme,
        &DockAnim::snap_with_look(&model, &look),
        &look,
    );
    assert_eq!(flared_scene.shapes.len(), flat_scene.shapes.len() + 2);

    look.dock.style = "island".to_owned();
    assert!(dock_notch_flares(&layout, &look).is_none());
}

#[test]
fn write_dock_light_tint_proof_when_requested() {
    let Some(dir) = std::env::var_os("BWLISS_PROOF_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let _ = std::fs::create_dir_all(&dir);
    let mut renderer = match crate::render::Renderer::new_embedded() {
        Ok(renderer) => renderer,
        Err(err) => {
            eprintln!("skip dock tint proof: renderer unavailable: {err}");
            return;
        }
    };
    renderer.set_font_family("Allo Variable");
    let mut look = live_look();
    look.dock.icon_tint = true;
    look.dock.icon_tint_amount = 1.0;
    look.dock.icon_tint_mono = true;
    // Light theme: pale containers, saturated mid-dark primary,
    // near-black on_surface (the combination that crushed icons).
    let theme = ThemePalette::default().overlay(&serde_json::json!({
        "surface_container": "#efe9e2",
        "surface_container_high": "#e6dfd5",
        "surface_container_highest": "#d9d2c6",
        "primary": "#7a4fd0",
        "on_primary": "#ffffff",
        "primary_container": "#e8def8",
        "on_primary_container": "#2a1060",
        "on_surface": "#1c1b1f",
        "on_surface_variant": "#49454f",
        "outline_variant": "#cac4bc",
        "secondary_container": "#e8def8",
        "on_secondary_container": "#1d192b"
    }));
    // Colorful folder-like icon: yellow body, blue tab, white cutout.
    let (w, h) = (64u32, 64u32);
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let (r, g, b, a) = if y < 18 && x < 30 {
                (52, 120, 235, 255) // blue tab
            } else if x >= 26 && x < 38 && y >= 26 && y < 38 {
                (255, 255, 255, 255) // white cutout dot
            } else if x >= 6 && x < 58 && y >= 14 && y < 56 {
                (240, 190, 60, 255) // yellow body
            } else {
                (0, 0, 0, 0)
            };
            pixels[i] = r;
            pixels[i + 1] = g;
            pixels[i + 2] = b;
            pixels[i + 3] = a;
        }
    }
    let asset = Arc::new(IconAsset {
        width: w,
        height: h,
        pixels: Arc::from(pixels),
        key: bwliss_shell::icons::IconKey {
            path: std::path::PathBuf::from("/fixture/folder.svg"),
            size: w,
            mtime_ns: 0,
            hash: 0xf01d,
        },
    });
    let entries: Vec<DockEntry> = (0..4)
        .map(|index| DockEntry {
            key: format!("app-{index}"),
            name: format!("App {index}"),
            pinned: true,
            running: index == 0,
            focused: index == 0,
            window_count: usize::from(index == 0),
            icon: Some(Arc::clone(&asset)),
        })
        .chain(std::iter::once(DockEntry {
            key: "zed".to_owned(),
            name: "Zed".to_owned(),
            pinned: true,
            running: false,
            focused: false,
            window_count: 0,
            icon: None,
        }))
        .collect();
    let model = DockModel {
        width: 960.0,
        height: DOCK_SURFACE_HEIGHT,
        entries,
        hover: None,
        pressed: None,
        tip: None,
        pointer_x: None,
    };
    let mut scene = dock_scene_animated_with_look(
        &model,
        &theme,
        &DockAnim::snap_with_look(&model, &look),
        &look,
    );
    scene.clear = [0.23, 0.21, 0.20, 1.0];
    let image = renderer
        .render_to_image(&scene, 960, DOCK_SURFACE_HEIGHT as u32)
        .expect("dock light tint offscreen render");
    let _ = image.save_png(dir.join("dock-light-tint.png"));
}

#[test]
fn dock_icon_tint_stays_legible_not_black_in_light_mode() {
    // Light dock, full mono tint amount: the tint must keep a
    // mid-tone luminance (not crush toward on_surface black).
    let theme = ThemePalette::default().overlay(&serde_json::json!({
        "surface_container": "#efe9e2",
        "primary": "#7a4fd0",
        "on_surface": "#1c1b1f"
    }));
    let look = live_look();
    let palette = Palette::from_theme_with_glass(&theme, look.glass_alpha);
    let tint = dock_icon_tint_color(&palette, 1.0);
    let luma = 0.2126 * tint[0] + 0.7152 * tint[1] + 0.0722 * tint[2];
    // Normalized into the mid-tone band (the mono shader multiplies
    // tint by each icon's luminance, compounding darkness).
    assert!(
        (0.47..=0.63).contains(&luma),
        "light-mode tint luma {luma} outside mid-tone band: {tint:?}"
    );
    // And it must remain recognizably the primary hue (not mostly
    // neutral on_surface): blue channel stays the dominant channel.
    assert!(tint[2] > tint[0] && tint[2] > tint[1], "tint lost its hue: {tint:?}");
    // Dark dock: tint is the primary verbatim.
    let dark = ThemePalette::default().overlay(&serde_json::json!({
        "surface_container": "#141218",
        "primary": "#d0bcff",
        "on_surface": "#e6e0e9"
    }));
    let dark_palette = Palette::from_theme_with_glass(&dark, look.glass_alpha);
    assert_eq!(dock_icon_tint_color(&dark_palette, 1.0), dark_palette.primary);
}
