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
setsid env -i "${CLIENT_ENV[@]}" "$(dirname -- "$SHELL_BIN")/bwliss-files" >"$OUT/files.log" 2>&1 &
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
