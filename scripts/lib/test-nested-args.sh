#!/usr/bin/env bash
# sourced by scripts/test-nested.sh — usage text and command-line parsing

usage() {
  cat <<'EOF'
usage: scripts/test-nested.sh [options]

  --probe               isolation-only nested smoke (works without candidates)
  --font-dropdown       also drive the Environment font dropdowns with real
                        pointer/keyboard input (open, filter, wheel, choose,
                        persistence on disk, document-font gsettings)
  --page <page>         Configure System page for bwlissctl (default: bar)
  --window-size <WxH>   nested KitWM window size (default: 1280x800)
  --shell <path>        bwliss-shell binary (default: target/debug/bwliss-shell)
  --ctl <path>          bwlissctl binary (default: target/debug/bwlissctl)
  --kitwm <path>        kitwm binary (default: /usr/local/bin/kitwm)
  --talkit <path>       talkit binary (default: /usr/local/bin/talkit)
  --awww <path>         awww CLI binary (default: /usr/bin/awww). Required
                        only in parity mode with a wallpaper: bwliss-shell
                        never paints a static wallpaper itself, so the
                        harness starts an awww-daemon (via the seeded
                        fixture set-wallpaper.sh stub) for the capture.
  --awww-daemon <path>  awww-daemon binary (default: /usr/bin/awww-daemon;
                        same parity-only requirement)
  --shell-arg <arg>     extra argument for bwliss-shell (repeatable)
  --parity-fixture <dir>
                        shared sanitized fixture from
                        scripts/make-parity-fixture.sh (same dir accepted by
                        test-reference.sh): live Lucid prefs, user fonts
                        incl. Allo Variable, wallpaper, shared kit styling.
                        Screenshots must match --window-size exactly and the
                        prefs font must resolve to a seeded font file.
                        Note: screencopy buffers follow host winit geometry,
                        so on this host request the native 1920x1080 for
                        the parity dimension assertion.
  --out <dir>           artifact directory (must be under /tmp/opencode)
  --start-timeout <s>   startup timeout seconds (default: 60)
  --profile-seconds <n> idle-resource profile of the running shell for n seconds
                        after the shell-running baseline (0=off, max 120)
  -h, --help            show this help

Artifacts (logs + screenshots) are always written to a new unique
/tmp/opencode/bwliss-nested-* directory. Exit codes: 0 pass, 1 check failed,
2 setup/precondition failed or candidate binary missing without --probe.
EOF
}

while [ $# -gt 0 ]; do
  case "$1" in
    --probe) PROBE=1; shift ;;
    --font-dropdown) FONT_DROPDOWN=1; shift ;;
    --page) [ $# -ge 2 ] || { echo "missing value for --page" >&2; exit 2; }; PAGE=$2; shift 2 ;;
    --window-size) [ $# -ge 2 ] || { echo "missing value for --window-size" >&2; exit 2; }; WINDOW_SIZE=$2; shift 2 ;;
    --shell) [ $# -ge 2 ] || { echo "missing value for --shell" >&2; exit 2; }; SHELL_BIN=$2; shift 2 ;;
    --ctl) [ $# -ge 2 ] || { echo "missing value for --ctl" >&2; exit 2; }; CTL_BIN=$2; shift 2 ;;
    --kitwm) [ $# -ge 2 ] || { echo "missing value for --kitwm" >&2; exit 2; }; KITWM_BIN=$2; shift 2 ;;
    --talkit) [ $# -ge 2 ] || { echo "missing value for --talkit" >&2; exit 2; }; TALKIT_BIN=$2; shift 2 ;;
    --awww) [ $# -ge 2 ] || { echo "missing value for --awww" >&2; exit 2; }; AWWW_BIN=$2; shift 2 ;;
    --awww-daemon) [ $# -ge 2 ] || { echo "missing value for --awww-daemon" >&2; exit 2; }; AWWW_DAEMON_BIN=$2; shift 2 ;;
    --shell-arg) [ $# -ge 2 ] || { echo "missing value for --shell-arg" >&2; exit 2; }; SHELL_ARGS+=("$2"); shift 2 ;;
    --parity-fixture) [ $# -ge 2 ] || { echo "missing value for --parity-fixture" >&2; exit 2; }; PARITY_FIXTURE=$2; shift 2 ;;
    --out) [ $# -ge 2 ] || { echo "missing value for --out" >&2; exit 2; }; OUT=$2; shift 2 ;;
    --start-timeout) [ $# -ge 2 ] || { echo "missing value for --start-timeout" >&2; exit 2; }; START_TIMEOUT=$2; shift 2 ;;
    --profile-seconds) [ $# -ge 2 ] || { echo "missing value for --profile-seconds" >&2; exit 2; }; PROFILE_SECONDS=$2; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "unknown argument: $1" >&2; usage >&2; exit 2 ;;
  esac
done

case "$WINDOW_SIZE" in
  [1-9][0-9]*x[1-9][0-9]*) ;;
  *) echo "invalid --window-size: $WINDOW_SIZE (want WIDTHxHEIGHT)" >&2; exit 2 ;;
