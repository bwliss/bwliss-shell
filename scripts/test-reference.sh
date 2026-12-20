#!/bin/bash
# test-reference.sh — sandboxed frozen-QML baseline harness for Bwliss.
#
# Runs the frozen Lucid QML snapshot against a private nested kitwm inside a
# bubblewrap sandbox and captures the three permitted baseline interactions:
# readiness, screenshots of the shell bar and Configure System, and the
# Quickshell IPC inventory. No privileged surfaces (lock, power, polkit, idle,
# startup, etc.) are invoked.
#
# Isolation contract:
#   * --input-root is required and mounted read-only at
#     /tmp/bwliss-input/quickshell (inside the private /tmp tmpfs).
#     Nothing under the live ~/.config is copied or read by this script.
#   * Host filesystem is read-only (--ro-bind / /). /home is replaced with a
#     tmpfs (live home hidden) and only the fixture home is bound at
#     /home/bwliss. /root, /run, /tmp and /var/tmp are private; the daily
#     runtime, system bus, SDDM and X11 sockets are therefore absent.
#   * Only the host Wayland socket file is bound (at a private path), and only
#     the needed hardware graphics nodes (/dev/dri/card*, /dev/dri/renderD*,
#     /dev/nvidia*, /dev/nvidia-caps/*, /dev/kfd) are exposed under a fresh
#     minimal /dev. The host /dev/rfkill, input, video, audio and TTY nodes
#     are not exposed.
#   * Private user, PID, network, IPC, UTS and cgroup namespaces, no
#     capabilities, no nested user namespaces, new session, die-with-parent.
#     A private D-Bus session daemon lives in the fixture runtime dir;
#     DBUS_SYSTEM_BUS_ADDRESS is unset.
#   * Only KIT_INSTANCE_SIGNATURE is set for the shell; MANGO_INSTANCE_SIGNATURE
#     is cleared so Mango.qml never enters its ambiguous-backend probe and
#     cannot discover any daily socket.
#   * PATH starts with logging stubs for systemctl, loginctl, timedatectl,
#     rfkill, pkill, pgrep, pkexec, sudo, sddm, uwsm, shutdown/reboot/poweroff/
#     halt, killall, notify-send, xdg-open, gsr-ui and hypridle. The mount and
#     PID barriers are the real protection; the stubs are defence in depth.
#   * launch-shell.sh is intentionally not run (it schedules a delayed SDDM
#     sync). The Kit OpenGL policy is applied directly: QSG_RHI_BACKEND=opengl,
#     LUCID_RHI_BACKEND=opengl, and __EGL_VENDOR_LIBRARY_FILENAMES /
#     VK_ICD_FILENAMES unset (NVIDIA/Qt OpenGL).
#   * Fixture $HOME/.config/kit/config.py is a fresh minimal fixture with no
#     host paths. KitConfig.qml is expected to append its lucid_overrides.py
#     snippet and write lucid_overrides.py under the fixture home on boot.
#     With --parity-fixture the seeded kit/config.py + lucid_overrides.py
#     come from the shared fixture instead (same files test-nested.sh uses).
#   * --parity-fixture DIR (optional, explicit) seeds this fixture home from
#     a shared sanitized live-Lucid snapshot created by
#     scripts/make-parity-fixture.sh: lucidprefs/prefs.json (+titlebar.json),
#     lucidbar/blur.json, luciddocks wallpaper/pinned, lucidwidgets, bwliss
#     preferences/widgets, cache current_*/matugen/weather, user fonts
#     (including Allo Variable) under .local/share/fonts, the current
#     wallpaper under Pictures/Wallpapers, and the shared kit config. The
#     @HOME@ token in stored text is rewritten to the in-sandbox home
#     (/home/bwliss); the fixture directory itself is never written. Without
#     the flag, behaviour is unchanged (no prefs seeded, bundled fonts only).
#     In parity mode screenshots must match --window-size exactly and the
#     configured font must resolve (fc-match inside the sandbox) to a seeded
#     font file; both facts and the PNG dimensions are recorded in
#     summary.txt / manifest.txt. Parity fixtures must contain
#     kit/config.py (creator --no-kit fixtures are rejected, exactly as in
#     test-nested.sh, so both sides run the same compositor base). The
#     seeded wallpaper is also actually displayed: neither shell paints a
#     static wallpaper itself (Lucid delegates to awww-daemon via
#     set-wallpaper.sh), so parity mode seeds a display-only
#     set-wallpaper.sh stub and the driver runs it against the nested
#     socket before Quickshell starts (see driver step 3a).
#   * --page PAGE (optional) opens Configure System on that page via the
#     named zero-argument settings IPC function of the same name (e.g.
#     --page bar calls `settings bar`) instead of the default toggle page,
#     so a reference configure.png can be compared page-for-page with a
#     test-nested.sh capture at the same --page (nested default: bar).
#     (`settings show <page>` is not used: qs's CLI parses the trailing
#     argument as its own show subcommand and rejects it.)
#   * All binaries passed into the sandbox are validated as absolute pinned
#     paths. Tools under hidden roots are rebound read-only into
#     /tmp/bwliss-tools; PATH also carries absolute wrappers for python3,
#     talkit, qs/quickshell and grim so QML-spawned helpers stay pinned.
#   * Host focus / host Kit IPC is OFF by default. --host-focus explicitly
#     opts in to raising the nested winit window on the host compositor;
#     without it the harness never queries or calls the host Kit instance.
#   * Readiness and every wait use wall-clock deadlines plus short per-call
#     timeouts, so a wedged IPC server yields a specific driver error well
#     before the outer timeout guard.
#
# Outputs (in --out, default /tmp/opencode/bwliss-reference-<utc>-<pid>):
#   bar.png, configure.png, ipc-show.txt, ipc-show.normalized.txt,
#   ipc-inventory.normalized.txt, ipc-diff.txt, driver-status.txt,
#   summary.txt, manifest.txt, fixture-before.txt, fixture-after.txt,
#   logs/{driver,kitwm,quickshell,dbus,talkit,grim,stubs,host-focus,...}.log
#
# Exit status: 0 on a clean capture with matching IPC inventory, 2 on usage or
# unsafe input validation failure, 1 on runtime/capture/comparison failure.
set -euo pipefail

REPO_ROOT=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
# shellcheck disable=SC1091
source "$REPO_ROOT/scripts/parity-fixture-common.sh"
BWRAP_BIN=/usr/bin/bwrap
TIMEOUT_BIN=/usr/bin/timeout

INPUT_ROOT=""
IPC_INVENTORY=""
OUT_DIR=""
WINDOW_SIZE="1280x800"
TIMEOUT=90
KIT_BIN=/usr/local/bin/kitwm
TALKIT_BIN=/usr/local/bin/talkit
QS_BIN=/usr/bin/quickshell
GRIM_BIN=/usr/bin/grim
DBUS_BIN=/usr/bin/dbus-daemon
PYTHON_BIN=/usr/bin/python3
AWWW_BIN=/usr/bin/awww
AWWW_DAEMON_BIN=/usr/bin/awww-daemon
AWWW_SB=""
AWWW_DAEMON_SB=""
KITWM_PYTHON=""
HOST_WAYLAND=""
HOST_FOCUS=0
DRY_RUN=0
PARITY_FIXTURE=""
SETTINGS_PAGE=""
PARITY_FAMILY=""
PARITY_FONTS=0
PARITY_WALLPAPER=none
PARITY_KIT_OVERRIDES=no
PARITY_EXPECTED_DIMS=""

usage() {
    cat <<'EOF'
Usage: scripts/test-reference.sh --input-root DIR [options]

Required:
  --input-root DIR       Frozen QML input: either the quickshell directory
                         containing shell.qml, or its parent reference root
                         (containing quickshell/ and qs-ipc.txt).

Options:
  --ipc-inventory FILE   Frozen IPC inventory (default: qs-ipc.txt beside the
                         QML root's parent, e.g. .../reference/qs-ipc.txt).
  --out DIR              Fresh empty output directory. Default:
                         /tmp/opencode/bwliss-reference-<utc>-<pid>
  --window-size WxH      Nested kitwm window size (default 1280x800).
  --page PAGE            Configure System page for the configure.png capture:
                         calls the named zero-argument settings IPC function
                         of that name (default: toggle page). Must exist in
                         the IPC inventory (e.g. bar, general, glass, dock,
                         notifications, environment). Use the same page as
                         test-nested.sh --page (its default is bar) for
                         comparable captures.
  --timeout SECONDS      Readiness timeout (default 90).
  --kit PATH             Absolute pinned kitwm binary (default /usr/local/bin/kitwm).
  --talkit PATH          Absolute pinned talkit binary (default /usr/local/bin/talkit).
  --quickshell PATH      Absolute pinned quickshell/qs binary (default /usr/bin/quickshell).
  --grim PATH            Absolute pinned grim binary (default /usr/bin/grim).
  --dbus-daemon PATH     Absolute pinned dbus-daemon (default /usr/bin/dbus-daemon).
  --awww PATH            Absolute pinned awww CLI (default /usr/bin/awww).
                         Required only in parity mode with a wallpaper: the
                         frozen QML never paints a static wallpaper itself,
                         it leaves display to an external awww-daemon, so the
                         driver starts that daemon (via the seeded fixture
                         set-wallpaper.sh stub) against the nested socket.
  --awww-daemon PATH     Absolute pinned awww-daemon (default
                         /usr/bin/awww-daemon; same parity-only requirement).
  --python PATH          Absolute pinned python3 (default /usr/bin/python3).
  --kitwm-python DIR     Read-only kitwm python module dir for kittool.py.
                         Default: sibling kit/python if present (auto-detected).
  --parity-fixture DIR   Shared sanitized fixture from
                         scripts/make-parity-fixture.sh (live Lucid prefs,
                         user fonts incl. Allo Variable, wallpaper, kit
                         styling). Seeds the fixture home; screenshots must
                         match --window-size and the prefs font must resolve
                         to a seeded font file. Default: no fixture (legacy
                         empty-prefs behaviour). Note: screencopy buffers
                         follow host winit geometry, so on this host request
                         the native 1920x1080 for the dimension assertion.
  --host-wayland PATH    Host Wayland socket (default: $XDG_RUNTIME_DIR/$WAYLAND_DISPLAY).
  --host-focus           Opt-in: ask the host Kit instance to focus the nested
                         winit window (uses host Kit IPC; default is off).
  --no-host-focus        Keep host focus and host Kit IPC off (default).
  --dry-run              Validate inputs/tools and print the planned isolation, then exit.
  -h, --help             Show this help.

The harness never invokes launch-shell.sh. It never reads the live
~/.config state directly; --parity-fixture seeds it only from the explicit
sanitized fixture directory produced by scripts/make-parity-fixture.sh.
EOF
}

die() { printf 'test-reference: %s\n' "$*" >&2; exit 2; }
log() { printf '[test-reference] %s\n' "$*" >&2; }

while [ "$#" -gt 0 ]; do
    case "$1" in
        --input-root) [ "$#" -ge 2 ] || die "--input-root needs a value"; INPUT_ROOT=$2; shift 2 ;;
        --ipc-inventory) [ "$#" -ge 2 ] || die "--ipc-inventory needs a value"; IPC_INVENTORY=$2; shift 2 ;;
        --out) [ "$#" -ge 2 ] || die "--out needs a value"; OUT_DIR=$2; shift 2 ;;
        --window-size) [ "$#" -ge 2 ] || die "--window-size needs a value"; WINDOW_SIZE=$2; shift 2 ;;
        --timeout) [ "$#" -ge 2 ] || die "--timeout needs a value"; TIMEOUT=$2; shift 2 ;;
        --kit) [ "$#" -ge 2 ] || die "--kit needs a value"; KIT_BIN=$2; shift 2 ;;
        --talkit) [ "$#" -ge 2 ] || die "--talkit needs a value"; TALKIT_BIN=$2; shift 2 ;;
        --quickshell) [ "$#" -ge 2 ] || die "--quickshell needs a value"; QS_BIN=$2; shift 2 ;;
        --grim) [ "$#" -ge 2 ] || die "--grim needs a value"; GRIM_BIN=$2; shift 2 ;;
        --dbus-daemon) [ "$#" -ge 2 ] || die "--dbus-daemon needs a value"; DBUS_BIN=$2; shift 2 ;;
        --awww) [ "$#" -ge 2 ] || die "--awww needs a value"; AWWW_BIN=$2; shift 2 ;;
        --awww-daemon) [ "$#" -ge 2 ] || die "--awww-daemon needs a value"; AWWW_DAEMON_BIN=$2; shift 2 ;;
        --python) [ "$#" -ge 2 ] || die "--python needs a value"; PYTHON_BIN=$2; shift 2 ;;
        --kitwm-python) [ "$#" -ge 2 ] || die "--kitwm-python needs a value"; KITWM_PYTHON=$2; shift 2 ;;
        --host-wayland) [ "$#" -ge 2 ] || die "--host-wayland needs a value"; HOST_WAYLAND=$2; shift 2 ;;
        --parity-fixture) [ "$#" -ge 2 ] || die "--parity-fixture needs a value"; PARITY_FIXTURE=$2; shift 2 ;;
        --page) [ "$#" -ge 2 ] || die "--page needs a value"; SETTINGS_PAGE=$2; shift 2 ;;
        --host-focus) HOST_FOCUS=1; shift ;;
        --no-host-focus) HOST_FOCUS=0; shift ;;
        --dry-run) DRY_RUN=1; shift ;;
        -h|--help) usage; exit 0 ;;
        *) die "unknown argument: $1 (try --help)" ;;
    esac
