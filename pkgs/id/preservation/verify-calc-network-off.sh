#!/usr/bin/env bash
# Reopen a previously verified Calculator on a Linux test host. Only
# the replay child is disconnected; downloading the fixture and tools
# before this command is outside the proof.
set -euo pipefail
if [[ $# != 2 || ! $2 =~ ^[a-f0-9]{64}$ ]]; then
    printf 'usage: %s VERIFIED_CALC.wasm EXPECTED_SHA256\n' "$0" >&2
    exit 2
fi

artifact=$(realpath -e -- "$1")
digest=$2
runner_uid=$(id -u)
runner_gid=$(id -g)
test "$runner_uid" != 0
outer_network=$(readlink /proc/self/ns/net)
test -n "$outer_network"
harness=$(realpath -e -- pkgs/id/scripts/test-preservation-calc-plaza.py)
unshare_bin=$(command -v unshare)
env_bin=$(command -v env)
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
mkdir -- "$scratch/bin"
ln -s -- "$(command -v python3)" "$scratch/bin/python3"
ln -s -- "$(command -v node)" "$scratch/bin/node"

printf '%s  %s\n' "$digest" "$artifact" | sha256sum --check --strict
sudo -n -- "$unshare_bin" --net --setgid "$runner_gid" --setuid "$runner_uid" \
    "$env_bin" -i PATH="$scratch/bin" HOME="$scratch" ROC="$scratch/no-roc" LC_ALL=C \
    "$scratch/bin/python3" -I - "$runner_uid" "$runner_gid" "$outer_network" "$harness" "$artifact" "$digest" <<'PY'
import os
import runpy
import shutil
import sys

uid, gid, caller_namespace, harness, artifact, digest = sys.argv[1:]
if os.getuid() != int(uid) or os.geteuid() != int(uid) or int(uid) == 0:
    raise SystemExit("replay must run as the non-root caller")
if os.getgid() != int(gid) or os.getegid() != int(gid):
    raise SystemExit("replay must use the caller's group")
if os.readlink("/proc/self/ns/net") == caller_namespace:
    raise SystemExit("no fresh network namespace")
with open("/proc/self/net/dev", encoding="ascii") as links:
    interfaces = {line.split(":", 1)[0].strip() for line in list(links)[2:]}
if interfaces != {"lo"}:
    raise SystemExit("the replay namespace has a non-loopback interface")
if shutil.which("roc") is not None:
    raise SystemExit("the replay process has access to Roc on its tool path")
print("CALC_REPLAY_FRESH_NETNS=loopback-only", flush=True)
sys.argv = [harness, "--staged-wasm", artifact, "--sha256", digest]
runpy.run_path(harness, run_name="__main__")
PY
