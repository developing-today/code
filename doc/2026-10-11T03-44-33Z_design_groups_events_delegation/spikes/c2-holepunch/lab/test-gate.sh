#!/usr/bin/env bash
# Deterministic harness for #22821: proves the matrix gate in reproduce.sh cannot
# undercount successful cells when the report writer lags.
#
# It runs reproduce.sh with stubbed tools and a delayed report writer: the `tee`
# on PATH sleeps 2s before consuming stdin, so when the matrix loop finishes the
# results file is still empty. The gate must still report 9/9, because it counts
# the per-cell dial-status files run.sh writes synchronously as each cell
# finishes — not the report file. Against the pre-fix reproduce.sh (which greps
# the report file) the same setup exits 1 with "matrix did not complete
# successfully", i.e. the harness detects the race it guards against.
#
# The stub run.sh mirrors the real run.sh's cell contract: it prints the
# `== NAME (dial exit N)` marker and writes the dial exit code to
# "$LOGS/dial-status". The real run.sh cannot run here (it needs network
# namespaces, a relay binary, and the holepunch binary); only reproduce.sh's
# gate is under test.
#
# Usage: lab/test-gate.sh [LAB_DIR]   (default: this script's directory)
set -euo pipefail

LAB_DIR=${1:-$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)}
REAL_TEE=$(command -v tee)
REAL_TIMEOUT=$(command -v timeout)

WORK=$(mktemp -d /tmp/c2-gate.XXXXXX)
trap 'rm -rf "$WORK"' EXIT

# Fake spike layout: reproduce.sh derives SPIKE_ROOT from its own path, so the
# lab under test is copied into a temp spike directory.
SPIKE="$WORK/spike"
mkdir -p "$SPIKE/lab" "$WORK/target" "$WORK/bin"
cp "$LAB_DIR/reproduce.sh" "$SPIKE/lab/reproduce.sh"
chmod +x "$SPIKE/lab/reproduce.sh" # plain cp drops the source's exec bit; the gate executes this copy (line 83)

# Stub cell runner: same contract as the real run.sh, instant and hermetic.
cat >"$SPIKE/lab/run.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
LOGS=${LOGS:-/tmp/c2-gate-stub-logs}
mkdir -p "$LOGS"
printf '%s\n' "0" >"$LOGS/dial-status"
printf '== stub-%s (dial exit 0)\n' "${2:-1}"
EOF
chmod +x "$SPIKE/lab/run.sh"

# Stub NAT probes: reproduce.sh only needs them to succeed and print.
cat >"$SPIKE/lab/probe-nat.sh" <<'EOF'
#!/usr/bin/env bash
printf '== NAT: %s\n' "${1:-cone}"
EOF
chmod +x "$SPIKE/lab/probe-nat.sh"

# Stub the tools reproduce.sh requires; the stubs do nothing and succeed.
for tool in cargo rustc nft ip unshare nsenter openssl python3; do
  printf '#!/bin/sh\nexit 0\n' >"$WORK/bin/$tool"
  chmod +x "$WORK/bin/$tool"
done

# Delayed report writer: sleeps before consuming stdin, so the results file
# is still empty when reproduce.sh reaches its gate.
cat >"$WORK/bin/tee" <<EOF
#!/bin/sh
sleep 2
exec "$REAL_TEE" "\$@"
EOF
chmod +x "$WORK/bin/tee"

# Binaries reproduce.sh requires to exist and be executable.
mkdir -p "$WORK/target/iroh-relay/bin" "$WORK/target/debug"
: >"$WORK/target/iroh-relay/bin/iroh-relay"
: >"$WORK/target/debug/c2-holepunch"
chmod +x "$WORK/target/iroh-relay/bin/iroh-relay" "$WORK/target/debug/c2-holepunch"

# Keep timeout real (the stubs do not need it, but the PATH must provide it).
ln -sf "$REAL_TIMEOUT" "$WORK/bin/timeout"

export PATH="$WORK/bin:$PATH"
export CARGO_TARGET_DIR="$WORK/target"
export XDG_CACHE_HOME="$WORK/cache"
export C2_WINDOW=1

status=0
"$SPIKE/lab/reproduce.sh" >"$WORK/stdout.txt" 2>&1 || status=$?
# The delayed tee may still be flushing when reproduce.sh exits; wait for it
# before reading the report.
sleep 3
if [ "$status" -ne 0 ]; then
  echo "FAIL: reproduce.sh exited $status with a delayed report writer" >&2
  cat "$WORK/stdout.txt" >&2
  exit 1
fi
grep -q "All nine C2 netfilter-emulation cells completed." "$WORK/stdout.txt" || {
  echo "FAIL: reproduce.sh exited 0 but printed no completion line" >&2
  cat "$WORK/stdout.txt" >&2
  exit 1
}
echo "PASS: gate reports 9/9 with a 2s-delayed report writer"
