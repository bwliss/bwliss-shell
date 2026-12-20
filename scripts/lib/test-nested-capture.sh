#!/usr/bin/env bash
# sourced by scripts/test-nested.sh — screenshot, pixel, surface and profiling helpers

png_check() {
  local file=$1
  [ -f "$file" ] || return 1
  [ "$(wc -c <"$file")" -ge 512 ] || return 1
  python3 - "$file" <<'PY' 2>/dev/null
import struct, sys
b = open(sys.argv[1], 'rb').read(24)
assert b[:8] == b'\x89PNG\r\n\x1a\n'
w, h = struct.unpack('>II', b[16:24])
assert w > 0 and h > 0
print(f'{w}x{h}')
PY
}

grim_with_jiggle() {
  # grim on nested KitWM: capture servicing needs a redraw while the frame is
  # pending (SHM readback is queued at present). Jiggling the nested pointer via
  # nested talkit only touches the nested compositor and wakes redraw without
  # clicking, clicking-through or touching the live session.
  local file=$1 use_output=$2 rc=0
  local -a cmd=(env -i "${CLIENT_ENV[@]}" "$GRIM_BIN")
  if [ "$use_output" -eq 1 ] && [ -n "$NESTED_OUTPUT" ]; then
    cmd+=(-o "$NESTED_OUTPUT")
  fi
  cmd+=("$file")
  timeout 3 "${cmd[@]}" >>"$OUT/grim.log" 2>&1 &
  local gp=$!
  local n=0
  while kill -0 "$gp" 2>/dev/null && [ "$n" -lt 40 ]; do
    # Keep inside every plausible nested viewport; do not click/hover controls.
    local y=$((NESTED_H / 2))
    local x=20
    [ $((n % 2)) -eq 1 ] && x=21
    timeout 1 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" input move "$x" "$y" \
      >>"$OUT/talkit-jiggle.log" 2>&1 || true
    n=$((n + 1))
    sleep 0.03
  done
  wait "$gp" || rc=$?
  return "$rc"
}

capture_shot() {
  local name=$1 baseline_file=${2:-}
  local file="$OUT/screens/$name.png"
  rm -f "$file"
  local attempt=0 dims=""
  while [ "$attempt" -lt 24 ]; do
    local err=0
    # Alternate -o and default-output capture so a stalled single-output
    # screencopy path can recover; both talk only to the nested socket.
    if [ "$attempt" -lt 12 ] && [ -n "$NESTED_OUTPUT" ] && [ $((attempt % 2)) -eq 0 ]; then
      grim_with_jiggle "$file" 1 || err=$?
    else
      grim_with_jiggle "$file" 0 || err=$?
    fi
    if [ "$err" -eq 0 ] && dims=$(png_check "$file"); then
      # Parity mode: retry briefly for the requested window size (transient
      # configure events), then accept so evidence is still captured and
      # record a mismatch marker; the run-level parity check turns any
      # marker into a failure. Accepted dimensions are recorded either way.
      if [ "$PARITY_MODE" -eq 1 ] && [ "$dims" != "$WINDOW_SIZE" ]; then
        if [ "$attempt" -lt 3 ]; then
          attempt=$((attempt + 1))
          sleep 0.3
          continue
        fi
        printf '%s != requested %s\n' "$dims" "$WINDOW_SIZE" >"$OUT/screens/$name.dimensions-mismatch"
      fi
      if [ -z "$baseline_file" ]; then
        printf '%s\n' "$dims" >"$OUT/screens/$name.dimensions"
        printf '%s\n' "$(sha256sum "$file" | awk '{print $1}')" >"$OUT/screens/$name.sha256"
        printf '%s\n' "$(date -u +%FT%TZ)" >"$OUT/screens/$name.captured-utc"
        return 0
      fi
      if [ -f "$baseline_file" ]; then
        local stats central
        stats=$(pixel_diff_stats "$baseline_file" "$file" 2>/dev/null || true)
        central=$(printf '%s\n' "$stats" | sed -n 's/.*central=\([0-9]*\).*/\1/p')
        if [ -n "$central" ] && [ "$central" -ge 200 ]; then
          printf '%s\n' "$dims" >"$OUT/screens/$name.dimensions"
          printf '%s\n' "$(sha256sum "$file" | awk '{print $1}')" >"$OUT/screens/$name.sha256"
          printf '%s\n' "$stats" >"$OUT/screens/$name.pixel-diff"
          printf '%s\n' "$(date -u +%FT%TZ)" >"$OUT/screens/$name.captured-utc"
          return 0
        fi
      fi
    fi
    attempt=$((attempt + 1))
    sleep 0.3
  done
  return 1
}

