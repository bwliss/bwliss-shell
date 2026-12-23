#!/usr/bin/env bash
# sourced by scripts/test-nested.sh — logging, process and cleanup helpers

ok()   { pass=$((pass + 1)); local m="PASS $*"; echo "$m"; echo "$m" >>"$LOG"; }
bad()  { fail=$((fail + 1)); local m="FAIL $*"; echo "$m"; echo "$m" >>"$LOG"; }
info() { local m="[nested] $*"; echo "$m"; echo "$m" >>"$LOG"; }
die()  { bad "$*"; cleanup; finish 2; }

RUN="$OUT/run"
HOME_DIR="$RUN/home"
CONFIG_HOME="$RUN/config"
CACHE_HOME="$RUN/cache"
STATE_HOME="$RUN/state"
DATA_HOME="$RUN/data"
RT="$RUN/runtime"
TMP_DIR="$RUN/tmp"
SYSCONFIG_DIR="$RUN/sysconf"
GUARD_BIN="$RUN/guard-bin"
GUARD_LOG="$RUN/guard.log"
NESTED_SOCKET="wayland-bwliss-$$"
NESTED_WAYLAND="$RT/$NESTED_SOCKET"
PRIVATE_DBUS="unix:path=$RT/session-bus"
DBUS_CFG="$RUN/dbus.conf"

mkdir -p "$HOME_DIR" "$CONFIG_HOME" "$CACHE_HOME" "$STATE_HOME" "$DATA_HOME" \
  "$RT" "$TMP_DIR" "$SYSCONFIG_DIR" "$GUARD_BIN"
chmod 700 "$HOME_DIR" "$CONFIG_HOME" "$CACHE_HOME" "$STATE_HOME" "$DATA_HOME" "$RT" "$TMP_DIR" "$SYSCONFIG_DIR"
mkdir -p -- "$DATA_HOME/applications" "$DATA_HOME/fonts" \
  "$HOME_DIR/.config/quickshell/luciddocks" \
  "$HOME_DIR/.config/quickshell/lucidprefs" "$HOME_DIR/.config/quickshell/lucidbar" \
  "$HOME_DIR/.config/quickshell/lucidwidgets" "$HOME_DIR/.cache/quickshell" \
  "$HOME_DIR/.config/bwliss" "$HOME_DIR/.config/kit" \
  "$HOME_DIR/.local/share/fonts" "$HOME_DIR/Pictures/Wallpapers" \
  "$CONFIG_HOME/quickshell/lucidwidgets" "$CONFIG_HOME/quickshell/lucidbar" \
  "$CONFIG_HOME/bwliss" "$CACHE_HOME/quickshell"
