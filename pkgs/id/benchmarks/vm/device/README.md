# Physical VM measurements

Use one clean checkout at a recorded Git revision. The probe runs the pinned WASM-4 micro workload in a visible canvas. It exercises the same guest, input, seed and final digest as the native comparison. It is a renderer benchmark. Keep the separate Launchpad cabinet, gameplay and live deployment checks.

Use a quiet device at normal temperature with the screen on. Record model, OS build, WebView or Chromium version, display refresh rate, power mode, charging state, ambient conditions and any throttling in the evidence notes. Do not include device serial numbers, sign-in data or private applications. Five repetitions of 120 inputs are fixed. Keep failed or over-budget runs. Never label a simulator, CI runner or container physical.

## Prepare

Run from the repository root with Node 24, Python 3, Git, and a clean working tree. Use a new output directory for every capture.

```bash
set -euo pipefail
vm=pkgs/id/benchmarks/vm
out=$(mktemp -d)
git rev-parse HEAD
test -z "$(git status --porcelain)"
validate_vm_result() {
  python3 "$vm/check_regression.py" --results "$1" --baseline "$vm/baselines.json" \
    --thresholds "$vm/alerting-thresholds.json" --strict-budgets
}
printf 'Save results from %s\n' "$out"
```

## Midrange and low-end Android

Use JDK 17, Android SDK 35 with build tools and platform tools, and Gradle 8.14.5. Connect one authorized physical Android device at a time. Run the block once per phone. Change the first line to `tier=android-webview-lowend` on the low-end phone. The debug-only test package has a separate application ID, no Internet permission and no Launchpad credentials. Build and install from the same trusted checkout. If a different test signing key is already installed, preserve that run and use its original signing environment.

```bash
tier=android-webview-midrange
node "$vm/device/measure.mjs" prepare
gradle -p pkgs/id/android --no-daemon -PvmProbe=true :vm-probe:assembleDebug
adb -d install -t -r pkgs/id/android/vm-probe/build/outputs/apk/debug/vm-probe-debug.apk
adb -d shell am start -S -W -n today.developing.id.vmprobe/.ProbeActivity
```

Keep the window visible. Wait for the finished message and two more seconds. Collect the report from this test package only.

```bash
adb -d exec-out run-as today.developing.id.vmprobe cat files/result.json > "$out/$tier.raw.json"
node "$vm/device/measure.mjs" "$tier" "$out" --physical "$out/$tier.raw.json"
validate_vm_result "$out/$tier.json"
```

Capture CPU time and PSS for the Android host separately from the WebView renderer. The trends file reports host process counters and whole-device current, remaining energy and thermal status when available. A missing sensor stays null. Use the device's system profiler for renderer CPU and power rails if available. Record unsupported counters explicitly. Do not equate phone current with app power.

## Physical ARM64 desktop

Use native ARM64 Node, Rust stable, Cargo and a headed ARM64 Chromium or Chrome. Set `CHROME_BIN` to its executable. On Linux the command below finds Chrome. On macOS export its full application executable path first.

```bash
test "$(node -p 'process.arch')" = arm64
export CHROME_BIN="${CHROME_BIN:-$(command -v google-chrome)}"
export PROBE_DEPS="$out/deps"
version=$(node -p 'require("./pkgs/id-explorer/package.json").devDependencies["playwright-core"]')
npm install --prefix "$PROBE_DEPS" --no-save --no-audit --no-fund "playwright-core@$version"
node "$vm/device/measure.mjs" desktop-arm64 "$out" --physical
validate_vm_result "$out/desktop-arm64.json"
base="$vm/native-compare"
cargo +stable build --release --locked --manifest-path "$base/Cargo.toml" --target-dir "$out/native"
node "$base/run_native_compare.mjs" --bin "$out/native/release/vm-native-compare" \
  --workdir "$out/work" --frames 120 --reps 5 --out "$out/native.json" \
  --comparison-out "$out/native-summary.json"
validate_vm_result "$out/native.json"
```

The native runner reports its own isolation scope. Retain that field. Pair with the physical browser report and the device record. Record platform CPU, energy and thermal counters before and after each run with the system profiler. Include measurement units and identify unsupported sensors.

## Interpret and review

- The canvas frame measurement includes guest work, the ABI read, pixel unpacking and Canvas2D submission. The trends file separately measures through the next animation callback, including refresh waits. This is an input-to-presentation proxy. It cannot verify when a pixel emits light. First playable includes validation, compilation, instantiation and the first rendering opportunity after draw. Repeated launches can benefit from engine caches.
- The workload is silent. The memory field measures guest linear memory. The fuel count is the fixed loop work per step. See the trends file for separate host metrics.
- Require the pinned digest after overwriting and restoring memory in every repetition. Require 120 executed, zero skipped, a successful strict check, and review the latency distribution and deadline misses. A missing comparable baseline is a first observation. It does not prove a regression-free comparison.
- Preserve sanitized output JSON and trends, host context and strict output under `evidence/31893/` in a review PR. Link the results on #32784 and #36101. A reviewer must confirm device provenance, budgets and reproducibility before replacing any pending rows. Leave unmeasured rows null.