pixel_diff_stats() {
  # $1 baseline, $2 candidate: changed pixels + changed pixels in the
  # central 80%/76% region (excludes top/bottom bar and side clock strips).
  python3 - "$1" "$2" <<'PY'
import sys
try:
    from PIL import Image, ImageChops
except Exception as exc:
    print(f'pixel-diff unavailable: {exc}', file=sys.stderr)
    sys.exit(2)
a = Image.open(sys.argv[1]).convert('RGB')
b = Image.open(sys.argv[2]).convert('RGB')
if a.size != b.size:
    print(f'changed={a.size[0]*a.size[1]} central={a.size[0]*a.size[1]} bbox=size-mismatch')
    sys.exit(0)
# Ignore tiny channel differences (subpixel AA/rounding), require >=8.
diff = ImageChops.difference(a, b)
# Convert difference to per-pixel changed mask via point on max channels.
r, g, bl = diff.split()
mx = ImageChops.lighter(ImageChops.lighter(r, g), bl)
mask = mx.point(lambda v: 255 if v >= 8 else 0)
w, h = a.size
bbox = mask.getbbox()
changed = sum(1 for v in mask.getdata() if v)
x0, x1 = int(w * 0.10), int(w * 0.90)
y0, y1 = int(h * 0.12), int(h * 0.88)
if x1 <= x0: x0, x1 = 0, w
if y1 <= y0: y0, y1 = 0, h
crop = mask.crop((x0, y0, x1, y1))
central = sum(1 for v in crop.getdata() if v)
print(f'changed={changed} central={central} bbox={bbox} size={w}x{h}')
PY
}

surface_snapshot() {
  local label=$1
  local dir="$OUT/surfaces"
  local clients="$dir/$label.clients.json"
  local hits="$dir/$label.hits.jsonl"
  timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" get all-clients \
    >"$clients" 2>>"$OUT/talkit.log" || printf '{"clients":[]}\n' >"$clients"
  : >"$hits"
  local coords=(
    "16 16"
    "$((NESTED_W / 2)) 16"
    "$((NESTED_W / 2)) $((NESTED_H / 2))"
    "$((NESTED_W / 2)) $((NESTED_H - 16))"
    "$((NESTED_W - 16)) 16"
    "$((NESTED_W - 16)) $((NESTED_H - 16))"
    "$((NESTED_W / 4)) $((NESTED_H / 3))"
    "$((NESTED_W * 3 / 4)) $((NESTED_H * 2 / 3))"
  )
  local xy resp
  for xy in "${coords[@]}"; do
    resp=$(timeout 5 env -i "${CLIENT_ENV[@]}" "$TALKIT_BIN" get surface-under $xy \
      2>>"$OUT/talkit.log" || printf '{}')
    printf '%s\n' "$resp" >>"$hits"
  done
  python3 - "$clients" "$hits" "$RT" >"$dir/$label.sig" <<'PY'
import json, sys
clients_path, hits_path, rt = sys.argv[1:]
out = []
try:
    data = json.load(open(clients_path))
    clients = data.get('clients', data) if isinstance(data, dict) else data
except Exception:
    clients = []
for c in clients if isinstance(clients, list) else []:
    if not isinstance(c, dict):
        continue
    out.append('client:{}:{}:{}'.format(
        c.get('id'), c.get('app_id') or c.get('appid') or '',
        c.get('title') or ''))
out.sort()
idx = 0
for line in open(hits_path, errors='replace'):
    line = line.strip()
    idx += 1
    try:
        h = json.loads(line) if line else {}
    except Exception:
        h = {}
    win = h.get('window')
    layer = h.get('layer')
    if isinstance(win, dict):
        desc = 'window:{}:{}:{}'.format(win.get('id'), win.get('app_id') or win.get('appid') or '', win.get('title') or '')
    elif isinstance(layer, dict):
        desc = 'layer:{}:{}'.format(h.get('namespace') or layer.get('namespace') or '', layer.get('band') or '')
    elif h.get('hit') is not None or h.get('namespace'):
        desc = 'hit:{}'.format(h.get('namespace') or 'surface')
    else:
        desc = 'none'
    # Surface identity only: geometry and transient pointer/cursor details
    # must not make a clock or animation look like a settings surface.
    out.append(f'hit{idx}:{desc}')
print('\n'.join(out))
PY
}

