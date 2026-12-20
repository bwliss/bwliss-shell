# parity-fixture-common.sh — shared validation/seeding for parity fixtures.
#
# Sourced (never executed) by scripts/test-reference.sh, scripts/test-nested.sh
# and scripts/make-parity-fixture.sh. Creates no files on source.
#
# Fixture format v1 (created by scripts/make-parity-fixture.sh):
#   <fixture>/parity-fixture.txt                 manifest (format=1, hashes)
#   <fixture>/home/.config/...                   allowlisted home files with the
#                                                live home prefix replaced by
#                                                the literal token @HOME@
#   <fixture>/home/.local/share/fonts/...        copied font files (binary)
#   <fixture>/home/Pictures/Wallpapers/<image>   copied current wallpaper
#   <fixture>/kit/config.py                      generated safe shared Kit config
#   <fixture>/kit/lucid_overrides.py             optional sanitized styling only
#
# Manifest lines: key=value scalars plus one line per payload file:
#   file <relative/path> <sha256> <bytes>
# Payload paths are relative to the fixture root and must start with home/ or
# kit/. The validator recomputes every hash, rejects symlinks and unlisted
# files, and rejects any remaining "/home/" prefix in text payloads (the only
# home reference allowed in stored text is the @HOME@ token).
#
# Seeding rewrites @HOME@ to the harness fixture home. For test-reference.sh
# the rewrite target is the in-sandbox HOME (/home/bwliss) while files are
# physically written under the host fixture home; for test-nested.sh both are
# the same private HOME. Text payloads are *.json, *.py, *.txt and the
# single-line cache files current_wallpaper/current_theme/current_mode/
# current_live_wallpaper — everything else is copied byte-for-byte.

parity_python() {
    if [ -n "${PARITY_PYTHON:-}" ] && [ -x "${PARITY_PYTHON:-}" ]; then
        printf '%s\n' "$PARITY_PYTHON"
    elif [ -x /usr/bin/python3 ]; then
        printf '%s\n' /usr/bin/python3
    else
        command -v python3 2>/dev/null || return 1
    fi
}