done

[ -n "$INPUT_ROOT" ] || die "--input-root is required"
case "$SETTINGS_PAGE" in
    ''|*[!A-Za-z0-9_-]*) [ -z "$SETTINGS_PAGE" ] || die "--page must be a page name (letters, digits, _ or -): $SETTINGS_PAGE" ;;
esac
[[ $WINDOW_SIZE =~ ^[1-9][0-9]*x[1-9][0-9]*$ ]] || die "--window-size must be WxH (e.g. 1280x800)"
[[ $TIMEOUT =~ ^[1-9][0-9]*$ ]] || die "--timeout must be a positive integer"

require_abs_exec() {
    local label=$1 path=$2
    case "$path" in
        /*) ;;
        *) die "$label must be an absolute pinned path: $path" ;;
    esac
    [ -x "$path" ] || die "$label is not executable: $path"
}

[ -x "$BWRAP_BIN" ] || die "bubblewrap not found at $BWRAP_BIN"
[ -x "$TIMEOUT_BIN" ] || die "timeout not found at $TIMEOUT_BIN"
require_abs_exec "--kit" "$KIT_BIN"
require_abs_exec "--talkit" "$TALKIT_BIN"
require_abs_exec "--quickshell" "$QS_BIN"
require_abs_exec "--grim" "$GRIM_BIN"
require_abs_exec "--dbus-daemon" "$DBUS_BIN"
require_abs_exec "--python" "$PYTHON_BIN"

# Resolve input root without ever consulting live config.
[ -d "$INPUT_ROOT" ] || die "input root is not a directory: $INPUT_ROOT"
INPUT_ROOT=$(realpath -e -- "$INPUT_ROOT")
if [ -f "$INPUT_ROOT/shell.qml" ]; then
    QML_ROOT=$INPUT_ROOT
    REF_ROOT=$(dirname -- "$INPUT_ROOT")
elif [ -f "$INPUT_ROOT/quickshell/shell.qml" ]; then
    QML_ROOT=$INPUT_ROOT/quickshell
    REF_ROOT=$INPUT_ROOT
else
    die "input root must contain shell.qml or quickshell/shell.qml: $INPUT_ROOT"
fi
QML_ROOT=$(realpath -e -- "$QML_ROOT")

if [ -z "$IPC_INVENTORY" ]; then
    if [ -f "$REF_ROOT/qs-ipc.txt" ]; then
        IPC_INVENTORY=$REF_ROOT/qs-ipc.txt
    else
        die "no qs-ipc.txt beside input root ($REF_ROOT/qs-ipc.txt); pass --ipc-inventory"
    fi
fi
[ -f "$IPC_INVENTORY" ] || die "IPC inventory not found: $IPC_INVENTORY"
IPC_INVENTORY=$(realpath -e -- "$IPC_INVENTORY")

if [ -z "$KITWM_PYTHON" ]; then
    if [ -d "$REPO_ROOT/../kit/python" ]; then
        KITWM_PYTHON=$(realpath -e -- "$REPO_ROOT/../kit/python")
    fi
elif [ -d "$KITWM_PYTHON" ]; then
    KITWM_PYTHON=$(realpath -e -- "$KITWM_PYTHON")
else
    die "--kitwm-python is not a directory: $KITWM_PYTHON"
fi

# Host Wayland socket is the only host socket exposed inside the sandbox.
if [ -z "$HOST_WAYLAND" ]; then
    host_wd=${WAYLAND_DISPLAY:-}
    [ -n "$host_wd" ] || die "WAYLAND_DISPLAY is unset; pass --host-wayland PATH"
    if [[ $host_wd == /* ]]; then
        HOST_WAYLAND=$host_wd
    else
        host_rt=${XDG_RUNTIME_DIR:-}
        [ -n "$host_rt" ] || die "XDG_RUNTIME_DIR is unset; pass --host-wayland PATH"
        HOST_WAYLAND="$host_rt/$host_wd"
    fi
fi
case "$HOST_WAYLAND" in
    /*) ;;
    *) die "--host-wayland must be an absolute socket path: $HOST_WAYLAND" ;;
esac
[ -S "$HOST_WAYLAND" ] || die "host Wayland socket not found or not a socket: $HOST_WAYLAND"
HOST_WAYLAND=$(realpath -e -- "$HOST_WAYLAND")

SANDBOX_UID=$(id -u)
SANDBOX_USER=$(id -un)
SANDBOX_RUNTIME="/run/user/$SANDBOX_UID"
NESTED_SOCKET="bwliss-ref-$SANDBOX_UID-$$-$(od -An -N4 -tx1 /dev/urandom | tr -d ' \n')"
NESTED_SOCKET=${NESTED_SOCKET:0:40}

# Resolve tools to either the visible host-root path or a private sandbox bind.
EXTRA_TOOL_BINDS=()
resolve_sandbox_tool() {
    local var=$1 path=$2 label=$3 real
    real=$(realpath -e -- "$path")
    [ -f "$real" ] && [ -x "$real" ] || die "$label realpath is not executable: $real"
    case "$real" in
        /usr/*|/bin/*|/sbin/*|/opt/*)
            printf -v "$var" '%s' "$real"
            ;;
        *)
            local dst="/tmp/bwliss-tools/tools/$label"
            EXTRA_TOOL_BINDS+=("$real" "$dst")
            printf -v "$var" '%s' "$dst"
            ;;
    esac
}
resolve_sandbox_tool KIT_SB "$KIT_BIN" kitwm
resolve_sandbox_tool TALKIT_SB "$TALKIT_BIN" talkit
resolve_sandbox_tool QS_SB "$QS_BIN" quickshell
resolve_sandbox_tool GRIM_SB "$GRIM_BIN" grim
resolve_sandbox_tool DBUS_SB "$DBUS_BIN" dbus-daemon
resolve_sandbox_tool PYTHON_SB "$PYTHON_BIN" python3
KIT_HOST_REAL=$(realpath -e -- "$KIT_BIN")
TALKIT_HOST_REAL=$(realpath -e -- "$TALKIT_BIN")
PYTHON_HOST_REAL=$(realpath -e -- "$PYTHON_BIN")

# Optional shared parity fixture: validate with the pinned python before any
# output directory or sandbox exists (also enforced on --dry-run).
if [ -n "$PARITY_FIXTURE" ]; then
    [ -d "$PARITY_FIXTURE" ] || die "--parity-fixture is not a directory: $PARITY_FIXTURE"
    PARITY_FIXTURE=$(realpath -e -- "$PARITY_FIXTURE")
    PARITY_VALIDATE_OUT=$(PARITY_PYTHON=$PYTHON_HOST_REAL parity_validate_fixture "$PARITY_FIXTURE") \
        || die "invalid --parity-fixture: $PARITY_FIXTURE (create one with scripts/make-parity-fixture.sh)"
    PARITY_FAMILY=$(printf '%s\n' "$PARITY_VALIDATE_OUT" | sed -n 's/^font_family=//p' | head -n 1)
    PARITY_FONTS=$(printf '%s\n' "$PARITY_VALIDATE_OUT" | sed -n 's/^fonts=//p' | head -n 1)
    PARITY_WALLPAPER=$(printf '%s\n' "$PARITY_VALIDATE_OUT" | sed -n 's/^wallpaper_name=//p' | head -n 1)
    PARITY_KIT_OVERRIDES=$(printf '%s\n' "$PARITY_VALIDATE_OUT" | sed -n 's/^kit_overrides=//p' | head -n 1)
    case "$PARITY_FONTS" in ''|*[!0-9]*) PARITY_FONTS=0 ;; esac
    [ -n "$PARITY_WALLPAPER" ] || PARITY_WALLPAPER=none
    [ -n "$PARITY_KIT_OVERRIDES" ] || PARITY_KIT_OVERRIDES=no
    # Same requirement as test-nested.sh: the fixture's own kit/config.py is
    # the compositor base on both sides. A creator --no-kit fixture would
    # silently fall back to this harness's different minimal config here
    # while test-nested.sh rejects it, so reject it on both sides instead.
    [ -f "$PARITY_FIXTURE/kit/config.py" ] || \
        die "parity fixture lacks kit/config.py (recreate without --no-kit): $PARITY_FIXTURE"
    PARITY_EXPECTED_DIMS=$WINDOW_SIZE
fi

# Wallpaper display (parity mode only): the frozen QML delegates static
# wallpaper display to an external awww-daemon (Lucid's set-wallpaper.sh
# calls `awww img`), and at startup it only *reads* the current wallpaper
# path -- it never re-applies it. A fresh sandbox has no daemon, so the
# background would be the compositor's flat colour. The driver therefore
# starts the pinned daemon against the nested socket (via the seeded
# stub, before Quickshell maps its layers) and this is a hard parity
# requirement: without the binaries there is nothing to capture against.
if [ -n "$PARITY_FIXTURE" ] && [ "$PARITY_WALLPAPER" != none ]; then
    require_abs_exec "--awww" "$AWWW_BIN"
    require_abs_exec "--awww-daemon" "$AWWW_DAEMON_BIN"
    resolve_sandbox_tool AWWW_SB "$AWWW_BIN" awww
    resolve_sandbox_tool AWWW_DAEMON_SB "$AWWW_DAEMON_BIN" awww-daemon
fi

# Count inventory targets (also used to wait for readiness).
INVENTORY_TARGETS=$("$PYTHON_HOST_REAL" - "$IPC_INVENTORY" <<'PY'
import re, sys
n = 0
for raw in open(sys.argv[1], encoding="utf-8", errors="replace"):
    if re.match(r"^\s*target\s+\S+\s*$", re.sub(r"\x1b\[[0-9;]*[A-Za-z]", "", raw)):
        n += 1
print(n)
PY
)
[ "$INVENTORY_TARGETS" -gt 0 ] || die "IPC inventory has no targets: $IPC_INVENTORY"

# --page must name a zero-argument settings function in the inventory; the
# driver calls it directly (`settings <page>`). Validated here so an
# unsupported page fails before any sandbox starts, not mid-capture.
if [ -n "$SETTINGS_PAGE" ]; then
    SETTINGS_PAGE_OK=$("$PYTHON_HOST_REAL" - "$IPC_INVENTORY" "$SETTINGS_PAGE" <<'PY'
import re, sys
ansi = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")
cur = None
found = set()
for raw in open(sys.argv[1], encoding="utf-8", errors="replace"):
    line = ansi.sub("", raw).rstrip("\r\n")
    m = re.match(r"^\s*target\s+(\S+)\s*$", line)
    if m:
        cur = m.group(1)
        continue
    m = re.match(r"^\s*function\s+([A-Za-z0-9_-]+)\(\)\s*:\s*\S+\s*$", line)
    if m and cur == "settings":
        found.add(m.group(1))
print("yes" if sys.argv[2] in found else "no")
PY
)
    [ "$SETTINGS_PAGE_OK" = yes ] || die "--page $SETTINGS_PAGE is not a zero-argument settings function in the IPC inventory (see $IPC_INVENTORY; e.g. bar, general, glass, dock, notifications, environment)"
fi

if [ "$DRY_RUN" = 1 ]; then
    cat <<EOF
dry-run: no sandbox started
input_root=$INPUT_ROOT
qml_root=$QML_ROOT
ipc_inventory=$IPC_INVENTORY
ipc_inventory_targets=$INVENTORY_TARGETS
window_size=$WINDOW_SIZE
settings_page=${SETTINGS_PAGE:-toggle}
host_wayland=$HOST_WAYLAND
nested_socket=$NESTED_SOCKET
kitwm=$KIT_SB (host $KIT_HOST_REAL)
talkit=$TALKIT_SB (host $TALKIT_HOST_REAL)
quickshell=$QS_SB
grim=$GRIM_SB
dbus_daemon=$DBUS_SB
awww=${AWWW_SB:-<none-parity-only>}
awww_daemon=${AWWW_DAEMON_SB:-<none-parity-only>}
python=$PYTHON_SB
kitwm_python=${KITWM_PYTHON:-<none>}
bwrap_namespaces=user,pid,net,ipc,uts,cgroup-try; disable-userns; new-session; die-with-parent; cap-drop ALL
bwrap_fs=ro-bind / /; tmpfs /home,/root,/run,/tmp,/var/tmp; private /dev minimal; proc /proc; fixture bind /home/bwliss; private runtime $SANDBOX_RUNTIME; ro input /tmp/bwliss-input/quickshell; out /tmp/bwliss-out; tools /tmp/bwliss-tools; host wayland socket file only
host_focus=$HOST_FOCUS
parity_fixture=${PARITY_FIXTURE:-<none>}
parity_font_family=${PARITY_FAMILY:-<none>}
parity_fonts=$PARITY_FONTS
parity_wallpaper=$PARITY_WALLPAPER
parity_kit_overrides=$PARITY_KIT_OVERRIDES
expected_screenshot_dims=${PARITY_EXPECTED_DIMS:-record-only}
EOF
    exit 0
fi

# Fresh output directory.
if [ -z "$OUT_DIR" ]; then
    OUT_DIR="/tmp/opencode/bwliss-reference-$(date -u +%Y%m%dT%H%M%SZ)-$$"
fi
mkdir -p -- "$OUT_DIR"
OUT_DIR=$(realpath -e -- "$OUT_DIR")
if [ -n "$(ls -A -- "$OUT_DIR")" ]; then
    die "--out must be empty: $OUT_DIR"
fi

LOG_DIR="$OUT_DIR/logs"
FIXTURE="$OUT_DIR/fixture"
FHOME="$FIXTURE/home"
FRUNTIME="$FIXTURE/runtime"
FBIN="$FIXTURE/bin"
mkdir -p -- "$LOG_DIR" \
    "$FHOME/.config/kit" \
    "$FHOME/.config/quickshell/lucidprefs" \
    "$FHOME/.config/quickshell/lucidbar" \
    "$FHOME/.config/quickshell/luciddocks" \
    "$FHOME/.config/quickshell/luciddesktop" \
    "$FHOME/.config/quickshell/lucidwidgets" \
    "$FHOME/.config/lucid" \
    "$FHOME/.config/mango" \
    "$FHOME/.config/hypr/modules" \
    "$FHOME/.config/gtk-3.0" \
    "$FHOME/.config/gtk-4.0" \
    "$FHOME/.config-dirs" \
    "$FHOME/.cache/quickshell" \
    "$FHOME/.local/share/icons" \
    "$FHOME/.local/share/fonts" \
    "$FHOME/.local/state" \
    "$FHOME/Desktop" \
    "$FHOME/Documents" \
    "$FHOME/Pictures/wallpapers" \
    "$FRUNTIME" \
    "$FBIN"
chmod 0700 "$FHOME" "$FRUNTIME"
chmod 0755 "$FBIN"

# Shared parity fixture (explicit opt-in): seed prefs/fonts/wallpaper/kit
# styling from the validated fixture, rewriting @HOME@ to the in-sandbox
# home (/home/bwliss). Physically writes only under this run's fixture home.
if [ -n "$PARITY_FIXTURE" ]; then
    PARITY_PYTHON=$PYTHON_HOST_REAL parity_seed_fixture "$PARITY_FIXTURE" "$FHOME" /home/bwliss \
        || die "failed to seed --parity-fixture into fixture home"
fi

# Fixture set-wallpaper.sh stub (parity wallpaper only): Lucid's QML shells
# out to $HOME/.config/hypr/scripts/wallpaper/set-wallpaper.sh to display a
# wallpaper via awww-daemon, but the live script (and its matugen colour
# pipeline) is not part of the fixture. Seed the display-only stub instead;
# the driver invokes it before starting Quickshell (see driver step 3).
if [ -n "$PARITY_FIXTURE" ] && [ "$PARITY_WALLPAPER" != none ]; then
    parity_write_awww_stub \
        "$FHOME/.config/hypr/scripts/wallpaper/set-wallpaper.sh" \
        "$AWWW_SB" "$AWWW_DAEMON_SB" \
        || die "failed to write fixture set-wallpaper.sh stub"
fi

# Fresh minimal kit config: no host paths, no live config/helper copy.
# Skipped when the parity fixture supplied its own shared kit/config.py.
if [ ! -f "$FHOME/.config/kit/config.py" ]; then
cat > "$FHOME/.config/kit/config.py" <<'PY'
# Bwliss sandbox fixture config.py — generated by scripts/test-reference.sh.
# No host paths. The frozen KitConfig.qml is expected to append its
# lucid_overrides.py snippet to this file on boot.
import kitwm as kit

kit.appearance(
    layout="floating",
    gap_inner_horizontal=8,
    gap_inner_vertical=8,
    gap_outer_horizontal=8,
    gap_outer_vertical=8,
    border_radius=10,
    border_width=1,
)
kit.titlebar(enabled=True, height=32)
kit.effects(open_ms=0, close_ms=0)
kit.workspaces(transition="fade", duration=0)
kit.blur(enabled=False)
PY
fi

# KitConfig.qml hardcodes $HOME/.config/quickshell/lucidprefs/kittool.py.
# Copy only that helper from the frozen read-only input (never from live home).
if [ -f "$QML_ROOT/lucidprefs/kittool.py" ]; then
    cp -- "$QML_ROOT/lucidprefs/kittool.py" "$FHOME/.config/quickshell/lucidprefs/kittool.py"
fi

# Defence-in-depth PATH stubs; bwrap mount/PID isolation is the primary barrier.
for stub in systemctl loginctl timedatectl rfkill pkill pgrep pkexec sudo \
            sddm uwsm shutdown reboot poweroff halt killall notify-send \
            xdg-open gsr-ui hypridle; do
    cat > "$FBIN/$stub" <<'STUB'
#!/bin/sh
printf 'stub %s %s\n' "${0##*/}" "$*" >> "${BWLISS_STUB_LOG:-/dev/null}"
exit 1
STUB
    chmod 0755 "$FBIN/$stub"
