#!/usr/bin/env bash
# sourced by scripts/test-nested.sh — log wait and final desktop/file setup

wait_log() {
  local pattern=$1 seconds=${2:-8}
  local deadline=$((SECONDS + seconds))
  while [ "$SECONDS" -le "$deadline" ]; do
    grep -Fq "$pattern" "$OUT/shell.log" 2>/dev/null && return 0
    sleep 0.1
  done
  return 1
}
mkdir -p "$HOME_DIR/Documents" "$HOME_DIR/Downloads" "$HOME_DIR/Music" "$HOME_DIR/Videos"
touch "$HOME_DIR/Documents/Notes.txt" "$HOME_DIR/Notes.txt" "$HOME_DIR/Screen.png"
# Expected visible top-level entries: the six harness entries above, plus a
# parity-seeded Pictures/Wallpapers directory when present (7 in parity
# mode). Counted from the actual fixture home so the check stays exact.
FILES_EXPECTED=$(find "$HOME_DIR" -mindepth 1 -maxdepth 1 ! -name '.*' 2>/dev/null | wc -l)
case "$FILES_EXPECTED" in ''|*[!0-9]*) FILES_EXPECTED=6 ;; esac
if [ -x "$FILES_BIN" ]; then
  setsid env -i "${CLIENT_ENV[@]}" "$FILES_BIN" >"$OUT/files.log" 2>&1 &
else
  echo "bwliss-files binary not built at $FILES_BIN (build: cargo build -p bwliss-files)" >"$OUT/files.log"
fi
FILES_PID=$!
FILES_START=$(proc_field "$FILES_PID" 20 || true)
for _ in {1..80}; do
  grep -q "Bwliss: Files presented $FILES_EXPECTED entries" "$OUT/files.log" && break
  sleep 0.1
done
if grep -q "Bwliss: Files presented $FILES_EXPECTED entries" "$OUT/files.log" && capture_shot 12-files; then
  ok "standalone bwliss-files presented the $FILES_EXPECTED private home entries"
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input key Down >>"$OUT/talkit.log" 2>&1
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input key Return >>"$OUT/talkit.log" 2>&1
  if capture_shot 12-files-folder; then
    prefs="$CONFIG_HOME/bwliss/preferences.json"
    mkdir -p "$(dirname -- "$prefs")"
    [ ! -f "$prefs" ] || cp -- "$prefs" "$OUT/prefs-before-files-glass.json"
    python3 - "$prefs" <<'PY'
import json, os, pathlib, sys
path = pathlib.Path(sys.argv[1])
prefs = json.loads(path.read_text()) if path.exists() else {}
prefs.update(filesGlassOverride=True, filesGlassOpacity=0.2)
temp = path.with_suffix(".fixture")
temp.write_text(json.dumps(prefs))
os.replace(temp, path)
PY
    sleep 0.6
    if capture_shot 12-files-glass "$OUT/screens/12-files-folder.png" && proc_alive "$FILES_PID"; then
      ok "running Files window redrew after the Glass preference changed"
    else
      bad "live Files Glass preference did not change the capture"
    fi
    if [ -f "$OUT/prefs-before-files-glass.json" ]; then
      mv -- "$OUT/prefs-before-files-glass.json" "$prefs"
    else
      rm -f -- "$prefs"
    fi
  fi
else
  bad "Files failed to present"
fi
if timeout 5 env -i "${CLIENT_ENV[@]}" "$CTL_BIN" files close \
  && wait_surface_condition files-closed equal shell-running; then
  ok "Files closed without leaving a mapped window"
else
  bad "Files failed to close"
fi
if timeout 15 env -i "${CLIENT_ENV[@]}" "$CTL_BIN" screenshot \
  >"$OUT/screenshot-ctl.out" 2>"$OUT/screenshot-ctl.err"; then
  ok "bwlissctl screenshot opened the capture overlay"
  if wait_log 'Bwliss: screenshot overlay presented' 10; then
    ok "screenshot overlay presented its first frame"
    sleep 1
    if capture_shot 13-screenshot-overlay "$cc_baseline"; then
      ok "grim screenshot overlay captured ($(cat "$OUT/screens/13-screenshot-overlay.pixel-diff"))"
    else
      bad "grim screenshot overlay missing or lacks central pixel delta"
    fi
    timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input key Escape \
      >>"$OUT/talkit.log" 2>&1 || true
    if wait_log 'Bwliss: screenshot cancelled' 4; then
      ok "Escape cancelled the screenshot overlay"
    else
      bad "Escape did not cancel the screenshot overlay"
    fi
  else
    bad "screenshot overlay never presented"
  fi
