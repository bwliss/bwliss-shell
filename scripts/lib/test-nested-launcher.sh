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

# Pointer tab switching: click the Commands tab with real pointer events.
# The accent Apps pill is located in the 07b capture, the transition is
# slowed via motionScale so pressed/mid-animation frames can be captured,
# and the settled pill position confirms the switch. Ends back on Apps.
tab_prefs="$CONFIG_HOME/bwliss/preferences.json"
mkdir -p "$(dirname -- "$tab_prefs")"
[ ! -f "$tab_prefs" ] || cp -- "$tab_prefs" "$OUT/prefs-before-tab.json"
cat >"$OUT/locate_tab.py" <<'PY'
import sys
from PIL import Image
from collections import Counter

def locate(path):
    # The selected mode pill is the largest solid accent-coloured
    # component in the frame. (The old bottom-right-quadrant row scan
    # missed it once the mode bar moved above the frame midpoint.)
    from collections import deque
    im = Image.open(path).convert("RGB")
    w, h = im.size
    px = im.load()
    def accent(x, y):
        r, g, b = px[x, y]
        return r > 230 and 150 < g < 210 and 110 < b < 180 and r - b > 60
    seen = bytearray(w * h)
    best = None
    for y in range(h):
        for x in range(w):
            if seen[y * w + x] or not accent(x, y):
                continue
            queue = deque([(x, y)])
            seen[y * w + x] = 1
            area = 0
            x0 = x1 = x
            y0 = y1 = y
            while queue:
                cx, cy = queue.popleft()
                area += 1
                x0 = min(x0, cx); x1 = max(x1, cx)
                y0 = min(y0, cy); y1 = max(y1, cy)
                for nx, ny in ((cx + 1, cy), (cx - 1, cy), (cx, cy + 1), (cx, cy - 1)):
                    if 0 <= nx < w and 0 <= ny < h and not seen[ny * w + nx] and accent(nx, ny):
                        seen[ny * w + nx] = 1
                        queue.append((nx, ny))
            pw = x1 - x0 + 1
            ph = y1 - y0 + 1
            if area >= 300 and 25 <= pw <= 220 and 10 <= ph <= 45 and area >= 0.55 * pw * ph:
                if best is None or area > best[0]:
                    best = (area, x0, x1, y0, y1)
    if best is None:
        return None
    _, x0, x1, y0, y1 = best
    return x0, x1, y0, y1

loc = locate(sys.argv[1])
if loc is None:
    print("none")