if [ "$PARITY_MODE" -eq 1 ]; then
  # Shared parity fixture: seed the private HOME, then mirror the files to
  # the XDG locations the Rust readers probe first (this harness splits
  # HOME from XDG_CONFIG_HOME/XDG_CACHE_HOME/XDG_DATA_HOME). Fonts go to
  # both $HOME/.local/share/fonts (fontdb home scan) and
  # $XDG_DATA_HOME/fonts (fontconfig xdg dir under the private data home).
  # cleanup() is not defined yet at this point, so a seeding failure exits
  # directly (nothing has been started yet).
  parity_seed_fixture "$PARITY_FIXTURE" "$HOME_DIR" "$HOME_DIR" || {
    echo "FAIL parity fixture seeding failed: $PARITY_FIXTURE" >&2
    exit 2
  }
  if [ -f "$HOME_DIR/.config/bwliss/preferences.json" ]; then
    cp -- "$HOME_DIR/.config/bwliss/preferences.json" "$CONFIG_HOME/bwliss/preferences.json"
  fi
  if [ -f "$HOME_DIR/.config/bwliss/widgets.json" ]; then
    cp -- "$HOME_DIR/.config/bwliss/widgets.json" "$CONFIG_HOME/bwliss/widgets.json"
  fi
  if [ -f "$HOME_DIR/.config/quickshell/lucidwidgets/widgets.json" ]; then
    cp -- "$HOME_DIR/.config/quickshell/lucidwidgets/widgets.json" \
      "$CONFIG_HOME/quickshell/lucidwidgets/widgets.json"
    HAVE_WIDGETS_FIXTURE=1
  fi
  if [ -f "$HOME_DIR/.config/quickshell/lucidbar/blur.json" ]; then
    cp -- "$HOME_DIR/.config/quickshell/lucidbar/blur.json" \
      "$CONFIG_HOME/quickshell/lucidbar/blur.json"
  fi
  for cache_file in current_wallpaper current_theme current_mode current_live_wallpaper; do
    if [ -f "$HOME_DIR/.cache/$cache_file" ]; then
      cp -- "$HOME_DIR/.cache/$cache_file" "$CACHE_HOME/$cache_file"
    fi
  done
  if [ -f "$HOME_DIR/.cache/quickshell/matugen.json" ]; then
    cp -- "$HOME_DIR/.cache/quickshell/matugen.json" "$CACHE_HOME/quickshell/matugen.json"
  fi
  if [ -f "$HOME_DIR/.cache/quickshell/lucid-weather.json" ]; then
    cp -- "$HOME_DIR/.cache/quickshell/lucid-weather.json" "$CACHE_HOME/quickshell/lucid-weather.json"
  else
    cp -- "$REPO/tests/fixtures/look/lucid-weather.json" \
      "$HOME_DIR/.cache/quickshell/lucid-weather.json"
    cp -- "$REPO/tests/fixtures/look/lucid-weather.json" \
      "$CACHE_HOME/quickshell/lucid-weather.json"
  fi
  if [ -d "$HOME_DIR/.local/share/fonts" ]; then
    cp -a -- "$HOME_DIR/.local/share/fonts/." "$DATA_HOME/fonts/"
  fi
  FIXTURE_CONFIG="$HOME_DIR/.config/kit/config.py"
  # Fixture set-wallpaper.sh stub (parity wallpaper only): the Rust shell
  # shells out to this path to change wallpapers (via awww-daemon), and
  # the harness runs it once against the nested socket before starting
  # the shell so the desktop background is actually displayed (and the
  # shell's own layers map over it). Display-only: no colour work, the
  # palette is seeded identically on both sides.
  if [ "$PARITY_WALLPAPER" != none ]; then
    parity_write_awww_stub \
      "$HOME_DIR/.config/hypr/scripts/wallpaper/set-wallpaper.sh" \
      "$AWWW_BIN" "$AWWW_DAEMON_BIN" || {
      echo "FAIL failed to write fixture set-wallpaper.sh stub" >&2
      exit 2
    }
  fi
else
cp -- "$REPO/tests/fixtures/look/lucidprefs/prefs.json" \
  "$HOME_DIR/.config/quickshell/lucidprefs/prefs.json"
cp -- "$REPO/tests/fixtures/look/lucidbar/blur.json" \
  "$HOME_DIR/.config/quickshell/lucidbar/blur.json"
cp -- "$REPO/tests/fixtures/look/lucidwidgets/widgets.json" \
  "$HOME_DIR/.config/quickshell/lucidwidgets/widgets.json"
cp -- "$REPO/tests/fixtures/look/lucidwidgets/widgets.json" \
  "$CONFIG_HOME/quickshell/lucidwidgets/widgets.json"
# Also seed Bwliss's own board path (its preferred persistence file) so the
# widget checks can read a baseline before any interaction saves over it.
mkdir -p "$HOME_DIR/.config/bwliss" "$CONFIG_HOME/bwliss"
cp -- "$REPO/tests/fixtures/look/lucidwidgets/widgets.json" \
  "$HOME_DIR/.config/bwliss/widgets.json"
cp -- "$REPO/tests/fixtures/look/lucidwidgets/widgets.json" \
  "$CONFIG_HOME/bwliss/widgets.json"
HAVE_WIDGETS_FIXTURE=1
cp -- "$REPO/tests/fixtures/look/lucid-weather.json" \
  "$HOME_DIR/.cache/quickshell/lucid-weather.json"
cp -- "$REPO/tests/fixtures/look/lucid-weather.json" \
  "$CACHE_HOME/quickshell/lucid-weather.json"
