#!/usr/bin/env bash
# Pure mock unit tests for infra/fleet-converge/systemd/install-units.sh (#28199).
#
# Oracle:
#   - Strict argument contract (#3352): -h/--help exits 0; unknown, duplicate,
#     empty, missing-value, --opt=value, --, and stray positional arguments exit 2
#     without creating directories or files.
#   - --dry-run prints the planned actions and exact systemctl commands without
#     creating directories/files or invoking systemctl.
#   - Installing into temp --unit-dir/--state-dir substitutes __FC_ROOT__ cleanly
#     (including paths containing "#" and spaces), creates empty JSON placeholders
#     without clobbering existing files on reinstall, anchors on the real script
#     path across symlinks (#24250), invokes expected systemctl subcommands, and
#     propagates systemctl failures as non-zero exit.
#   - The rendered fleet-converge.service ExecStart invokes
#     scripts/laptop_converge.py cleanly against empty manifest/state JSON and
#     produces valid fleet-laptop-converge/v1 dry-run JSON with exit 0.
#
# Command line: no arguments.
if [[ $# -ne 0 ]]; then
  printf 'test-install-units.sh: usage error: unexpected argument: %q\n' "$1" >&2
  printf 'Usage: %s\n' "$0" >&2
  exit 2
fi
set -euo pipefail

script_path="$(readlink -f -- "$0" 2>/dev/null)" || script_path=""
if [[ -z $script_path ]]; then
  printf 'test-install-units.sh: cannot resolve script path\n' >&2
  exit 1
fi
SYSTEMD_DIR="$(dirname "$script_path")"
INSTALLER="$SYSTEMD_DIR/install-units.sh"
REPO_ROOT="$(cd "$SYSTEMD_DIR/../../.." && pwd -P)"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fail() {
  printf 'FAIL: %s\n' "$1" >&2
  exit 1
}

assert_exit() {
  local expected="$1"
  local label="$2"
  shift 2
  local rc=0
  "$@" >/dev/null 2>&1 || rc=$?
  if [[ $rc -ne $expected ]]; then
    fail "$label: expected exit $expected, got $rc"
  fi
}

# Create stub systemctl that logs args and optionally fails.
bin_dir="$tmp/bin"
mkdir -p "$bin_dir"
systemctl_log="$tmp/systemctl.log"
cat >"$bin_dir/systemctl" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' "$*" >>"${SYSTEMCTL_LOG:?}"
exit "${SYSTEMCTL_RC:-0}"
EOF
chmod +x "$bin_dir/systemctl"

# 1. -h / --help exit 0
for flag in -h --help; do
  out="$(bash "$INSTALLER" "$flag")"
  grep -q '^Usage: install-units.sh' <<<"$out" || fail "$flag missing Usage header"
done

# 2. Invalid CLI flags all exit 2 and create no dirs/files
no_unit="$tmp/never-unit"
no_state="$tmp/never-state"
assert_exit 2 "unknown flag" env HOME="$tmp/never-home" PATH="$bin_dir:$PATH" SYSTEMCTL_LOG="$systemctl_log" \
  bash "$INSTALLER" --bogus --unit-dir "$no_unit" --state-dir "$no_state"
assert_exit 2 "duplicate --dry-run" bash "$INSTALLER" --dry-run --dry-run --unit-dir "$no_unit" --state-dir "$no_state"
assert_exit 2 "duplicate --unit-dir" bash "$INSTALLER" --unit-dir "$no_unit" --unit-dir "$no_unit" --state-dir "$no_state"
assert_exit 2 "duplicate --state-dir" bash "$INSTALLER" --unit-dir "$no_unit" --state-dir "$no_state" --state-dir "$no_state"
assert_exit 2 "duplicate --repo-root" bash "$INSTALLER" --unit-dir "$no_unit" --state-dir "$no_state" --repo-root "$REPO_ROOT" --repo-root "$REPO_ROOT"
assert_exit 2 "duplicate help" bash "$INSTALLER" -h --help
assert_exit 2 "help with unknown flag" bash "$INSTALLER" -h --bogus
assert_exit 2 "missing --unit-dir value" bash "$INSTALLER" --unit-dir
assert_exit 2 "missing --state-dir value" bash "$INSTALLER" --state-dir
assert_exit 2 "missing --repo-root value" bash "$INSTALLER" --repo-root
assert_exit 2 "empty --unit-dir value" bash "$INSTALLER" --unit-dir "" --state-dir "$no_state"
assert_exit 2 "empty --state-dir value" bash "$INSTALLER" --unit-dir "$no_unit" --state-dir ""
assert_exit 2 "empty --repo-root value" bash "$INSTALLER" --unit-dir "$no_unit" --state-dir "$no_state" --repo-root ""
assert_exit 2 "--unit-dir=value refused" bash "$INSTALLER" "--unit-dir=$no_unit" --state-dir "$no_state"
assert_exit 2 "--state-dir=value refused" bash "$INSTALLER" --unit-dir "$no_unit" "--state-dir=$no_state"
assert_exit 2 "--repo-root=value refused" bash "$INSTALLER" --unit-dir "$no_unit" --state-dir "$no_state" "--repo-root=$REPO_ROOT"
assert_exit 2 "stray positional" bash "$INSTALLER" --unit-dir "$no_unit" --state-dir "$no_state" extra
assert_exit 2 "double-dash sentinel" bash "$INSTALLER" -- --dry-run

[[ ! -e $no_unit ]] || fail "usage error created unit dir"
[[ ! -e $no_state ]] || fail "usage error created state dir"
[[ ! -e $systemctl_log ]] || fail "usage error invoked systemctl"

# 3. --dry-run prints plan and creates no dirs/files or systemctl calls
dry_out="$(
  PATH="$bin_dir:$PATH" SYSTEMCTL_LOG="$systemctl_log" \
    bash "$INSTALLER" --dry-run --unit-dir "$no_unit" --state-dir "$no_state"
)"
[[ ! -e $no_unit ]] || fail "--dry-run created unit dir"
[[ ! -e $no_state ]] || fail "--dry-run created state dir"
[[ ! -e $systemctl_log ]] || fail "--dry-run invoked systemctl"
grep -q 'systemctl --user daemon-reload' <<<"$dry_out" || fail "--dry-run missing daemon-reload command"
grep -q 'systemctl --user enable --now fleet-converge.timer' <<<"$dry_out" || fail "--dry-run missing enable --now command"
grep -q "systemctl --user list-timers 'fleet-converge\*' --no-pager" <<<"$dry_out" || fail "--dry-run missing list-timers command"

# 4. Install into temp --unit-dir / --state-dir with stubbed systemctl
unit_dir="$tmp/units"
state_dir="$tmp/state"
: >"$systemctl_log"
PATH="$bin_dir:$PATH" SYSTEMCTL_LOG="$systemctl_log" \
  bash "$INSTALLER" --unit-dir "$unit_dir" --state-dir "$state_dir" >/dev/null

for u in fleet-converge.service fleet-converge.timer; do
  [[ -f "$unit_dir/$u" ]] || fail "missing installed unit $u"
  if grep -q '__FC_ROOT__' "$unit_dir/$u"; then
    fail "leftover __FC_ROOT__ in $unit_dir/$u"
  fi
done
grep -q "^ExecStart=/usr/bin/python3 -I $REPO_ROOT/scripts/laptop_converge.py " "$unit_dir/fleet-converge.service" ||
  fail "rendered ExecStart does not anchor on $REPO_ROOT"
grep -q '^Type=oneshot$' "$unit_dir/fleet-converge.service" || fail "missing Type=oneshot"
grep -q '^WorkingDirectory=%h$' "$unit_dir/fleet-converge.service" || fail "missing WorkingDirectory=%h"
grep -q '^OnBootSec=5min$' "$unit_dir/fleet-converge.timer" || fail "missing OnBootSec=5min"
grep -q '^OnUnitActiveSec=15min$' "$unit_dir/fleet-converge.timer" || fail "missing OnUnitActiveSec=15min"
grep -q '^RandomizedDelaySec=2m$' "$unit_dir/fleet-converge.timer" || fail "missing RandomizedDelaySec=2m"
grep -q '^Persistent=true$' "$unit_dir/fleet-converge.timer" || fail "missing Persistent=true"
grep -q '^WantedBy=timers.target$' "$unit_dir/fleet-converge.timer" || fail "missing WantedBy=timers.target"

python3 - "$state_dir/manifest.json" "$state_dir/state.json" <<'PYEOF'
import json, pathlib, sys
for p in sys.argv[1:]:
    data = json.loads(pathlib.Path(p).read_text(encoding="utf-8"))
    if data != {"units": {}}:
        raise SystemExit(f"FAIL: unexpected placeholder contents in {p}: {data!r}")
PYEOF

grep -Fqx -- '--user daemon-reload' "$systemctl_log" || fail "missing systemctl --user daemon-reload"
grep -Fqx -- '--user enable --now fleet-converge.timer' "$systemctl_log" || fail "missing systemctl --user enable --now fleet-converge.timer"
grep -Fqx -- '--user list-timers fleet-converge* --no-pager' "$systemctl_log" || fail "missing systemctl --user list-timers fleet-converge* --no-pager"

# 5. Reinstall preserves existing state.json and manifest.json
printf '{"units": {"sentinel": {"tag": "v0.0.1"}}}\n' >"$state_dir/state.json"
printf '{"units": {"sentinel": {"tag": "v0.0.2"}}}\n' >"$state_dir/manifest.json"
: >"$systemctl_log"
PATH="$bin_dir:$PATH" SYSTEMCTL_LOG="$systemctl_log" \
  bash "$INSTALLER" --unit-dir "$unit_dir" --state-dir "$state_dir" >/dev/null
grep -q 'v0.0.1' "$state_dir/state.json" || fail "reinstall clobbered state.json"
grep -q 'v0.0.2' "$state_dir/manifest.json" || fail "reinstall clobbered manifest.json"

# 6. Special characters ("#" and spaces) in --repo-root render cleanly
special_root="$tmp/repo #1 with spaces"
special_units="$tmp/special-units"
special_state="$tmp/special-state"
mkdir -p "$special_root"
: >"$systemctl_log"
PATH="$bin_dir:$PATH" SYSTEMCTL_LOG="$systemctl_log" \
  bash "$INSTALLER" --unit-dir "$special_units" --state-dir "$special_state" --repo-root "$special_root" >/dev/null
if grep -q '__FC_ROOT__' "$special_units/fleet-converge.service"; then
  fail "leftover __FC_ROOT__ for special --repo-root"
fi
python3 - "$special_units/fleet-converge.service" "$special_root" <<'PYEOF'
import pathlib, shlex, sys
service_path, root = sys.argv[1], sys.argv[2]
exec_lines = [ln for ln in pathlib.Path(service_path).read_text(encoding="utf-8").splitlines() if ln.startswith("ExecStart=")]
assert len(exec_lines) == 1, f"expected 1 ExecStart line, got {exec_lines}"
argv = shlex.split(exec_lines[0][len("ExecStart="):])
assert argv[0:2] == ["/usr/bin/python3", "-I"], f"unexpected python prefix: {argv[:2]}"
assert argv[2] == f"{root}/scripts/laptop_converge.py", f"bad script arg: {argv[2]!r}"
idx_u = argv.index("--units-json")
assert argv[idx_u + 1] == f"{root}/deploy/units.json", f"bad --units-json arg: {argv[idx_u + 1]!r}"
idx_r = argv.index("--repo-dir")
assert argv[idx_r + 1] == root, f"bad --repo-dir arg: {argv[idx_r + 1]!r}"
PYEOF

# 7. Symlink decoy anchor (#24250) resolves real checkout root
decoy_dir="$tmp/decoy/infra/fleet-converge/systemd"
mkdir -p "$decoy_dir"
ln -s "$INSTALLER" "$decoy_dir/install-units.sh"
sym_out="$(
  PATH="$bin_dir:$PATH" SYSTEMCTL_LOG="$systemctl_log" \
    bash "$decoy_dir/install-units.sh" --dry-run --unit-dir "$no_unit" --state-dir "$no_state"
)"
grep -q "^dry-run: repo_root=$REPO_ROOT$" <<<"$sym_out" || fail "symlink invocation did not anchor on real repo root"
if grep -q "$tmp/decoy" <<<"$sym_out"; then
  fail "symlink invocation leaked decoy path"