done

# Absolute-path wrappers for tools QML/helpers invoke by bare name. PATH picks
# these first, so even a pinned tool outside /usr is always reached at its
# pinned absolute path inside the sandbox.
write_tool_wrapper() {
    local name=$1 target=$2
    cat > "$FBIN/$name" <<WRAP
#!/bin/sh
exec "$target" "\$@"
WRAP
    chmod 0755 "$FBIN/$name"
}
write_tool_wrapper python3 "$PYTHON_SB"
write_tool_wrapper talkit "$TALKIT_SB"
write_tool_wrapper qs "$QS_SB"
write_tool_wrapper quickshell "$QS_SB"
write_tool_wrapper grim "$GRIM_SB"

# Capture the initial fixture hashes to prove later writes stay in fixture.
(
    cd -- "$FHOME"
    find . -type f -exec sha256sum {} + | sort -k2
) > "$OUT_DIR/fixture-before.txt"

# Sandbox-side driver. Every external binary is an absolute path validated above.
cat > "$OUT_DIR/driver.sh" <<'DRIVER'
#!/bin/sh
set -u

QML_ROOT=$BWLISS_QML_ROOT
NESTED_SOCKET=$BWLISS_NESTED_SOCKET
WINDOW_SIZE=$BWLISS_WINDOW_SIZE
KIT_BIN=$BWLISS_KIT_BIN
TALKIT_BIN=$BWLISS_TALKIT_BIN
QS_BIN=$BWLISS_QS_BIN
GRIM_BIN=$BWLISS_GRIM_BIN
DBUS_BIN=$BWLISS_DBUS_BIN
PYTHON_BIN=$BWLISS_PYTHON_BIN
HOST_WAYLAND=$BWLISS_HOST_WAYLAND
WAIT_TIMEOUT=$BWLISS_TIMEOUT
EXPECTED_TARGETS=$BWLISS_EXPECTED_TARGETS
WAIT_HOST_FOCUS=$BWLISS_WAIT_HOST_FOCUS
PARITY_FAMILY=${BWLISS_PARITY_FAMILY:-}
PARITY_EXPECTED_DIMS=${BWLISS_PARITY_EXPECTED_DIMS:-}
PARITY_WALLPAPER=${BWLISS_PARITY_WALLPAPER:-none}
SETTINGS_PAGE=${BWLISS_SETTINGS_PAGE:-}