cat >"$HOME_DIR/.config/quickshell/luciddocks/pinned.json" <<'EOF'
{"pinnedApps":[
 {"appId":"org.gnome.Nautilus","appKey":"files","command":"/usr/bin/true","iconName":"org.gnome.Nautilus","name":"Files"},
 {"appId":"utilities-terminal","appKey":"terminal","command":"/usr/bin/true","iconName":"utilities-terminal","name":"Terminal"},
 {"appId":"org.gnome.Calculator","appKey":"calculator","command":"/usr/bin/true","iconName":"org.gnome.Calculator","name":"Calculator"},
 {"appId":"preferences-system","appKey":"settings","command":"/usr/bin/true","iconName":"preferences-system","name":"Settings"}
]}
EOF
fi
cat >"$DATA_HOME/applications/bwliss-harness.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Zxqv Bwliss
Comment=Disposable launcher harness target
Exec=/usr/bin/touch $OUT/launcher-launched-marker
Terminal=false
EOF
: >"$GUARD_LOG"

DBUS_PID=""
DBUS_START=""
KIT_PID=""
KIT_START=""
SHELL_PID=""
PLAYER_PID=""
SHELL_START=""
AWWW_PID=""
AWWW_START=""
NESTED_IPC=""
NESTED_OUTPUT=""

# Safe PATH front: prevent accidental portal/SDDM/live-shell helpers from
# touching the active session. Every invocation is logged and fails.
for blocked in systemctl loginctl busctl sddm sddm-helper sddm-greeter \
  xdg-desktop-portal xdg-desktop-portal-gtk xdg-desktop-portal-kde \
  xdg-desktop-portal-hyprland xdg-desktop-portal-wlr qs quickshell \
  pkill killall reboot poweroff shutdown; do
  cat >"$GUARD_BIN/$blocked" <<EOF
#!/bin/sh
printf '%s %s\\n' "$blocked" "\$*" >> "$GUARD_LOG"
echo "blocked by bwliss nested harness: $blocked" >&2
exit 126
EOF
  chmod 700 "$GUARD_BIN/$blocked"
done

# Servicedirs let the private bus activate helpers such as dconf-service
# (still under the private HOME, so writes stay isolated); without them
# gsettings writes silently fail to commit on this bus.
cat >"$DBUS_CFG" <<EOF
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-BUS Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>$PRIVATE_DBUS</listen>
  <servicedir>/usr/share/dbus-1/services</servicedir>
  <servicedir>/usr/local/share/dbus-1/services</servicedir>
  <policy context="default">
    <allow send_destination="*"/>
    <allow receive_sender="*"/>
    <allow own="*"/>
    <allow user="*"/>
  </policy>
</busconfig>
EOF

BASE_ENV=(
  "HOME=$HOME_DIR"
  "USER=$(id -un)"
  "LOGNAME=$(id -un)"
  "SHELL=/bin/sh"
  "PATH=$GUARD_BIN:/usr/local/bin:/usr/bin:/bin"
  "LANG=C.UTF-8"
  "TERM=dumb"
  "TMPDIR=$TMP_DIR"
  "XDG_RUNTIME_DIR=$RT"
  "XDG_CONFIG_HOME=$CONFIG_HOME"
  "XDG_CACHE_HOME=$CACHE_HOME"
  "XDG_STATE_HOME=$STATE_HOME"
  "XDG_DATA_HOME=$DATA_HOME"
  "XDG_CONFIG_DIRS=$SYSCONFIG_DIR"
  "XDG_DATA_DIRS=/usr/local/share:/usr/share"
  "XDG_CURRENT_DESKTOP=Kit"
  "XDG_SESSION_TYPE=wayland"
  "DBUS_SESSION_BUS_ADDRESS=$PRIVATE_DBUS"
  "BWLISS_GLINT_LIBRARY=$GLINT_LIBRARY"
)
CLIENT_ENV=("${BASE_ENV[@]}")
CLIENT_ENV+=("WAYLAND_DISPLAY=$NESTED_SOCKET" "KIT_INSTANCE_SIGNATURE=$NESTED_IPC")