# parity_validate_fixture DIR
# On success prints summary lines (font_family=..., files=N, fonts=N,
# wallpaper_name=...) to stdout and returns 0. On failure prints a reason to
# stderr and returns 2.
parity_validate_fixture() {
    local dir=${1:-} py
    py=$(parity_python) || { printf 'parity-fixture: python3 not found\n' >&2; return 2; }
    [ -n "$dir" ] || { printf 'parity-fixture: empty fixture directory\n' >&2; return 2; }
    "$py" - "$dir" <<'PY'
import hashlib, json, os, re, sys

root = sys.argv[1]
def fail(msg):
    print(f"parity-fixture: {msg}", file=sys.stderr)
    sys.exit(2)

if not os.path.isdir(root):
    fail(f"fixture is not a directory: {root}")
manifest_path = os.path.join(root, "parity-fixture.txt")
if not os.path.isfile(manifest_path):
    fail(f"missing manifest: {manifest_path}")

scalars = {}
listed = []  # (relpath, sha256, size)
for raw in open(manifest_path, encoding="utf-8", errors="strict"):
    line = raw.rstrip("\r\n")
    if not line or line.startswith("#"):
        continue
    m = re.match(r"^file\s+(\S+)\s+([0-9a-f]{64})\s+(\d+)\s*$", line)
    if m:
        listed.append((m.group(1), m.group(2), int(m.group(3))))
        continue
    if "=" in line:
        k, v = line.split("=", 1)
        scalars[k.strip()] = v.strip()
        continue
    fail(f"unparsable manifest line: {line!r}")

if scalars.get("format") != "1":
    fail("manifest format must be 1 (create with scripts/make-parity-fixture.sh)")
if not listed:
    fail("manifest lists no payload files")

TEXT_SUFFIXES = (".json", ".py", ".txt")
TEXT_BASENAMES = {"current_wallpaper", "current_theme", "current_mode", "current_live_wallpaper"}
listed_rels = []
for rel, sha, size in listed:
    norm = os.path.normpath(rel)
    if norm != rel or rel.startswith("/") or rel.startswith("../") or "/../" in rel:
        fail(f"unsafe payload path in manifest: {rel!r}")
    if not (rel.startswith("home/") or rel.startswith("kit/")):
        fail(f"payload path must start with home/ or kit/: {rel!r}")
    listed_rels.append(rel)
    path = os.path.join(root, rel)
    # Reject symlinks on every path component below the fixture root.
    cur = root
    for part in rel.split("/"):
        cur = os.path.join(cur, part)
        if os.path.islink(cur):
            fail(f"symlink in fixture payload path: {rel}")
    if not os.path.isfile(path):
        fail(f"listed payload missing: {rel}")
    data = open(path, "rb").read()
    if len(data) != size:
        fail(f"payload size mismatch for {rel}: manifest {size}, actual {len(data)}")
    digest = hashlib.sha256(data).hexdigest()
    if digest != sha:
        fail(f"payload sha256 mismatch for {rel}")
    is_text = rel.endswith(TEXT_SUFFIXES) or os.path.basename(rel) in TEXT_BASENAMES
    if is_text:
        text = data.decode("utf-8", errors="replace")
        if "/home/" in text:
            fail(f"text payload still contains an absolute /home/ path: {rel} "
                 "(live home prefix must be stored as @HOME@)")

# No unlisted payload files anywhere under the fixture root.
actual = set()
for dirpath, dirnames, filenames in os.walk(root):
    for d in dirnames:
        if os.path.islink(os.path.join(dirpath, d)):
            fail(f"symlinked directory in fixture: {os.path.join(dirpath, d)}")
    for name in filenames:
        rel = os.path.relpath(os.path.join(dirpath, name), root)
        actual.add(rel)
extra = actual - set(listed_rels) - {"parity-fixture.txt"}
if extra:
    fail(f"unlisted files in fixture (manifest must list every payload): {sorted(extra)[:5]}")

required = "home/.config/quickshell/lucidprefs/prefs.json"
if required not in listed_rels:
    fail(f"manifest must list required prefs file: {required}")
prefs = json.loads(open(os.path.join(root, required), encoding="utf-8").read())
if not isinstance(prefs, dict):
    fail("lucidprefs/prefs.json must be a JSON object")
fam = prefs.get("fontFamily")
fam = fam if isinstance(fam, str) else ""
manifest_fam = scalars.get("font_family", "")
if manifest_fam and fam and manifest_fam != fam:
    fail(f"manifest font_family {manifest_fam!r} != prefs fontFamily {fam!r}")
fonts = [r for r in listed_rels if r.startswith("home/.local/share/fonts/")]
if fam and fam not in ("", "Google Sans") and not fonts:
    fail(f"prefs fontFamily={fam!r} but fixture contains no font files under home/.local/share/fonts/")
wallpaper_name = scalars.get("wallpaper_name", "none")
if wallpaper_name != "none":
    if "/" in wallpaper_name or wallpaper_name in ("", ".", ".."):
        fail(f"invalid wallpaper_name in manifest: {wallpaper_name!r}")
    need = f"home/Pictures/Wallpapers/{wallpaper_name}"
    if need not in listed_rels:
        fail(f"manifest wallpaper_name listed but payload missing: {need}")
    # The seeded pointers must name the copied image at its fixture
    # location, or both harnesses would silently show no (or a different)
    # wallpaper than the manifest claims.
    want_pointer = f"@HOME@/Pictures/Wallpapers/{wallpaper_name}"
    wp_rel = "home/.config/quickshell/luciddocks/wallpaper.json"
    if wp_rel in listed_rels:
        wp = json.loads(open(os.path.join(root, wp_rel), encoding="utf-8").read())
        cur = wp.get("current") if isinstance(wp, dict) else None
        if cur != want_pointer:
            fail(f"luciddocks/wallpaper.json current must be {want_pointer!r}, got {cur!r}")
    cw_rel = "home/.cache/current_wallpaper"
    if cw_rel in listed_rels:
        text = open(os.path.join(root, cw_rel), encoding="utf-8").read().strip()
        first = text.splitlines()[0] if text else ""
        if first != want_pointer:
            fail(f".cache/current_wallpaper must be {want_pointer!r}, got {first!r}")

print(f"font_family={fam}")
print(f"files={len(listed_rels)}")
print(f"fonts={len(fonts)}")
print(f"wallpaper_name={wallpaper_name}")
print(f"kit_overrides={scalars.get('kit_overrides', 'no')}")
PY
}

