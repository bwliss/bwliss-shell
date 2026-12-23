#!/usr/bin/env bash
# sourced by scripts/test-nested.sh — environment checks, tree paths and desktop media checks

check_env() {
  local pid=$1 label=$2 require_ipc=${3:-1}
  python3 - "$pid" "$HOME_DIR" "$CONFIG_HOME" "$CACHE_HOME" "$STATE_HOME" "$DATA_HOME" \
    "$RT" "$TMP_DIR" "$PRIVATE_DBUS" "$NESTED_SOCKET" "$NESTED_IPC" "$UID_NUM" \
    "$SYS_USER_HOME" "$require_ipc" "$label" <<'PY'
import os, sys
(pid, home, cfg, cache, state, data, rt, tmp, bus, wl, ipc, uid, sys_home,
 require_ipc, label) = sys.argv[1:]
try:
    raw = open(f'/proc/{pid}/environ', 'rb').read().split(b'\0')
except Exception as exc:
    print(f'{label}: cannot read environ: {exc}', file=sys.stderr)
    sys.exit(1)
env = {}
for item in raw:
    if b'=' in item:
        k, v = item.split(b'=', 1)
        env[k.decode('utf-8', 'replace')] = v.decode('utf-8', 'replace')
errors = []
expected = {
    'HOME': home,
    'XDG_CONFIG_HOME': cfg,
    'XDG_CACHE_HOME': cache,
    'XDG_STATE_HOME': state,
    'XDG_DATA_HOME': data,
    'XDG_RUNTIME_DIR': rt,
    'TMPDIR': tmp,
    'DBUS_SESSION_BUS_ADDRESS': bus,
    'WAYLAND_DISPLAY': wl,
}
for k, v in expected.items():
    if env.get(k) != v:
        errors.append(f'{k}!=private')
if require_ipc == '1':
    if env.get('KIT_INSTANCE_SIGNATURE') != ipc:
        errors.append('KIT_INSTANCE_SIGNATURE!=nested')
elif 'KIT_INSTANCE_SIGNATURE' in env and env['KIT_INSTANCE_SIGNATURE'] != ipc:
    errors.append('KIT_INSTANCE_SIGNATURE!=nested')
for forbidden in ('MANGO_INSTANCE_SIGNATURE', 'KIT_PRELOAD_RULES', 'KIT_TITLEBAR_FLAG',
                  'KIT_XWAYLAND_DISPLAY', 'DISPLAY', 'XAUTHORITY', 'WAYLAND_SOCKET',
                  'HYPRLAND_INSTANCE_SIGNATURE'):
    if forbidden in env:
        errors.append(f'forbidden inherited {forbidden}')
for k, v in env.items():
    if f'/run/user/{uid}' in v:
        errors.append(f'live runtime path in {k}')
    if (v.startswith(sys_home + '/.config') or v.startswith(sys_home + '/.cache')
            or v.startswith(sys_home + '/.local/state') or v.startswith(sys_home + '/.local/share')):
        errors.append(f'live home state path in {k}')
if errors:
    print(f'{label}: ' + '; '.join(errors), file=sys.stderr)
    sys.exit(1)
PY
}

if check_env "$SHELL_PID" "bwliss-shell" 1; then
  ok "bwliss-shell environment pinned to private fixture/nested sockets"
else
  bad "bwliss-shell environment is not isolated"
fi

# Check cwd and open fds of shell descendants do not touch live session state.
check_tree_paths() {
  local root=$1 root_start=$2 label=$3
  local pids=()
  mapfile -t pids < <(session_members "$root" "$root_start")
  python3 - "$UID_NUM" "$SYS_USER_HOME" "$label" "${pids[@]}" <<'PY'
import os, sys
uid, sys_home, label = sys.argv[1], sys.argv[2], sys.argv[3]
pids = [int(x) for x in sys.argv[4:] if x.isdigit()]
errors = []
for pid in pids:
    try:
        cwd = os.readlink(f'/proc/{pid}/cwd')
    except Exception:
        cwd = ''
    if f'/run/user/{uid}' in cwd or cwd.startswith(sys_home + '/.config') or cwd.startswith(sys_home + '/.cache') or cwd.startswith(sys_home + '/.local/state'):
        errors.append(f'pid {pid} cwd in live state')
    try:
        fds = os.listdir(f'/proc/{pid}/fd')
    except Exception:
        continue
    for fd in fds:
        try:
            target = os.readlink(f'/proc/{pid}/fd/{fd}')
        except Exception:
            continue
        if target.startswith(f'/run/user/{uid}/') or target.startswith(sys_home + '/.config') or target.startswith(sys_home + '/.cache') or target.startswith(sys_home + '/.local/state'):
            errors.append(f'pid {pid} fd{fd} opens live state')
if errors:
    print(f'{label}: ' + '; '.join(sorted(set(errors))[:8]), file=sys.stderr)
    sys.exit(1)
PY
}

