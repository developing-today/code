#!/usr/bin/env bash
# #10394 slice 2: Q1 against the real Nix-built binaries.
#
# Measures, on one host:
#   1. exec-per-call cost of `id --version` and `mcpx --version`
#      (hyperfine, warm page cache, every run timed);
#   2. the mcpx daemon's per-call latency over its unix socket, on one
#      kept-alive HTTP connection (curl reusing its connection across
#      URLs, timing each request);
#   3. the size of each binary as built and stripped.
#
# Run from the repository root on a host with Nix and flakes enabled.
# Prints a markdown report on stdout; build output goes to stderr.
set -euo pipefail

runs=${RUNS:-200}
calls=${CALLS:-2000}
system=$(nix eval --impure --raw --expr builtins.currentSystem)
work=$(mktemp -d)
trap 'kill "${daemon_pid:-0}" 2>/dev/null || true; rm -rf "$work"' EXIT

echo "host: $(uname -srm); cpus: $(nproc); system: $system" >&2
grep -m1 'model name' /proc/cpuinfo >&2 || true

# build NAME REF...: build the first flake reference that evaluates and
# print its store path. The root flake re-exports both packages; the
# per-package flakes are the fallback.
build() {
  local name=$1 ref start end out
  shift
  for ref in "$@"; do
    nix eval --raw "$ref.outPath" >/dev/null 2>&1 || continue
    start=$(date +%s)
    if ! out=$(nix build --no-link --print-out-paths "$ref" | tail -n1) || [ -z "$out" ]; then
      echo "$name: $ref failed to build" >&2
      return 1
    fi
    end=$(date +%s)
    echo "$name: $ref built in $((end - start)) s (includes any cache hits): $out" >&2
    printf '%s\n' "$out"
    return 0
  done
  echo "$name: none of $* evaluates" >&2
  return 1
}

id_out=$(build id ".#packages.$system.id" ".#packages.$system.id-cli" "./pkgs/id#packages.$system.default")
mcpx_out=$(build mcpx ".#packages.$system.mcpx" "./pkgs/mcpx#packages.$system.default")
id_bin="$id_out/bin/id"
mcpx_bin="$mcpx_out/bin/mcpx"
for bin in "$id_bin" "$mcpx_bin"; do
  [ -x "$bin" ] || {
    echo "missing $bin; bin/ holds: $(ls "$(dirname "$bin")")" >&2
    exit 1
  }
done
hyperfine=$(nix build --no-link --print-out-paths nixpkgs#hyperfine | tail -n1)/bin/hyperfine

# percentile FILE P: the P-th percentile (nearest rank) of one number per line.
percentile() {
  sort -g "$1" | awk -v p="$2" '{v[NR]=$1} END {i=int((p/100)*NR+0.999999); if (i<1) i=1; print v[i]}'
}

exec_row() {
  local name=$1 bin=$2 json="$work/$1.json" secs="$work/$1.secs"
  "$hyperfine" --warmup 20 --runs "$runs" --shell=none --export-json "$json" \
    "$bin --version" >&2
  # hyperfine's JSON has every run's wall time in seconds.
  # hyperfine 2.0 moved per-run times to measurements[].time_wall_clock.value;
  # accept both shapes so the script works across hyperfine versions.
  python3 -c 'import json,sys; r=json.load(open(sys.argv[1]))["results"][0]; ts=r["times"] if "times" in r else [m["time_wall_clock"]["value"] for m in r["measurements"]]; [print(t) for t in ts]' "$json" >"$secs"
  awk -v n="$name" -v p50="$(percentile "$secs" 50)" -v p95="$(percentile "$secs" 95)" \
    'BEGIN {printf "| exec `%s --version` | %.0f µs | %.0f µs |\n", n, p50*1e6, p95*1e6}'
}

size_row() {
  local name=$1 bin=$2 stripped="$work/$1.stripped"
  cp "$bin" "$stripped"
  chmod u+w "$stripped"
  strip "$stripped" 2>/dev/null || true
  printf '| %s | %s | %s |\n' "$name" \
    "$(numfmt --to=iec-i --suffix=B "$(stat -L -c %s "$bin")")" \
    "$(numfmt --to=iec-i --suffix=B "$(stat -c %s "$stripped")")"
}

# The mcpx daemon, started on a private socket with an empty config so
# no MCP servers are spawned: the figure is the daemon's own HTTP path.
sock="$work/mcpx.sock"
printf '{}\n' >"$work/mcpx.json"
export MCPX_SOCKET="$sock" MCPX_CONFIG="$work/mcpx.json"
export XDG_STATE_HOME="$work/state" XDG_RUNTIME_DIR="$work/run" XDG_CACHE_HOME="$work/cache"
mkdir -p "$XDG_STATE_HOME" "$XDG_RUNTIME_DIR" "$XDG_CACHE_HOME"
"$mcpx_bin" daemon --config "$work/mcpx.json" >"$work/daemon.log" 2>&1 &
daemon_pid=$!
for _ in $(seq 1 100); do
  [ -S "$sock" ] && curl -fsS --unix-socket "$sock" http://mcpx/v1/health >/dev/null 2>&1 && break
  sleep 0.1
done
if ! curl -fsS --unix-socket "$sock" http://mcpx/v1/health >/dev/null; then
  echo "mcpx daemon did not answer on $sock; log follows" >&2
  cat "$work/daemon.log" >&2
  exit 1
fi

socket_row() {
  local path=$1 secs="$work/socket$(echo "$path" | tr '/' '_').secs" urls=()
  for _ in $(seq 1 "$calls"); do urls+=("http://mcpx$path"); done
  # One curl process, one connection reused for every URL; -w prints
  # each request's own time_total. The first 100 are warm-up.
  curl -sS --unix-socket "$sock" -o /dev/null -w '%{time_total}\n' "${urls[@]}" | tail -n +101 >"$secs"
  awk -v p="$path" -v p50="$(percentile "$secs" 50)" -v p95="$(percentile "$secs" 95)" \
    'BEGIN {printf "| mcpx daemon `GET %s`, kept-alive unix socket | %.0f µs | %.0f µs |\n", p, p50*1e6, p95*1e6}'
}

echo "## Real binaries ($system, $(nproc) CPUs)"
echo
echo "| Boundary | p50 | p95 |"
echo "|---|---|---|"
exec_row id "$id_bin"
exec_row mcpx "$mcpx_bin"
socket_row /v1/health
socket_row /v1/status
echo
echo "| Binary | As built | Stripped |"
echo "|---|---|---|"
size_row id "$id_bin"
size_row mcpx "$mcpx_bin"
echo
echo "runs per exec row: $runs; requests per socket row: $((calls - 100)) after 100 warm-up"
