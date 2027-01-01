#!/usr/bin/env bash
# linux-install-oracle.sh — the clean-distro Linux installation oracle
# (#23089, acceptance item 2; pkgs/id/book/research/releases.md, "First
# installation oracle", row 1).
#
# Two halves, so the build and the check never share a machine state:
#
#   pack  --store-path PATH --rev SHA --module WASM OUTDIR
#         On a machine with Nix: write the runtime closure of the built
#         `id` package as a tar.gz, a manifest naming the source
#         revision, the store path, the SHA-256 of bin/id and of the world
#         module, the module's BLAKE3 hash (the world's module identity,
#         which the guest pins with --module-hash), a copy of that module
#         (world.wasm), and a SHA256SUMS file.
#
#   check --manifest FILE [--port PORT] [--timeout SECONDS]
#         In a clean distribution image with the closure mounted at
#         /nix and no Nix installed: identify the build (the manifest's
#         revision and store path, and bin/id's SHA-256 recomputed here),
#         launch it, serve the bundled world module on loopback, invite a
#         guest, join as the guest, chat a line carrying a fresh nonce and
#         see it come back, send the module one known input and see its
#         view change, read the world records, stop the host, and check
#         the journal the host wrote with `id world journal check`. It prints one line:
#           ORACLE verdict=PASS|FAIL distro=<id>-<version> rev=<sha> ...
#
# Not covered yet: the scoped file-provider refusal. `client.file.read`
# lives in the native shell (crates/id-native-shell), a windowed client,
# and a CLI check cannot qualify a GUI (releases.md). That slice needs a
# display server in the image and is tracked separately.
#
# The admin token and the guest capability travel only in environment
# variables (ID_WORLD_ADMIN_TOKEN, ID_WORLD_CAPABILITY), never on a
# command line. All traffic is direct loopback with relay, gossip and
# mDNS off.
#
# Exit status: 0 PASS, 1 FAIL, 2 usage error. Arguments are parsed
# strictly before any file, process or network use.
#
# Usage: linux-install-oracle.sh pack --store-path PATH --rev SHA --module WASM OUTDIR
#        linux-install-oracle.sh check --manifest FILE [--port PORT]
#                                      [--timeout SECONDS]
#        linux-install-oracle.sh --help
set -euo pipefail

PROG="linux-install-oracle.sh"

usage() {
  sed -n '2,/^set -euo pipefail$/p' "$0" | sed '$d; s/^# \?//'
}

fail_usage() {
  printf '%s: usage error: %s\n' "$PROG" "$1" >&2
  printf 'usage: %s pack --store-path PATH --rev SHA --module WASM OUTDIR | check --manifest FILE [--port PORT] [--timeout SECONDS]\n' "$PROG" >&2
  exit 2
}

is_positive_int() {
  case "$1" in
  '' | *[!0-9]*) return 1 ;;
  *) [ "$1" -gt 0 ] ;;
  esac
}

is_store_path() {
  [[ $1 =~ ^/nix/store/[0-9a-z]{32}-[A-Za-z0-9+._?=-]+$ ]]
}

[ $# -gt 0 ] || fail_usage "missing mode (pack or check)"
mode="$1"
shift
case "$mode" in
--help | -h)
  usage
  exit 0
  ;;
pack | check) ;;
*) fail_usage "unknown mode $(printf '%q' "$mode")" ;;
esac

store_path=""
rev=""
module=""
outdir=""
manifest=""
port=17011
timeout_s=120

while [ $# -gt 0 ]; do
  case "$1" in
  --store-path | --rev | --module | --manifest | --port | --timeout)
    opt="$1"
    if [ $# -lt 2 ] || [ -z "$2" ]; then
      fail_usage "$opt requires a non-empty value"
    fi
    val="$2"
    shift 2
    ;;
  --store-path=* | --rev=* | --module=* | --manifest=* | --port=* | --timeout=*)
    opt="${1%%=*}"
    val="${1#*=}"
    [ -n "$val" ] || fail_usage "$opt requires a non-empty value"
    shift
    ;;
  -*) fail_usage "unknown argument $(printf '%q' "$1")" ;;
  *)
    [ "$mode" = pack ] || fail_usage "unexpected argument $(printf '%q' "$1")"
    [ -z "$outdir" ] || fail_usage "only one OUTDIR"
    outdir="$1"
    shift
    continue
    ;;
  esac
  case "$mode:$opt" in
  pack:--store-path) store_path="$val" ;;
  pack:--rev) rev="$val" ;;
  pack:--module) module="$val" ;;
  check:--manifest) manifest="$val" ;;
  check:--port) port="$val" ;;
  check:--timeout) timeout_s="$val" ;;
  *) fail_usage "$opt does not apply to $mode" ;;
  esac
