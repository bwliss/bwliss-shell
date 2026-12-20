#!/usr/bin/env bash
# sourced by scripts/test-nested.sh — launcher control and verification

run_launcher_ctl() {
  local action=$1 rc=0
  timeout 15 env -i "${CLIENT_ENV[@]}" "$CTL_BIN" launcher "$action" \
    >"$OUT/ctl-launcher-$action.out" 2>"$OUT/ctl-launcher-$action.err" || rc=$?
  info "bwlissctl launcher $action rc=$rc"
  if [ "$rc" -ne 0 ]; then
    info "bwlissctl launcher $action stderr tail: $(tail -3 "$OUT/ctl-launcher-$action.err" 2>/dev/null | tr '\n' ' ')"
  fi
  [ "$rc" -eq 0 ]
}

if run_launcher_ctl open; then
  ok "bwlissctl launcher open succeeded"
else
  bad "bwlissctl launcher open failed"
fi
if wait_surface_condition launcher-open changed shell-running; then
  ok "launcher-open changed nested surface state"
else
  bad "launcher-open did not change nested surface state"
  info "surface diff launcher open: $(surface_diff_summary shell-running launcher-open)"
fi
if capture_shot 07-launcher-open "$OUT/screens/01-shell-running.png"; then
  ok "grim launcher-open captured with central pixel delta ($(cat "$OUT/screens/07-launcher-open.pixel-diff"))"
else
  bad "grim launcher-open missing or lacks central pixel delta"
fi

# Wait for the background desktop-entry discovery, then type a unique query
# with real keyboard events and activate the single matching disposable app.
deadline=$((SECONDS + 10))
while [ "$SECONDS" -le "$deadline" ]; do
  grep -Fq 'Bwliss: launcher loaded ' "$OUT/shell.log" 2>/dev/null && break
  sleep 0.2
done
if grep -Fq 'Bwliss: launcher loaded ' "$OUT/shell.log"; then
  ok "launcher loaded desktop applications in background"
else
  bad "launcher did not report loaded desktop applications"
fi
sleep 0.3
if capture_shot 07b-launcher-loaded "$OUT/screens/01-shell-running.png"; then
  ok "grim launcher-loaded captures listed apps over the closed-shell baseline"
else
  bad "grim launcher-loaded missing or lacks central pixel delta from loading state"
fi

if timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input type zxqv \
  >>"$OUT/talkit.log" 2>&1; then
  sleep 0.35
  if capture_shot 07c-launcher-query "$OUT/screens/07b-launcher-loaded.png"; then
    ok "launcher keyboard query changed the rendered result list"
  else
    bad "launcher keyboard query did not change rendered results"
  fi
else
  bad "nested keyboard input injection failed for launcher query"
fi
if timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input key Return \
  >>"$OUT/talkit.log" 2>&1; then
  deadline=$((SECONDS + 10))
  while [ "$SECONDS" -le "$deadline" ] && [ ! -e "$OUT/launcher-launched-marker" ]; do
    sleep 0.2
  done
  if [ -e "$OUT/launcher-launched-marker" ]; then
    ok "Enter launched the selected desktop entry (disposable marker written)"
  else
    bad "Enter did not launch the selected desktop entry"
  fi
else
  bad "nested keyboard input injection failed for Enter"
fi
if wait_surface_condition launcher-after-launch equal shell-running; then
  ok "successful app launch closed the launcher"
else
  bad "successful app launch left the launcher open"
fi
if capture_shot 07d-launcher-launched "$OUT/screens/07c-launcher-query.png"; then
  ok "grim launcher-launched captured launcher dismissal with pixel delta"
else
  bad "grim launcher-launched missing or lacks pixel delta"
fi

# KDE-style launch bounce: enable the preference in the fixture home,
# relaunch the marker app, and capture the bouncing icon by the cursor.
bounce_prefs="$CONFIG_HOME/bwliss/preferences.json"
mkdir -p "$(dirname -- "$bounce_prefs")"
[ ! -f "$bounce_prefs" ] || cp -- "$bounce_prefs" "$OUT/prefs-before-bounce.json"
python3 - "$bounce_prefs" <<'PY'
import json, os, pathlib, sys
path = pathlib.Path(sys.argv[1])
prefs = json.loads(path.read_text()) if path.exists() else {}
prefs["launchBounce"] = True
temp = path.with_suffix(".fixture")
temp.write_text(json.dumps(prefs))
os.replace(temp, path)
PY
sleep 1.5
if run_launcher_ctl toggle; then
  sleep 0.5
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input type zxqv \
    >>"$OUT/talkit.log" 2>&1 || true
  sleep 0.35
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input key Return \
    >>"$OUT/talkit.log" 2>&1 || true
  bounce_deadline=$((SECONDS + 6))
  while [ "$SECONDS" -le "$bounce_deadline" ] \
    && ! grep -Fq 'Bwliss: launch bounce started' "$OUT/shell.log"; do
    sleep 0.2
  done
  if grep -Fq 'Bwliss: launch bounce started' "$OUT/shell.log"; then
    if capture_shot 07e-launch-bounce "$OUT/screens/07d-launcher-launched.png"; then
      ok "grim launch-bounce captured ($(cat "$OUT/screens/07e-launch-bounce.pixel-diff"))"
    else
      bad "launch-bounce screenshot missing or lacks pixel delta"
    fi
  else
    bad "launch bounce never started"
  fi
  bounce_deadline=$((SECONDS + 8))
  while [ "$SECONDS" -le "$bounce_deadline" ] \
    && ! grep -Fq 'Bwliss: launch bounce ended' "$OUT/shell.log"; do
    sleep 0.2
  done