# parity_seed_fixture FIXTURE DEST_HOME_FS REWRITE_HOME
# Copies every manifest-listed payload into the harness home. home/... files
# land under DEST_HOME_FS/..., kit/... files under DEST_HOME_FS/.config/kit/.
# @HOME@ in text payloads is rewritten to REWRITE_HOME.
parity_seed_fixture() {
    local fixture=${1:-} dest_home=${2:-} rewrite_home=${3:-} py
    py=$(parity_python) || { printf 'parity-fixture: python3 not found\n' >&2; return 2; }
    [ -n "$fixture" ] && [ -n "$dest_home" ] && [ -n "$rewrite_home" ] || {
        printf 'parity-fixture: parity_seed_fixture needs fixture, dest home, rewrite home\n' >&2
        return 2
    }
    "$py" - "$fixture" "$dest_home" "$rewrite_home" <<'PY'
import os, re, shutil, sys

root, dest_home, rewrite_home = sys.argv[1:4]
manifest = os.path.join(root, "parity-fixture.txt")
listed = []
for raw in open(manifest, encoding="utf-8"):
    m = re.match(r"^file\s+(\S+)\s+[0-9a-f]{64}\s+\d+\s*$", raw.rstrip("\r\n"))
    if m:
        listed.append(m.group(1))
if not listed:
    print("parity-fixture: manifest lists no payload files", file=sys.stderr)
    sys.exit(2)

TEXT_SUFFIXES = (".json", ".py", ".txt")
TEXT_BASENAMES = {"current_wallpaper", "current_theme", "current_mode", "current_live_wallpaper"}
for rel in listed:
    src = os.path.join(root, rel)
    if rel.startswith("home/"):
        dst = os.path.join(dest_home, rel[len("home/"):])
    elif rel.startswith("kit/"):
        dst = os.path.join(dest_home, ".config", "kit", rel[len("kit/"):])
    else:
        print(f"parity-fixture: refusing unlisted payload root: {rel}", file=sys.stderr)
        sys.exit(2)
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    if rel.endswith(TEXT_SUFFIXES) or os.path.basename(rel) in TEXT_BASENAMES:
        text = open(src, encoding="utf-8", errors="strict").read()
        text = text.replace("@HOME@", rewrite_home)
        if "/home/" in rewrite_home and "@HOME@" in text:
            print("parity-fixture: @HOME@ remained after rewrite", file=sys.stderr)
            sys.exit(2)
        # Preserve single-line cache files byte-style (no newline translation).
        with open(dst, "w", encoding="utf-8", newline="") as out:
            out.write(text)
    else:
        shutil.copyfile(src, dst)
PY
}