else
  bad "bwlissctl screenshot failed"
  info "screenshot ctl stderr: $(head -c 200 "$OUT/screenshot-ctl.err" 2>/dev/null)"
fi
presented_before=$(grep -Fc 'Bwliss: screenshot overlay presented' "$OUT/shell.log" 2>/dev/null || true)
if timeout 15 env -i "${CLIENT_ENV[@]}" "$CTL_BIN" screenshot \
  >"$OUT/screenshot-ctl-save.out" 2>"$OUT/screenshot-ctl-save.err"; then
  shot_deadline=$((SECONDS + 10))
  shot_pulse=0
  while [ "$SECONDS" -le "$shot_deadline" ]; do
    count=$(grep -Fc 'Bwliss: screenshot overlay presented' "$OUT/shell.log" 2>/dev/null || true)
    [ "${count:-0}" -gt "${presented_before:-0}" ] && break
    timeout 1 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "$((20 + shot_pulse % 2))" "$((NESTED_H / 2))" \
      >>"$OUT/talkit.log" 2>&1 || true
    shot_pulse=$((shot_pulse + 1))
    sleep 0.1
  done
  count=$(grep -Fc 'Bwliss: screenshot overlay presented' "$OUT/shell.log" 2>/dev/null || true)
  if [ "${count:-0}" -gt "${presented_before:-0}" ]; then
    timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input key Return \
      >>"$OUT/talkit.log" 2>&1 || true
    if wait_log 'Bwliss: screenshot saved:' 6; then
      saved_shot=$(find "$HOME_DIR/Pictures/Screenshots" -maxdepth 1 -name 'screenshot_*.png' -type f 2>/dev/null | head -n 1)
      if [ -n "$saved_shot" ] && [ -s "$saved_shot" ]; then
        ok "Return saved a screenshot into the fixture Pictures/Screenshots"
        # The save lands in the bottom-right shot card; capture it, then
        # open its markup preview stage.
        sleep 1
        if capture_shot 14-shot-card "$OUT/screens/01-shell-running.png"; then
          ok "grim shot card captured ($(cat "$OUT/screens/14-shot-card.pixel-diff"))"
          markup_x=$((shot_w - 305))
          markup_y=$((shot_h - 52))
          if timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "$markup_x" "$markup_y" \
            >>"$OUT/talkit.log" 2>&1 \
            && timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input click left \
            >>"$OUT/talkit.log" 2>&1; then
            sleep 1
            if capture_shot 15-markup-preview "$OUT/screens/01-shell-running.png"; then
              ok "grim markup preview captured ($(cat "$OUT/screens/15-markup-preview.pixel-diff"))"
            else
              bad "markup preview screenshot missing or lacks central pixel delta"
            fi
            timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input key Escape \
              >>"$OUT/talkit.log" 2>&1 || true
          else
            bad "shot card markup click failed"
          fi
        else
          bad "shot card screenshot missing or lacks central pixel delta"
        fi
      else
        bad "screenshot save reported success without a PNG file"
      fi
    else
      bad "Return did not save the screenshot"
    fi
  else
    bad "second screenshot overlay never presented"
  fi
else
  bad "second bwlissctl screenshot failed"
fi

if proc_alive "$SHELL_PID"; then
  ok "bwliss-shell process still alive after settings open/show/close/toggle"
else
  bad "bwliss-shell exited during settings smoke"
fi

# Re-check shell env after operations (no candidate self-repointing).
if check_env "$SHELL_PID" "bwliss-shell-after" 1; then
  ok "bwliss-shell environment remained pinned after operations"
else
  bad "bwliss-shell environment changed away from fixture"
