#!/usr/bin/env bash
# sourced by scripts/test-nested.sh — surface signature verification and settings checks

surface_diff_summary() {
  local a=$1 b=$2
  diff -u "$OUT/surfaces/$a.sig" "$OUT/surfaces/$b.sig" 2>/dev/null | \
    sed -n 's/^[+-][^+-]/&/p' | head -6 | tr '\n' ';'
}

# before -> open -> show -> close -> toggle -> final close.
# Each settings transition asserts nested compositor surface identity
# (all-clients + surface-under) separately from pixel changes, then requires
# a central-region pixel delta (clock/bar strips excluded) for open/close.
if run_ctl open; then
  ok "bwlissctl settings open succeeded"
else
  bad "bwlissctl settings open failed"
fi
if wait_surface_condition settings-open changed shell-running; then
  ok "settings-open changed nested surface state (separate from pixels)"
else
  bad "settings-open did not change nested surface state"
  info "surface diff open: $(surface_diff_summary shell-running settings-open)"
fi
if capture_shot 02-settings-open "$OUT/screens/01-shell-running.png"; then
  ok "grim settings-open captured with central pixel delta ($(cat "$OUT/screens/02-settings-open.pixel-diff"))"
else
  bad "grim settings-open missing or lacks central pixel delta from before"
fi

if run_ctl show; then
  ok "bwlissctl settings show $PAGE succeeded"
else
  bad "bwlissctl settings show $PAGE failed"
fi
if wait_surface_condition settings-show changed shell-running; then
  ok "settings-show keeps a settings surface present in nested state"
else
  bad "settings-show surface state equals closed baseline"
fi
case "$PAGE" in
  kit|kitwm|hyprland|glass|compositor|environment|theme|colours|palettes) presented_page=appearance ;;
  dock) presented_page=dock ;;
  bar-layout) presented_page=bar ;;
  wallpaper|wallpapers) presented_page=general ;;
  general|appearance|bar|launcher|notifications|about|widgets|windows|keybinds|input|displays|sound|network|startup|datetime|storage|power) presented_page=$PAGE ;;
  *) presented_page=general ;;
esac
settings_page_log="Bwliss: Configure System page presented: $presented_page"
settings_page_deadline=$((SECONDS + 5))
while [ "$SECONDS" -lt "$settings_page_deadline" ] && ! grep -Fq "$settings_page_log" "$OUT/shell.log"; do
  sleep 0.05
done
if [ "$PARITY_MODE" -eq 1 ] && grep -Fq "$settings_page_log" "$OUT/shell.log"; then
  # Parity settle, matching the reference driver's post-map settle.
  sleep 2
fi
if grep -Fq "$settings_page_log" "$OUT/shell.log" && capture_shot 03-settings-show; then
  ok "grim settings-show screenshot captured ($(cat "$OUT/screens/03-settings-show.dimensions"))"
else
  bad "requested settings page was not presented and captured"
fi