# parity_write_awww_stub DEST AWWW_BIN AWWW_DAEMON_BIN
# Writes the fixture-home $HOME/.config/hypr/scripts/wallpaper/
# set-wallpaper.sh stub both harnesses seed in parity mode. Neither the
# frozen Lucid QML nor the Rust shell paints a static wallpaper itself:
# both leave display to the external awww-daemon (the live
# set-wallpaper.sh's daemon), so a fresh nested session shows a flat
# compositor background unless the harness starts that daemon itself.
# The stub therefore only ensures the daemon (against the caller's
# WAYLAND_DISPLAY/XDG_RUNTIME_DIR, i.e. the nested socket) and sets the
# image with --transition-type none (instant, so captures never straddle
# a fade). It deliberately does no matugen/colour work: the palette is
# already seeded identically on both sides from the fixture. The daemon
# pid is recorded in ${BWLISS_AWWW_PIDFILE:-$HOME/.cache/awww-daemon.pid}
# so the harness can stop exactly the daemon it started. AWWW_BIN /
# AWWW_DAEMON_BIN are pinned absolute paths from the caller.
parity_write_awww_stub() {
    local dest=${1:-} awww=${2:-} daemon=${3:-} qa qd
    [ -n "$dest" ] && [ -n "$awww" ] && [ -n "$daemon" ] || {
        printf 'parity-fixture: parity_write_awww_stub needs dest, awww, awww-daemon\n' >&2
        return 2
    }
    printf -v qa '%q' "$awww"
    printf -v qd '%q' "$daemon"
    mkdir -p -- "$(dirname -- "$dest")" || return 2
    cat > "$dest" <<EOF
#!/bin/sh
# Fixture set-wallpaper.sh stub (generated by the Bwliss parity harnesses).
# Displays the image via awww-daemon only; see parity_write_awww_stub.
set -u
AWWW_BIN=$qa
AWWW_DAEMON_BIN=$qd
IMG=\${1:-}
LOG=\${BWLISS_AWWW_LOG:-\$HOME/.cache/awww.log}
PIDFILE=\${BWLISS_AWWW_PIDFILE:-\$HOME/.cache/awww-daemon.pid}
mkdir -p "\$(dirname "\$LOG")" "\$(dirname "\$PIDFILE")" 2>/dev/null || true
printf 'awww stub: img=%s wayland=%s runtime=%s\n' "\$IMG" "\${WAYLAND_DISPLAY:-}" "\${XDG_RUNTIME_DIR:-}" >>"\$LOG" 2>&1
if [ -z "\$IMG" ] || [ ! -f "\$IMG" ]; then
    echo "awww stub: image missing: \$IMG" >>"\$LOG"
    exit 1
fi
if ! timeout 3 "\$AWWW_BIN" query >>"\$LOG" 2>&1; then
    echo "awww stub: starting awww-daemon" >>"\$LOG"
    # Own session (setsid) so the caller's session-scoped cleanup can find
    # and stop exactly this daemon by the recorded pid.
    setsid "\$AWWW_DAEMON_BIN" >>"\$LOG.daemon" 2>&1 &
    printf '%s\n' "\$!" >"\$PIDFILE"
    tries=0
    ready=0
    while [ "\$tries" -lt 25 ]; do
        if timeout 3 "\$AWWW_BIN" query >>"\$LOG" 2>&1; then
            ready=1
            break
        fi
        tries=\$((tries + 1))
        sleep 0.2
    done
    if [ "\$ready" != 1 ]; then
        echo "awww stub: awww-daemon did not answer after 5s (see \$LOG.daemon)" >>"\$LOG"
        exit 1
    fi
fi
timeout 20 "\$AWWW_BIN" img "\$IMG" --transition-type none >>"\$LOG" 2>&1
rc=\$?
timeout 5 "\$AWWW_BIN" query >>"\$LOG" 2>&1 || true
printf 'awww stub: img rc=%s\n' "\$rc" >>"\$LOG"
exit "\$rc"
EOF
    chmod 0755 "$dest"
}

# parity_png_dims FILE — prints WxH from the PNG IHDR, or returns 1.
parity_png_dims() {
    local file=${1:-} py
    py=$(parity_python) || return 1
    "$py" - "$file" <<'PY' 2>/dev/null
import struct, sys
try:
    b = open(sys.argv[1], "rb").read(24)
    assert b[:8] == b"\x89PNG\r\n\x1a\n"
    w, h = struct.unpack(">II", b[16:24])
    assert w > 0 and h > 0
    print(f"{w}x{h}")
except Exception:
    sys.exit(1)
PY
}

# parity_prefs_font_family PREFS_JSON — prints fontFamily (may be empty).
parity_prefs_font_family() {
    local file=${1:-} py
    py=$(parity_python) || return 1
    "$py" - "$file" <<'PY' 2>/dev/null
import json, sys
try:
    d = json.load(open(sys.argv[1], encoding="utf-8"))
    v = d.get("fontFamily") if isinstance(d, dict) else ""
    print(v if isinstance(v, str) else "")
except Exception:
    sys.exit(1)
PY
}