if check_tree_paths "$SHELL_PID" "$SHELL_START" "shell-tree"; then
  ok "shell process tree has no live runtime/home state paths open"
else
  bad "shell process tree touched live paths"
fi

# Wait for shell connection to nested compositor (client count increases).
CLIENTS_AFTER=$CLIENTS_BEFORE
deadline=$((SECONDS + 10))
while [ "$SECONDS" -le "$deadline" ]; do
  CLIENTS_AFTER=$(grep -c 'wayland client connected' "$OUT/kitwm.log" 2>/dev/null || true)
  CLIENTS_AFTER=${CLIENTS_AFTER:-0}
  [ "$CLIENTS_AFTER" -gt "$CLIENTS_BEFORE" ] && break
  proc_alive "$SHELL_PID" || break
  sleep 0.3
done
if [ "$CLIENTS_AFTER" -gt "$CLIENTS_BEFORE" ]; then
  ok "nested compositor observed new Wayland client connection(s) for shell"
else
  bad "nested compositor did not observe shell Wayland connection"
fi

# Optional evidence: what nested surface answers hit-testing at center.
timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" get surface-under \
  "$((NESTED_W / 2))" "$((NESTED_H / 2))" \
  >"$OUT/nested-surface-under.json" 2>>"$OUT/talkit.log" || true

# Wait for the first presented bar frame under nested Kit (pointer pulses wake
# the nested host redraw), then capture and check its input region.
bar_ready=0
deadline=$((SECONDS + 12))
while [ "$SECONDS" -le "$deadline" ]; do
  timeout 1 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move 20 300 \
    >>"$OUT/talkit.log" 2>&1 || true
  if timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" get surface-under 20 15 \
    2>>"$OUT/talkit.log" | grep -q '"namespace":"bwliss-bar"'; then
    bar_ready=1
    break
  fi
  sleep 0.25
done
if [ "$bar_ready" -ne 1 ]; then
  bad "bar pill did not become hit-testable in nested compositor"
fi

widget_shot_pixels() {
  local shot=${1:-$OUT/screens/01-shell-running.png}
  python3 - "$OUT/screens/00-before.png" "$shot" <<'PY' 2>/dev/null || echo 0
import sys
from PIL import Image, ImageChops
a = Image.open(sys.argv[1]).convert('RGB')
b = Image.open(sys.argv[2]).convert('RGB')
w, h = a.size
box = (0, 60, min(w, 560), min(h, 520))
if box[2] <= box[0] or box[3] <= box[1]:
    print(0)
    raise SystemExit
d = ImageChops.difference(a.crop(box), b.crop(box))
r, g, bl = d.split()
mx = ImageChops.lighter(ImageChops.lighter(r, g), bl)
mask = mx.point(lambda v: 255 if v >= 12 else 0)
print(sum(1 for v in mask.getdata() if v))
PY
}

# Wait for the desktop widget layer's first presented frame and let the
# nested compositor composite it before the baseline capture.
if [ "$HAVE_WIDGETS_FIXTURE" -eq 1 ]; then
  deadline=$((SECONDS + 8))
  while [ "$SECONDS" -le "$deadline" ]; do
    grep -Fq 'Bwliss: widgets first frame presented' "$OUT/shell.log" 2>/dev/null && break
    sleep 0.1
  done
  for n in 1 2 3 4 5 6 7 8; do
    x=20
    [ $((n % 2)) -eq 1 ] && x=21
    timeout 1 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "$x" 300 \
      >>"$OUT/talkit.log" 2>&1 || true
    sleep 0.15
  done
fi

if [ "$HAVE_WIDGETS_FIXTURE" -eq 1 ]; then
  if grep -Fq 'Bwliss: widgets first frame presented' "$OUT/shell.log" 2>/dev/null; then
    ok "desktop widget layer presented its first frame"
  else
    bad "desktop widget layer did not present a frame"
  fi
fi

# Capture a shell-running baseline before opening settings. In parity
# mode let entrance animations settle first (the reference driver sleeps
# 4s after IPC readiness before bar.png), so both captures show settled
# frames rather than different points mid-animation.
if [ "$PARITY_MODE" -eq 1 ]; then
  sleep 2