done

# ---------------------------------------------------------------------------
# pack
# ---------------------------------------------------------------------------
if [ "$mode" = pack ]; then
  [ -n "$store_path" ] || fail_usage "pack needs --store-path"
  [ -n "$rev" ] || fail_usage "pack needs --rev"
  [ -n "$module" ] || fail_usage "pack needs --module"
  [ -n "$outdir" ] || fail_usage "pack needs OUTDIR"
  is_store_path "$store_path" || fail_usage "--store-path is not a /nix/store path"
  [[ $rev =~ ^[0-9a-f]{40}$ ]] || fail_usage "--rev must be a 40-character commit SHA"
  if [ -e "$outdir" ] && [ -n "$(ls -A "$outdir" 2>/dev/null)" ]; then
    fail_usage "OUTDIR must be absent or empty"
  fi
  [ -x "$store_path/bin/id" ] || {
    printf '%s: no executable at %s/bin/id\n' "$PROG" "$store_path" >&2
    exit 1
  }
  [ -f "$module" ] || {
    printf '%s: no world module at %q\n' "$PROG" "$module" >&2
    exit 1
  }
  # The world names its module by the BLAKE3 hash of its bytes.
  if command -v b3sum >/dev/null 2>&1; then
    module_blake3="$(b3sum --no-names "$module")"
  else
    module_blake3="$(nix run nixpkgs#b3sum -- --no-names "$module")"
  fi
  [[ $module_blake3 =~ ^[0-9a-f]{64}$ ]] || {
    printf '%s: could not hash the world module\n' "$PROG" >&2
    exit 1
  }
  # Process substitution would hide a failed query that printed a partial
  # closure. Validate the complete result before making a bundle.
  if ! closure_text="$(nix-store -qR "$store_path" | LC_ALL=C sort -u)"; then
    printf '%s: closure query failed for %s\n' "$PROG" "$store_path" >&2
    exit 1
  fi
  closure=()
  if [ -n "$closure_text" ]; then
    mapfile -t closure <<<"$closure_text"
  fi
  [ "${#closure[@]}" -gt 0 ] || {
    printf '%s: empty closure for %s\n' "$PROG" "$store_path" >&2
    exit 1
  }
  rel=()
  root_present=0
  for path in "${closure[@]}"; do
    is_store_path "$path" || {
      printf '%s: unexpected closure entry %q\n' "$PROG" "$path" >&2
      exit 1
    }
    if [ "$path" = "$store_path" ]; then root_present=1; fi
    rel+=("${path#/}")
  done
  [ "$root_present" -eq 1 ] || {
    printf '%s: closure omits root %s\n' "$PROG" "$store_path" >&2
    exit 1
  }
  mkdir -p "$outdir"
  cp "$module" "$outdir/world.wasm"
  tar -C / --owner=0 --group=0 --numeric-owner -czf "$outdir/closure.tar.gz" "${rel[@]}"
  id_sha="$(sha256sum "$store_path/bin/id" | cut -d' ' -f1)"
  closure_bytes="$(du -scb "${closure[@]}" | tail -1 | cut -f1)"
  {
    printf 'rev=%s\n' "$rev"
    printf 'store_path=%s\n' "$store_path"
    printf 'id_sha256=%s\n' "$id_sha"
    printf 'module_sha256=%s\n' "$(sha256sum "$outdir/world.wasm" | cut -d' ' -f1)"
    printf 'module_blake3=%s\n' "$module_blake3"
    printf 'closure_paths=%s\n' "${#closure[@]}"
    printf 'closure_bytes=%s\n' "$closure_bytes"
  } >"$outdir/manifest.txt"
  (cd "$outdir" && sha256sum closure.tar.gz manifest.txt world.wasm >SHA256SUMS)
  printf 'PACK rev=%s store_path=%s closure_paths=%s closure_bytes=%s\n' \
    "$rev" "$store_path" "${#closure[@]}" "$closure_bytes"
  exit 0