# Parity font/wallpaper evidence: prove (host-side, private env only) that
# the seeded prefs family resolves to a seeded font file and the seeded
# wallpaper path points at the copied image. fc-match/fontconfig is the same
# discovery stack Qt uses on the reference side; the Rust shell's fontdb
# scans $HOME/.local/share/fonts and the fontconfig dirs, both of which are
# seeded above. No session tools are involved.
if [ "$PARITY_MODE" -eq 1 ]; then
  PARITY_INFO="$OUT/parity-fonts.txt"
  seeded_family=$(parity_prefs_font_family "$HOME_DIR/.config/quickshell/lucidprefs/prefs.json" 2>/dev/null || true)
  {
    echo "parity_fixture=$PARITY_FIXTURE"
    echo "font_family_manifest=$PARITY_FAMILY"
    echo "font_family_seeded_prefs=${seeded_family:-<unreadable>}"
    echo "parity_fonts=$PARITY_FONTS"
    echo "parity_wallpaper=$PARITY_WALLPAPER"
    echo "seeded-font-files:"
    find "$HOME_DIR/.local/share/fonts" "$DATA_HOME/fonts" -type f 2>/dev/null | sort | while IFS= read -r ff; do
      echo "$ff sha256=$(sha256sum -- "$ff" 2>/dev/null | cut -d' ' -f1)"
    done
    echo "fc-match:"
    FC_MATCH_BIN=$(command -v fc-match 2>/dev/null || true)
    if [ -n "$FC_MATCH_BIN" ] && [ -n "$PARITY_FAMILY" ]; then
      timeout 10 env -i "${BASE_ENV[@]}" "$FC_MATCH_BIN" "$PARITY_FAMILY" 2>&1 || true
      timeout 10 env -i "${BASE_ENV[@]}" "$FC_MATCH_BIN" -v "$PARITY_FAMILY" 2>&1 \
        | grep -E '^[[:space:]]*file:' || true
    else
      echo "unavailable (fc-match not found on host)"
    fi
  } >"$PARITY_INFO" 2>&1 || true
  if [ "$seeded_family" = "$PARITY_FAMILY" ]; then
    ok "parity seeded prefs fontFamily=$PARITY_FAMILY"
  else
    bad "parity seeded prefs fontFamily '${seeded_family:-}' != fixture family '$PARITY_FAMILY'"
  fi
  if [ -n "${FC_MATCH_BIN:-}" ]; then
    if grep -Eq "^[[:space:]]*file:[[:space:]]*\"?($HOME_DIR/.local/share/fonts|$DATA_HOME/fonts)/" "$PARITY_INFO"; then
      ok "parity font resolves to seeded font file via fc-match (see parity-fonts.txt)"
    else
      bad "parity font '$PARITY_FAMILY' did not resolve to a seeded font file via fc-match (see parity-fonts.txt)"
    fi
  elif [ "$PARITY_FONTS" -gt 0 ] && [ -n "$(find "$HOME_DIR/.local/share/fonts" -type f 2>/dev/null | head -n 1)" ]; then
    ok "parity fonts seeded under private HOME (fc-match unavailable on host; see parity-fonts.txt)"
  else
    bad "parity font evidence missing (no fc-match and no seeded font files)"
  fi
  if [ "$PARITY_WALLPAPER" != "none" ]; then
    if [ -s "$HOME_DIR/Pictures/Wallpapers/$PARITY_WALLPAPER" ]; then
      ok "parity wallpaper seeded: Pictures/Wallpapers/$PARITY_WALLPAPER"
    else
      bad "parity wallpaper missing from seeded home: $PARITY_WALLPAPER"
    fi
  fi
  info "parity fixture=$PARITY_FIXTURE family=$PARITY_FAMILY fonts=$PARITY_FONTS wallpaper=$PARITY_WALLPAPER kit_overrides=$PARITY_KIT_OVERRIDES evidence=$PARITY_INFO"
fi

proc_field() {
  # field index after comm: 1=state, 2=ppid, 3=pgrp, 4=session, 20=starttime
  local pid=$1 idx=$2 rest
  [ -r "/proc/$pid/stat" ] || return 1
  rest=$(sed -E 's/^[0-9]+ \(.*\) //' "/proc/$pid/stat" 2>/dev/null) || return 1
  printf '%s\n' "$rest" | awk -v n="$idx" '{print $n}'
}

proc_alive() {
  local pid=${1:-}
  [ -n "$pid" ] || return 1
  [ -d "/proc/$pid" ] || return 1
  local st
  st=$(proc_field "$pid" 1) || return 1
  [ -n "$st" ] && [ "$st" != "Z" ]
}

wait_for_socket() {
  local path=$1 deadline=$((SECONDS + START_TIMEOUT))
  while [ "$SECONDS" -le "$deadline" ]; do
    [ -S "$path" ] && return 0
    sleep 0.2
  done
  return 1
}

wait_for_proc_gone() {
  local pid=$1 tries=$2
  while [ "$tries" -gt 0 ]; do
    proc_alive "$pid" || return 0
    sleep 0.1
    tries=$((tries - 1))
  done
  ! proc_alive "$pid"
}