LOG_DIR=/tmp/bwliss-out/logs
mkdir -p "$LOG_DIR"
STATUS=/tmp/bwliss-out/driver-status.txt
: > "$STATUS"
note() { printf '%s\n' "$*" >> "$STATUS"; printf '[driver] %s\n' "$*"; }
fail() { printf 'FAIL: %s\n' "$*" | tee -a "$STATUS" >&2; exit 1; }
now() { date +%s; }
START_TS=$(now)
READY_DEADLINE=$((START_TS + WAIT_TIMEOUT))
elapsed() { echo $(( $(now) - START_TS )); }

KIT_PID=""
QS_PID=""
DBUS_PID=""
cleanup() {
    trap - EXIT INT TERM
    # Stop the fixture awww-daemon (started by the wallpaper stub, not a
    # direct child) by its recorded pid; PID-namespace teardown is the
    # backstop if the pidfile is missing/stale.
    if [ -f "$HOME/.cache/awww-daemon.pid" ]; then
        apid=$(cat "$HOME/.cache/awww-daemon.pid" 2>/dev/null || true)
        case "$apid" in
            ''|*[!0-9]*) ;;
            *) kill "$apid" 2>/dev/null || true ;;
        esac
    fi
    for pid in "$QS_PID" "$KIT_PID" "$DBUS_PID"; do
        if [ -n "$pid" ]; then
            kill "$pid" 2>/dev/null || true
        fi
    done
    sleep 0.2
    for pid in "$QS_PID" "$KIT_PID" "$DBUS_PID"; do
        if [ -n "$pid" ]; then
            kill -KILL "$pid" 2>/dev/null || true
        fi
    done
    for pid in "$QS_PID" "$KIT_PID" "$DBUS_PID"; do
        if [ -n "$pid" ]; then
            wait "$pid" 2>/dev/null || true
        fi
    done
    printf '[driver] cleanup complete\n' >> "$LOG_DIR/driver.log"
}
trap cleanup EXIT
trap 'exit 130' INT TERM

note "driver start: uid=$(id -u) home=$HOME runtime=$XDG_RUNTIME_DIR"
note "policy: QSG_RHI_BACKEND=${QSG_RHI_BACKEND:-} LUCID_RHI_BACKEND=${LUCID_RHI_BACKEND:-} MANGO_INSTANCE_SIGNATURE=${MANGO_INSTANCE_SIGNATURE:-<unset>} wait_host_focus=$WAIT_HOST_FOCUS"
note "deadline: readiness budget ${WAIT_TIMEOUT}s total wall-clock (start=$START_TS deadline=$READY_DEADLINE)"

# Font evidence (parity mode): record what fontconfig resolves the prefs
# fontFamily to inside this sandbox, so the run proves the seeded user font
# (e.g. Allo Variable) is discoverable by the same stack Qt uses. Read-only.
FONTS_LOG="$LOG_DIR/fonts.txt"
{
    echo "font_family=${PARITY_FAMILY:-<none>}"
    echo "seeded-font-files:"
    find "$HOME/.local/share/fonts" -type f 2>/dev/null | sort || true
    echo "fc-match:"
    if [ -n "${PARITY_FAMILY:-}" ] && [ -x /usr/bin/fc-match ]; then
        /usr/bin/fc-match "$PARITY_FAMILY" 2>&1 || true
        /usr/bin/fc-match -v "$PARITY_FAMILY" 2>&1 | grep -E '^[[:space:]]*file:' || true
    else
        echo "unavailable (no parity family or no /usr/bin/fc-match)"
    fi
    echo "fc-list:"
    if [ -n "${PARITY_FAMILY:-}" ] && [ -x /usr/bin/fc-list ]; then
        /usr/bin/fc-list "$PARITY_FAMILY" 2>&1 | head -n 20 || true
    else
        echo "unavailable (no parity family or no /usr/bin/fc-list)"
    fi
} > "$FONTS_LOG" 2>&1 || true
note "fonts: logs/fonts.txt recorded (family=${PARITY_FAMILY:-<none>})"

# 1. Private D-Bus session bus in fixture runtime.
"$DBUS_BIN" --session --nofork --address="$DBUS_SESSION_BUS_ADDRESS" \
    >"$LOG_DIR/dbus.log" 2>&1 &
DBUS_PID=$!
DBUS_DEADLINE=$((START_TS + 10))
while [ ! -S "$XDG_RUNTIME_DIR/bus" ]; do
    kill -0 "$DBUS_PID" 2>/dev/null || fail "dbus-daemon exited before creating $XDG_RUNTIME_DIR/bus (see logs/dbus.log)"
    [ "$(now)" -lt "$DBUS_DEADLINE" ] || fail "timed out waiting for private session bus after $(elapsed)s (see logs/dbus.log)"
    sleep 0.1
done
note "readiness: private session bus $DBUS_SESSION_BUS_ADDRESS elapsed=$(elapsed)s"

# 2. Nested kitwm, with only the host Wayland socket exposed for winit.
export WAYLAND_DISPLAY="$HOST_WAYLAND"
unset KIT_INSTANCE_SIGNATURE MANGO_INSTANCE_SIGNATURE HYPRLAND_INSTANCE_SIGNATURE HYPRLAND_CMD DISPLAY WAYLAND_SOCKET 2>/dev/null || true
export KIT_NO_AUTOSTART=1
export KIT_PYTHON="$PYTHON_BIN"
"$KIT_BIN" --socket "$NESTED_SOCKET" --window-size "$WINDOW_SIZE" \
    --config "$HOME/.config/kit/config.py" >"$LOG_DIR/kitwm.log" 2>&1 &
KIT_PID=$!
note "nested kitwm pid=$KIT_PID socket=$NESTED_SOCKET"

while :; do
    [ -S "$XDG_RUNTIME_DIR/kit-$KIT_PID.sock" ] && break
    kill -0 "$KIT_PID" 2>/dev/null || fail "nested kitwm exited before its IPC socket appeared (see logs/kitwm.log)"
    [ "$(now)" -lt "$READY_DEADLINE" ] || fail "readiness timeout after $(elapsed)s: nested kitwm IPC socket missing (budget ${WAIT_TIMEOUT}s; see logs/kitwm.log)"
    sleep 0.2
done
NESTED_IPC="$XDG_RUNTIME_DIR/kit-$KIT_PID.sock"
note "nested IPC: $NESTED_IPC elapsed=$(elapsed)s"

talk_nested() {
    /usr/bin/timeout 2 env KIT_INSTANCE_SIGNATURE="$NESTED_IPC" "$TALKIT_BIN" "$@" 2>>"$LOG_DIR/talkit.log"
}

ver=""
while :; do
    kill -0 "$KIT_PID" 2>/dev/null || fail "nested kitwm exited during readiness (see logs/kitwm.log)"
    [ "$(now)" -lt "$READY_DEADLINE" ] || fail "readiness timeout after $(elapsed)s: nested talkit get version did not answer (budget ${WAIT_TIMEOUT}s; see logs/talkit.log, logs/kitwm.log)"
    ver=$(talk_nested get version 2>/dev/null) || ver=""
    case "$ver" in
        *kit*) break ;;
    esac
    sleep 0.2
done
printf '%s\n' "$ver" > /tmp/bwliss-out/nested-version.json

while [ ! -S "$XDG_RUNTIME_DIR/$NESTED_SOCKET" ]; do
    kill -0 "$KIT_PID" 2>/dev/null || fail "nested kitwm exited before its Wayland socket appeared"
    [ "$(now)" -lt "$READY_DEADLINE" ] || fail "readiness timeout after $(elapsed)s: nested Wayland socket $NESTED_SOCKET missing (budget ${WAIT_TIMEOUT}s)"
    sleep 0.2
done