fi
if capture_shot 01-shell-running; then
  ok "grim shell-running screenshot captured ($(cat "$OUT/screens/01-shell-running.dimensions"))"
  if [ "$HAVE_WIDGETS_FIXTURE" -eq 1 ]; then
    widget_pixels=$(widget_shot_pixels)
    widget_pixels=${widget_pixels:-0}
    retry=0
    while [ "$widget_pixels" -lt 3000 ] && [ "$retry" -lt 6 ]; do
      for n in 1 2 3 4; do
        x=20
        [ $((n % 2)) -eq 1 ] && x=21
        timeout 1 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "$x" 300 \
          >>"$OUT/talkit.log" 2>&1 || true
        sleep 0.2
      done
      capture_shot 01-shell-running
      widget_pixels=$(widget_shot_pixels)
      widget_pixels=${widget_pixels:-0}
      retry=$((retry + 1))
    done
    if [ "$widget_pixels" -ge 3000 ]; then
      ok "desktop widgets visibly rendered in shell-running capture ($widget_pixels px)"
    else
      bad "desktop widgets not visible in shell-running capture ($widget_pixels px changed)"
    fi
  fi
else
  bad "grim shell-running screenshot failed"
fi
settle_surface shell-running
cp "$OUT/surfaces/shell-running.sig" "$OUT/surfaces/shell-running-baseline.sig"

if [ "${BWLISS_TEST_MEDIA:-0}" = 1 ]; then
  check_media_click() {
    local x=$1 y=$2 expected=$3
    local coords sx sy
    coords=$(python3 - "$NESTED_W" "$NESTED_H" "$x" "$y" <<'PY'
import sys
w, h, x, y = map(float, sys.argv[1:5])
scale = min(w / 1920.0, h / 1080.0)
print(round(x * scale), round(y * scale))
PY
)
    read -r sx sy <<<"$coords"
    timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "$sx" "$sy" >>"$OUT/talkit.log" 2>&1
    timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input click left >>"$OUT/talkit.log" 2>&1
    for _ in {1..25}; do
      if grep -Fxq "$expected" "$OUT/player.log"; then
        ok "desktop media click: $expected"
        return
      fi
      if [ "${expected#seek }" != "$expected" ]; then
        if awk -v want="${expected#seek }" '/^seek / { d = $2 - want; ok = (d < 0 ? -d : d) <= 2000000 } END { exit ok ? 0 : 1 }' "$OUT/player.log"; then
          ok "desktop media click: $expected"
          return
        fi
      fi
      sleep 0.04
    done
    bad "desktop media click: $expected"
  }
  check_media_click 177 636 toggle
  for _ in {1..35}; do
    grep -Fq "media=playing (Test track" "$OUT/shell.log" && break
    sleep 0.02
  done
  if grep -Fq "media=playing (Test track" "$OUT/shell.log"; then
    ok "desktop player updated within one second of play"
  else
    bad "desktop player did not update within one second of play"
  fi
  check_media_click 100 560 raise
  check_media_click 159 698 previous
  check_media_click 196 698 next
  check_media_click 83 724 'seek 60000000'
  capture_shot 01-media-seek
fi

# Live widget-edit flows (look fixture only; parity boards differ): drag a
# card, drive its options sheet by keyboard, open the desktop menu by
# keyboard, and type into the Notes/Todo inline fields. Persistence is
# asserted on the saved private board, never the seeded Lucid copy.
if [ "$HAVE_WIDGETS_FIXTURE" -eq 1 ] && [ "$PARITY_MODE" -eq 0 ]; then
  widget_board_file="$CONFIG_HOME/bwliss/widgets.json"
  widget_scaled() {
    # Scale from the actual captured output size (grim dimensions of the
    # shell-running frame), not the talkit-reported monitor size: the
    # nested KitWM window is clamped by the host layout (1146x549 in
    # practice vs the 1280x800 window request talkit reports), and
    # pointer coordinates must land in the real output space.
    local w="$NESTED_W" h="$NESTED_H" dims=""
    if [ -f "$OUT/screens/01-shell-running.dimensions" ]; then
      dims=$(tr -d '[:space:]' <"$OUT/screens/01-shell-running.dimensions")
    fi
    case "$dims" in
      *x*)
        case "${dims%x*}" in *[!0-9]*|'') ;; *) w="${dims%x*}" ;; esac
        case "${dims##*x}" in *[!0-9]*|'') ;; *) h="${dims##*x}" ;; esac
        ;;
    esac
    python3 - "$w" "$h" "$1" "$2" <<'PY'