session_members() {
  # All live processes sharing a harness-created session, plus any live
  # descendants of the root (even if they changed session).
  local root=$1 root_start=${2:-0}
  python3 - "$root" "$root_start" <<'PY' 2>/dev/null
import os, sys
root = int(sys.argv[1])
root_start = int(sys.argv[2] or "0")
procs = {}
for entry in os.listdir('/proc'):
    if not entry.isdigit():
        continue
    pid = int(entry)
    try:
        data = open(f'/proc/{pid}/stat', 'rb').read().decode('utf-8', 'replace')
        tail = data[data.rfind(')') + 2:].split()
        state = tail[0]
        ppid = int(tail[1])
        sid = int(tail[3])
        start = int(tail[19])
    except Exception:
        continue
    if state == 'Z':
        continue
    procs[pid] = (ppid, sid, start)
members = {p for p, (_, sid, start) in procs.items()
           if sid == root and (root_start == 0 or start >= root_start)}
frontier = set(members)
frontier.add(root)
changed = True
while changed:
    changed = False
    for p, (ppid, _sid, start) in procs.items():
        if p in members:
            continue
        if ppid in frontier and (root_start == 0 or start >= root_start):
            members.add(p)
            frontier.add(p)
            changed = True
for p in sorted(members):
    print(p)
PY
}

stop_root() {
  local root=$1 root_start=$2 label=$3
  [ -n "$root" ] || return 0
  local members=()
  mapfile -t members < <(session_members "$root" "$root_start")
  if [ "${#members[@]}" -eq 0 ]; then
    return 0
  fi
  info "cleanup: stopping $label session pids: ${members[*]}"
  local pid
  for pid in "${members[@]}"; do
    kill -TERM "$pid" 2>/dev/null || true
  done
  local tries=0
  while [ "$tries" -lt 40 ]; do
    local alive=0
    for pid in "${members[@]}"; do
      proc_alive "$pid" && alive=1
    done
    [ "$alive" -eq 0 ] && break
    sleep 0.1
    tries=$((tries + 1))
  done
  mapfile -t members < <(session_members "$root" "$root_start")
  for pid in "${members[@]}"; do
    proc_alive "$pid" && kill -KILL "$pid" 2>/dev/null || true
  done
  sleep 0.2
  wait "$root" 2>/dev/null || true
}

CLEANED=0
cleanup() {
  [ "$CLEANED" -eq 1 ] && return 0
  CLEANED=1
  trap - EXIT INT TERM
  info "cleanup: stopping only harness child sessions"
  stop_root "$SHELL_PID" "${SHELL_START:-0}" "shell"
  stop_root "${AWWW_PID:-}" "${AWWW_START:-0}" "awww-daemon"
  stop_root "${PLAYER_PID:-}" "${PLAYER_START:-0}" "fixture-player"
  stop_root "${FILES_PID:-}" "${FILES_START:-0}" "files"
  stop_root "$KIT_PID" "${KIT_START:-0}" "nested-kitwm"
  stop_root "$DBUS_PID" "${DBUS_START:-0}" "private-dbus"
  rm -f "$RT/host-parent-wayland" 2>/dev/null || true
}

finish() {
  local code=${1:-0}
  info "results: pass=$pass fail=$fail artifacts=$OUT"
  echo "SUMMARY $OUT/summary.txt"
  exit "$code"
}


trap 'cleanup' EXIT
trap 'bad "interrupted"; cleanup; finish 130' INT TERM

# --------------------------------------------------------------------------
# Private session D-Bus
# --------------------------------------------------------------------------
info "artifacts=$OUT"
info "kitwm=$KITWM_BIN talkit=$TALKIT_BIN grim=$GRIM_BIN"
info "nested wayland socket=$NESTED_SOCKET runtime=$RT"
info "fixture config=$FIXTURE_CONFIG page=$PAGE window=$WINDOW_SIZE probe=$PROBE"

(cd "$HOME_DIR" && exec setsid env -i "${BASE_ENV[@]}" \
  dbus-daemon --config-file="$DBUS_CFG" --nofork --nopidfile) \
  >"$OUT/dbus.log" 2>&1 &
DBUS_PID=$!
DBUS_START=$(proc_field "$DBUS_PID" 20 || true)

if wait_for_socket "$RT/session-bus"; then
  ok "private session dbus socket ready"