# Optional font-dropdown drive (--font-dropdown): open the Environment
# font dropdowns with real pointer input, filter / wheel / choose with
# real keyboard input, and assert the persisted keys land on disk in the
# private preferences file (plus the document font's live gsettings
# write). Click points derive from the Configure System window rect at
# runtime (talkit get all-clients) plus tuned window-relative offsets
# for the 1180-wide default window. System-font families are used as
# targets because the nested HOME has no user fonts (fontdb system scan).
if [ "$FONT_DROPDOWN" -eq 1 ]; then
  font_prefs_file="$CONFIG_HOME/bwliss/preferences.json"
  font_pref_value() {
    python3 - "$font_prefs_file" "$1" <<'PY' 2>/dev/null || true
import json, sys
try:
    data = json.load(open(sys.argv[1]))
    v = data.get(sys.argv[2], "")
    print(v if isinstance(v, str) else "")
except Exception:
    print("")
PY
  }
  font_move() {
    timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "$1" "$2" >>"$OUT/talkit.log" 2>&1
  }
  font_click_at() {
    font_move "$1" "$2" \
      && timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input click left >>"$OUT/talkit.log" 2>&1
  }
  font_key() {
    timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input key "$1" >>"$OUT/talkit.log" 2>&1
  }
  font_type() {
    # Deliberately unquoted: talkit joins the words of `input type ...`.
    timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input type $1 >>"$OUT/talkit.log" 2>&1
  }
  font_wait_pref() {
    local key=$1 want=$2 deadline=$((SECONDS + 6)) got=""
    while [ "$SECONDS" -le "$deadline" ]; do
      got=$(font_pref_value "$key")
      [ "$got" = "$want" ] && return 0
      sleep 0.2
    done
    info "font pref $key: wanted '$want' got '$got'"
    return 1
  }

  font_env_log="Bwliss: Configure System page presented: appearance"
  font_env_before=$(grep -c -F "$font_env_log" "$OUT/shell.log" 2>/dev/null || true)
  timeout 15 env -i "${CLIENT_ENV[@]}" "$CTL_BIN" settings show environment \
    >"$OUT/ctl-font-show.out" 2>"$OUT/ctl-font-show.err" || true
  font_env_deadline=$((SECONDS + 5))
  while [ "$SECONDS" -lt "$font_env_deadline" ]; do
    font_env_now=$(grep -c -F "$font_env_log" "$OUT/shell.log" 2>/dev/null || true)
    [ "${font_env_now:-0}" -gt "${font_env_before:-0}" ] && break
    sleep 0.1
  done
  sleep 0.4

  font_win=$(timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" get all-clients 2>>"$OUT/talkit.log" \
    | python3 -c '
import json, sys
try:
    data = json.load(sys.stdin)
except Exception:
    sys.exit(1)
for c in data.get("clients", []):
    if c.get("title") == "Configure System":
        print(c.get("x", 0), c.get("y", 0), c.get("width", 0))
        break
' 2>/dev/null || true)
  read -r FWX FWY FWW <<<"${font_win:-0 0 0}"
  if [ "$FWW" = "1180" ]; then
    FX=$((FWX + 715))
    # Lucid TYPE placement: POINTER and THEMES cards precede TYPE, so
    # the font triggers start 600px below the old FONTS-first layout
    # (Interface unscrolled at FWY+824 = 224+348+26+200+26, from the
    # paint row heights 72/120/144 + 4px gaps + 26px section gaps).
    # One talkit scroll step moves the pane ~15px (calibrated against
    # the Axis handler's absolute-delta path in this harness), so
    # scroll down 40 (~600px) puts Interface back at its old tuned
    # +224. Document sits 620px further down the TYPE card
    # (124+148+76+124+148) and Monospace 124px below that, so each
    # gets its own scroll step below to bring its trigger into view.
    IFACE_Y=$((FWY + 224))
    DOC_Y=$((FWY + 844))
    MONO_Y=$((FWY + 968))
    if capture_shot 03b-fontpage; then
      ok "font section: environment page baseline captured"
    else
      bad "font section: environment page baseline capture failed"
    fi
    font_move "$FX" "$((FWY + 300))" || true
    timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input scroll down 40 >>"$OUT/talkit.log" 2>&1 || true
    sleep 0.8

    # Open by real pointer, filter and choose by keyboard, persist to disk.
    if font_click_at "$FX" "$IFACE_Y"; then sleep 0.4; fi
    if capture_shot 03c-font-open "$OUT/screens/03b-fontpage.png"; then
      ok "clicking the Interface font trigger opened the dropdown by real pointer"
    else
      bad "clicking the Interface font trigger did not open the dropdown"
    fi
    if font_type "inter variable"; then sleep 0.4; fi
    if capture_shot 03d-font-filtered "$OUT/screens/03c-font-open.png"; then
      ok "typing filtered the open font dropdown"
    else
      bad "typing did not change the open font dropdown"
    fi
    font_key Return || true
    if font_wait_pref fontFamily "Inter Variable"; then
      ok "keyboard filter + Enter persisted fontFamily to the private preferences file"
    else
      bad "keyboard selection did not persist fontFamily=Inter Variable"
    fi
    if capture_shot 03e-font-chosen "$OUT/screens/03d-font-filtered.png"; then
      ok "dropdown closed after keyboard selection"
    else
      bad "dropdown did not close after keyboard selection"
    fi

    # Document font: scroll down 13 more steps (~195px) to bring its
    # trigger from +844 to +649, then click. The live effect is
    # envtool's gsettings write.
    font_move "$FX" "$((FWY + 400))" || true
    timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input scroll down 13 >>"$OUT/talkit.log" 2>&1 || true
    sleep 0.8
    DOC_Y=$((FWY + 649))
    if font_click_at "$FX" "$DOC_Y"; then sleep 0.4; fi
    if capture_shot 03f-font-doc-open "$OUT/screens/03e-font-chosen.png"; then
      ok "clicking the Document font trigger opened its dropdown"
    else
      bad "clicking the Document font trigger did not open its dropdown"
    fi
    if font_type "adwaita mono"; then sleep 0.4; fi
    font_key Return || true
    if font_wait_pref envDocumentFont "Adwaita Mono"; then
      ok "keyboard selection persisted envDocumentFont to disk"
    else
      bad "keyboard selection did not persist envDocumentFont=Adwaita Mono"
    fi
    # The applied size is the adopted document size: whatever the
    # private machine's document-font-name said at startup adoption,
    # persisted as envDocumentFontSize (schema default 11 only when the
    # machine never adopted one). Derive it instead of hardcoding.
    gs_doc_size=$(python3 - "$font_prefs_file" <<'PY' 2>/dev/null || true
import json, sys
try:
    data = json.load(open(sys.argv[1]))
    print(int(float(data.get("envDocumentFontSize", 11))))
except Exception:
    print(11)
PY
)
    case "$gs_doc_size" in ''|*[!0-9]*) gs_doc_size=11 ;; esac
    gs_doc_want="'Adwaita Mono $gs_doc_size'"
    gs_doc=""
    gs_deadline=$((SECONDS + 6))
    while [ "$SECONDS" -le "$gs_deadline" ]; do
      gs_doc=$(timeout 5 env -i "${CLIENT_ENV[@]}" gsettings get \
        org.gnome.desktop.interface document-font-name 2>>"$OUT/talkit.log" || true)
      [ "$gs_doc" = "$gs_doc_want" ] && break
      sleep 0.3
    done
    if [ "$gs_doc" = "$gs_doc_want" ]; then
      ok "envDocumentFont applied live: gsettings document-font-name updated"
    else
      bad "envDocumentFont did not reach gsettings document-font-name (got '$gs_doc', wanted '$gs_doc_want')"
    fi

    # Monospace font: at the Document scroll position it sits at
    # FWY+773; scroll down 18 more steps (~270px) to bring its trigger
    # to FWY+503 (room for the panel below it), then choose by real
    # pointer click on the filtered item.
    font_move "$FX" "$((FWY + 400))" || true
    timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input scroll down 18 >>"$OUT/talkit.log" 2>&1 || true
    sleep 0.8
    MONO_Y=$((FWY + 503))
    if font_click_at "$FX" "$MONO_Y"; then sleep 0.4; fi
    if font_type "liberation mono"; then sleep 0.4; fi
    if font_click_at "$FX" "$((MONO_Y + 88))"; then sleep 0.3; fi
    if font_wait_pref envMonoFont "Liberation Mono"; then
      ok "pointer click on a filtered item persisted envMonoFont to disk"
    else
      bad "pointer selection did not persist envMonoFont=Liberation Mono"
    fi

    # Wheel scrolls the open list; Escape cancels without saving.
    # First scroll back up the 31 steps spent reaching Document and
    # Monospace (13+18) so the Interface trigger is at IFACE_Y again.
    font_move "$FX" "$((FWY + 400))" || true
    timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input scroll up 31 >>"$OUT/talkit.log" 2>&1 || true
    sleep 0.8
    if font_click_at "$FX" "$IFACE_Y"; then sleep 0.4; fi
    if capture_shot 03g-font-reopen "$OUT/screens/03e-font-chosen.png"; then
      ok "Interface font dropdown reopened by real pointer"
    else
      bad "Interface font dropdown did not reopen"
    fi
    font_move "$FX" "$((IFACE_Y + 88))" || true
    timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input scroll down 3 >>"$OUT/talkit.log" 2>&1 || true
    sleep 0.4
    if capture_shot 03h-font-wheel "$OUT/screens/03g-font-reopen.png"; then
      ok "wheel scrolled the open font dropdown"
    else
      bad "wheel did not change the open font dropdown"
    fi
    font_key Down || true
    sleep 0.3
    font_key Escape || true
    sleep 0.3
    if capture_shot 03i-font-escaped "$OUT/screens/03h-font-wheel.png"; then
      ok "Escape closed the dropdown"
    else
      bad "Escape did not close the dropdown"
    fi
    if [ "$(font_pref_value fontFamily)" = "Inter Variable" ]; then
      ok "Escape cancelled: fontFamily unchanged after wheel/Down/Escape"
    else
      bad "Escape path changed fontFamily unexpectedly"
    fi

    # Reopen settings from disk state: all three choices survive.
    timeout 15 env -i "${CLIENT_ENV[@]}" "$CTL_BIN" settings close \
      >"$OUT/ctl-font-close.out" 2>"$OUT/ctl-font-close.err" || true
    sleep 0.5
    timeout 15 env -i "${CLIENT_ENV[@]}" "$CTL_BIN" settings show environment \
      >"$OUT/ctl-font-reshow.out" 2>"$OUT/ctl-font-reshow.err" || true
    sleep 0.6
    if capture_shot 03j-font-reopened "$OUT/screens/03b-fontpage.png"; then
      ok "settings reopened showing the persisted font choices"
    else
      bad "settings reopen capture lacks delta from the font baseline"
    fi
    if [ "$(font_pref_value fontFamily)" = "Inter Variable" ] \
      && [ "$(font_pref_value envDocumentFont)" = "Adwaita Mono" ] \
      && [ "$(font_pref_value envMonoFont)" = "Liberation Mono" ]; then
      ok "all three font choices persisted on disk across settings close/reopen"
    else
      bad "font choices missing from disk after settings close/reopen"
    fi
  else
    bad "font section: unexpected Configure System window geometry ('$font_win')"
  fi
