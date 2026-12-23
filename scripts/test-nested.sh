#!/usr/bin/env bash
# Isolated nested KitWM smoke harness for Bwliss.
#
# Runs a private nested KitWM (unique Wayland + Kit IPC sockets, private
# HOME/XDG dirs/runtime/session bus, explicit fixture config) and, when the
# candidate binaries exist, boots target/debug/bwliss-shell + bwlissctl and
# captures grim screenshots before/open/close. Use --probe for the
# isolation-only smoke when candidate binaries are not built yet.
#
# Only processes started by this script are ever signalled. Live session
# sockets are never contacted or queried.
#
# --parity-fixture DIR (optional, explicit) seeds the private home from the
# same shared sanitized fixture test-reference.sh accepts (created by
# scripts/make-parity-fixture.sh): live Lucid prefs, user fonts (including
# Allo Variable), current wallpaper, shared kit styling, bwliss preferences,
# matugen/weather caches. Seeded files are distributed to both the HOME-based
# (.config/.cache/.local) and XDG_CONFIG_HOME/XDG_CACHE_HOME/XDG_DATA_HOME
# locations the Rust readers actually probe, because this harness splits
# HOME from the XDG dirs. In parity mode screenshots must match
# --window-size exactly and fc-match under the private HOME must resolve the
# prefs fontFamily to a seeded font file. The seeded wallpaper is also
# actually displayed: bwliss-shell never paints a static wallpaper itself
# (like Lucid, it leaves that to awww-daemon), so parity mode seeds a
# display-only set-wallpaper.sh stub and starts the pinned daemon against
# the nested socket before the shell (see the awww step below). Without
# the flag the built-in tests/fixtures/look seeding below is used unchanged.

set -uo pipefail
umask 077

REPO=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
# shellcheck disable=SC1091
source "$REPO/scripts/parity-fixture-common.sh"
FIXTURE_CONFIG="$REPO/tests/fixtures/kit/config.py"

SHELL_BIN=${BWLISS_SHELL:-$REPO/target/debug/bwliss-shell}
if [ ! -f "$SHELL_BIN" ] && [ -f "$REPO/../target/debug/bwliss-shell" ]; then
    SHELL_BIN="$REPO/../target/debug/bwliss-shell"
fi
CTL_BIN=${BWLISS_CTL:-$REPO/target/debug/bwlissctl}
if [ ! -f "$CTL_BIN" ] && [ -f "$REPO/../target/debug/bwlissctl" ]; then
    CTL_BIN="$REPO/../target/debug/bwlissctl"
fi
FILES_BIN=${BWLISS_FILES:-$REPO/target/debug/bwliss-files}
if [ ! -f "$FILES_BIN" ] && [ -f "$REPO/../target/debug/bwliss-files" ]; then
    FILES_BIN="$REPO/../target/debug/bwliss-files"
fi
KITWM_BIN=${KITWM:-/usr/local/bin/kitwm}
TALKIT_BIN=${TALKIT:-/usr/local/bin/talkit}
AWWW_BIN=${BWLISS_AWWW:-/usr/bin/awww}
AWWW_DAEMON_BIN=${BWLISS_AWWW_DAEMON:-/usr/bin/awww-daemon}
GRIM_BIN=$(command -v grim 2>/dev/null || true)
PAGE=${BWLISS_SETTINGS_PAGE:-bar}
WINDOW_SIZE=${BWLISS_WINDOW_SIZE:-1280x800}
HAVE_WIDGETS_FIXTURE=0
GLINT_LIBRARY=${BWLISS_GLINT_LIBRARY:-$REPO/../target/debug/libglint.so}
if [ ! -f "$GLINT_LIBRARY" ] && [ -f "$REPO/../libglint/target/debug/libglint.so" ]; then
    GLINT_LIBRARY="$REPO/../libglint/target/debug/libglint.so"
fi
PROBE=0
FONT_DROPDOWN=0
PARITY_FIXTURE=""
PARITY_MODE=0
PARITY_FAMILY=""
PARITY_FONTS=0
PARITY_WALLPAPER=none
PARITY_KIT_OVERRIDES=no
PROFILE_SECONDS=0
START_TIMEOUT=60
OUT=""
SHELL_ARGS=()

# shellcheck source=/dev/null
source "$REPO/scripts/lib/test-nested-args.sh"
# shellcheck source=/dev/null
source "$REPO/scripts/lib/test-nested-helpers.sh"
# shellcheck source=/dev/null
source "$REPO/scripts/lib/test-nested-capture.sh"
# shellcheck source=/dev/null
source "$REPO/scripts/lib/test-nested-profile.sh"
# shellcheck source=/dev/null
source "$REPO/scripts/lib/test-nested-checks.sh"
# shellcheck source=/dev/null
source "$REPO/scripts/lib/test-nested-surface.sh"
# shellcheck source=/dev/null
source "$REPO/scripts/lib/test-nested-launcher.sh"
# shellcheck source=/dev/null
source "$REPO/scripts/lib/test-nested-final.sh"