else
  bad "private session dbus did not start"
  tail -20 "$OUT/dbus.log" >>"$LOG" 2>&1 || true
  cleanup; finish 1
fi

if proc_alive "$DBUS_PID"; then
  ok "private session dbus process alive pid=$DBUS_PID"
else
  bad "private session dbus process exited"
fi

if timeout 5 env -i "${BASE_ENV[@]}" dbus-send --session \
  --dest=org.freedesktop.DBus --type=method_call --print-reply \
  / org.freedesktop.DBus.ListNames >"$OUT/dbus-names.txt" 2>>"$OUT/dbus.log"; then
  if grep -q 'org.freedesktop.DBus' "$OUT/dbus-names.txt"; then
    ok "private dbus responds on isolated address"
  else
    bad "private dbus reply missing org.freedesktop.DBus"
  fi
  if grep -q 'org.freedesktop.portal' "$OUT/dbus-names.txt"; then
    bad "portal service unexpectedly present on private bus"
  else
    ok "no portal service on private bus"
  fi
else
  bad "private dbus-send failed"
fi

# --------------------------------------------------------------------------
# Nested KitWM with private runtime alias to parent Wayland
# --------------------------------------------------------------------------
ln -s -- "$HOST_WAYLAND" "$RT/host-parent-wayland"
info "parent Wayland reached only through private runtime alias host-parent-wayland"

(cd "$HOME_DIR" && exec setsid env -i "${BASE_ENV[@]}" \
  WAYLAND_DISPLAY=host-parent-wayland \
  KIT_NO_AUTOSTART=1 \
  WINIT_UNIX_BACKEND=wayland \
  "$KITWM_BIN" --socket "$NESTED_SOCKET" --window-size "$WINDOW_SIZE" \
  --config "$FIXTURE_CONFIG") >"$OUT/kitwm.log" 2>&1 &
KIT_PID=$!
KIT_START=$(proc_field "$KIT_PID" 20 || true)

if wait_for_socket "$NESTED_WAYLAND"; then
  ok "nested Wayland socket created in private runtime"
else
  bad "nested Wayland socket did not appear"
  tail -30 "$OUT/kitwm.log" >>"$LOG" 2>&1 || true
  cleanup; finish 1
fi

NESTED_IPC="$RT/kit-$KIT_PID.sock"
if wait_for_socket "$NESTED_IPC"; then
  ok "nested Kit IPC socket created in private runtime"
else
  bad "nested Kit IPC socket did not appear"
  tail -30 "$OUT/kitwm.log" >>"$LOG" 2>&1 || true
  cleanup; finish 1
fi

# Keep the parent-display alias available while KitWM initializes winit: the
# nested listeners are bound before init_winit connects to the parent. It is
# removed once the nested IPC loop answers and the nested output is ready,
# which is before any candidate client environment is used.
CLIENT_ENV=("${BASE_ENV[@]}" "WAYLAND_DISPLAY=$NESTED_SOCKET" "KIT_INSTANCE_SIGNATURE=$NESTED_IPC")

if [ -n "$NESTED_IPC" ] && [ "$NESTED_IPC" != "$LIVE_IPC" ] && [ "$NESTED_WAYLAND" != "$HOST_WAYLAND" ]; then
  ok "nested Wayland and nested Kit IPC are distinct private paths"
else
  bad "nested paths overlap parent session paths"
fi

if proc_alive "$KIT_PID"; then
  ok "nested kitwm process alive pid=$KIT_PID"
else
  bad "nested kitwm process died"
  tail -30 "$OUT/kitwm.log" >>"$LOG" 2>&1 || true
fi

# Wait for nested IPC readiness and nested Wayland client count baseline.
NESTED_READY=0
deadline=$((SECONDS + START_TIMEOUT))
while [ "$SECONDS" -le "$deadline" ]; do
  if proc_alive "$KIT_PID" && timeout 5 env -i "${CLIENT_ENV[@]}" \
    "$TALKIT_BIN" get version >"$OUT/nested-version.json" 2>>"$OUT/talkit.log"; then
    if grep -q '"version"' "$OUT/nested-version.json"; then
      NESTED_READY=1
      break
    fi
  fi
  proc_alive "$KIT_PID" || break
  sleep 0.25
done
if [ "$NESTED_READY" -eq 1 ]; then
  ok "nested Kit IPC answers with explicit nested KIT_INSTANCE_SIGNATURE"