surface_sig() { cat "$OUT/surfaces/$1.sig" 2>/dev/null || true; }

wait_surface_condition() {
  local label=$1 mode=$2 ref=$3
  local deadline=$((SECONDS + 10))
  local ref_sig
  ref_sig=$(surface_sig "$ref")
  while [ "$SECONDS" -le "$deadline" ]; do
    surface_snapshot "$label"
    local cur
    cur=$(surface_sig "$label")
    if [ "$mode" = "changed" ] && [ "$cur" != "$ref_sig" ]; then
      return 0
    fi
    if [ "$mode" = "equal" ] && [ "$cur" = "$ref_sig" ]; then
      return 0
    fi
    proc_alive "$SHELL_PID" || return 1
    sleep 0.3
  done
  return 1
}

settle_surface() {
  local label=$1 prev="" cur i=0
  while [ "$i" -lt 20 ]; do
    surface_snapshot "$label"
    cur=$(surface_sig "$label")
    if [ "$i" -gt 0 ] && [ "$cur" = "$prev" ]; then
      return 0
    fi
    prev=$cur
    i=$((i + 1))
    sleep 0.4
  done
  return 0
}

# --------------------------------------------------------------------------
# Optional idle resource profile of the single harness shell process.
# All samples are read-only and restricted to $SHELL_PID (plus nvidia-smi rows
# filtered to that exact pid). There is no UI interaction, no signalling and
# no polling loop: just one sleep. Any failure is informational and never
# calls bad(), so profiling cannot change the harness result.
# --------------------------------------------------------------------------
profile_snapshot() {
  local pid=$1 dest=$2
  python3 - "$pid" "$dest" <<'PY' 2>/dev/null
import json, re, sys
pid, dest = sys.argv[1], sys.argv[2]

def rd(path):
    try:
        with open(path, 'r', errors='replace') as fh:
            return fh.read()
    except Exception:
        return None

def int_field(text, key):
    m = re.search(r'^' + re.escape(key) + r':\s*(\d+)', text or '', re.M)
    return int(m.group(1)) if m else None

d = {}
stat = rd('/proc/%s/stat' % pid)
if stat:
    try:
        # comm may include spaces and parentheses: split after its final ')'
        # so utime/stime stay correct for any process name.
        tail = stat[stat.rfind(')') + 2:].split()
        d['utime'] = int(tail[11])
        d['stime'] = int(tail[12])
        d['threads'] = int(tail[17])
    except Exception:
        pass
status = rd('/proc/%s/status' % pid)
if status:
    for key, name in (('VmRSS', 'rss_kb'), ('VmHWM', 'hwm_kb'),
                      ('voluntary_ctxt_switches', 'vcs'),
                      ('nonvoluntary_ctxt_switches', 'nvcs')):
        val = int_field(status, key)
        if val is not None:
            d[name] = val
io = rd('/proc/%s/io' % pid)
if io:
    for key in ('rchar', 'wchar', 'read_bytes', 'write_bytes'):
        val = int_field(io, key)
        if val is not None:
            d[key] = val
children = rd('/proc/%s/task/%s/children' % (pid, pid))
if children is not None:
    d['children'] = len(children.split())
cg = rd('/proc/%s/cgroup' % pid)
cgroup_path = None
if cg:
    v2 = None
    for line in cg.splitlines():
        parts = line.split(':', 2)
        if len(parts) != 3 or not parts[2].startswith('/'):
            continue
        if parts[1] == '' and v2 is None:
            v2 = parts[2]
        if cgroup_path is None:
            cgroup_path = parts[2]
    if v2 is not None:
        cgroup_path = v2
if cgroup_path:
    d['cgroup_path'] = cgroup_path
    def cgroup_file(name, bases):
        for base in bases:
            text = rd(base + '/' + name)
            if text is not None:
                m = re.search(r'(\d+)', text)
                if m:
                    return int(m.group(1))
        return None
    mem = cgroup_file('memory.current', ['/sys/fs/cgroup' + cgroup_path,
                                         '/sys/fs/cgroup/memory' + cgroup_path])
    if mem is not None:
        d['cgroup_memory_current_bytes'] = mem
    peak = cgroup_file('memory.peak', ['/sys/fs/cgroup' + cgroup_path,
                                       '/sys/fs/cgroup/memory' + cgroup_path])
    if peak is not None:
        d['cgroup_memory_peak_bytes'] = peak
    cpu_text = None
    for base in ('/sys/fs/cgroup' + cgroup_path,
                 '/sys/fs/cgroup/cpu,cpuacct' + cgroup_path,
                 '/sys/fs/cgroup/cpu' + cgroup_path):
        cpu_text = rd(base + '/cpu.stat')
        if cpu_text is not None:
            break
    if cpu_text:
        m = re.search(r'^usage_usec\s+(\d+)', cpu_text, re.M)
        if m:
            d['cgroup_cpu_usage_usec'] = int(m.group(1))
try:
    with open(dest, 'w') as fh:
        json.dump(d, fh, sort_keys=True)
except Exception:
    pass
PY
}