talk_nested get all-monitors > "$LOG_DIR/all-monitors.json" 2>>"$LOG_DIR/talkit.log" || fail "talkit get all-monitors failed (see logs/talkit.log)"
NESTED_INFO=$("$PYTHON_BIN" -c 'import json,sys
try:
    d=json.load(sys.stdin)
    mons=d.get("monitors",[]) if isinstance(d,dict) else d
    if mons:
        print(str(mons[0].get("name","")), int(mons[0].get("height") or 0))
except Exception:
    pass' < "$LOG_DIR/all-monitors.json" 2>/dev/null) || NESTED_INFO=""
NESTED_OUTPUT=${NESTED_INFO%% *}
NESTED_H=${NESTED_INFO##* }
case "$NESTED_H" in ''|*[!0-9]*|0) NESTED_H=${WINDOW_SIZE#*x} ;; esac
case "$NESTED_H" in ''|*[!0-9]*|0) NESTED_H=800 ;; esac
JIGGLE_Y=$((NESTED_H / 2))
JIGGLE_N=0
JIGGLE_LOG="$LOG_DIR/talkit-jiggle.log"
: > "$JIGGLE_LOG"
note "readiness: nested kit $ver output=${NESTED_OUTPUT:-unknown} height=$NESTED_H elapsed=$(elapsed)s"
: > /tmp/bwliss-out/.kit-ready

# Explicit nested IPC identity is established above (NESTED_IPC + talkit
# version/all-monitors answered). These helpers use only that nested socket,
# never host Kit IPC. A neutral pointer move (x 20/21, y = half the nested
# output height) requests a redraw without clicks, hotkeys, or hover targets;
# nested KitWM polls pending dmabuf imports at the start of a render, and
# pending grim captures are serviced on a present.
jiggle_nested() {
    JIGGLE_N=$((JIGGLE_N + 1))
    jx=20
    if [ $((JIGGLE_N % 2)) -eq 0 ]; then jx=21; fi
    /usr/bin/timeout 1 env KIT_INSTANCE_SIGNATURE="$NESTED_IPC" "$TALKIT_BIN" \
        input move "$jx" "$JIGGLE_Y" >>"$JIGGLE_LOG" 2>&1 || true
}
note "redraw-pulse: nested-only talkit input move x=20/21 y=$JIGGLE_Y (half of $NESTED_H)"

# 3. Quickshell reference under the nested compositor, exact nested IPC.
export WAYLAND_DISPLAY="$NESTED_SOCKET"
export KIT_INSTANCE_SIGNATURE="$NESTED_IPC"
unset MANGO_INSTANCE_SIGNATURE 2>/dev/null || true
export XDG_CURRENT_DESKTOP=Kit
export QSG_RHI_BACKEND=opengl
export LUCID_RHI_BACKEND=opengl
unset __EGL_VENDOR_LIBRARY_FILENAMES VK_ICD_FILENAMES 2>/dev/null || true
export QT_QPA_PLATFORM=wayland
mkdir -p "$XDG_RUNTIME_DIR/quickshell"

# 3a. Parity wallpaper: display the seeded image via awww-daemon BEFORE
#     Quickshell maps its background layers, mirroring the live session
#     (daemon first, shell layers over it). The QML itself never paints a
#     static wallpaper and never re-applies the current one at startup,
#     so without this step the capture background is the compositor's
#     flat colour. The stub sets the image with --transition-type none,
#     so no fade can straddle a capture. Hard failure in parity mode:
#     a capture without the wallpaper is not comparable evidence.
if [ "$PARITY_WALLPAPER" != none ]; then
    WALLPAPER_IMG="$HOME/Pictures/Wallpapers/$PARITY_WALLPAPER"
    WALLPAPER_STUB="$HOME/.config/hypr/scripts/wallpaper/set-wallpaper.sh"
    [ -f "$WALLPAPER_IMG" ] || fail "parity wallpaper missing in fixture home: $WALLPAPER_IMG"
    [ -x "$WALLPAPER_STUB" ] || fail "fixture set-wallpaper.sh stub missing/not executable: $WALLPAPER_STUB"
    note "wallpaper: displaying seeded $PARITY_WALLPAPER via awww-daemon (before quickshell)"
    /usr/bin/timeout 30 "$WALLPAPER_STUB" "$WALLPAPER_IMG" \
        || fail "parity wallpaper stub failed (see logs/awww.log, logs/awww.log.daemon)"
    note "wallpaper: awww-daemon set $PARITY_WALLPAPER (query in logs/awww.log)"
fi

"$QS_BIN" -p "$QML_ROOT" --no-color >"$LOG_DIR/quickshell.log" 2>&1 &
QS_PID=$!
note "quickshell pid=$QS_PID config=$QML_ROOT"

# --any-display is in Quickshell's Config Selection option group and cannot be
# combined with --pid/-i (which select by Instance Selection). Inside the
# sandbox private runtime only this instance exists; use the captured short
# instance id (-i) once the by-pid symlink appears, else fall back to --pid.
# Per-call timeout 3s plus wall-clock READY_DEADLINE prevents retry multiplication.
QS_IPC_ATTEMPTS="$LOG_DIR/qs-ipc-attempts.log"
: > "$QS_IPC_ATTEMPTS"
QS_ID=""
qs_instance_id() {
    link="$XDG_RUNTIME_DIR/quickshell/by-pid/$QS_PID"
    [ -L "$link" ] || return 0
    target=$(readlink "$link" 2>/dev/null) || return 0
    basename "$target" 2>/dev/null || true
}
qs_ipc() {
    if [ -n "${QS_ID:-}" ]; then
        /usr/bin/timeout 3 "$QS_BIN" ipc -i "$QS_ID" "$@"
    else
        /usr/bin/timeout 3 "$QS_BIN" ipc --pid "$QS_PID" "$@"
    fi
}
diag_dump() {
    if [ -z "${QS_ID:-}" ]; then QS_ID=$(qs_instance_id) || QS_ID=""; fi
    note "diag: elapsed=$(elapsed)s pid=$QS_PID alive=$(kill -0 "$QS_PID" 2>/dev/null && echo yes || echo no) id=${QS_ID:-unknown} jiggle_moves=$JIGGLE_N"
    if [ -S "$XDG_RUNTIME_DIR/quickshell/by-pid/$QS_PID/ipc.sock" ]; then
        note "diag: ipc.sock present"
    else
        note "diag: ipc.sock absent at $XDG_RUNTIME_DIR/quickshell/by-pid/$QS_PID/ipc.sock"
    fi
    ls -l "$XDG_RUNTIME_DIR/quickshell/by-pid" > "$LOG_DIR/qs-paths.txt" 2>&1 || true
    /usr/bin/timeout 3 "$QS_BIN" list -p "$QML_ROOT" --any-display > "$LOG_DIR/qs-list.txt" 2>&1 || true
    /usr/bin/ps -ef > "$LOG_DIR/ps.txt" 2>&1 || true
    {
        echo "--- quickshell.log tail ---"
        tail -n 25 "$LOG_DIR/quickshell.log" 2>/dev/null || true
        echo "--- qs-ipc.err ---"
        cat "$LOG_DIR/qs-ipc.err" 2>/dev/null || true
        echo "--- qs-ipc-attempts.log (last 12) ---"
        tail -n 12 "$QS_IPC_ATTEMPTS" 2>/dev/null || true
        echo "--- qs-paths ---"
        cat "$LOG_DIR/qs-paths.txt" 2>/dev/null || true
    } > "$LOG_DIR/qs-diag.txt" 2>&1 || true
    if [ -f "$LOG_DIR/quickshell.log" ]; then
        tail -n 5 "$LOG_DIR/quickshell.log" | while IFS= read -r line; do note "diag quickshell: $line"; done
    fi
    if [ -s "$LOG_DIR/qs-ipc.err" ]; then
        tail -n 3 "$LOG_DIR/qs-ipc.err" | while IFS= read -r line; do note "diag ipc err: $line"; done
    fi
    if [ -s "$LOG_DIR/qs-list.txt" ]; then
        tail -n 5 "$LOG_DIR/qs-list.txt" | while IFS= read -r line; do note "diag qs list: $line"; done
    fi
}

# Run `qs ipc show` while pulsing the nested pointer until the call finishes,
# bounded by its own 3s timeout plus a small wall-clock guard. Jiggle only
# through NESTED_IPC, after the nested identity/version/all-monitors check.
qs_ipc_show_with_jiggle() {
    dest=$1
    err=$2
    if [ -n "${QS_ID:-}" ]; then
        /usr/bin/timeout 3 "$QS_BIN" ipc -i "$QS_ID" show >"$dest" 2>"$err" &
    else
        /usr/bin/timeout 3 "$QS_BIN" ipc --pid "$QS_PID" show >"$dest" 2>"$err" &
    fi
    qpid=$!
    qend=$(( $(now) + 4 ))
    while kill -0 "$qpid" 2>/dev/null && [ "$(now)" -lt "$qend" ]; do
        jiggle_nested
        sleep 0.05
    done
    wait "$qpid"
}

attempt=0
last_rc=0
last_out=0
last_err=0
ready=0
while [ "$(now)" -lt "$READY_DEADLINE" ]; do
    if ! kill -0 "$QS_PID" 2>/dev/null; then
        diag_dump
        fail "quickshell exited before IPC readiness after $(elapsed)s (see logs/quickshell.log, logs/qs-diag.txt)"
    fi
    attempt=$((attempt + 1))
    if [ -z "${QS_ID:-}" ]; then QS_ID=$(qs_instance_id) || QS_ID=""; fi
    qs_ipc_show_with_jiggle "$LOG_DIR/ipc-probe.txt" "$LOG_DIR/qs-ipc.err"
    last_rc=$?
    last_out=$(wc -c < "$LOG_DIR/ipc-probe.txt" 2>/dev/null || echo 0)
    last_err=$(wc -c < "$LOG_DIR/qs-ipc.err" 2>/dev/null || echo 0)
    printf '%s attempt=%s elapsed=%ss id=%s rc=%s stdout=%sB stderr=%sB\n' \
        "$(date -u +%H:%M:%S)" "$attempt" "$(elapsed)" "${QS_ID:-pid:$QS_PID}" "$last_rc" "$last_out" "$last_err" >> "$QS_IPC_ATTEMPTS"
    if [ "$last_rc" -eq 0 ] && grep -q 'target settings' "$LOG_DIR/ipc-probe.txt" && grep -q 'target desktop' "$LOG_DIR/ipc-probe.txt"; then
        ready=1
        break
    fi
    sleep 0.3
done
if [ "$ready" != 1 ]; then
    diag_dump
    fail "readiness timeout after $(elapsed)s: Quickshell IPC did not answer with desktop/settings targets (budget ${WAIT_TIMEOUT}s, attempts=$attempt, last_rc=$last_rc, last_stdout=${last_out}B, last_stderr=${last_err}B; see logs/qs-ipc-attempts.log, logs/quickshell.log, logs/qs-diag.txt)"
fi

# Give lazy root targets a short extra window, still inside wall-clock bounds.
targets=$(grep -c 'target ' "$LOG_DIR/ipc-probe.txt" 2>/dev/null || true)
TARGET_DEADLINE=$(( $(now) + 3 ))
if [ "$TARGET_DEADLINE" -gt "$READY_DEADLINE" ]; then TARGET_DEADLINE=$READY_DEADLINE; fi
while [ "$targets" -lt "$EXPECTED_TARGETS" ] && [ "$(now)" -lt "$TARGET_DEADLINE" ]; do
    sleep 0.25
    qs_ipc_show_with_jiggle "$LOG_DIR/ipc-probe.txt" "$LOG_DIR/qs-ipc.err" || true
    targets=$(grep -c 'target ' "$LOG_DIR/ipc-probe.txt" 2>/dev/null || true)
done
note "readiness: quickshell IPC up after $(elapsed)s (attempts=$attempt targets=$targets expected=$EXPECTED_TARGETS)"
if [ "$targets" -lt "$EXPECTED_TARGETS" ]; then
    note "WARN: IPC target count below inventory; letting outer compare report exact diff"
fi

# Let the bar/layout settle before capturing.
sleep 4

# Capture the IPC inventory before opening any window.
qs_ipc_show_with_jiggle /tmp/bwliss-out/ipc-show.txt "$LOG_DIR/qs-ipc.err"
IPC_RC=$?
if [ "$IPC_RC" -ne 0 ]; then
    diag_dump
    fail "qs ipc show failed after readiness (rc=$IPC_RC; see logs/qs-ipc.err, logs/qs-diag.txt)"
fi
/usr/bin/timeout 3 "$QS_BIN" list -p "$QML_ROOT" --any-display > "$LOG_DIR/qs-list.txt" 2>&1 || true
note "capture: ipc-show.txt (id=${QS_ID:-pid:$QS_PID})"

# Wait for the optional host-focus watcher to raise the nested window.
if [ "$WAIT_HOST_FOCUS" = 1 ]; then
    i=0
    while [ ! -e /tmp/bwliss-out/.host-focused ] && [ ! -e /tmp/bwliss-out/.host-focus-skipped ] && [ "$i" -lt 150 ]; do
        i=$((i + 1))
        sleep 0.2
    done
fi

grim_try() {
    dest=$1
    use_output=$2
    rm -f "$dest"
    if [ "$use_output" = 1 ] && [ -n "$NESTED_OUTPUT" ]; then
        /usr/bin/timeout 4 "$GRIM_BIN" -o "$NESTED_OUTPUT" "$dest" 2>>"$LOG_DIR/grim.log" &
    else
        /usr/bin/timeout 4 "$GRIM_BIN" "$dest" 2>>"$LOG_DIR/grim.log" &
    fi
    gpid=$!
    gend=$(( $(now) + 5 ))
    while kill -0 "$gpid" 2>/dev/null && [ "$(now)" -lt "$gend" ]; do
        jiggle_nested
        sleep 0.05
    done
    wait "$gpid"
}
shot_ok() {
    # $1 file, $2 gate-dims (1 on the first attempts only). Wrong-size frames
    # are retried briefly (transient configure events), then accepted so the
    # run still produces complete evidence; the host-side summary asserts
    # the exact dimensions and fails the run in parity mode.
    [ -s "$1" ] && [ "$(wc -c < "$1")" -ge 1024 ] || return 1
    if [ "${2:-0}" = 1 ] && [ -n "${PARITY_EXPECTED_DIMS:-}" ]; then
        dims=$("$PYTHON_BIN" -c 'import struct,sys
b=open(sys.argv[1],"rb").read(24)
assert b[:8]==b"\x89PNG\r\n\x1a\n"
w,h=struct.unpack(">II",b[16:24])
print(f"{w}x{h}")' "$1" 2>/dev/null) || return 1
        [ "$dims" = "$PARITY_EXPECTED_DIMS" ] || return 1
    fi
    return 0
}
shot() {
    name=$1
    tries=${2:-8}
    n=1
    while :; do
        if [ $((n % 2)) -eq 1 ]; then
            grim_try "/tmp/bwliss-out/$name.png" 1
        else
            grim_try "/tmp/bwliss-out/$name.png" 0
        fi
        gate=0
        if [ "$n" -le 2 ]; then gate=1; fi
        shot_ok "/tmp/bwliss-out/$name.png" "$gate" && return 0
        [ "$n" -ge "$tries" ] && return 1
        n=$((n + 1))
        sleep 0.4
    done
}

# 4. Bar screenshot (no Configure window yet).
if ! shot bar 8; then
    diag_dump
    fail "failed to capture bar.png after 8 bounded attempts (see logs/grim.log, logs/qs-diag.txt)"
fi
note "capture: bar.png bytes=$(wc -c < /tmp/bwliss-out/bar.png) utc=$(date -u +%FT%TZ)"
BAR_SHA=$(sha256sum /tmp/bwliss-out/bar.png | cut -d' ' -f1)

# 5. Configure System screenshot through the settings IPC. With --page the
#    window opens directly on that named page function (validated against
#    the inventory on the host), matching the page test-nested.sh
#    captures; without it the historic toggle page is used.
if [ -n "$SETTINGS_PAGE" ]; then
    note "settings: page function=$SETTINGS_PAGE"
    qs_ipc call settings "$SETTINGS_PAGE" >"$LOG_DIR/settings-toggle.log" 2>&1
else
    qs_ipc call settings toggle >"$LOG_DIR/settings-toggle.log" 2>&1
fi
TOGGLE_RC=$?
if [ "$TOGGLE_RC" -ne 0 ]; then
    diag_dump
    fail "settings IPC failed after $(elapsed)s (page=${SETTINGS_PAGE:-toggle} rc=$TOGGLE_RC; see logs/settings-toggle.log, logs/qs-diag.txt)"
fi
CONFIG_WAIT=20
if [ "$WAIT_TIMEOUT" -lt "$CONFIG_WAIT" ]; then CONFIG_WAIT=$WAIT_TIMEOUT; fi
CONFIG_DEADLINE=$(( $(now) + CONFIG_WAIT ))
seen=0
while [ "$(now)" -lt "$CONFIG_DEADLINE" ]; do
    jiggle_nested
    talk_nested get all-clients > "$LOG_DIR/clients.json" 2>>"$LOG_DIR/talkit.log" || true
    if "$PYTHON_BIN" -c 'import json,sys
try:
    d=json.load(sys.stdin)
    cs=d.get("clients",[]) if isinstance(d,dict) else d
    for c in cs:
        t=str(c.get("title") or "")
        w=int(c.get("width") or 0); h=int(c.get("height") or 0)
        if "Configure System" in t and w >= 64 and h >= 64:
            print(w, h)
            sys.exit(0)
except Exception:
    pass
sys.exit(1)' < "$LOG_DIR/clients.json" > "$LOG_DIR/configure-geom.txt" 2>/dev/null; then
        seen=1
        break
    fi
    sleep 0.25
done
if [ "$seen" != 1 ]; then
    diag_dump
    note "diag clients: $(tr '\n' ' ' < "$LOG_DIR/clients.json" 2>/dev/null | cut -c1-400)"
    fail "Configure System window did not reach usable size after settings toggle within ${CONFIG_WAIT}s (elapsed=$(elapsed)s; see logs/clients.json, logs/qs-diag.txt)"
fi
note "Configure window mapped after $(elapsed)s: $(cat "$LOG_DIR/configure-geom.txt")"
SETTLE_END=$(( $(now) + 4 ))
while [ "$(now)" -lt "$SETTLE_END" ]; do
    jiggle_nested
    sleep 0.1
done

if ! shot configure 8; then
    diag_dump
    fail "failed to capture configure.png after 8 bounded attempts (see logs/grim.log, logs/qs-diag.txt)"
fi
CFG_SHA=$(sha256sum /tmp/bwliss-out/configure.png | cut -d' ' -f1)
if [ "$CFG_SHA" = "$BAR_SHA" ]; then
    note "WARN: configure.png identical to bar.png; retrying after settle"
    SETTLE_END=$(( $(now) + 2 ))
    while [ "$(now)" -lt "$SETTLE_END" ]; do
        jiggle_nested
        sleep 0.1
    done
    shot configure 8 || true
    CFG_SHA=$(sha256sum /tmp/bwliss-out/configure.png | cut -d' ' -f1)
    if [ "$CFG_SHA" = "$BAR_SHA" ]; then
        diag_dump
        fail "configure.png is identical to bar.png after retry; Configure System did not paint (see logs/qs-diag.txt, logs/quickshell.log)"
    fi
fi
note "capture: configure.png bytes=$(wc -c < /tmp/bwliss-out/configure.png) utc=$(date -u +%FT%TZ)"
note "PASS: baseline captured"
DRIVER
chmod 0755 "$OUT_DIR/driver.sh"

# Static manifest of the isolated inputs and policy.
{
    echo "input_root=$INPUT_ROOT"
    echo "qml_root=$QML_ROOT"
    echo "ipc_inventory=$IPC_INVENTORY"
    echo "ipc_inventory_targets=$INVENTORY_TARGETS"
    echo "window_size=$WINDOW_SIZE"
    echo "settings_page=${SETTINGS_PAGE:-toggle}"
    echo "out=$OUT_DIR"
    echo "fixture_home=$FHOME"
    echo "fixture_runtime=$FRUNTIME"
    echo "host_wayland=$HOST_WAYLAND"
    echo "nested_socket=$NESTED_SOCKET"
    echo "kit_bin=$KIT_SB"
    echo "talkit_bin=$TALKIT_SB"
    echo "quickshell_bin=$QS_SB"
    echo "grim_bin=$GRIM_SB"
    echo "dbus_daemon_bin=$DBUS_SB"
    echo "python_bin=$PYTHON_SB"
    echo "kitwm_python=${KITWM_PYTHON:-<none>}"
    echo "bwrap=$BWRAP_BIN"
    echo "namespaces=user,pid,net,ipc,uts,cgroup-try; disable-userns; new-session; die-with-parent; cap-drop ALL"
    echo "mounts=host / ro; /home,/root,/run,/tmp,/var/tmp private; /dev minimal; /proc fresh; only fixture home/runtime and needed sockets/devices"
    echo "live_home_hidden=yes (/home tmpfs; live /home/$SANDBOX_USER absent)"
    echo "session_bus=private dbus-daemon at unix:path=$SANDBOX_RUNTIME/bus; system bus hidden"
    echo "opengl_policy=QSG_RHI_BACKEND=opengl LUCID_RHI_BACKEND=opengl; __EGL_VENDOR_LIBRARY_FILENAMES/VK_ICD_FILENAMES unset; launch-shell.sh NOT invoked"
    echo "mango_probe=disabled (MANGO_INSTANCE_SIGNATURE cleared; exact KIT_INSTANCE_SIGNATURE only)"
    echo "host_focus=$HOST_FOCUS (default off; crosses host Kit IPC only when --host-focus is passed)"
    echo "readiness_deadline=wall-clock ${TIMEOUT}s total; per-call timeouts 2-3s; outer guard $((TIMEOUT + 150))s"
    echo "live_config_used=no"
    echo "parity_fixture=${PARITY_FIXTURE:-<none>}"
    echo "parity_font_family=${PARITY_FAMILY:-<none>}"
    echo "parity_fonts=$PARITY_FONTS"
    echo "parity_wallpaper=$PARITY_WALLPAPER"
    echo "parity_kit_overrides=$PARITY_KIT_OVERRIDES"
    echo "awww_bin=${AWWW_SB:-<none-parity-only>}"
    echo "awww_daemon_bin=${AWWW_DAEMON_SB:-<none-parity-only>}"
    echo "expected_screenshot_dims=${PARITY_EXPECTED_DIMS:-record-only}"
    if [ -d "$FHOME/.local/share/fonts" ]; then
        find "$FHOME/.local/share/fonts" -type f 2>/dev/null | sort | while IFS= read -r ff; do
            echo "parity_font_file=${ff#$FHOME/.local/share/fonts/} sha256=$(sha256sum -- "$ff" | cut -d' ' -f1) bytes=$(wc -c < "$ff")"
        done || true
    fi
} > "$OUT_DIR/manifest.txt"

# Build the bubblewrap argument list.
BWRAP_ARGS=(
    --unshare-user --unshare-pid --unshare-net --unshare-ipc --unshare-uts --unshare-cgroup-try
    --disable-userns --new-session --die-with-parent --clearenv --cap-drop ALL
    --hostname bwliss-reference
    --ro-bind / /
    --tmpfs /home
    --dir /home/bwliss
    --bind "$FHOME" /home/bwliss
    --tmpfs /root
    --tmpfs /run
    --dir /run/user
    --dir "$SANDBOX_RUNTIME"
    --bind "$FRUNTIME" "$SANDBOX_RUNTIME"
    --dir /run/bwliss-host-wayland
    --bind "$HOST_WAYLAND" /run/bwliss-host-wayland/wayland
    --tmpfs /tmp
    --dir /tmp/.X11-unix
    --chmod 1777 /tmp/.X11-unix
    --chmod 1777 /tmp
    --dir /tmp/bwliss-input
    --dir /tmp/bwliss-input/quickshell
    --ro-bind "$QML_ROOT" /tmp/bwliss-input/quickshell
    --dir /tmp/bwliss-tools
    --dir /tmp/bwliss-tools/bin
    --ro-bind "$FBIN" /tmp/bwliss-tools/bin
    --dir /tmp/bwliss-tools/tools
    --dir /tmp/bwliss-out
    --bind "$OUT_DIR" /tmp/bwliss-out
    --tmpfs /var/tmp
    --dev /dev
    --tmpfs /dev/shm
    --chmod 1777 /dev/shm
    --proc /proc
)
if [ -n "$KITWM_PYTHON" ]; then
    BWRAP_ARGS+=(--dir /tmp/bwliss-tools/kit-python --ro-bind "$KITWM_PYTHON" /tmp/bwliss-tools/kit-python)
fi
if [ "${#EXTRA_TOOL_BINDS[@]}" -gt 0 ]; then
    for ((i = 0; i < ${#EXTRA_TOOL_BINDS[@]}; i += 2)); do
        BWRAP_ARGS+=(--ro-bind "${EXTRA_TOOL_BINDS[i]}" "${EXTRA_TOOL_BINDS[i + 1]}")
    done
fi

# Hardware graphics nodes only (never a whole-host /dev bind).
if [ -d /dev/dri ]; then
    BWRAP_ARGS+=(--dir /dev/dri)
    for node in /dev/dri/card* /dev/dri/renderD*; do
        [ -c "$node" ] || continue
        BWRAP_ARGS+=(--dev-bind "$node" "/dev/dri/${node##*/}")
    done
fi
for node in /dev/nvidiactl /dev/nvidia0 /dev/nvidia-uvm /dev/nvidia-uvm-tools /dev/nvidia-modeset /dev/kfd; do
    [ -c "$node" ] || continue
    BWRAP_ARGS+=(--dev-bind "$node" "$node")
done
if [ -d /dev/nvidia-caps ]; then
    BWRAP_ARGS+=(--dir /dev/nvidia-caps)
    for node in /dev/nvidia-caps/*; do
        [ -c "$node" ] || continue
        BWRAP_ARGS+=(--dev-bind "$node" "/dev/nvidia-caps/${node##*/}")
    done
fi

# Explicit clean environment. No live desktop/session variables are inherited.
BWRAP_ARGS+=(
    --setenv HOME /home/bwliss
    --setenv USER "$SANDBOX_USER"
    --setenv LOGNAME "$SANDBOX_USER"
    --setenv SHELL /bin/sh
    --setenv PATH /tmp/bwliss-tools/bin:/usr/local/bin:/usr/bin:/bin
    --setenv LANG C.UTF-8
    --setenv XDG_RUNTIME_DIR "$SANDBOX_RUNTIME"
    --setenv XDG_CONFIG_HOME /home/bwliss/.config
    --setenv XDG_CACHE_HOME /home/bwliss/.cache
    --setenv XDG_DATA_HOME /home/bwliss/.local/share
    --setenv XDG_STATE_HOME /home/bwliss/.local/state
    --setenv XDG_CONFIG_DIRS /home/bwliss/.config-dirs
    --setenv XDG_DATA_DIRS /usr/local/share:/usr/share
    --setenv TMPDIR /tmp
    --setenv XDG_CURRENT_DESKTOP Kit
    --setenv XDG_SESSION_TYPE wayland
    --setenv DBUS_SESSION_BUS_ADDRESS "unix:path=$SANDBOX_RUNTIME/bus"
    --setenv QSG_RHI_BACKEND opengl
    --setenv LUCID_RHI_BACKEND opengl
    --setenv QT_QPA_PLATFORM wayland
    --setenv PYTHONDONTWRITEBYTECODE 1
    --setenv PYTHONUNBUFFERED 1
    --setenv NO_COLOR 1
    --setenv BWLISS_STUB_LOG /tmp/bwliss-out/logs/stubs.log
    --setenv BWLISS_QML_ROOT /tmp/bwliss-input/quickshell
    --setenv BWLISS_NESTED_SOCKET "$NESTED_SOCKET"
    --setenv BWLISS_WINDOW_SIZE "$WINDOW_SIZE"
    --setenv BWLISS_KIT_BIN "$KIT_SB"
    --setenv BWLISS_TALKIT_BIN "$TALKIT_SB"
    --setenv BWLISS_QS_BIN "$QS_SB"
    --setenv BWLISS_GRIM_BIN "$GRIM_SB"
    --setenv BWLISS_DBUS_BIN "$DBUS_SB"
    --setenv BWLISS_PYTHON_BIN "$PYTHON_SB"
    --setenv BWLISS_HOST_WAYLAND /run/bwliss-host-wayland/wayland
    --setenv BWLISS_TIMEOUT "$TIMEOUT"
    --setenv BWLISS_EXPECTED_TARGETS "$INVENTORY_TARGETS"
    --setenv BWLISS_WAIT_HOST_FOCUS "$HOST_FOCUS"
    --setenv BWLISS_SETTINGS_PAGE "$SETTINGS_PAGE"
    --setenv BWLISS_PARITY_FAMILY "$PARITY_FAMILY"
    --setenv BWLISS_PARITY_WALLPAPER "$PARITY_WALLPAPER"
    --setenv BWLISS_AWWW_LOG /tmp/bwliss-out/logs/awww.log
    --setenv BWLISS_PARITY_EXPECTED_DIMS "$PARITY_EXPECTED_DIMS"
)
if [ -n "$KITWM_PYTHON" ]; then
    BWRAP_ARGS+=(--setenv KITWM_PYTHON /tmp/bwliss-tools/kit-python)
else
    BWRAP_ARGS+=(--unsetenv KITWM_PYTHON)
fi
BWRAP_ARGS+=(--chdir /home/bwliss)

# Optional opt-in host-side focus watcher (--host-focus): raises the nested
# winit window by pid on the host Kit compositor so nested presents do not
# starve. Off by default; when off this script never reads or calls host Kit
# IPC. When opted in it uses only the host's KIT_INSTANCE_SIGNATURE socket and
# never enters the sandbox.
HOST_FOCUS_PID=""
: > "$OUT_DIR/logs/host-focus.log"
if [ "$HOST_FOCUS" = 1 ] && [ -n "${KIT_INSTANCE_SIGNATURE:-}" ] && [ -S "${KIT_INSTANCE_SIGNATURE:-}" ] && [ -x "$TALKIT_HOST_REAL" ] && [ -x "$PYTHON_HOST_REAL" ]; then
    (
        set +e
        host_ipc=$KIT_INSTANCE_SIGNATURE
        deadline=$(( $(date +%s) + TIMEOUT + 30 ))
        while [ ! -e "$OUT_DIR/.kit-ready" ] && [ ! -e "$OUT_DIR/.driver-exit" ] && [ "$(date +%s)" -lt "$deadline" ]; do
            sleep 0.2
        done
        if [ -e "$OUT_DIR/.driver-exit" ]; then
            exit 0
        fi
        if [ ! -e "$OUT_DIR/.kit-ready" ]; then
            echo "host focus: kit-ready marker missing; skipping"
            : > "$OUT_DIR/.host-focus-skipped"
            exit 0
        fi
        npid=""
        deadline=$(( $(date +%s) + 30 ))
        while [ -z "$npid" ] && [ ! -e "$OUT_DIR/.driver-exit" ] && [ "$(date +%s)" -lt "$deadline" ]; do
            for cmdline in /proc/[0-9]*/cmdline; do
                [ -r "$cmdline" ] || continue
                cmd=$(tr '\0' ' ' < "$cmdline" 2>/dev/null) || continue
                case "$cmd" in
                    *"--socket $NESTED_SOCKET"*)
                        p=${cmdline#/proc/}
                        npid=${p%/cmdline}
                        break
                        ;;
                esac
            done
            [ -n "$npid" ] || sleep 0.2
        done
        if [ -z "$npid" ]; then
            echo "host focus: nested kitwm host pid not found (socket $NESTED_SOCKET)"
            : > "$OUT_DIR/.host-focus-skipped"
            exit 0
        fi
        echo "host focus: nested kitwm host pid=$npid"
        cid=""
        deadline=$(( $(date +%s) + 30 ))
        while [ -z "$cid" ] && [ ! -e "$OUT_DIR/.driver-exit" ] && [ "$(date +%s)" -lt "$deadline" ]; do
            json=$(/usr/bin/timeout 5 env KIT_INSTANCE_SIGNATURE="$host_ipc" "$TALKIT_HOST_REAL" get all-clients 2>/dev/null) || json=""
            if [ -n "$json" ]; then
                cid=$(printf '%s' "$json" | "$PYTHON_HOST_REAL" -c 'import json,sys
try:
    d=json.load(sys.stdin)
    cs=d.get("clients",[]) if isinstance(d,dict) else d
    want=sys.argv[1]
    for c in cs:
        if str(c.get("pid","")) == want:
            print(c.get("id","")); break
except Exception:
    pass' "$npid" 2>/dev/null) || cid=""
            fi
            [ -n "$cid" ] || sleep 0.3
        done
        if [ -n "$cid" ]; then
            /usr/bin/timeout 5 env KIT_INSTANCE_SIGNATURE="$host_ipc" "$TALKIT_HOST_REAL" dispatch focusid "$cid" >/dev/null 2>&1 || true
            echo "host focus: focused host client id=$cid pid=$npid"
            : > "$OUT_DIR/.host-focused"
        else
            echo "host focus: host client for pid=$npid not found"
            : > "$OUT_DIR/.host-focus-skipped"
        fi
    ) >> "$OUT_DIR/logs/host-focus.log" 2>&1 &
    HOST_FOCUS_PID=$!
else
    if [ "$HOST_FOCUS" = 1 ]; then
        echo "host focus: skipped (no host KIT_INSTANCE_SIGNATURE socket)" >> "$OUT_DIR/logs/host-focus.log"
    else
        echo "host focus: disabled by default (pass --host-focus to opt in; no host IPC used)" >> "$OUT_DIR/logs/host-focus.log"
    fi
    : > "$OUT_DIR/.host-focus-skipped"
fi

cleanup_outer() {
    if [ -n "${HOST_FOCUS_PID:-}" ]; then
        : > "$OUT_DIR/.driver-exit" 2>/dev/null || true
        kill "$HOST_FOCUS_PID" 2>/dev/null || true
        wait "$HOST_FOCUS_PID" 2>/dev/null || true
        HOST_FOCUS_PID=""
    fi
}
trap cleanup_outer EXIT
trap 'cleanup_outer; exit 130' INT TERM

log "starting sandbox: input=$QML_ROOT out=$OUT_DIR window=$WINDOW_SIZE timeout=${TIMEOUT}s"
set +e
"$TIMEOUT_BIN" --kill-after=5 "$((TIMEOUT + 150))" "$BWRAP_BIN" "${BWRAP_ARGS[@]}" \
    -- /bin/sh /tmp/bwliss-out/driver.sh > "$OUT_DIR/logs/sandbox.log" 2>&1
BWRAP_RC=$?
set -e
: > "$OUT_DIR/.driver-exit"
cleanup_outer

# Capture final fixture hashes and compute changes.
(
    cd -- "$FHOME"
    find . -type f -exec sha256sum {} + | sort -k2
) > "$OUT_DIR/fixture-after.txt"
diff -u "$OUT_DIR/fixture-before.txt" "$OUT_DIR/fixture-after.txt" > "$OUT_DIR/fixture-changes.txt" 2>&1 || true

# Normalize and compare IPC inventories.
normalize_ipc() {
    "$PYTHON_HOST_REAL" - "$1" "$2" <<'PY'
import re, sys
src, dst = sys.argv[1], sys.argv[2]
ansi = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")
targets = {}
cur = None
for raw in open(src, "r", encoding="utf-8", errors="replace"):
    line = ansi.sub("", raw).rstrip("\r\n")
    m = re.match(r"^\s*target\s+(\S+)\s*$", line)
    if m:
        cur = m.group(1)
        targets.setdefault(cur, set())
        continue
    m = re.match(r"^\s*function\s+(.+?)\s*$", line)
    if m and cur is not None:
        targets[cur].add(" ".join(m.group(1).split()))
with open(dst, "w", encoding="utf-8") as out:
    for name in sorted(targets):
        out.write("target %s\n" % name)
        for sig in sorted(targets[name]):
            out.write("  function %s\n" % sig)
print(len(targets))
PY
}

FAIL=0
fail_reason() { FAIL=1; printf 'FAIL: %s\n' "$*" >&2; }

if [ "$BWRAP_RC" -ne 0 ]; then
    fail_reason "sandbox driver exited rc=$BWRAP_RC (see logs/sandbox.log and driver-status.txt)"
fi
if [ ! -f "$OUT_DIR/bar.png" ] || [ ! -s "$OUT_DIR/bar.png" ]; then
    fail_reason "missing/empty bar.png"
fi
if [ ! -f "$OUT_DIR/configure.png" ] || [ ! -s "$OUT_DIR/configure.png" ]; then
    fail_reason "missing/empty configure.png"
fi
if [ ! -f "$OUT_DIR/ipc-show.txt" ] || [ ! -s "$OUT_DIR/ipc-show.txt" ]; then
    fail_reason "missing/empty ipc-show.txt"
fi

# Screenshot dimensions: always recorded; asserted against the requested
# window size in parity mode (the driver already retries mismatches).
BAR_DIMENSIONS=""
CONFIGURE_DIMENSIONS=""
for shot_file in bar.png configure.png; do
    if [ -f "$OUT_DIR/$shot_file" ] && [ -s "$OUT_DIR/$shot_file" ]; then
        dims=$(parity_png_dims "$OUT_DIR/$shot_file" || true)
        case "$shot_file" in
            bar.png) BAR_DIMENSIONS=$dims ;;
            configure.png) CONFIGURE_DIMENSIONS=$dims ;;
        esac
        if [ -n "$PARITY_FIXTURE" ] && [ "$dims" != "$WINDOW_SIZE" ]; then
            fail_reason "$shot_file dimensions ${dims:-unreadable} != requested window_size=$WINDOW_SIZE"
        fi
    fi
done

# Font evidence (parity mode): the in-sandbox fc-match section must resolve
# the prefs fontFamily to a seeded font file under /home/bwliss.
FONT_EVIDENCE=missing
if [ -n "$PARITY_FIXTURE" ]; then
    if [ -f "$OUT_DIR/logs/fonts.txt" ] \
        && awk '/^fc-match:/{flag=1;next} /^fc-list:/{flag=0} flag' "$OUT_DIR/logs/fonts.txt" \
            | grep -q '/home/bwliss/.local/share/fonts/'; then
        FONT_EVIDENCE=present
    else
        fail_reason "parity font evidence missing: logs/fonts.txt fc-match does not resolve '${PARITY_FAMILY}' to a seeded font under /home/bwliss/.local/share/fonts/"
    fi
elif [ -f "$OUT_DIR/logs/fonts.txt" ]; then
    FONT_EVIDENCE=present
fi

# Optional blank-frame check when ImageMagick is available.
if [ -x /usr/bin/magick ]; then
    for shot_file in bar.png configure.png; do
        if [ -f "$OUT_DIR/$shot_file" ] && [ -s "$OUT_DIR/$shot_file" ]; then
            sd=$(/usr/bin/magick "$OUT_DIR/$shot_file" -colorspace Gray -format '%[fx:standard_deviation]' info: 2>/dev/null || true)
            case "$sd" in
                ''|*[!0-9.eE+-]*) ;;
                *)
                    if awk -v v="$sd" 'BEGIN { exit !(v < 0.002) }'; then
                        fail_reason "$shot_file looks blank/constant (stddev=$sd)"
                    fi
                    ;;
            esac
        fi
    done
fi

ACTUAL_TARGETS=0
IPC_MATCH=no
if [ -f "$OUT_DIR/ipc-show.txt" ] && [ -s "$OUT_DIR/ipc-show.txt" ]; then
    ACTUAL_TARGETS=$(normalize_ipc "$OUT_DIR/ipc-show.txt" "$OUT_DIR/ipc-show.normalized.txt")
    normalize_ipc "$IPC_INVENTORY" "$OUT_DIR/ipc-inventory.normalized.txt" >/dev/null
    if diff -u "$OUT_DIR/ipc-inventory.normalized.txt" "$OUT_DIR/ipc-show.normalized.txt" > "$OUT_DIR/ipc-diff.txt" 2>&1; then
        IPC_MATCH=yes
        : > "$OUT_DIR/ipc-diff.txt"
    else
        fail_reason "IPC inventory mismatch (see ipc-diff.txt)"
    fi
fi

{
    if [ "$FAIL" = 0 ]; then echo "result=PASS"; else echo "result=FAIL"; fi
    echo "bwrap_rc=$BWRAP_RC"
    echo "host_focus=$HOST_FOCUS"
    echo "input_root=$INPUT_ROOT"
    echo "qml_root=$QML_ROOT"
    echo "ipc_inventory=$IPC_INVENTORY"
    echo "ipc_inventory_targets=$INVENTORY_TARGETS"
    echo "ipc_actual_targets=$ACTUAL_TARGETS"
    echo "ipc_match=$IPC_MATCH"
    echo "window_size=$WINDOW_SIZE"
    echo "settings_page=${SETTINGS_PAGE:-toggle}"
    echo "parity_fixture=${PARITY_FIXTURE:-<none>}"
    echo "parity_font_family=${PARITY_FAMILY:-<none>}"
    echo "parity_fonts=$PARITY_FONTS"
    echo "parity_wallpaper=$PARITY_WALLPAPER"
    echo "parity_kit_overrides=$PARITY_KIT_OVERRIDES"
    if [ -n "$PARITY_FIXTURE" ] && [ "$PARITY_WALLPAPER" != none ]; then
        echo "wallpaper_display=awww-daemon-via-fixture-stub (see logs/awww.log)"
    else
        echo "wallpaper_display=none"
    fi
    echo "bar_dimensions=${BAR_DIMENSIONS:-unknown}"
    echo "configure_dimensions=${CONFIGURE_DIMENSIONS:-unknown}"
    echo "font_evidence=$FONT_EVIDENCE"
    for f in bar.png configure.png ipc-show.txt; do
        if [ -f "$OUT_DIR/$f" ]; then
            echo "$f=present bytes=$(wc -c < "$OUT_DIR/$f") sha256=$(sha256sum "$OUT_DIR/$f" | cut -d' ' -f1)"
        else
            echo "$f=missing"
        fi
    done
    echo "fixture_changes=$(wc -l < "$OUT_DIR/fixture-changes.txt" 2>/dev/null || echo 0)"
    echo "evidence=$OUT_DIR"
} > "$OUT_DIR/summary.txt"

log "summary: $OUT_DIR/summary.txt"
if [ -f "$OUT_DIR/driver-status.txt" ]; then
    sed 's/^/[driver-status] /' "$OUT_DIR/driver-status.txt" >&2 || true
fi
cat "$OUT_DIR/summary.txt"
[ "$FAIL" = 0 ]