fi

# ---------------------------------------------------------------------------
# check
# ---------------------------------------------------------------------------
[ -n "$manifest" ] || fail_usage "check needs --manifest"
is_positive_int "$port" && [ "$port" -lt 65536 ] || fail_usage "--port must be 1-65535"
is_positive_int "$timeout_s" || fail_usage "--timeout must be a positive integer"
[ -f "$manifest" ] || fail_usage "manifest not found: $manifest"

distro="unknown"
if [ -r /etc/os-release ]; then
  # shellcheck disable=SC1091 # the image's own release file
  distro="$(. /etc/os-release && printf '%s-%s' "${ID:-unknown}" "${VERSION_ID:-rolling}")"
fi
distro="$(printf '%s' "$distro" | tr -c 'A-Za-z0-9._-' '_')"

m_rev=""
m_store=""
m_sha=""
m_module_sha=""
m_module_blake3=""
while IFS= read -r line || [ -n "$line" ]; do
  case "$line" in
  rev=*) m_rev="${line#rev=}" ;;
  store_path=*) m_store="${line#store_path=}" ;;
  id_sha256=*) m_sha="${line#id_sha256=}" ;;
  module_sha256=*) m_module_sha="${line#module_sha256=}" ;;
  module_blake3=*) m_module_blake3="${line#module_blake3=}" ;;
  closure_paths=* | closure_bytes=*) ;;
  *)
    printf '%s: unexpected manifest line\n' "$PROG" >&2
    exit 1
    ;;
  esac
done <"$manifest"

verdict() {
  # $1 = PASS|FAIL, $2 = step, $3 = reason
  printf 'ORACLE verdict=%s distro=%s rev=%s step=%s reason=%s\n' \
    "$1" "$distro" "${m_rev:-unknown}" "$2" "$3"
}

[[ $m_rev =~ ^[0-9a-f]{40}$ ]] || {
  verdict FAIL manifest "bad-rev"
  exit 1
}
is_store_path "$m_store" || {
  verdict FAIL manifest "bad-store-path"
  exit 1
}
[[ $m_sha =~ ^[0-9a-f]{64}$ ]] || {
  verdict FAIL manifest "bad-sha"
  exit 1
}
[[ $m_module_sha =~ ^[0-9a-f]{64}$ ]] || {
  verdict FAIL manifest "bad-module-sha"
  exit 1
}
[[ $m_module_blake3 =~ ^[0-9a-f]{64}$ ]] || {
  verdict FAIL manifest "bad-module-hash"
  exit 1
}

for tool in sha256sum mktemp date od tr sleep grep head tail wc dirname ls; do
  command -v "$tool" >/dev/null 2>&1 || {
    verdict FAIL tools "missing-$tool"
    exit 1
  }
done

if command -v nix >/dev/null 2>&1 || command -v nix-store >/dev/null 2>&1; then
  verdict FAIL clean "nix-present"
  exit 1
fi

id_bin="$m_store/bin/id"
[ -x "$id_bin" ] || {
  verdict FAIL install "no-binary"
  exit 1
}

# 1. identify: the bytes here are the bytes that were built.
got_sha="$(sha256sum "$id_bin" | cut -d' ' -f1)"
[ "$got_sha" = "$m_sha" ] || {
  verdict FAIL identify "sha-mismatch"
  exit 1
}
world_module="$(cd "$(dirname "$manifest")" && pwd)/world.wasm"
[ -f "$world_module" ] || {
  verdict FAIL identify "no-module"
  exit 1
}
[ "$(sha256sum "$world_module" | cut -d' ' -f1)" = "$m_module_sha" ] || {
  verdict FAIL identify "module-sha-mismatch"
  exit 1
}
printf 'identify: rev %s, %s, bin/id sha256 %s\n' "$m_rev" "$m_store" "$got_sha"