else
  bad "launcher did not reopen for launch-bounce check"
fi
if [ -f "$OUT/prefs-before-bounce.json" ]; then
  mv -- "$OUT/prefs-before-bounce.json" "$bounce_prefs"
else
  rm -f -- "$bounce_prefs"
fi
sleep 0.5

# The successful launch left the launcher closed; toggle must reopen it,
# then a second toggle must close it and return to the baseline surfaces.
if run_launcher_ctl toggle; then
  ok "bwlissctl launcher toggle (open) succeeded"
else
  bad "bwlissctl launcher toggle (open) failed"
fi
if wait_surface_condition launcher-toggle-open changed shell-running; then
  ok "launcher toggle reopened the launcher from closed"
else
  bad "launcher toggle did not open the launcher"
fi
if capture_shot 08-launcher-toggle-open "$OUT/screens/07-launcher-open.png"; then
  ok "grim launcher-toggle-open captured with central pixel delta ($(cat "$OUT/screens/08-launcher-toggle-open.pixel-diff"))"
else
  bad "grim launcher-toggle-open missing or lacks central pixel delta"
fi

if run_launcher_ctl toggle; then
  ok "bwlissctl launcher toggle (close) succeeded"
else
  bad "bwlissctl launcher toggle (close) failed"
fi
if wait_surface_condition launcher-toggle-closed equal shell-running; then
  ok "launcher toggle closed the launcher"
else
  bad "launcher toggle did not close the launcher"
fi
if capture_shot 09-launcher-toggle-closed "$OUT/screens/08-launcher-toggle-open.png"; then
  ok "grim launcher-toggle-closed captured with central pixel delta from open ($(cat "$OUT/screens/09-launcher-toggle-closed.pixel-diff"))"
else
  bad "grim launcher-toggle-closed missing or lacks central pixel delta from open"
fi

# Pointer path: the compact bar glyph opens the launcher; clicking the
# backdrop (outside the centered panel) closes it.
if timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move 20 15 \
  >>"$OUT/talkit.log" 2>&1 \
  && timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input click left \
  >>"$OUT/talkit.log" 2>&1; then
  if wait_surface_condition launcher-pointer-open changed shell-running; then
    ok "clicking the compact bar glyph opened the launcher by pointer"
    if timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move 10 300 \
      >>"$OUT/talkit.log" 2>&1 \
      && timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input click left \
      >>"$OUT/talkit.log" 2>&1; then
      if wait_surface_condition launcher-pointer-outside equal shell-running; then
        ok "clicking the launcher backdrop dismissed it"
      else
        bad "clicking the launcher backdrop left it open"
      fi
    else
      bad "nested pointer input injection failed for backdrop click"
    fi
  else
    bad "clicking the compact bar glyph did not open the launcher"
  fi
else
  bad "nested pointer input injection failed for launcher glyph click"
fi

if run_launcher_ctl toggle; then
  ok "bwlissctl launcher toggle (open) succeeded"
else
  bad "bwlissctl launcher toggle (open) failed"
fi
if wait_surface_condition launcher-toggle-open changed shell-running; then
  ok "launcher toggle reopened from closed"
else
  bad "launcher toggle did not reopen"
fi
if run_launcher_ctl close; then
  ok "bwlissctl launcher close succeeded"
else
  bad "bwlissctl launcher close failed"
fi
if wait_surface_condition launcher-closed-final equal shell-running; then
  ok "launcher close restored baseline nested surface state"
else
  bad "launcher close did not restore baseline nested surface state"
fi
if grep -Fq 'Bwliss: launcher opened' "$OUT/shell.log" \
  && grep -Fq 'Bwliss: launcher closed' "$OUT/shell.log" \
  && grep -Fq 'Bwliss: launcher has keyboard focus' "$OUT/shell.log"; then
  ok "launcher lifecycle and keyboard focus observed in shell log"
else
  bad "launcher lifecycle/focus not observed in shell log"
fi