fi
if check_tree_paths "$SHELL_PID" "$SHELL_START" "shell-tree-after"; then
  ok "shell process tree still opens no live runtime/home state"
else
  bad "shell process tree opened live paths after operations"
fi

# Guard log must stay empty: no portal/SDDM/live-shell helper execution.
if [ ! -s "$GUARD_LOG" ]; then
  ok "no blocked portal/SDDM/live helper commands invoked"
else
  bad "blocked helper commands invoked: $(tr '\n' ';' <"$GUARD_LOG")"
fi

if timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" get version \
  >"$OUT/nested-version-after.json" 2>>"$OUT/talkit.log"; then
  ok "nested Kit IPC still answers after shell operations"
else
  bad "nested Kit IPC stopped answering"
fi


# Optional dock-preview / bar capture hook: BWLISS_TEST_DOCK_PREVIEW=1.
if [ "${BWLISS_TEST_DOCK_PREVIEW:-0}" = 1 ]; then
  cdpx_prefs_home="$HOME_DIR/.config/quickshell/lucidprefs/prefs.json"
  cdpx_prefs_xdg="$CONFIG_HOME/quickshell/lucidprefs/prefs.json"
  python3 - "$cdpx_prefs_home" "$cdpx_prefs_xdg" <<'PY'
import json, sys
from pathlib import Path
for raw in sys.argv[1:]:
    p = Path(raw)
    if not p.exists():
        continue
    try:
        d = json.loads(p.read_text())
    except Exception:
        continue
    d["dockAutoHide"] = False
    d["dockDynamicHide"] = False
    p.write_text(json.dumps(d))
PY
  cdpx_shot() {
    local name=$1 px=$2 py=$3
    local file="$OUT/screens/$name.png"
    rm -f "$file"
    local attempt=0 dims="" err=0
    while [ "$attempt" -lt 12 ]; do
      err=0
      if [ -n "$NESTED_OUTPUT" ] && [ $((attempt % 2)) -eq 0 ]; then
        timeout 6 env -i "${CLIENT_ENV[@]}" "$GRIM_BIN" -o "$NESTED_OUTPUT" "$file" >>"$OUT/grim.log" 2>&1 &
      else
        timeout 6 env -i "${CLIENT_ENV[@]}" "$GRIM_BIN" "$file" >>"$OUT/grim.log" 2>&1 &
      fi
      local gp=$!
      local n=0
      while kill -0 "$gp" 2>/dev/null && [ "$n" -lt 40 ]; do
        timeout 1 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move \
          "$((px + n % 2))" "$((py + (n / 2) % 2))" >>"$OUT/talkit.log" 2>&1 || true
        n=$((n + 1))
        sleep 0.03
      done
      wait "$gp" || err=$?
      if [ "$err" -eq 0 ] && dims=$(png_check "$file"); then
        printf '%s\n' "$dims" >"$OUT/screens/$name.dimensions"
        timeout 1 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "$px" "$py" >>"$OUT/talkit.log" 2>&1 || true
        return 0
      fi
      attempt=$((attempt + 1))
      sleep 0.2
    done
    return 1
  }
  sleep 1.5
  env -i "${CLIENT_ENV[@]}" zenity --info --title="Preview Alpha" \
    --text="Alpha document preview content" --width=380 --height=220 \
    >"$OUT/zenity-a.log" 2>&1 &
  CEDPX_A=$!
  env -i "${CLIENT_ENV[@]}" zenity --info --title="Preview Beta" \
    --text="Beta document preview content" --width=380 --height=220 \
    >"$OUT/zenity-b.log" 2>&1 &
  CEDPX_B=$!
  env -i "${CLIENT_ENV[@]}" zenity --info --title="Preview Gamma" \
    --text="Gamma document preview content" --width=380 --height=220 \
    >"$OUT/zenity-c.log" 2>&1 &
  CEDPX_C=$!
  cdpx_ready=0
  deadline=$((SECONDS + 20))
  while [ "$SECONDS" -le "$deadline" ]; do
    timeout 3 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" get all-clients \
      >"$OUT/dock-preview-clients.json" 2>>"$OUT/talkit.log" || true
    if python3 - "$OUT/dock-preview-clients.json" <<'PY'
