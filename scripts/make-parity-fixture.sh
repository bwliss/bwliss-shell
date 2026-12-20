#!/usr/bin/env bash
# make-parity-fixture.sh — build a shared parity fixture from live Lucid config.
#
# Explicit opt-in creator for the paired inputs used by:
#   scripts/test-reference.sh --parity-fixture DIR
#   scripts/test-nested.sh    --parity-fixture DIR
#
# The output directory is a self-contained fixture (format 1, see
# scripts/parity-fixture-common.sh). Only an allowlist of files is read from
# the live home — never the whole home — and the live home is never written.
# Stored text has the live home prefix rewritten to the literal token @HOME@;
# each harness rewrites @HOME@ to its own private fixture home when seeding,
# so one fixture drives both harnesses faithfully. No session/desktop tools
# are contacted: font discovery uses read-only fc-list queries, and nothing
# here signals or queries the running compositor or shell.
#
# Sanitization (applied to every copied JSON payload, recursively):
#   * any key matching secret|token|password|passwd|credential|api-key style
#     names is dropped;
#   * *Cmd keys (gameMode*Cmd) are blanked and startupApps/startupEnv are
#     reset to "[]", so no live command strings enter a fixture;
#   * luciddocks pinned commands are replaced with /usr/bin/true (dock icons
#     and names are kept; launch behaviour is a harness convenience, not part
#     of the visual state, and inert commands cannot launch host binaries
#     from inside a fixture);
#   * the widget board seeded for Bwliss (.config/bwliss/widgets.json) is
#     derived from the Lucid board (.config/quickshell/lucidwidgets/
#     widgets.json) whenever that exists, never copied independently: Lucid
#     reads only its own board while Bwliss reads its own copy first, and
#     the live Bwliss copy legitimately diverges after cards are dragged
#     in Bwliss, which would otherwise seed the paired harnesses with
#     different Glance/GitHub positions. The live Bwliss file is left
#     untouched; a Bwliss-only board (no Lucid board) is copied as-is;
#   * every remaining string has the live home prefix replaced by @HOME@;
#   * the copied wallpaper's own pointers (luciddocks/wallpaper.json
#     current, cache current_wallpaper/current_live_wallpaper) are rewritten
#     to the fixture location @HOME@/Pictures/Wallpapers/<name>, wherever
#     the live image actually lives.
#   Files outside the allowlist (desktop icon positions, emoji state, key
#   state, browser/app state, caches other than the listed ones, ...) are
#   never read.
#
# Fonts: font files are copied for the families named by the live prefs
# (fontFamily, envAppFont, envDocumentFont, envMonoFont) that fontconfig
# resolves inside the live ~/.local/share/fonts, plus ~/.local/share/fonts/
# AlloVariable.ttf when present, plus each --font-file. System fonts are not
# copied (both sandboxes can already read /usr/share/fonts). Caps: 256 auto
# files / 128 MiB total auto fonts, 64 MiB per --font-file, 64 MiB wallpaper.
#
# Kit styling: the live ~/.config/kit/lucid_overrides.py is copied only if it
# is pure styling (no autostart/spawn/exec, no /home/ paths, no file IO);
# otherwise kit_overrides=no is recorded and no overrides are seeded. The
# generated kit/config.py is the shared base (tests/fixtures/kit/config.py)
# plus an @HOME@-rewritten import of the overrides file; the full live
# ~/.config/kit/config.py is never copied (it contains autostart/binds).
#
# Exit status: 0 fixture created and self-validated, 2 usage/unsafe/refused,
# 1 creation or validation failure.
set -uo pipefail
umask 077

REPO=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
# shellcheck disable=SC1091
source "$REPO/scripts/parity-fixture-common.sh"

OUT=""
LIVE_HOME=""
NO_WALLPAPER=0
NO_KIT=0
FONT_FILES=()

