#!/usr/bin/env bash
# sourced by scripts/test-nested.sh — idle profile capture and reporting

if capture_shot 00-before; then
  ok "grim baseline screenshot captured ($(cat "$OUT/screens/00-before.dimensions"))"
else
  bad "grim baseline screenshot failed"
fi

if [ "$PROBE" -eq 1 ]; then
  if [ "$PARITY_MODE" -eq 1 ] && ls "$OUT"/screens/*.dimensions-mismatch >/dev/null 2>&1; then
    bad "parity screenshot dimensions mismatch (requested $WINDOW_SIZE): $(cat "$OUT"/screens/*.dimensions-mismatch | tr '\n' ';')"
  elif [ "$PARITY_MODE" -eq 1 ]; then
    ok "parity screenshot dimensions match requested $WINDOW_SIZE"
  fi
  if [ ! -s "$GUARD_LOG" ]; then
    ok "no blocked portal/SDDM/live helper commands invoked during probe"
  else
    bad "blocked helper command invoked during probe: $(tr '\n' ';' <"$GUARD_LOG")"
  fi
  cleanup
  if [ -z "$(session_members "$KIT_PID" 0)" ] 2>/dev/null && ! proc_alive "${KIT_PID:-}"; then
    ok "probe nested processes cleaned up"
  fi
  finish $([ "$fail" -eq 0 ] && echo 0 || echo 1)
fi

# --------------------------------------------------------------------------
# Candidate shell
# --------------------------------------------------------------------------
if [ ! -x "$SHELL_BIN" ]; then
  bad "bwliss-shell missing or not executable: $SHELL_BIN"
  cleanup; finish 1
fi
if [ ! -x "$CTL_BIN" ]; then
  bad "bwlissctl missing or not executable: $CTL_BIN"
  cleanup; finish 1
fi
info "shared libglint=$GLINT_LIBRARY"

CLIENTS_BEFORE=$(grep -c 'wayland client connected' "$OUT/kitwm.log" 2>/dev/null || true)
CLIENTS_BEFORE=${CLIENTS_BEFORE:-0}

if [ "${BWLISS_TEST_MEDIA:-0}" = 1 ]; then
  setsid env -i "${CLIENT_ENV[@]}" python3 "$REPO/tests/fixtures/media_player.py" \
    >"$OUT/player.log" 2>&1 &
  PLAYER_PID=$!
  PLAYER_START=$(proc_field "$PLAYER_PID" 20 || true)
fi
info "starting bwliss-shell: $SHELL_BIN"
(cd "$HOME_DIR" && exec setsid env -i "${CLIENT_ENV[@]}" \
  "$SHELL_BIN" "${SHELL_ARGS[@]}") >"$OUT/shell.log" 2>&1 &
SHELL_PID=$!
SHELL_START=$(proc_field "$SHELL_PID" 20 || true)

# Wait for the exact Vulkan startup line.
deadline=$((SECONDS + START_TIMEOUT))
RENDERER_OK=0
while [ "$SECONDS" -le "$deadline" ]; do
  if grep -Fq 'Bwliss renderer: Vulkan' "$OUT/shell.log" 2>/dev/null; then
    RENDERER_OK=1
    break
  fi
  if ! proc_alive "$SHELL_PID"; then
    break
  fi
  sleep 0.2
done
sleep 0.5

if [ "$RENDERER_OK" -eq 1 ]; then
  ok "shell startup line contains 'Bwliss renderer: Vulkan'"
else
  bad "shell startup line 'Bwliss renderer: Vulkan' not observed"
  info "shell.log tail follows"
  tail -40 "$OUT/shell.log" >>"$LOG" 2>&1 || true
fi

# Require real adapter info and reject software/non-Vulkan fallback evidence.
if python3 - "$OUT/shell.log" <<'PY'
import re, sys
text = open(sys.argv[1], 'r', errors='replace').read()
lines = text.splitlines()
renderer_lines = [ln for ln in lines if 'Bwliss renderer: Vulkan' in ln]
if not renderer_lines:
    print('missing Bwliss renderer: Vulkan', file=sys.stderr)
    sys.exit(1)
soft = re.compile(r'llvmpipe|lavapipe|swiftshader|software renderer|software adapter', re.I)
for ln in lines:
    if re.search(r'renderer|adapter|device|gpu', ln, re.I) and soft.search(ln):
        print('software adapter marker in startup log', file=sys.stderr)
        sys.exit(1)
adapter_evidence = []
for ln in renderer_lines:
    after = ln.split('Bwliss renderer: Vulkan', 1)[1].strip(' :-\t')
    if after:
        adapter_evidence.append(ln)
for ln in lines:
    if 'Bwliss renderer: Vulkan' in ln:
        continue
    if re.search(r'\b(adapter|physical device|gpu|device)\b', ln, re.I) and re.search(r'[:=]\s*\S+', ln):
        # Must carry an actual name/detail beyond a bare label.
        rhs = re.split(r'[:=]', ln, maxsplit=1)[-1].strip()
        if len(rhs) >= 3 and not rhs.startswith('None'):
            adapter_evidence.append(ln)
    elif re.search(r'\b(NVIDIA|GeForce|RTX|GTX|Quadro|AMD|Radeon|Intel|Arc|Apple|Mali|Adreno|Qualcomm)\b', ln, re.I):
        if re.search(r'renderer|adapter|device|gpu|vulkan', ln, re.I):
            adapter_evidence.append(ln)
if not adapter_evidence:
    print('no real adapter info found in startup log', file=sys.stderr)
    sys.exit(1)
print('adapter evidence: ' + adapter_evidence[0][:240])
PY
then
  ok "shell startup log reports hardware Vulkan adapter info"
else
  bad "shell startup log lacks usable non-software adapter info"
  tail -40 "$OUT/shell.log" >>"$LOG" 2>&1 || true
fi

if proc_alive "$SHELL_PID"; then
  ok "bwliss-shell process alive pid=$SHELL_PID after startup"
else
  bad "bwliss-shell exited during startup"
  tail -40 "$OUT/shell.log" >>"$LOG" 2>&1 || true
fi

if grep -Fq 'Bwliss: shared libglint ABI 1 active' "$OUT/shell.log" \
  && grep -Fq "$GLINT_LIBRARY" "/proc/$SHELL_PID/maps" 2>/dev/null; then
  ok "shell mapped the explicit shared libglint: $GLINT_LIBRARY"
else
  bad "shell did not map the explicit shared libglint"
fi

# Verify the startup log has no fallback renderer evidence.
if grep -Eqi 'Bwliss renderer: (OpenGL|GLES|Gles|Vulkan \(software)|fallback to (GL|software)' "$OUT/shell.log"; then
  bad "shell log shows renderer fallback"
else
  ok "shell log shows no renderer fallback marker"
fi