import json, sys
try:
    d = json.load(open(sys.argv[1]))
except Exception:
    sys.exit(1)
cs = d.get('clients', d) if isinstance(d, dict) else []
ids = {c.get('app_id') or c.get('appid') or '' for c in cs if c.get('app_id') or c.get('appid')}
sys.exit(0 if len(cs) >= 3 and len(ids) >= 1 else 1)
PY
    then
      cdpx_ready=1
      break
    fi
    sleep 0.4
  done
  if [ "$cdpx_ready" -eq 1 ]; then
    ok "dock preview: three same-app windows appeared in nested compositor"
  else
    bad "dock preview: zenity windows did not appear"
    cat "$OUT/zenity-a.log" "$OUT/zenity-b.log" "$OUT/zenity-c.log" >>"$LOG" 2>&1 || true
  fi
  sleep 1.5
  timeout 3 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" get all-clients \
    >"$OUT/dock-preview-before.json" 2>>"$OUT/talkit.log" || true
  CDPX_W=$NESTED_W
  CDPX_H=$NESTED_H
  if capture_shot 19-dock-preview-baseline; then
    cdpx_dims=$(cat "$OUT/screens/19-dock-preview-baseline.dimensions")
    CDPX_W=${cdpx_dims%x*}
    CDPX_H=${cdpx_dims#*x}
    ok "dock preview baseline screenshot captured ($cdpx_dims)"
  else
    bad "dock preview baseline screenshot failed"
  fi
  eval "$(python3 - "$cdpx_prefs_home" "$HOME_DIR/.config/quickshell/luciddocks/pinned.json" "$CDPX_W" "$CDPX_H" <<'PY'
import json, math, sys
from pathlib import Path
prefs_path, pinned_path, w_raw, h_raw = sys.argv[1:]
W, H = int(w_raw), int(h_raw)
def jr(v): return math.floor(v + 0.5)
try:
    prefs = json.loads(Path(prefs_path).read_text())
except Exception:
    prefs = {}
try:
    pins = json.loads(Path(pinned_path).read_text()).get('pinnedApps', [])
    pin_count = len(pins)
except Exception:
    pin_count = 4
ui = float(prefs.get('uiScale', 0.85))
icon = jr(float(prefs.get('dockIconSize', 49)) * ui)
gap = jr(float(prefs.get('dockSpacing', 17)) * ui)
pad_left = jr(12 * ui)
pad_total = jr(24 * ui)
row_spacing = jr(10 * ui)
lead = jr(21 * ui)
shell_h = icon + jr(20 * ui)
bottom_margin = 0 if prefs.get('dockStyle', 'notch') == 'notch' else jr(float(prefs.get('dockBottomMargin', 4)) * ui)
dock_h = 112.0
panel_y = max(0.0, dock_h - bottom_margin - shell_h)
floor = panel_y + (shell_h + icon) / 2
pinned = pin_count
running = 1
pinned_w = pinned * icon + max(0, pinned - 1) * gap
running_w = running * icon + max(0, running - 1) * gap
rest_w = pinned_w + running_w + (row_spacing if pinned and running else 0) + (lead if running else 0)
panel_w = rest_w + pad_total
panel_x = (W - panel_w) / 2
content_left = panel_x + pad_left
running_left = content_left + pinned_w + (row_spacing if pinned and running else 0) + (lead if running else 0)
anchor_x = running_left + icon / 2
dock_panel_y = H - dock_h + panel_y
dock_x = anchor_x
dock_y = H - dock_h + floor - icon / 2
n = 3
card_w = jr(188 * ui)
thumb_h = jr(106 * ui)
footer_h = jr(46 * ui)
card_h = thumb_h + footer_h
pad = jr(12 * ui)
c_gap = jr(12 * ui)
panel_w2 = n * card_w + (n - 1) * c_gap + 2 * pad
panel_h2 = card_h + 2 * pad
panel_x2 = max(jr(8 * ui), min(W - panel_w2 - jr(8 * ui), anchor_x - panel_w2 / 2))
panel_y2 = dock_panel_y - jr(10 * ui) - panel_h2
card_y = panel_y2 + pad
close_size = jr(28 * ui)
close_inset = jr(7 * ui)
print(f'CDPX_DOCK_X={dock_x:.2f}')
print(f'CDPX_DOCK_Y={dock_y:.2f}')
print(f'CDPX_DOCK_TOP={dock_panel_y:.2f}')
print(f'CDPX_ANCHOR_X={anchor_x:.2f}')
print(f'CDPX_PANEL_X={panel_x2:.2f}')
print(f'CDPX_PANEL_Y={panel_y2:.2f}')
print(f'CDPX_CARD_W={card_w:.2f}')
print(f'CDPX_CARD_H={card_h:.2f}')
print(f'CDPX_CARD_Y={card_y:.2f}')
print(f'CDPX_CARD_GAP={c_gap:.2f}')
print(f'CDPX_PAD={pad:.2f}')
print(f'CDPX_CLOSE_SIZE={close_size:.2f}')
print(f'CDPX_CLOSE_INSET={close_inset:.2f}')
print(f'CDPX_THUMB_H={thumb_h:.2f}')
PY
)"
  info "dock preview geometry dock=($CDPX_DOCK_X,$CDPX_DOCK_Y) panel=($CDPX_PANEL_X,$CDPX_PANEL_Y) card=${CDPX_CARD_W}x${CDPX_CARD_H}"
  timeout 3 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "${CDPX_DOCK_X%.*}" "$((CDPX_H - 2))" \
    >>"$OUT/talkit.log" 2>&1 || true
  sleep 0.45
  timeout 3 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "${CDPX_DOCK_X%.*}" "${CDPX_DOCK_Y%.*}" \
    >>"$OUT/talkit.log" 2>&1 || true
  sleep 0.25
  timeout 3 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "$(python3 -c "print(round(float('${CDPX_DOCK_X}')+1))")" "${CDPX_DOCK_Y%.*}" \
    >>"$OUT/talkit.log" 2>&1 || true
  cdpx_opened=0
  deadline=$((SECONDS + 8))
  while [ "$SECONDS" -le "$deadline" ]; do
    if grep -Fq 'Bwliss: dock preview open' "$OUT/shell.log" 2>/dev/null; then
      cdpx_opened=1
      break
    fi
    sleep 0.2
  done
  if [ "$cdpx_opened" -eq 1 ]; then
    ok "dock preview: hover opened multi-window preview surface"
  else
    bad "dock preview: hover did not open preview"
  fi
  sleep 2.2
  if cdpx_shot 20-dock-preview-hover "${CDPX_DOCK_X%.*}" "${CDPX_DOCK_Y%.*}"; then
    ok "dock preview hover screenshot captured"
  else
    bad "dock preview hover screenshot failed"
  fi
  timeout 3 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" get surface-under \
    "$(python3 -c "print(round(float('${CDPX_PANEL_X}') + float('${CDPX_PAD}') + 40))")" \
    "$(python3 -c "print(round(float('${CDPX_CARD_Y}') + 40))")" \
    >"$OUT/dock-preview-surface-under.json" 2>>"$OUT/talkit.log" || true
  python3 - "$OUT/dock-preview-before.json" "$OUT/dock-preview-target.json" <<'PY'