usage() {
  cat <<'EOF'
usage: scripts/make-parity-fixture.sh --out DIR [options]

Create a shared parity fixture (format 1) from live Lucid configuration.
Read-only: the live home is never modified and no session tools are used.

Required:
  --out DIR            New fixture directory (must not exist, or be an
                       existing empty directory). Created with mode 700.

Options:
  --home DIR           Home to snapshot (default: $HOME). Absolute path.
                       Only allowlisted files under it are read.
  --font-file PATH     Extra font file to copy into
                       home/.local/share/fonts/ (repeatable, absolute path,
                       max 64 MiB). Auto-copied user fonts (Allo Variable,
                       Geist, Inter, ...) need no flag.
  --no-wallpaper       Do not copy the current wallpaper image.
  --no-kit             Do not generate kit/config.py / copy kit overrides.
  -h, --help           Show this help.

Then run the SAME fixture on both sides, at the SAME requested size, e.g.:
  scripts/test-reference.sh --input-root DIR --parity-fixture FIXTURE \
      --window-size 1920x1080
  scripts/test-nested.sh --parity-fixture FIXTURE --window-size 1920x1080
Note: screencopy buffers follow the host winit window geometry (the host
compositor tiles the nested window), so --window-size sets the nested
logical size while PNG buffers may follow the host-native size. On this
host, request the native 1920x1080 for the parity dimension assertion.

No live paths, secrets, or unrelated home content are stored: text payloads
carry @HOME@ instead of the live home prefix, secret-like keys are dropped,
command keys are blanked, and dock pinned commands become /usr/bin/true.
EOF
}

die() { printf 'make-parity-fixture: %s\n' "$*" >&2; exit 2; }

while [ $# -gt 0 ]; do
  case "$1" in
    --out) [ $# -ge 2 ] || die "--out needs a value"; OUT=$2; shift 2 ;;
    --home) [ $# -ge 2 ] || die "--home needs a value"; LIVE_HOME=$2; shift 2 ;;
    --font-file) [ $# -ge 2 ] || die "--font-file needs a value"; FONT_FILES+=("$2"); shift 2 ;;
    --no-wallpaper) NO_WALLPAPER=1; shift ;;
    --no-kit) NO_KIT=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) die "unknown argument: $1 (try --help)" ;;
  esac
done