else
  bad "nested Kit IPC did not become ready"
  tail -20 "$OUT/talkit.log" >>"$LOG" 2>&1 || true
fi

if timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" get all-monitors \
  >"$OUT/nested-monitors.json" 2>>"$OUT/talkit.log"; then
  NESTED_OUTPUT=$(python3 - "$OUT/nested-monitors.json" <<'PY' 2>/dev/null
import json, sys
try:
    data = json.load(open(sys.argv[1]))
    mons = data.get("monitors", data) if isinstance(data, dict) else data
    if mons:
        print(mons[0].get("name", ""))
except Exception:
    pass
PY
)
  MONITOR_VALID=0
  if python3 - "$OUT/nested-monitors.json" <<'PY'
import json, sys
data = json.load(open(sys.argv[1]))
mons = data.get("monitors", []) if isinstance(data, dict) else data
assert isinstance(mons, list) and len(mons) == 1
assert mons[0].get("width", 0) > 0 and mons[0].get("height", 0) > 0
PY
  then
    MONITOR_VALID=1
    ok "nested IPC reports exactly one monitor (output=${NESTED_OUTPUT:-unknown})"
  else
    bad "nested IPC monitor list is not a single valid nested output"
  fi
else
  MONITOR_VALID=0
  bad "nested talkit get all-monitors failed"
fi

if [ -n "$NESTED_OUTPUT" ]; then
  read -r NESTED_W NESTED_H < <(python3 - "$OUT/nested-monitors.json" <<'PY'
import json, sys
data = json.load(open(sys.argv[1]))
m = data["monitors"][0]
print(int(m.get("width", 1280)), int(m.get("height", 800)))
PY
  )
else
  NESTED_W=1280; NESTED_H=800
fi
[ -n "${NESTED_W:-}" ] && [ -n "${NESTED_H:-}" ] || { NESTED_W=1280; NESTED_H=800; }

# Wait for KitWM's init_winit to finish (renderer log or valid pinned output)
# before removing the parent-display alias.
init_deadline=$((SECONDS + START_TIMEOUT))
while [ "$SECONDS" -le "$init_deadline" ]; do
  if grep -Eq 'nested renderer:|falling back to GLES' "$OUT/kitwm.log" 2>/dev/null || [ "$MONITOR_VALID" -eq 1 ]; then
    break
  fi
  proc_alive "$KIT_PID" || break
  sleep 0.2
done
rm -f "$RT/host-parent-wayland"
if [ -L "$RT/host-parent-wayland" ] || [ -e "$RT/host-parent-wayland" ]; then
  bad "parent Wayland runtime alias was not removed"
else
  ok "parent Wayland alias held through compositor init then removed before clients"
fi

# Check kitwm's own visible environment: no live runtime/paths should appear.
if python3 - "$KIT_PID" "$HOME_DIR" "$RT" "$NESTED_IPC" "$NESTED_SOCKET" "$UID_NUM" "$SYS_USER_HOME" <<'PY'
import os, sys
pid, home, rt, ipc, sock, uid, sys_home = sys.argv[1:]
raw = open(f'/proc/{pid}/environ', 'rb').read().split(b'\0')
env = {}
for item in raw:
    if b'=' in item:
        k, v = item.split(b'=', 1)
        env[k.decode('utf-8', 'replace')] = v.decode('utf-8', 'replace')
errors = []
if env.get('HOME') != home:
    errors.append('HOME not private')
if env.get('XDG_RUNTIME_DIR') != rt:
    errors.append('XDG_RUNTIME_DIR not private')
for key, val in env.items():
    if f'/run/user/{uid}' in val:
        errors.append(f'live runtime path in {key}')
    if val.startswith(sys_home + '/.config') or val.startswith(sys_home + '/.cache') or val.startswith(sys_home + '/.local/state'):
        errors.append(f'live home state path in {key}')
if 'DBUS_SESSION_BUS_ADDRESS' in env and not env['DBUS_SESSION_BUS_ADDRESS'].startswith('unix:path=' + rt + '/'):
    errors.append('dbus address not private')
if errors:
    print('; '.join(errors), file=sys.stderr)
    sys.exit(1)
PY
then
  ok "nested kitwm environment uses private paths"
else
  bad "nested kitwm environment leaked live paths"
fi