import json, sys
src, dst = sys.argv[1:]
try:
    d = json.load(open(src))
except Exception:
    d = {}
cs = d.get('clients', d) if isinstance(d, dict) else []
if not isinstance(cs, list):
    cs = []
app_ids = [c.get('app_id') or c.get('appid') or '' for c in cs if (c.get('title') or '').startswith('Preview ')]
app_id = app_ids[0] if app_ids else ('zenity' if any((c.get('app_id') or c.get('appid') or '') == 'zenity' for c in cs) else None)
if app_id is not None:
    cs = [c for c in cs if (c.get('app_id') or c.get('appid') or '') == app_id]
focused = next((c.get('id') for c in cs if c.get('focused')), None)
unfocused = [c for c in cs if not c.get('focused')]
chosen = unfocused[0] if unfocused else (cs[0] if cs else {})
json.dump({'focused': focused, 'close_index': cs.index(chosen) if cs else 0, 'chosen_id': chosen.get('id'), 'app_id': app_id, 'clients': cs}, open(dst, 'w'))
PY
  CDPX_CLOSE_INDEX=$(python3 -c "import json; print(json.load(open('$OUT/dock-preview-target.json'))['close_index'])")
  CDPX_CHOSEN_ID=$(python3 -c "import json; print(json.load(open('$OUT/dock-preview-target.json'))['chosen_id'])")
  CDPX_FOCUSED_ID=$(python3 -c "import json; print(json.load(open('$OUT/dock-preview-target.json'))['focused'])")
  CDPX_CARD_X=$(python3 -c "print(round(float('${CDPX_PANEL_X}') + float('${CDPX_PAD}') + ${CDPX_CLOSE_INDEX} * (float('${CDPX_CARD_W}') + float('${CDPX_CARD_GAP}'))))")
  CDPX_CLOSE_X=$(python3 -c "print(round(float('${CDPX_CARD_X}') + float('${CDPX_CARD_W}') - float('${CDPX_CLOSE_INSET}') - float('${CDPX_CLOSE_SIZE}') / 2))")
  CDPX_CLOSE_Y=$(python3 -c "print(round(float('${CDPX_CARD_Y}') + float('${CDPX_CLOSE_INSET}') + float('${CDPX_CLOSE_SIZE}') / 2))")
  timeout 3 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "$CDPX_CLOSE_X" "$CDPX_CLOSE_Y" \
    >>"$OUT/talkit.log" 2>&1 || true
  sleep 0.4
  if cdpx_shot 21-dock-preview-close-hover "$CDPX_CLOSE_X" "$CDPX_CLOSE_Y"; then
    ok "dock preview close-hover screenshot captured"
  else
    bad "dock preview close-hover screenshot failed"
  fi
  timeout 3 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input click left >>"$OUT/talkit.log" 2>&1 || true
  sleep 1.2
  timeout 3 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" get all-clients \
    >"$OUT/dock-preview-after-close.json" 2>>"$OUT/talkit.log" || true
  python3 - "$OUT/dock-preview-after-close.json" "$CDPX_CHOSEN_ID" "$CDPX_FOCUSED_ID" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