[ -n "$OUT" ] || die "--out is required"
case "$OUT" in
  /*) ;;
  *) OUT=$(pwd)/$OUT ;;
esac
if [ -z "$LIVE_HOME" ]; then
  LIVE_HOME=${HOME:-}
fi
[ -n "$LIVE_HOME" ] || die "no live home known; pass --home DIR"
case "$LIVE_HOME" in
  /*) ;;
  *) die "--home must be an absolute path: $LIVE_HOME" ;;
esac
[ -d "$LIVE_HOME" ] || die "--home is not a directory: $LIVE_HOME"
LIVE_HOME=$(realpath -e -- "$LIVE_HOME")
case "$OUT" in
  "$LIVE_HOME"|"$LIVE_HOME"/*)
    die "--out must not be inside the live home being snapshotted: $OUT" ;;
esac

PY=$(parity_python) || die "python3 not found"
[ -x "$PY" ] || die "python3 is not executable: $PY"

for f in ${FONT_FILES[@]+"${FONT_FILES[@]}"}; do
  case "$f" in
    /*) ;;
    *) die "--font-file must be an absolute path: $f" ;;
  esac
  [ -f "$f" ] && [ ! -L "$f" ] || die "--font-file is not a regular file: $f"
done

if [ -e "$OUT" ]; then
  if [ -d "$OUT" ] && [ -z "$(ls -A -- "$OUT" 2>/dev/null)" ]; then
    : # existing empty directory is accepted
  else
    die "--out already exists and is not an empty directory: $OUT"
  fi
else
  mkdir -m 700 -- "$OUT" || die "cannot create --out directory: $OUT"
fi
OUT=$(realpath -e -- "$OUT")

# Build the fixture payload. All copying/sanitizing is done by one python
# program so the allowlist and rewriting live in exactly one place.
"$PY" - "$LIVE_HOME" "$OUT" "$REPO" "$NO_WALLPAPER" "$NO_KIT" \
  ${FONT_FILES[@]+"${FONT_FILES[@]:-}"} <<'PY'
import json, os, re, shutil, subprocess, sys

live_home, out_root, repo = sys.argv[1], sys.argv[2], sys.argv[3]
no_wallpaper = sys.argv[4] == "1"
no_kit = sys.argv[5] == "1"
extra_fonts = [a for a in sys.argv[6:] if a]

def fail(msg):
    print(f"make-parity-fixture: {msg}", file=sys.stderr)
    sys.exit(2)

DENY_KEY = re.compile(r"secret|token|password|passwd|credential|api[_-]?key|access[_-]?key|private[_-]?key", re.I)
BLANK_CMD_KEYS = {"gamemodeoncmd", "gamemodeoffcmd", "gamemodestatuscmd"}
LIST_KEYS = {"startupapps", "startupenv"}

def sanitize(node, key=""):
    if isinstance(node, dict):
        out = {}
        for k, v in node.items():
            if DENY_KEY.search(k):
                continue
            lk = k.lower()
            if lk in BLANK_CMD_KEYS:
                out[k] = ""
            elif lk in LIST_KEYS and isinstance(v, str):
                out[k] = "[]"
            else:
                out[k] = sanitize(v, k)
        return out
    if isinstance(node, list):
        return [sanitize(v, key) for v in node]
    if isinstance(node, str):
        return node.replace(live_home, "@HOME@")
    return node

def load_json(rel):
    path = os.path.join(live_home, rel)
    if not os.path.isfile(path):
        return None
    try:
        return json.loads(open(path, encoding="utf-8").read())
    except Exception as exc:
        fail(f"live file is not valid JSON ({rel}): {exc}")

def write_text(rel, text):
    dst = os.path.join(out_root, rel)
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    with open(dst, "w", encoding="utf-8", newline="") as fh:
        fh.write(text)

def write_json(rel, obj):
    write_text(rel, json.dumps(sanitize(obj), indent=2, sort_keys=True) + "\n")

def copy_file(src, rel, cap=None):
    size = os.path.getsize(src)
    if cap is not None and size > cap:
        fail(f"file exceeds size cap ({size} > {cap}): {src}")
    dst = os.path.join(out_root, rel)
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    shutil.copyfile(src, dst)
    return size

# --- required lucid prefs (abort if absent/invalid) -------------------------
prefs_rel = ".config/quickshell/lucidprefs/prefs.json"
prefs = load_json(prefs_rel)
if prefs is None:
    fail(f"required live prefs missing: {os.path.join(live_home, prefs_rel)} (pass --home DIR)")
if not isinstance(prefs, dict):
    fail("live lucidprefs/prefs.json must be a JSON object")
write_json("home/" + prefs_rel, prefs)
font_family = prefs.get("fontFamily") if isinstance(prefs.get("fontFamily"), str) else ""

# --- optional JSON payloads ---------------------------------------------------
for rel in [
    ".config/quickshell/lucidprefs/titlebar.json",
    ".config/quickshell/lucidbar/blur.json",
    ".config/quickshell/lucidwidgets/widgets.json",
    ".config/bwliss/preferences.json",
    ".cache/quickshell/matugen.json",
    ".cache/quickshell/lucid-weather.json",
]:
    obj = load_json(rel)
    if obj is not None:
        write_json("home/" + rel, obj)

# --- widget board: one canonical board for both sides -------------------------
# Lucid reads only lucidwidgets/widgets.json; Bwliss reads its own
# bwliss/widgets.json first and only falls back to the Lucid board. The
# live Bwliss copy legitimately diverges once a user drags cards in
# Bwliss (observed 2026-12-19: glance wy 79->102, github wy 748->824,
# calendar wy 199->200), so copying both verbatim seeds the paired
# harnesses with different positions despite "shared inputs". For parity
# the Lucid board is the canonical shared input: seed Bwliss's copy from
# it (sanitized identically) whenever the Lucid board exists. Live files
# are never written; a Bwliss-only board (no Lucid board) is copied as-is.
lucid_board = load_json(".config/quickshell/lucidwidgets/widgets.json")
if lucid_board is not None:
    write_json("home/.config/bwliss/widgets.json", lucid_board)
else:
    bwliss_board = load_json(".config/bwliss/widgets.json")
    if bwliss_board is not None:
        write_json("home/.config/bwliss/widgets.json", bwliss_board)

# Pinned dock apps: keep names/icons/ids, inert commands only.
pinned = load_json(".config/quickshell/luciddocks/pinned.json")
if pinned is not None:
    pinned = sanitize(pinned)
    if isinstance(pinned, dict) and isinstance(pinned.get("pinnedApps"), list):
        for app in pinned["pinnedApps"]:
            if isinstance(app, dict) and "command" in app:
                app["command"] = "/usr/bin/true"
    write_text("home/.config/quickshell/luciddocks/pinned.json",
               json.dumps(pinned, indent=2, sort_keys=True) + "\n")

# --- single-line cache files + wallpaper -------------------------------------
wallpaper_name = "none"
wallpaper_src = None
wp_json = load_json(".config/quickshell/luciddocks/wallpaper.json")
if wp_json is not None:
    write_json("home/.config/quickshell/luciddocks/wallpaper.json", wp_json)
    cur = wp_json.get("current") if isinstance(wp_json, dict) else None
    if isinstance(cur, str) and cur:
        wallpaper_src = cur
for name in ["current_wallpaper", "current_theme", "current_mode", "current_live_wallpaper"]:
    src = os.path.join(live_home, ".cache", name)
    if os.path.isfile(src) and not os.path.islink(src):
        text = open(src, encoding="utf-8", errors="replace").read().replace(live_home, "@HOME@")
        write_text(f"home/.cache/{name}", text)
        if name == "current_wallpaper" and wallpaper_src is None:
            first = text.strip().splitlines()[0] if text.strip() else ""
            if first:
                wallpaper_src = first.replace("@HOME@", live_home)

if not no_wallpaper and wallpaper_src:
    src = wallpaper_src if os.path.isabs(wallpaper_src) else os.path.join(live_home, wallpaper_src)
    if not os.path.isfile(src):
        fail(f"live wallpaper referenced but missing: {src} (pass --no-wallpaper to skip)")
    wallpaper_name = os.path.basename(src)
    copy_file(src, f"home/Pictures/Wallpapers/{wallpaper_name}", cap=64 * 1024 * 1024)
    # The image now lives at Pictures/Wallpapers/<name> in the fixture, but
    # the already-written pointer files still name the live location (which
    # may be outside Pictures/Wallpapers, relative, or an absolute path
    # outside the live home that sanitization left untouched). Rewrite
    # every form of that pointer to the fixture location so both harnesses
    # display the copied image. current_live_wallpaper lines naming other
    # files (e.g. a live-video frame) are left alone.
    new_pointer = f"@HOME@/Pictures/Wallpapers/{wallpaper_name}"
    old_pointers = {src, wallpaper_src,
                    src.replace(live_home, "@HOME@"),
                    wallpaper_src.replace(live_home, "@HOME@")}
    for rel in ["home/.config/quickshell/luciddocks/wallpaper.json",
                "home/.cache/current_wallpaper",
                "home/.cache/current_live_wallpaper"]:
        dst = os.path.join(out_root, rel)
        if not os.path.isfile(dst):
            continue
        text = open(dst, encoding="utf-8", errors="replace").read()
        new_text = text
        for old in old_pointers:
            if old and old != new_pointer:
                new_text = new_text.replace(old, new_pointer)
        if new_text != text:
            write_text(rel, new_text)

# --- fonts ---------------------------------------------------------------------
fonts_root = os.path.join(live_home, ".local/share/fonts")
font_files = {}  # dest rel -> src path
def add_font(src, why):
    if not os.path.isfile(src) or os.path.islink(src):
        fail(f"font file is not a regular non-symlink file ({why}): {src}")
    try:
        rel_under_home = os.path.relpath(src, fonts_root)
    except ValueError:
        rel_under_home = None
    if rel_under_home is not None and not rel_under_home.startswith(".."):
        dest = f"home/.local/share/fonts/{rel_under_home}"
    else:
        dest = f"home/.local/share/fonts/{os.path.basename(src)}"
    if dest in font_files and font_files[dest] != src:
        fail(f"two font sources map to fixture path {dest}: {font_files[dest]} and {src}")
    font_files[dest] = src

allo = os.path.join(fonts_root, "AlloVariable.ttf")
if os.path.isfile(allo):
    add_font(allo, "Allo Variable default")

families = []
for key in ["fontFamily", "envAppFont", "envDocumentFont", "envMonoFont"]:
    v = prefs.get(key)
    if isinstance(v, str) and v and v not in families:
        families.append(v)
auto_count = 0
auto_bytes = 0
for fam in families:
    try:
        out = subprocess.run(["fc-list", "-f", "%{file}\n", fam],
                             capture_output=True, text=True, timeout=20)
        paths = [ln.strip() for ln in out.stdout.splitlines() if ln.strip()]
    except Exception:
        paths = []
    for p in paths:
        if not (p == fonts_root or p.startswith(fonts_root + os.sep)):
            continue  # system font: available in both sandboxes already
        if p in font_files.values():
            continue
        auto_count += 1
        if auto_count > 256:
            fail("auto-discovered user fonts exceed 256 files cap (pass fewer --font-file values)")
        auto_bytes += os.path.getsize(p) if os.path.isfile(p) else 0
        if auto_bytes > 128 * 1024 * 1024:
            fail("auto-discovered user fonts exceed 128 MiB cap")
        add_font(p, f"family {fam!r}")
for src in extra_fonts:
    add_font(src, "--font-file")
    if os.path.getsize(src) > 64 * 1024 * 1024:
        fail(f"--font-file exceeds 64 MiB cap: {src}")
for dest, src in sorted(font_files.items()):
    copy_file(src, dest)

# --- kit styling ---------------------------------------------------------------
kit_overrides = "no"
if not no_kit:
    overrides_src = os.path.join(live_home, ".config/kit/lucid_overrides.py")
    base_src = os.path.join(repo, "tests/fixtures/kit/config.py")
    if not os.path.isfile(base_src):
        fail(f"shared kit base config missing: {base_src}")
    snippet = ""
    if os.path.isfile(overrides_src):
        text = open(overrides_src, encoding="utf-8", errors="strict").read()
        bad = re.search(r"autostart|spawn|exec\s*\(|os\.system|subprocess|open\s*\(|/home/", text)
        if bad:
            print(f"make-parity-fixture: WARNING: live lucid_overrides.py matched "
                  f"{bad.group(0)!r}; skipping kit overrides (kit_overrides=no)", file=sys.stderr)
        else:
            write_text("kit/lucid_overrides.py", text.replace(live_home, "@HOME@"))
            kit_overrides = "yes"
            snippet = (
                "\n\n# Parity fixture: live Lucid styling overrides (sanitized).\n"
                "try:\n"
                "    import importlib.util as _ilu\n"
                "    _spec = _ilu.spec_from_file_location(\n"
                "        \"lucid_overrides\", \"@HOME@/.config/kit/lucid_overrides.py\")\n"
                "    if _spec is not None:\n"
                "        _mod = _ilu.module_from_spec(_spec)\n"
                "        _spec.loader.exec_module(_mod)\n"
                "        _mod.apply(kit)\n"
                "except Exception:\n"
                "    pass\n"
            )
    base = open(base_src, encoding="utf-8").read()
    # Drop the base fixture's mid-file kit.apply(): in the reference sandbox
    # apply() waits for the compositor IPC answer and can time out during
    # slow renderer init ("compositor did not answer"), leaving a config
    # error card. The reference harness's own minimal config calls no
    # apply() at all (kitwm applies the collected settings at load end), so
    # the shared parity config follows the same pattern: base calls, then
    # the overrides snippet, no explicit apply().
    base_lines = [ln for ln in base.splitlines() if ln.strip() != "kit.apply()"]
    write_text("kit/config.py", "\n".join(base_lines).rstrip() + "\n" + snippet)

# --- manifest ------------------------------------------------------------------
import hashlib
payload = []
for dirpath, _dirs, filenames in os.walk(out_root):
    for name in filenames:
        rel = os.path.relpath(os.path.join(dirpath, name), out_root)
        if rel == "parity-fixture.txt":
            continue
        data = open(os.path.join(dirpath, name), "rb").read()
        payload.append((rel, hashlib.sha256(data).hexdigest(), len(data)))
payload.sort()
lines = [
    "format=1",
    f"font_family={font_family}",
    f"wallpaper_name={wallpaper_name}",
    f"kit_overrides={kit_overrides}",
    "sanitized=home_prefix=@HOME@,deny_secret_keys,blank_cmd_keys,pinned_commands=/usr/bin/true,widget_board=lucid_canonical",
]
lines += [f"file {rel} {sha} {size}" for rel, sha, size in payload]
write_text("parity-fixture.txt", "\n".join(lines) + "\n")
print(f"make-parity-fixture: wrote {len(payload)} payload files to {out_root}")
print(f"make-parity-fixture: font_family={font_family!r} wallpaper={wallpaper_name!r} kit_overrides={kit_overrides}")
PY
rc=$?
# The heredoc python word-splitting above can inject an empty string when no
# --font-file is given; stray empty font args are filtered in python. Any
# other failure is a creation failure.
if [ "$rc" -ne 0 ]; then
  printf 'make-parity-fixture: fixture creation failed (rc=%s); inspect %s\n' "$rc" "$OUT" >&2
  exit 1
fi

# Self-validate with the shared validator (same check the harnesses run).
if ! parity_validate_fixture "$OUT" >/dev/null; then
  printf 'make-parity-fixture: created fixture failed validation: %s\n' "$OUT" >&2
  exit 1
fi
echo "make-parity-fixture: validated $OUT"
echo "make-parity-fixture: use with --parity-fixture $OUT on both harnesses"