fi

# 8. Rendered ExecStart works against real scripts/laptop_converge.py with empty manifest/state
python3 - "$unit_dir/fleet-converge.service" "$state_dir" <<'PYEOF'
import json, pathlib, shlex, subprocess, sys
service_path, state_dir = sys.argv[1], sys.argv[2]
exec_line = next(
    ln for ln in pathlib.Path(service_path).read_text(encoding="utf-8").splitlines()
    if ln.startswith("ExecStart=")
)
cmd = exec_line[len("ExecStart="):].replace("%h/.local/state/fleet-converge", state_dir)
argv = shlex.split(cmd)
proc = subprocess.run(argv, capture_output=True, text=True, check=False)
if proc.returncode != 0:
    raise SystemExit(f"FAIL: laptop_converge.py exited {proc.returncode}: {proc.stderr}\nargv={argv}")
data = json.loads(proc.stdout)
assert data.get("schema") == "fleet-laptop-converge/v1", f"unexpected schema: {data.get('schema')!r}"
assert data.get("mode") == "dry-run", f"unexpected mode: {data.get('mode')!r}"
assert data.get("ok") is True, f"unexpected ok: {data.get('ok')!r}"
PYEOF

# 9. systemctl failure propagates exit 1
fail_rc=0
PATH="$bin_dir:$PATH" SYSTEMCTL_LOG="$systemctl_log" SYSTEMCTL_RC=1 \
  bash "$INSTALLER" --unit-dir "$unit_dir" --state-dir "$state_dir" >/dev/null 2>&1 || fail_rc=$?
if [[ $fail_rc -ne 1 ]]; then
  fail "expected exit 1 on systemctl failure, got $fail_rc"
fi

echo "test-install-units.sh: all checks passed"
