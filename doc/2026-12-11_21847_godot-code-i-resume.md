# Godot slice 4 runtime resume — code-i, 2026-12-11

Fleet task 28098; continuation of [PR #22398](https://github.com/developing-today/code/pull/22398) and [the original receipt](2026-12-11_21847_godot-slice-4.md). Parent #21847 remains open for behavior and lifecycle parity.

## Corrections

Read-only review found that the native negative oracle expected a clean exit, but the scene only printed a refusal and kept running. Commit `4f7309ed485a698deeb43a74d2d43f18bf4f7b00` quits native smoke on host error and reports a fixed-schema refusal with explicit `snapshot_received`. Any snapshot before refusal invalidates the negative result. No host-provided code or message is copied to the refusal receipt.

`node --test scripts/godot-sketch-presenter-runner.test.mjs` passes five process-boundary tests locally. Oracle: a clean native exit plus structured refusal before any snapshot; timeout, crash, missing/malformed/legacy refusal, prior snapshot or drawn result must fail. These mocked process checks do **not** establish Godot runtime success. A read-only reviewer agreed with the correction.

## Dispatch ledger

- [48771195866](https://github.com/dezren39/fleet/actions/runs/48771195866): superseded/cancellation requested after discovering the native refusal termination defect; no runtime success claimed.
- [48772138562](https://github.com/dezren39/fleet/actions/runs/48772138562): failed before execution. `actions/checkout` treated the abbreviated SHA `4f7309ed485a` as a branch/tag pattern. No build or scene result exists.
- [48772811492](https://github.com/dezren39/fleet/actions/runs/48772811492): pinned host build and exports completed; five process-boundary tests passed on the runner. Failed at the desktop scene oracle, with raw runtime output withheld. Published [runtime closure artifact 16519830968](https://github.com/dezren39/fleet/actions/runs/48772811492/artifacts/16519830968), 66,060,030 bytes, ZIP SHA-256 `9aaad40ed83a2018d5e0850de9a000a57831ec7f5834fad052f352557be44dc6`. No successful scene receipt exists.
- [48777198558](https://github.com/dezren39/fleet/actions/runs/48777198558): consumes that closure via Fleet follow-up, imports it with `gzip -dc "$GITHUB_WORKSPACE/.fleet/previous-output/godot-host-runtime/closure.nar.gz" | nix-store --import`, reads `store-path.txt` from the same directory, then repeats the red/green smoke. Pinned presenter SHA `611351a44ce85ddc840f87b72a32e75fa19706e2` adds fixed-schema native failure classifications (exit code, timeout, script/library/display errors, presence of refusal/result, numeric preflight HTTP status), never raw logs. Result pending.

The successful earlier pinned build had zero published artifacts. The new command builds that same pinned host and runs the actual presenter exports in one job; it also exports the host's runtime Nix closure under `fleet-output/godot-host-runtime/` before launching the smoke, permitting later import even if runtime fails. Live Fleet runner action uploads checkout-relative `fleet-output/` on failure as well as success. A bare binary or prior `/nix/store` path is insufficient across runner containers.

## Reproduction command

Dispatch against the full presenter SHA above using `fleet queue dispatch --repo developing-today/code --ref SHA --followup dezren39/fleet#48755420088 --timeout-minutes 90 --command COMMAND --dispatch --json` after inspecting dry-run placement. `COMMAND` is:

```sh
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y nodejs xvfb xauth unzip curl ca-certificates libfontconfig1 \
  libgl1-mesa-dri libgl1 libx11-6 libxcursor1 libxinerama1 libxrandr2 libxi6 \
  libxrender1 libasound2t64 libpulse0
bun x playwright@1.58.2 install-deps chromium
mkdir -p fleet-output
node --test scripts/godot-sketch-presenter-runner.test.mjs
host_package="$(nix build --impure --expr '
  let flake = builtins.getFlake "github:developing-today/code/98695e1a70ba1d3fcc793f57bcb7f9bcb06a116f?dir=pkgs/id";
  in flake.packages.x86_64-linux.id-web.overrideAttrs (_: { doCheck = false; })
' --out-link "$PWD/target/id-godot-host" --print-out-paths)"
test -x "$host_package/bin/id"
mkdir -p fleet-output/godot-host-runtime
printf '%s\n' "$host_package" > fleet-output/godot-host-runtime/store-path.txt
nix-store --query --requisites "$host_package" > fleet-output/godot-host-runtime/closure-paths.txt
nix-store --export $(cat fleet-output/godot-host-runtime/closure-paths.txt) \
  | gzip -1 > fleet-output/godot-host-runtime/closure.nar.gz
ID_GODOT_HOST_BIN="$host_package/bin/id" ID_GODOT_RED_GREEN=1 \
  bash scripts/godot-sketch-presenter-smoke.sh
```

This pins only the host package. The unchanged Sketch app, host fixture and presenter scripts come from the presenter checkout. The host fixture receives the capability in process memory; no credential is part of the command, project or receipt.