profile_gpu_mib() {
  local pid=$1 rows mib
  command -v nvidia-smi >/dev/null 2>&1 || { printf 'unknown\n'; return 0; }
  rows=$(timeout 5 nvidia-smi --query-compute-apps=pid,used_memory \
    --format=csv,noheader,nounits 2>/dev/null || true)
  mib=$(printf '%s\n' "$rows" | awk -F',' -v pid="$pid" '
    NF >= 2 {
      p = $1; v = $2
      gsub(/[[:space:]]/, "", p); gsub(/[[:space:]]/, "", v)
      if (p ~ /^[0-9]+$/ && p + 0 == pid && v ~ /^[0-9]+$/) { sum += v + 0; found = 1 }
    }
    END { if (found) printf "%.0f\n", sum }')
  [ -n "$mib" ] && printf '%s\n' "$mib" || printf 'unknown\n'
}

profile_shell_idle() {
  local seconds=$1 pid=$2
  local before="$OUT/profile-before.json" after="$OUT/profile-after.json"
  local summary gpu_mib line tck
  [ -n "$pid" ] || return 0
  tck=$(getconf CLK_TCK 2>/dev/null || true)
  profile_snapshot "$pid" "$before" || true
  # One polling-safe wait: no redraw jiggle, no input events, no live processes.
  sleep "$seconds" || true
  profile_snapshot "$pid" "$after" || true
  gpu_mib=$(profile_gpu_mib "$pid")
  summary=$(python3 - "$before" "$after" "$pid" "$seconds" "$gpu_mib" \
    "$tck" "$OUT/profile.txt" <<'PY' 2>/dev/null
import json, sys
before_path, after_path, pid, seconds, gpu, tck_arg, dest = sys.argv[1:]

def load(path):
    try:
        with open(path) as fh:
            return json.load(fh)
    except Exception:
        return {}

b, a = load(before_path), load(after_path)
try:
    n = float(seconds)
except Exception:
    n = 0.0
try:
    tck = float(tck_arg)
except Exception:
    tck = 100.0
if tck <= 0:
    tck = 100.0

def num(d, key):
    v = d.get(key)
    return v if isinstance(v, (int, float)) else None

def fmt(v, digits=2):
    if v is None:
        return 'unknown'
    return ('%.' + str(digits) + 'f') % v

def delta(key):
    x, y = num(b, key), num(a, key)
    return (y - x) if (x is not None and y is not None) else None

ticks_b = num(b, 'utime') + num(b, 'stime') if (num(b, 'utime') is not None and num(b, 'stime') is not None) else None
ticks_a = num(a, 'utime') + num(a, 'stime') if (num(a, 'utime') is not None and num(a, 'stime') is not None) else None
cpu_percent = None
if ticks_b is not None and ticks_a is not None and n > 0:
    cpu_percent = max(0.0, (ticks_a - ticks_b) / tck / n * 100.0)
vcs = delta('vcs')
ctx_per_s = max(0.0, vcs / n) if (vcs is not None and n > 0) else None
cpu_usec = delta('cgroup_cpu_usage_usec')
cgroup_cpu_percent = None
if cpu_usec is not None and n > 0:
    cgroup_cpu_percent = max(0.0, cpu_usec / n) / 10000.0
gpu_mib = gpu if gpu and gpu != '' else 'unknown'

summary = {
    'profile_idle_seconds': '%g' % n,
    'profile_cpu_percent': fmt(cpu_percent),
    'profile_rss_kb': fmt(num(a, 'rss_kb'), 0),
    'profile_hwm_kb': fmt(num(a, 'hwm_kb'), 0),
    'profile_gpu_mib': gpu_mib,
    'profile_ctx_switches_per_s': fmt(ctx_per_s),
}

lines = ['%s=%s' % (k, v) for k, v in summary.items()]
detail = {
    'shell_pid': int(pid) if str(pid).isdigit() else pid,
    'clock_ticks_per_second': tck,
    'cpu': {
        'utime_ticks_before': num(b, 'utime'), 'stime_ticks_before': num(b, 'stime'),
        'utime_ticks_after': num(a, 'utime'), 'stime_ticks_after': num(a, 'stime'),
        'ticks_delta': None if ticks_b is None or ticks_a is None else ticks_a - ticks_b,
    },
    'context_switches': {
        'voluntary_before': num(b, 'vcs'), 'voluntary_after': num(a, 'vcs'),
        'voluntary_delta': vcs,
        'nonvoluntary_before': num(b, 'nvcs'), 'nonvoluntary_after': num(a, 'nvcs'),
        'nonvoluntary_delta': delta('nvcs'),
    },
    'memory_kb': {'VmRSS': num(a, 'rss_kb'), 'VmHWM': num(a, 'hwm_kb')},
    'io_bytes': {k: num(a, k) for k in ('rchar', 'wchar', 'read_bytes', 'write_bytes')},
    'threads': num(a, 'threads'),
    'children': num(a, 'children'),
    'cgroup': {
        'path': a.get('cgroup_path') or 'unknown',
        'memory_current_bytes': num(a, 'cgroup_memory_current_bytes'),
        'memory_peak_bytes': num(a, 'cgroup_memory_peak_bytes'),
        'cpu_usage_usec_before': num(b, 'cgroup_cpu_usage_usec'),
        'cpu_usage_usec_after': num(a, 'cgroup_cpu_usage_usec'),
        'cpu_usage_usec_delta': cpu_usec,
        'cpu_usage_percent': None if cgroup_cpu_percent is None else round(cgroup_cpu_percent, 2),
        'note': 'cgroup counters are shared by all processes in the shell cgroup',
    },
    'gpu': {
        'used_memory_mib_for_pid': gpu_mib,
        'source': 'nvidia-smi compute-apps rows filtered to exact pid' if gpu_mib != 'unknown' else 'unavailable',
    },
}
extra = [
    'profile_children=%s' % fmt(num(a, 'children'), 0),
    'profile_threads=%s' % fmt(num(a, 'threads'), 0),
    'profile_ctx_nonvoluntary_delta=%s' % fmt(delta('nvcs'), 0),
    'profile_ctx_switches_source=voluntary_ctxt_switches (/proc/<pid>/status)',
    'profile_cgroup_path=%s' % (a.get('cgroup_path') or 'unknown'),
    'profile_cgroup_memory_current_bytes=%s' % fmt(num(a, 'cgroup_memory_current_bytes'), 0),
    'profile_cgroup_memory_peak_bytes=%s' % fmt(num(a, 'cgroup_memory_peak_bytes'), 0),
    'profile_cgroup_cpu_usage_usec_delta=%s' % fmt(cpu_usec, 0),
    'profile_cgroup_cpu_percent=%s' % fmt(cgroup_cpu_percent),
    'profile_io_rchar=%s' % fmt(num(a, 'rchar'), 0),
    'profile_io_wchar=%s' % fmt(num(a, 'wchar'), 0),
]
body = [
    '# Bwliss idle resource profile: harness shell pid=%s, settled %s s before settings/launcher' % (pid, seconds),
    '# sampled only /proc/%s (nvidia-smi rows filtered to that pid); no UI input, no signalling' % pid,
]
body += lines + extra + ['', json.dumps(detail, indent=2, sort_keys=True)]
try:
    with open(dest, 'w') as fh:
        fh.write('\n'.join(body) + '\n')
except Exception:
    pass
print('\n'.join(lines))
PY
)
  [ -z "$summary" ] && return 0
  while IFS= read -r line; do
    [ -n "$line" ] || continue
    case "$line" in
      profile_*)
        echo "$line"
        echo "$line" >>"$LOG"
        ;;
    esac
  done <<<"$summary"
  info "idle profile written to $OUT/profile.txt (shell pid=$pid, ${seconds}s, UI untouched)"
  return 0
}