cs = d.get('clients', d) if isinstance(d, dict) else []
ids = [c.get('id') for c in cs]
chosen = int(float(sys.argv[2])) if sys.argv[2] not in ('None', '') else None
focused = next((c.get('id') for c in cs if c.get('focused')), None)
old_focused = sys.argv[3]
ok = chosen is not None and chosen not in ids
if old_focused not in ('None', '') and chosen != int(float(old_focused)):
    ok = ok and focused == int(float(old_focused))
sys.exit(0 if ok else 1)
PY
  if [ $? -eq 0 ]; then
    ok "dock preview close button closed only its window without activation"
  else
    bad "dock preview close button behavior incorrect"
  fi
  if cdpx_shot 22-dock-preview-after-close "$CDPX_CLOSE_X" "$CDPX_CLOSE_Y"; then
    ok "dock preview after-close screenshot captured"
  else
    bad "dock preview after-close screenshot failed"
  fi
  # Click a remaining, unfocused preview card and verify it becomes focused.
  CDPX_APP_ID=$(python3 -c "import json; print(json.load(open('$OUT/dock-preview-target.json')).get('app_id') or '')")
  remaining_focus=$(python3 - "$OUT/dock-preview-after-close.json" "$OUT/dock-preview-click-target.json" "$CDPX_APP_ID" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
cs = d.get('clients', d) if isinstance(d, dict) else []
app_id = sys.argv[3]
if app_id:
    cs = [c for c in cs if (c.get('app_id') or c.get('appid') or '') == app_id]
focused = next((c.get('id') for c in cs if c.get('focused')), None)
rest = [c for c in cs if not c.get('focused')]
chosen = rest[0] if rest else (cs[0] if cs else {})
json.dump({'focused': focused, 'chosen_id': chosen.get('id'), 'index': cs.index(chosen) if cs else 0, 'count': len(cs)}, open(sys.argv[2], 'w'))
print(len(cs))
PY
)
  CDPX_CLICK_INDEX=$(python3 -c "import json; print(json.load(open('$OUT/dock-preview-click-target.json'))['index'])")
  CDPX_CLICK_ID=$(python3 -c "import json; print(json.load(open('$OUT/dock-preview-click-target.json'))['chosen_id'])")
  CDPX_CLICK_COUNT=$(python3 -c "import json; print(json.load(open('$OUT/dock-preview-click-target.json'))['count'])")
  read -r CDPX_PANEL_X_N CDPX_CLICK_X CDPX_CLICK_Y <<< "$(python3 - "${CDPX_ANCHOR_X}" "${CDPX_W}" "${CDPX_CARD_W}" "${CDPX_CARD_GAP}" "${CDPX_PAD}" "${CDPX_CLICK_COUNT}" "${CDPX_CLICK_INDEX}" "${CDPX_CARD_Y}" "${CDPX_THUMB_H}" <<'PY'