esac
case "$START_TIMEOUT" in
  ''|*[!0-9]*) echo "invalid --start-timeout: $START_TIMEOUT" >&2; exit 2 ;;
esac
case "$PROFILE_SECONDS" in
  ''|*[!0-9]*) echo "invalid --profile-seconds: $PROFILE_SECONDS (want integer 0..120)" >&2; exit 2 ;;
esac
[ "${#PROFILE_SECONDS}" -le 3 ] || { echo "invalid --profile-seconds: $PROFILE_SECONDS (max 120)" >&2; exit 2; }
[ "$PROFILE_SECONDS" -le 120 ] || { echo "invalid --profile-seconds: $PROFILE_SECONDS (max 120)" >&2; exit 2; }
[ -n "$PAGE" ] || { echo "--page must not be empty" >&2; exit 2; }

UID_NUM=$(id -u)
SYS_USER_HOME=$(getent passwd "$UID_NUM" 2>/dev/null | cut -d: -f6)
[ -n "$SYS_USER_HOME" ] || SYS_USER_HOME="$HOME"

# Capture parent session identity only for comparisons; never print or pass
# these values into any child process.
LIVE_WAYLAND=${WAYLAND_DISPLAY:-}
LIVE_RUNTIME=${XDG_RUNTIME_DIR:-/run/user/$UID_NUM}
LIVE_IPC=${KIT_INSTANCE_SIGNATURE:-}

if [ -z "$LIVE_WAYLAND" ]; then
  echo "precondition: WAYLAND_DISPLAY is not set; run from the parent session" >&2
  exit 2
fi
case "$LIVE_WAYLAND" in
  /*) HOST_WAYLAND=$LIVE_WAYLAND ;;
  */*) echo "precondition: relative WAYLAND_DISPLAY with a slash is unsafe: $LIVE_WAYLAND" >&2; exit 2 ;;
  *) HOST_WAYLAND="$LIVE_RUNTIME/$LIVE_WAYLAND" ;;