import sys
w, h, x, y = map(float, sys.argv[1:5])
scale = min(w / 1920.0, h / 1080.0)
print(round(x * scale), round(y * scale))
PY
  }
  widget_talkit_at() {
    local coords sx sy
    coords=$(widget_scaled "$1" "$2")
    read -r sx sy <<<"$coords"
    timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "$sx" "$sy" >>"$OUT/talkit.log" 2>&1
  }
  widget_wait_board() {
    # $1 = python predicate over the parsed board dict (exit 0 = present)
    local n=0
    while [ "$n" -lt 50 ]; do
      if [ -f "$widget_board_file" ] && python3 - "$widget_board_file" "$1" <<'PY' 2>/dev/null
import json, sys
try:
    board = json.load(open(sys.argv[1]))
    expr = sys.argv[2].strip()
    if len(expr) >= 2 and expr[0] == expr[-1] and expr[0] in "'\"":
        expr = expr[1:-1]
    result = eval(expr, {}, {"b": board})
    ok = bool(result) and not isinstance(result, str)
except Exception:
    ok = False
sys.exit(0 if ok else 1)
PY
      then
        return 0
      fi
      sleep 0.05
      n=$((n + 1))
    done
    return 1
  }
  widget_inst=$(python3 - "$widget_board_file" <<'PY' 2>/dev/null || echo ""
import json, sys
try:
    board = json.load(open(sys.argv[1]))
    print(next(i["wx"] for i in board["instances"] if i["uid"] == "w18"))
except Exception:
    print("")
PY
)

  # Drag the stack clock (w18) by its centre.
  clock_before=$widget_inst
  widget_talkit_at 384 329
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input down left >>"$OUT/talkit.log" 2>&1
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input moveby 80 40 >>"$OUT/talkit.log" 2>&1
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input up left >>"$OUT/talkit.log" 2>&1
  sleep 0.3
  if widget_wait_board "any(i[\"uid\"]==\"w18\" and i[\"wx\"]>=360 for i in b[\"instances\"])"; then
    ok "desktop widget drag moved the clock card"
  else
    bad "desktop widget drag did not move the clock card (before wx=$clock_before)"
  fi

  # Right-click the moved clock, then walk its sheet by keyboard to the
  # first face (digital) and activate it with Return.
  widget_talkit_at 464 369
  sleep 0.2
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input click right >>"$OUT/talkit.log" 2>&1
  sleep 0.5
  if capture_shot 01-widget-menu "$OUT/screens/01-shell-running.png"; then
    ok "widget options sheet presented after right-click (grim delta)"
  else
    bad "widget options sheet did not present after right-click"
  fi
  for _ in 1 2 3; do
    timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input key Down >>"$OUT/talkit.log" 2>&1
  done
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input key Return >>"$OUT/talkit.log" 2>&1
  sleep 0.3
  if widget_wait_board "any(i[\"uid\"]==\"w18\" and i[\"variant\"]==\"digital\" for i in b[\"instances\"])"; then
    ok "widget menu keyboard activation changed the clock face"
  else
    bad "widget menu keyboard activation did not change the clock face"
  fi
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input key Escape >>"$OUT/talkit.log" 2>&1
  sleep 0.3

  # Desktop menu by keyboard: right-click bare desktop, Down to
  # Change Wallpaper, Return opens the wallpaper launcher. First settle
  # any launcher an earlier mis-hit may have opened (its keyboard focus
  # would intercept the menu keys and skew the opened-line count).
  timeout 5 env -i "${CLIENT_ENV[@]}" "$CTL_BIN" launcher close >>"$OUT/talkit.log" 2>&1 || true
  sleep 0.5
  launcher_lines_before=$(grep -c "launcher opened" "$OUT/shell.log" 2>/dev/null || true)
  widget_talkit_at 900 600
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input click right >>"$OUT/talkit.log" 2>&1
  sleep 0.5
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input key Down >>"$OUT/talkit.log" 2>&1
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input key Down >>"$OUT/talkit.log" 2>&1
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input key Return >>"$OUT/talkit.log" 2>&1
  sleep 0.5
  launcher_lines_after=$(grep -c "launcher opened" "$OUT/shell.log" 2>/dev/null || true)
  if [ "${launcher_lines_after:-0}" -gt "${launcher_lines_before:-0}" ]; then
    ok "desktop menu keyboard choice opened the wallpaper launcher"
  else
    bad "desktop menu keyboard choice did not open the launcher"
  fi
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move 20 15 >>"$OUT/talkit.log" 2>&1
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input click left >>"$OUT/talkit.log" 2>&1
  # Real settle: wait until the launcher's close animation has finished
  # (opened/closed log lines balanced) so it cannot race the Notes click
  # below or steal its keyboard focus.
  for _ in {1..30}; do
    opened_now=$(grep -c "launcher opened" "$OUT/shell.log" 2>/dev/null || true)
    closed_now=$(grep -c "launcher closed" "$OUT/shell.log" 2>/dev/null || true)
    [ "${closed_now:-0}" -ge "${opened_now:-0}" ] && break
    sleep 0.1
  done
  sleep 0.2

  # Notes inline field: click the sticky, type, Escape finishes.
  widget_talkit_at 1604 273
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input click left >>"$OUT/talkit.log" 2>&1
  sleep 0.3
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input type "live note" >>"$OUT/talkit.log" 2>&1
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input key Escape >>"$OUT/talkit.log" 2>&1
  sleep 0.3
  if widget_wait_board "any(i[\"uid\"]==\"w19\" and \"live note\" in i[\"opts\"].get(\"text\",\"\") for i in b[\"instances\"])"; then
    ok "notes inline typing persisted to the saved board"
  else
    bad "notes inline typing did not persist to the saved board"
  fi

  # Todo adder: click the pill, type a task, Return adds it.
  widget_talkit_at 1604 667
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input click left >>"$OUT/talkit.log" 2>&1
  sleep 0.3
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input type "live task" >>"$OUT/talkit.log" 2>&1
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input key Return >>"$OUT/talkit.log" 2>&1
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input key Escape >>"$OUT/talkit.log" 2>&1
  sleep 0.3
  if widget_wait_board "any(i[\"uid\"]==\"w20\" and \"live task\" in i[\"opts\"].get(\"items\",\"\") for i in b[\"instances\"])"; then
    ok "todo adder typing persisted a new item"
  else
    bad "todo adder typing did not persist a new item"
  fi