# Notifications: send through the real private session bus, capture the
# popup, then click the bar bell to open the shade.
shot_dims=$(cat "$OUT/screens/01-shell-running.dimensions" 2>/dev/null || echo 960x600)
shot_w=${shot_dims%x*}
[ -n "$shot_w" ] || shot_w=960
shot_h=${shot_dims#*x}
[ -n "$shot_h" ] || shot_h=600
if timeout 5 env -i "${CLIENT_ENV[@]}" notify-send -a "Bwliss Harness" -t 0 \
  "Bwliss notification" "Popup body from the harness" \
  >"$OUT/notify-send.out" 2>"$OUT/notify-send.err"; then
  ok "notify-send delivered a notification to the Bwliss daemon"
  n_deadline=$((SECONDS + 6))
  while [ "$SECONDS" -le "$n_deadline" ]; do
    grep -Fq 'Bwliss: notification arrived' "$OUT/shell.log" 2>/dev/null \
      && grep -Fq 'Bwliss: notification overlay presented' "$OUT/shell.log" 2>/dev/null \
      && break
    sleep 0.1
  done
  for n in 1 2 3 4; do
    x=20
    [ $((n % 2)) -eq 1 ] && x=21
    timeout 1 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "$x" 300 \
      >>"$OUT/talkit.log" 2>&1 || true
    sleep 0.15
  done
  if capture_shot 10-notify-popup "$OUT/screens/01-shell-running.png"; then
    ok "grim notification popup captured ($(cat "$OUT/screens/10-notify-popup.pixel-diff"))"
  else
    bad "grim notification popup not visible"
  fi
  bell_x=$((shot_w - 194))
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "$bell_x" 15 \
    >>"$OUT/talkit.log" 2>&1 || true
  sleep 0.2
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input click left \
    >>"$OUT/talkit.log" 2>&1 || true
  n_deadline=$((SECONDS + 4))
  while [ "$SECONDS" -le "$n_deadline" ]; do
    grep -Fq 'Bwliss: notification centre opened' "$OUT/shell.log" 2>/dev/null && break
    sleep 0.1
  done
  for n in 1 2 3 4; do
    x=20
    [ $((n % 2)) -eq 1 ] && x=21
    timeout 1 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "$x" 300 \
      >>"$OUT/talkit.log" 2>&1 || true
    sleep 0.15
  done
  if capture_shot 11-notify-center "$OUT/screens/10-notify-popup.png"; then
    ok "grim notification shade captured ($(cat "$OUT/screens/11-notify-center.pixel-diff"))"
  else
    bad "clicking the notification bell did not open the shade"
  fi
else
  bad "notify-send could not reach the Bwliss notification daemon"
  info "notify-send stderr: $(head -c 200 "$OUT/notify-send.err" 2>/dev/null)"
fi

# Close the notification shade by clicking the outer barrier, then open
# the Control Centre from the bar's system cluster and capture it.
if timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move 20 300 \
  >>"$OUT/talkit.log" 2>&1 \
  && timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input click left \
  >>"$OUT/talkit.log" 2>&1; then
  cc_deadline=$((SECONDS + 4))
  while [ "$SECONDS" -le "$cc_deadline" ]; do
    grep -Fq 'Bwliss: notification centre closed' "$OUT/shell.log" 2>/dev/null && break
    sleep 0.1
  done
fi
cc_baseline="$OUT/screens/01-shell-running.png"
if capture_shot 11a-control-pre "$OUT/screens/01-shell-running.png"; then
  cc_baseline="$OUT/screens/11a-control-pre.png"
fi
sys_x=$((shot_w - 110))
if timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "$sys_x" 15 \
  >>"$OUT/talkit.log" 2>&1 \
  && timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input click left \
  >>"$OUT/talkit.log" 2>&1; then
  cc_deadline=$((SECONDS + 6))
  while [ "$SECONDS" -le "$cc_deadline" ]; do
    grep -Fq 'Bwliss: control centre presented' "$OUT/shell.log" 2>/dev/null && break
    sleep 0.1
  done
  if grep -Fq 'Bwliss: control centre presented' "$OUT/shell.log" 2>/dev/null; then
    ok "clicking the system cluster opened and presented the Control Centre"
    sleep 1
    if capture_shot 12-control-centre "$cc_baseline"; then
      ok "grim control-centre screenshot captured ($(cat "$OUT/screens/12-control-centre.pixel-diff"))"
    else
      bad "grim control-centre screenshot missing or lacks central pixel delta"
    fi
    timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move 20 300 \
      >>"$OUT/talkit.log" 2>&1 \
      && timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input click left \
      >>"$OUT/talkit.log" 2>&1 || true
    cc_deadline=$((SECONDS + 4))
    while [ "$SECONDS" -le "$cc_deadline" ]; do
      grep -Fq 'Bwliss: control centre closed' "$OUT/shell.log" 2>/dev/null && break
      sleep 0.1
    done
    if grep -Fq 'Bwliss: control centre closed' "$OUT/shell.log" 2>/dev/null; then
      ok "clicking outside closed the Control Centre"
    else
      bad "clicking outside did not close the Control Centre"
    fi
  else
    bad "clicking the system cluster did not open the Control Centre"
  fi
else
  bad "nested pointer input injection failed for the Control Centre"
fi

# Native screenshot overlay: open from IPC, verify presentation, cancel with
# Escape, then reopen and save a full-screen capture into the fixture home.