# Nested kitwm rendering path: record evidence (hardware Vulkan expected).
if grep -q 'nested renderer: Vulkan' "$OUT/kitwm.log"; then
  ok "nested kitwm renderer: Vulkan"
else
  if grep -qi 'falling back to GLES' "$OUT/kitwm.log"; then
    bad "nested kitwm fell back to GLES"
  else
    info "nested kitwm renderer line not found in log (recording only)"
  fi
fi
if grep -Eqi 'llvmpipe|lavapipe|swiftshader' "$OUT/kitwm.log"; then
  bad "software Vulkan marker in nested kitwm log"
else
  ok "no software Vulkan marker in nested kitwm log"
fi

# Verify fixture config did not produce a config error card/overlay.
if grep -q 'configuration error shown' "$OUT/kitwm.log" || grep -qi 'rejected the configuration' "$OUT/kitwm.log"; then
  bad "fixture Kit config reported an error"
else
  ok "fixture Kit config loaded without reported error"
fi

# --------------------------------------------------------------------------
# Parity wallpaper display via awww-daemon (before any shell client).
# bwliss-shell only reads the wallpaper cache; painting the desktop
# background is the external awww-daemon's job (same as live Lucid). The
# parent-Wayland alias has already been removed above, so the daemon can
# only reach the nested socket. It is started through the seeded stub
# (transition none, so no fade straddles a capture) before the shell --
# and before the 00-before capture -- so shell layers map over it, and
# its pid is taken from the stub pidfile for session-scoped cleanup.
# --------------------------------------------------------------------------
if [ "$PARITY_MODE" -eq 1 ] && [ "$PARITY_WALLPAPER" != none ]; then
  AWWW_STUB="$HOME_DIR/.config/hypr/scripts/wallpaper/set-wallpaper.sh"
  WALLPAPER_IMG="$HOME_DIR/Pictures/Wallpapers/$PARITY_WALLPAPER"
  info "parity wallpaper: displaying seeded $PARITY_WALLPAPER via awww-daemon (stub, before shell)"
  if timeout 30 env -i "${CLIENT_ENV[@]}" \
      "BWLISS_AWWW_LOG=$OUT/awww.log" \
      "BWLISS_AWWW_PIDFILE=$HOME_DIR/.cache/awww-daemon.pid" \
      "$AWWW_STUB" "$WALLPAPER_IMG" >>"$OUT/awww.log" 2>&1; then
    if [ -s "$HOME_DIR/.cache/awww-daemon.pid" ]; then
      AWWW_PID=$(cat "$HOME_DIR/.cache/awww-daemon.pid" 2>/dev/null || true)
      case "$AWWW_PID" in ''|*[!0-9]*) AWWW_PID="" ;; esac
      if [ -n "$AWWW_PID" ]; then
        AWWW_START=$(proc_field "$AWWW_PID" 20 || true)
      fi
    fi
    if timeout 5 env -i "${CLIENT_ENV[@]}" "$AWWW_BIN" query \
        >"$OUT/awww-query.txt" 2>>"$OUT/awww.log" \
        && grep -q "$PARITY_WALLPAPER" "$OUT/awww-query.txt"; then
      ok "parity wallpaper displayed by awww-daemon on nested output (see awww.log, awww-query.txt)"
      # Let the daemon's first frame present before the 00-before capture:
      # an immediate screencopy can catch the compositor clear colour
      # before the background buffer commits (observed flaky). Pulse the
      # nested pointer (nested IPC only) to force a redraw, mirroring
      # grim_with_jiggle.
      sleep 1
      for i in 1 2 3; do
        x=20
        [ $((i % 2)) -eq 0 ] && x=21
        timeout 1 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "$x" "$((NESTED_H / 2))" \
          >>"$OUT/talkit-jiggle.log" 2>&1 || true
        sleep 0.2
      done
      sleep 1
    else
      bad "awww query did not confirm the parity wallpaper on the nested output"
    fi
  else
    bad "parity wallpaper stub failed (see awww.log, awww.log.daemon)"
    tail -20 "$OUT/awww.log" >>"$LOG" 2>&1 || true
  fi
  info "parity wallpaper daemon pid=${AWWW_PID:-unknown} image=$WALLPAPER_IMG"
fi

# --------------------------------------------------------------------------
# grim screenshot helper (talks only to nested Wayland socket)
# --------------------------------------------------------------------------