run_dir="$(mktemp -d)"
# `serve --world` keeps world directories under ./.id-worlds, so the
# host runs from inside the run directory.
cd "$run_dir"
host_dir="$run_dir/host"
serve_log="$run_dir/serve.log"
serve_pid=""
join_pid=""
world="oracle"

cleanup() {
  if [ -n "$join_pid" ] && kill -0 "$join_pid" 2>/dev/null; then
    kill "$join_pid" 2>/dev/null || true
  fi
  if [ -n "$serve_pid" ] && kill -0 "$serve_pid" 2>/dev/null; then
    kill "$serve_pid" 2>/dev/null || true
    wait "$serve_pid" 2>/dev/null || true
  fi
}
trap cleanup EXIT

fail() {
  # $1 = step, $2 = reason, $3 = log to show (optional)
  if [ -n "${3:-}" ] && [ -f "$3" ]; then
    printf -- '--- %s (last 30 lines)\n' "$3"
    tail -n 30 "$3" || true
  fi
  verdict FAIL "$1" "$2"
  exit 1
}

# 2. launch: the binary starts on this distribution and reports itself.
"$id_bin" --version >"$run_dir/version.txt" 2>&1 || fail launch "version-exit" "$run_dir/version.txt"
first_version="$(head -n 1 "$run_dir/version.txt")"
[[ $first_version =~ [0-9]+\.[0-9]+\.[0-9]+ ]] || fail launch "version-text" "$run_dir/version.txt"
printf 'launch: %s\n' "$first_version"

ID_WORLD_ADMIN_TOKEN="$(od -An -tx1 -N 16 /dev/urandom | tr -d ' \n')"
export ID_WORLD_ADMIN_TOKEN
[ -n "$ID_WORLD_ADMIN_TOKEN" ] || fail serve "no-admin-token"

# 3. serve a world on loopback.
"$id_bin" --data-dir "$host_dir" serve --world --world-name "$world" \
  --world-module "$world_module" --iroh-port "$port" --no-relay --no-gossip --no-mdns \
  >"$serve_log" 2>&1 &
serve_pid=$!

node=""
deadline=$(($(date +%s) + timeout_s))
while :; do
  kill -0 "$serve_pid" 2>/dev/null || fail serve "exited" "$serve_log"
  node="$("$id_bin" --data-dir "$host_dir" id 2>/dev/null || true)"
  [[ $node =~ ^[0-9a-f]{64}$ ]] && break
  [ "$(date +%s)" -lt "$deadline" ] || fail serve "no-node-id" "$serve_log"
  sleep 2
done
deadline=$(($(date +%s) + timeout_s))
until "$id_bin" world list "$node" --addr "127.0.0.1:$port" --no-relay >/dev/null 2>&1; do
  kill -0 "$serve_pid" 2>/dev/null || fail serve "exited" "$serve_log"
  [ "$(date +%s)" -lt "$deadline" ] || fail serve "not-reachable" "$serve_log"
  sleep 2
done
printf 'serve: world %s on 127.0.0.1:%s\n' "$world" "$port"

# 4. invite a guest.
capability="$("$id_bin" world invite "$node" --name guest --world "$world" \
  --addr "127.0.0.1:$port" --no-relay 2>"$run_dir/invite.err")" ||
  fail invite "exit" "$run_dir/invite.err"
[ -n "$capability" ] || fail invite "empty"
export ID_WORLD_CAPABILITY="$capability"
printf 'invite: guest capability issued\n'

# 5. join, act, and see the action come back.
nonce="oracle-$(od -An -tx1 -N 6 /dev/urandom | tr -d ' \n')"
join_err="$run_dir/join.err"
join_out="$run_dir/join.out"
: >"$join_out"
coproc JOIN {
  "$id_bin" world join "$node" --world "$world" \
    --addr "127.0.0.1:$port" --no-relay --module-hash "$m_module_blake3" \
    --command-mode --json 2>"$join_err"
}
# shellcheck disable=SC2154 # JOIN_PID and JOIN are set by the coproc
join_pid="$JOIN_PID"
# shellcheck disable=SC2154
join_out_fd="${JOIN[0]}"
# shellcheck disable=SC2154
join_in_fd="${JOIN[1]}"