esac
[ -S "$HOST_WAYLAND" ] || { echo "precondition: parent Wayland socket not found" >&2; exit 2; }
case "$HOST_WAYLAND" in
  /*) ;;
  *) echo "precondition: parent Wayland socket path is not absolute" >&2; exit 2 ;;
esac

[ -x "$KITWM_BIN" ] || { echo "kitwm not executable: $KITWM_BIN" >&2; exit 2; }
[ -x "$TALKIT_BIN" ] || { echo "talkit not executable: $TALKIT_BIN" >&2; exit 2; }
[ -n "$GRIM_BIN" ] && [ -x "$GRIM_BIN" ] || { echo "grim not found" >&2; exit 2; }
[ -f "$FIXTURE_CONFIG" ] || { echo "fixture config missing: $FIXTURE_CONFIG" >&2; exit 2; }

# Optional shared parity fixture: validate before creating any artifact dir.
# The fixture's own kit/config.py becomes the nested compositor config in
# parity mode, so it is required (creator --no-kit fixtures are rejected here
# because the two sides would otherwise run different compositor bases).
if [ -n "$PARITY_FIXTURE" ]; then
  [ -d "$PARITY_FIXTURE" ] || { echo "parity fixture is not a directory: $PARITY_FIXTURE" >&2; exit 2; }
  PARITY_FIXTURE=$(realpath -e -- "$PARITY_FIXTURE")
  if ! PARITY_VALIDATE_OUT=$(parity_validate_fixture "$PARITY_FIXTURE"); then
    echo "invalid --parity-fixture: $PARITY_FIXTURE (create one with scripts/make-parity-fixture.sh)" >&2
    exit 2
  fi
  PARITY_FAMILY=$(printf '%s\n' "$PARITY_VALIDATE_OUT" | sed -n 's/^font_family=//p' | head -n 1)
  PARITY_FONTS=$(printf '%s\n' "$PARITY_VALIDATE_OUT" | sed -n 's/^fonts=//p' | head -n 1)
  PARITY_WALLPAPER=$(printf '%s\n' "$PARITY_VALIDATE_OUT" | sed -n 's/^wallpaper_name=//p' | head -n 1)
  PARITY_KIT_OVERRIDES=$(printf '%s\n' "$PARITY_VALIDATE_OUT" | sed -n 's/^kit_overrides=//p' | head -n 1)
  case "$PARITY_FONTS" in ''|*[!0-9]*) PARITY_FONTS=0 ;; esac
  [ -n "$PARITY_WALLPAPER" ] || PARITY_WALLPAPER=none
  [ -f "$PARITY_FIXTURE/kit/config.py" ] || {
    echo "parity fixture lacks kit/config.py (recreate without --no-kit): $PARITY_FIXTURE" >&2
    exit 2
  }
  # Wallpaper display needs awww here too: the shell only *reads* the
  # wallpaper cache (for its label/theme), display is the external
  # daemon's job, and a fresh nested session has none running.
  if [ "$PARITY_WALLPAPER" != none ]; then
    case "$AWWW_BIN" in /*) ;; *) echo "--awww must be an absolute path: $AWWW_BIN" >&2; exit 2 ;; esac
    case "$AWWW_DAEMON_BIN" in /*) ;; *) echo "--awww-daemon must be an absolute path: $AWWW_DAEMON_BIN" >&2; exit 2 ;; esac
    [ -x "$AWWW_BIN" ] || { echo "awww not executable: $AWWW_BIN (required to display the parity wallpaper)" >&2; exit 2; }
    [ -x "$AWWW_DAEMON_BIN" ] || { echo "awww-daemon not executable: $AWWW_DAEMON_BIN (required to display the parity wallpaper)" >&2; exit 2; }
  fi
  PARITY_MODE=1
fi

# Assess installed kitwm support explicitly so a stale binary fails early.
KITWM_HELP=$("$KITWM_BIN" --help 2>&1 || true)
for opt in --config --socket --window-size; do
  case "$KITWM_HELP" in
    *"$opt"*) ;;
    *) echo "kitwm at $KITWM_BIN does not advertise $opt" >&2; exit 2 ;;
  esac
done

if [ -z "$OUT" ]; then
  OUT="/tmp/opencode/bwliss-nested-$(date +%Y%m%d-%H%M%S)-$$"
fi
if [ "$PROBE" -eq 0 ]; then
  case "$GLINT_LIBRARY" in
    /*) ;;
    *) echo "shared Glint library must be an absolute path: $GLINT_LIBRARY" >&2; exit 2 ;;
  esac
  [ -f "$GLINT_LIBRARY" ] || {
    echo "shared Glint library is missing: $GLINT_LIBRARY (build kit glint or set BWLISS_GLINT_LIBRARY)" >&2
    exit 2
  }
  GLINT_LIBRARY=$(realpath -e -- "$GLINT_LIBRARY")
fi
REAL_OPENCODE=$(realpath -e /tmp/opencode 2>/dev/null) || {
  echo "precondition: /tmp/opencode does not resolve" >&2; exit 2;
}
[ -d "$REAL_OPENCODE" ] || { echo "precondition: /tmp/opencode is not a directory" >&2; exit 2; }
OUT_LEAF=$(basename -- "$OUT")
OUT_PARENT=$(dirname -- "$OUT")
case "$OUT_LEAF" in
  ''|.|..|*/*) echo "--out must name a fresh leaf directory under /tmp/opencode" >&2; exit 2 ;;
esac
OUT_PARENT_REAL=$(realpath -e -- "$OUT_PARENT" 2>/dev/null) || {
  echo "--out parent does not exist or is not resolvable: $OUT_PARENT" >&2; exit 2;
}
case "$OUT_PARENT_REAL/" in
  "$REAL_OPENCODE"/*) ;;
  *) echo "--out resolves outside real /tmp/opencode: $OUT" >&2; exit 2 ;;
esac
OUT="$OUT_PARENT_REAL/$OUT_LEAF"
if [ -e "$OUT" ] || [ -L "$OUT" ]; then
  echo "artifact directory already exists: $OUT" >&2
  exit 2
fi
# Fresh leaf created with plain mkdir (not mkdir -p): no overwrite/race.
if ! mkdir -m 700 -- "$OUT"; then
  echo "cannot create artifact directory: $OUT" >&2
  exit 2
fi
OUT=$(realpath -e -- "$OUT")
case "$OUT/" in
  "$REAL_OPENCODE"/*) ;;
  *) echo "--out resolved outside real /tmp/opencode after create" >&2; exit 2 ;;
esac

if [ "$PROBE" -eq 0 ]; then
  missing=""
  [ -x "$SHELL_BIN" ] || missing="$missing $SHELL_BIN"
  [ -x "$CTL_BIN" ] || missing="$missing $CTL_BIN"
  if [ -n "$missing" ]; then
    echo "candidate binary missing:$missing" >&2
    echo "run with --probe for the isolation-only nested smoke" >&2
    exit 2
  fi
fi

mkdir -- "$OUT/screens" "$OUT/run" "$OUT/surfaces"
chmod 700 "$OUT/screens" "$OUT/run" "$OUT/surfaces"
LOG="$OUT/summary.txt"
: >"$LOG"

pass=0
fail=0