fi

if run_ctl close; then
  ok "bwlissctl settings close succeeded"
else
  bad "bwlissctl settings close failed"
fi
if wait_surface_condition settings-close equal shell-running; then
  ok "settings-close restored baseline nested surface state"
else
  bad "settings-close did not restore baseline nested surface state"
  info "surface diff close: $(surface_diff_summary shell-running settings-close)"
fi
if capture_shot 04-settings-close "$OUT/screens/02-settings-open.png"; then
  ok "grim settings-close captured with central pixel delta from open ($(cat "$OUT/screens/04-settings-close.pixel-diff"))"
else
  bad "grim settings-close missing or lacks central pixel delta from open"
fi

if run_ctl toggle; then
  ok "bwlissctl settings toggle succeeded"
else
  bad "bwlissctl settings toggle failed"
fi
if wait_surface_condition settings-toggle changed shell-running; then
  ok "settings-toggle opened expected nested surface state from closed"
else
  bad "settings-toggle did not open a nested surface state"
fi
if capture_shot 05-settings-toggle "$OUT/screens/04-settings-close.png"; then
  ok "grim settings-toggle captured with central pixel delta from closed ($(cat "$OUT/screens/05-settings-toggle.pixel-diff"))"
else
  bad "grim settings-toggle missing or lacks central pixel delta from closed"
fi

if run_ctl close; then
  ok "bwlissctl settings close (final) succeeded"
else
  bad "bwlissctl settings close (final) failed"
fi
if wait_surface_condition settings-closed-final equal shell-running; then
  ok "final settings-close restored baseline nested surface state"
else
  bad "final settings-close did not restore baseline nested surface state"
  info "surface diff final close: $(surface_diff_summary shell-running settings-closed-final)"
fi
if capture_shot 06-settings-closed-final "$OUT/screens/05-settings-toggle.png"; then
  ok "grim final-close captured with central pixel delta from toggle ($(cat "$OUT/screens/06-settings-closed-final.pixel-diff"))"
else
  bad "grim final-close missing or lacks central pixel delta from toggle"
fi