import sys
anchor, W, cw, gap, pad, n, idx, card_y, thumb_h = sys.argv[1:]
anchor=float(anchor); W=float(W); cw=float(cw); gap=float(gap); pad=float(pad)
n=int(n); idx=int(idx); card_y=float(card_y); thumb_h=float(thumb_h)
margin=round(8*0.85)
panel_w = n*cw + max(0,n-1)*gap + 2*pad
px = max(margin, min(W - panel_w - margin, anchor - panel_w/2))
cx = round(px + pad + idx*(cw+gap) + cw/2)
cy = round(card_y + thumb_h/2)
print(f'{px:.2f} {cx} {cy}')
PY
)"
  timeout 3 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "$CDPX_CLICK_X" "$CDPX_CLICK_Y" \
    >>"$OUT/talkit.log" 2>&1 || true
  sleep 0.3
  timeout 3 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input click left >>"$OUT/talkit.log" 2>&1 || true
  sleep 1.2
  timeout 3 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" get all-clients \
    >"$OUT/dock-preview-after-click.json" 2>>"$OUT/talkit.log" || true
  python3 - "$OUT/dock-preview-after-click.json" "$CDPX_CLICK_ID" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
cs = d.get('clients', d) if isinstance(d, dict) else []
chosen = int(float(sys.argv[2]))
focused = next((c.get('id') for c in cs if c.get('focused')), None)
sys.exit(0 if focused == chosen else 1)
PY
  if [ $? -eq 0 ]; then
    ok "dock preview click activated the correct window"
  else
    bad "dock preview click did not activate the selected window"
  fi
  if capture_shot 23-dock-preview-after-activate; then
    ok "dock preview after-activate screenshot captured"
  else
    bad "dock preview after-activate screenshot failed"
  fi
  kill "$CEDPX_A" "$CEDPX_B" "$CEDPX_C" 2>/dev/null || true
  wait "$CEDPX_A" "$CEDPX_B" "$CEDPX_C" 2>/dev/null || true
  sleep 0.5
fi

cleanup
# Confirm no process in any of our harness sessions survived cleanup.
leftovers=""
for spec in "shell:$SHELL_PID:${SHELL_START:-0}" "files:${FILES_PID:-}:${FILES_START:-0}" "awww:${AWWW_PID:-}:${AWWW_START:-0}" "kitwm:$KIT_PID:${KIT_START:-0}" "dbus:$DBUS_PID:${DBUS_START:-0}"; do
  name=${spec%%:*}
  rest=${spec#*:}
  pid=${rest%%:*}
  start=${rest#*:}
  [ -n "$pid" ] || continue
  if [ -n "$(session_members "$pid" "$start")" ]; then
    leftovers="$leftovers $name"
  fi
done
if [ -z "$leftovers" ]; then
  ok "only known harness child sessions started and cleaned up"
else
  bad "harness processes survived cleanup:$leftovers"
fi

if [ "$PARITY_MODE" -eq 1 ]; then
  if ls "$OUT"/screens/*.dimensions-mismatch >/dev/null 2>&1; then
    bad "parity screenshot dimensions mismatch (requested $WINDOW_SIZE): $(cat "$OUT"/screens/*.dimensions-mismatch | tr '\n' ';')"
  else
    ok "parity screenshot dimensions match requested $WINDOW_SIZE"
  fi
fi

finish $([ "$fail" -eq 0 ] && echo 0 || echo 1)