else:
    x0, x1, y0, y1 = loc
    print(x0, x1, y0, y1, (x0 + x1) // 2, (y0 + y1) // 2, x1 - x0 + 1, y1 - y0 + 1)
PY
tab_loc=$(python3 "$OUT/locate_tab.py" "$OUT/screens/07b-launcher-loaded.png" 2>>"$OUT/talkit.log" || true)
info "tab locator on 07b-launcher-loaded: $tab_loc"
read -r tab_x0 tab_x1 tab_y0 tab_y1 tab_cx tab_cy tab_w tab_h <<<"$tab_loc"
if [ "${tab_x0:-none}" != "none" ] && [ -n "${tab_y0:-}" ]; then
  tab_pill_h=$((tab_y1 - tab_y0 + 1))
  tab_cmd_x=$((tab_x1 + 3 + tab_pill_h / 2))
  tab_cmd_y=$tab_cy
  info "tab click target Commands centre=( $tab_cmd_y ) pill_h=$tab_pill_h"
  python3 - "$tab_prefs" <<'PY'
import json, os, pathlib, sys
path = pathlib.Path(sys.argv[1])
prefs = json.loads(path.read_text()) if path.exists() else {}
prefs["motionScale"] = 3.0
temp = path.with_suffix(".fixture")
temp.write_text(json.dumps(prefs))
os.replace(temp, path)
PY
  sleep 1.5
  tab_done=0
  tab_attempt=0
  for tab_off in 0 -8 8; do
    [ "$tab_done" -eq 1 ] && break
    tab_try_x=$((tab_cmd_x + tab_off))
    info "tab click attempt=$tab_attempt offset=$tab_off at ($tab_try_x,$tab_cmd_y)"
    timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "$tab_try_x" "$tab_cmd_y" >>"$OUT/talkit.log" 2>&1 || continue
    timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input down left >>"$OUT/talkit.log" 2>&1 || continue
    if [ "$tab_attempt" -eq 0 ]; then
      sleep 0.35
      capture_shot 07f-tab-pressed || true
      # The grim jiggle moved the pointer; return to the tab before release
      # so press and release hit the same target.
      timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "$tab_try_x" "$tab_cmd_y" >>"$OUT/talkit.log" 2>&1 || true
    fi
    timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input up left >>"$OUT/talkit.log" 2>&1 || continue
    if [ "$tab_attempt" -eq 0 ]; then
      # Let the switch present and enter its slowed transition before the
      # screencopy, otherwise grim returns the pre-release pressed frame.
      sleep 0.45
      capture_shot 07g-tab-mid || true
    fi
    sleep 1.0
    capture_shot 07h-tab-settled || true
    tab_settled_loc=$(python3 "$OUT/locate_tab.py" "$OUT/screens/07h-tab-settled.png" 2>>"$OUT/talkit.log" || true)
    info "tab settled locator attempt=$tab_attempt: $tab_settled_loc"
    read -r ts_x0 ts_x1 ts_y0 ts_y1 ts_cx ts_cy ts_w ts_h <<<"$tab_settled_loc"
    if [ "${ts_x0:-none}" != "none" ] && [ -n "${ts_w:-}" ] && [ "$ts_w" -ge 65 ] && [ "$ts_x0" -gt $((tab_x0 + 10)) ]; then
      tab_done=1
      ok "clicking the Commands tab switched modes (settled pill x0=$ts_x0 w=$ts_w)"
    elif [ "${ts_x0:-none}" != "none" ] && [ -n "${ts_x0:-}" ] && [ "$ts_x0" -lt $((tab_x0 + 10)) ]; then
      info "tab click missed (pill still at Apps x0=$ts_x0); retrying offset"
    else
      info "tab click landed on another tab (settled locator $tab_settled_loc); clicking Home to reset"
      tab_home_x=$((ts_x0 - 3 - tab_pill_h - 8 - tab_pill_h / 2))
      tab_home_y=${ts_cy:-$tab_cmd_y}
      timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "$tab_home_x" "$tab_home_y" >>"$OUT/talkit.log" 2>&1 || true
      timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input click left >>"$OUT/talkit.log" 2>&1 || true
      sleep 0.8
    fi
    tab_attempt=$((tab_attempt + 1))
  done
  if [ "$tab_done" -eq 1 ]; then
    tab_pressed_changed=$(python3 - "$OUT/screens/07b-launcher-loaded.png" "$OUT/screens/07f-tab-pressed.png" "$tab_cmd_x" "$tab_cmd_y" <<'PY' 2>>"$OUT/talkit.log" || true
import sys
from PIL import Image, ImageChops
a = Image.open(sys.argv[1]).convert("RGB"); b = Image.open(sys.argv[2]).convert("RGB")
cx, cy = int(sys.argv[3]), int(sys.argv[4])
box = (max(0, cx - 28), max(0, cy - 22), min(a.size[0], cx + 28), min(a.size[1], cy + 22))
diff = ImageChops.difference(a.crop(box), b.crop(box)).convert("L")
changed = sum(1 for v in diff.getdata() if v >= 8)
print(changed)
PY
)
    info "tab pressed frame changed pixels near Commands tab: $tab_pressed_changed"
    if [ "${tab_pressed_changed:-0}" -ge 20 ] 2>/dev/null; then
      ok "Commands tab press showed ripple/state-layer feedback"
    else
      bad "Commands tab press showed no ripple/state-layer change"
    fi
    tab_mid_diffs=$(python3 - "$OUT/screens/07b-launcher-loaded.png" "$OUT/screens/07f-tab-pressed.png" "$OUT/screens/07g-tab-mid.png" "$OUT/screens/07h-tab-settled.png" "$tab_x0" "$tab_x1" "$tab_y0" "$tab_y1" "$ts_x1" <<'PY' 2>>"$OUT/talkit.log" || true
import sys
from PIL import Image, ImageChops
def changed_between(pa, pb, box):
    a = Image.open(pa).convert("RGB").crop(box)
    b = Image.open(pb).convert("RGB").crop(box)
    diff = ImageChops.difference(a, b).convert("L")
    return sum(1 for v in diff.getdata() if v >= 8)
base, pressed, mid, settled = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4]
x0, x1, y0, y1, sx1 = (int(v) for v in sys.argv[5:10])
head_box = (max(0, x0 - 40), max(0, y0 - 15), sx1 + 40, y1 + 15)
head_vs_settled = changed_between(settled, mid, head_box)
head_vs_pressed = changed_between(pressed, mid, head_box)
body = changed_between(settled, mid, (x0, y1 + 80, sx1, y1 + 320))
print(head_vs_settled, body, head_vs_pressed)
PY
)
    info "tab mid-animation diffs (vs settled head/body, vs pressed head): $tab_mid_diffs"
    read -r tab_mid_head tab_mid_body tab_mid_pressed <<<"$tab_mid_diffs"
    if [ "${tab_mid_head:-0}" -ge 100 ] 2>/dev/null && [ "${tab_mid_body:-0}" -ge 40 ] 2>/dev/null && [ "${tab_mid_pressed:-0}" -ge 50 ] 2>/dev/null; then
      ok "mid-animation frame shows outgoing+incoming bodies sliding/fading"
    else
      bad "mid-animation frame lacked outgoing/incoming transition evidence (head=$tab_mid_head body=$tab_mid_body vs_pressed=$tab_mid_pressed)"
    fi
    # Restore motion scale, then click Home (mark left of the tab row) to
    # return to Apps for the keyboard-query steps that follow.
    if [ -f "$OUT/prefs-before-tab.json" ]; then
      mv -- "$OUT/prefs-before-tab.json" "$tab_prefs"
    else
      rm -f -- "$tab_prefs"
    fi
    sleep 1.5
    tab_home_x=$((ts_x0 - 3 - tab_pill_h - 8 - tab_pill_h / 2))
    tab_home_y=${ts_cy:-$tab_cmd_y}
    timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "$tab_home_x" "$tab_home_y" >>"$OUT/talkit.log" 2>&1 || true
    timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input click left >>"$OUT/talkit.log" 2>&1 || true
    sleep 0.8
    capture_shot 07i-tab-back-apps || true
    tab_back_loc=$(python3 "$OUT/locate_tab.py" "$OUT/screens/07i-tab-back-apps.png" 2>>"$OUT/talkit.log" || true)
    info "tab back-to-Apps locator: $tab_back_loc"
    read -r tb_x0 tb_x1 tb_y0 tb_y1 tb_cx tb_cy tb_w tb_h <<<"$tab_back_loc"
    if [ "${tb_x0:-none}" != "none" ] && [ -n "${tb_x0:-}" ] && [ "$tb_x0" -lt $((tab_x0 + 12)) ] && [ "$tb_x0" -gt $((tab_x0 - 12)) ]; then
      ok "Home click returned the launcher to Apps"
    else
      bad "launcher did not return to Apps after tab test (locator $tab_back_loc)"
    fi
  else
    bad "clicking the Commands tab did not switch modes"
    if [ -f "$OUT/prefs-before-tab.json" ]; then
      mv -- "$OUT/prefs-before-tab.json" "$tab_prefs"
    else
      rm -f -- "$tab_prefs"
    fi
    sleep 1.5
  fi
else
  bad "could not locate the Apps pill for the Commands tab click"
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

# Pointer path: the bar launcher glyph opens the launcher; clicking the
# backdrop (outside the centered panel) closes it.
if timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move 20 15 \
  >>"$OUT/talkit.log" 2>&1 \
  && timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input click left \
  >>"$OUT/talkit.log" 2>&1; then
  if wait_surface_condition launcher-pointer-open changed shell-running; then
    ok "clicking the bar launcher glyph opened the launcher by pointer"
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
    bad "clicking the bar launcher glyph did not open the launcher"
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