frame=""
IFS= read -r -t "$timeout_s" frame <&"$join_out_fd" || fail join "no-first-frame" "$join_err"
printf '%s\n' "$frame" >>"$join_out"
printf 'join: first server frame received\n'

# In command mode a plain line is chat; commands start with a slash.
printf '%s\n' "$nonce" >&"$join_in_fd" || fail act "write" "$join_err"
seen=0
deadline=$(($(date +%s) + timeout_s))
while [ "$(date +%s)" -lt "$deadline" ]; do
  if IFS= read -r -t 5 frame <&"$join_out_fd"; then
    printf '%s\n' "$frame" >>"$join_out"
    case "$frame" in
    *"$nonce"*)
      seen=1
      break
      ;;
    esac
  elif ! kill -0 "$join_pid" 2>/dev/null; then
    break
  fi
done
[ "$seen" = 1 ] || fail act "nonce-not-echoed" "$join_out"
printf 'act: chat %s came back from the host\n' "$nonce"

# The module's own action: "inc" (hex 696e63) moves its view to count=1.
printf '/input 696e63\n' >&"$join_in_fd" || fail act "write-input" "$join_err"
seen=0
deadline=$(($(date +%s) + timeout_s))
while [ "$(date +%s)" -lt "$deadline" ]; do
  if IFS= read -r -t 5 frame <&"$join_out_fd"; then
    printf '%s\n' "$frame" >>"$join_out"
    case "$frame" in
    *count=1*)
      seen=1
      break
      ;;
    esac
  elif ! kill -0 "$join_pid" 2>/dev/null; then
    break
  fi
done
[ "$seen" = 1 ] || fail act "input-not-applied" "$join_out"
printf 'act: input inc moved the world to count=1\n'

printf '/quit\n' >&"$join_in_fd" || true
deadline=$(($(date +%s) + 30))
while kill -0 "$join_pid" 2>/dev/null; do
  [ "$(date +%s)" -lt "$deadline" ] || fail join "no-exit-after-quit" "$join_err"
  sleep 1
done
wait "$join_pid" || fail join "exit-status" "$join_err"
join_pid=""

# 6. read the records with the guest capability.
"$id_bin" world records "$node" --world "$world" \
  --addr "127.0.0.1:$port" --no-relay \
  >"$run_dir/records.out" 2>"$run_dir/records.err" ||
  fail records "exit" "$run_dir/records.err"
[ -s "$run_dir/records.out" ] || fail records "empty"
printf 'records: %s bytes\n' "$(wc -c <"$run_dir/records.out" | tr -d ' ')"

# 7. stop the host and reconcile its journal.
kill "$serve_pid" 2>/dev/null || true
wait "$serve_pid" 2>/dev/null || true
serve_pid=""
# World directories are hidden (.id-worlds), so the search includes dot
# directories wherever serve put them.
shopt -s globstar nullglob dotglob
journals=("$run_dir"/**/journal.jsonl)
shopt -u globstar nullglob dotglob
if [ "${#journals[@]}" -eq 0 ]; then
  ls -laR "$run_dir" | head -n 80 >"$run_dir/tree.txt" 2>&1 || true
  fail journal "none-written" "$run_dir/tree.txt"
fi
inputs=0
for journal in "${journals[@]}"; do
  dir="$(dirname "$journal")"
  "$id_bin" world journal check "$dir" --json >"$run_dir/journal-check.json" 2>&1 ||
    fail journal "invalid" "$run_dir/journal-check.json"
  inputs=$((inputs + $(grep -c . "$journal" || true)))
done
[ "$inputs" -gt 0 ] || fail journal "empty" "$run_dir/journal-check.json"
printf 'journal: %s checked valid, %s entries\n' "${#journals[@]}" "$inputs"

trap - EXIT
verdict PASS complete "journals=${#journals[@]},entries=$inputs"