fi

# Optional idle resource profile: only the harness shell is sampled, and the
# UI is left untouched while it sleeps. Runs before settings/launcher open.
if [ "$PROFILE_SECONDS" -gt 0 ]; then
  profile_shell_idle "$PROFILE_SECONDS" "$SHELL_PID" || true
fi

# Input region: a bar pill receives hits, while a transparent gap between
# modules passes through. Where the gap sits depends on the configured
# style (joined island modules sit flush, so the old fixed probe at x=41
# lands inside the workspaces pill there), so probe several candidate
# columns and require a pass-through at any of them.
timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" get surface-under 20 15 \
  >"$OUT/surface-under-bar-pill.json" 2>>"$OUT/talkit.log" || true
BAR_GAP_HIT=1
for gap_x in 41 100 300 $((NESTED_W / 2 - 300)) $((NESTED_W * 3 / 4)); do
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" get surface-under "$gap_x" 15 \
    >"$OUT/surface-under-bar-gap.json" 2>>"$OUT/talkit.log" || true
  if ! grep -q '"namespace":"bwliss-bar"' "$OUT/surface-under-bar-gap.json"; then
    BAR_GAP_HIT=0
    info "surface-under gap probe x=$gap_x passes through"
    break
  fi
done
if grep -q '"namespace":"bwliss-bar"' "$OUT/surface-under-bar-pill.json" \
  && [ "$BAR_GAP_HIT" -eq 0 ]; then
  ok "bar input region hits pills and passes through the transparent gap"
else
  bad "bar input region does not match visible pills"
  info "surface-under pill: $(head -c 260 "$OUT/surface-under-bar-pill.json" 2>/dev/null)"
  info "surface-under gap: $(head -c 260 "$OUT/surface-under-bar-gap.json" 2>/dev/null)"
fi

run_ctl() {
  local sub=$1
  local out="$OUT/ctl-$sub.out" err="$OUT/ctl-$sub.err"
  local rc=0
  # bwlissctl contract: open/close/toggle take no page argument; only
  # `show <page>` selects a Configure System page.
  local -a ctl_args=(settings "$sub")
  if [ "$sub" = "show" ]; then
    ctl_args+=("$PAGE")
  fi
  timeout 15 env -i "${CLIENT_ENV[@]}" "$CTL_BIN" "${ctl_args[@]}" \
    >"$out" 2>"$err" || rc=$?
  info "bwlissctl ${ctl_args[*]} rc=$rc"
  if [ "$rc" -ne 0 ]; then
    info "bwlissctl $sub stderr tail: $(tail -3 "$err" 2>/dev/null | tr '\n' ' ')"
  fi
  [ "$rc" -eq 0 ]
}
