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

Use the **Prepare** block above on one physical ARM64 Linux or Apple Silicon desktop. Use a checkout including #36184 with native Node 24, Python 3, Rust stable from rustup, and a headed ARM64 Chromium or Chrome. Choose the installed browser executable for your machine. For example, use `export CHROME_BIN="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"` on macOS or `export CHROME_BIN="$(command -v chromium)"` on Linux.

```bash
test "$(node -p 'process.arch')" = arm64
test -x "$CHROME_BIN"
rustc +stable -vV | grep '^host: aarch64-'
export PROBE_DEPS="$out/deps"
version=$(node -p 'require("./pkgs/id-explorer/package.json").devDependencies["playwright-core"]')
npm install --prefix "$PROBE_DEPS" --no-save --no-audit --no-fund "playwright-core@$version"
cargo +stable build --release --locked --manifest-path "$vm/native-compare/Cargo.toml" --target-dir "$out/native"
file "$out/native/release/vm-native-compare" | grep -Ei 'arm64|aarch64'
python3 -I "$vm/device/arm64.py" "$out" --physical
```

Keep the browser visible during capture. Require a successful exit and the final line beginning `Matched Chromium, Cranelift, Pulley and Wasmi`. Record the printed revision and input digest. Each engine must run the same pinned 120 inputs five times. The script checks hardware, build, digest, skipped ticks, summary samples and both strict checks. The Chromium report has physical isolation. Native reports retain the runner's isolated scope.

Archive the JSON and strict logs from `$out/capture/` with your device notes. Keep `work/`, executable files and dependencies out of the evidence. The resource sidecars measure elapsed nanoseconds and child CPU seconds for each entire command including startup. Before and after samples include Linux CPU temperature (°C) and whole-device discharge (W) when available. Use the platform profiler for separate renderer CPU, energy and thermal evidence. Record units and unsupported sensors. A null sample remains unknown.

## Interpret and review

- The canvas frame measurement includes guest work, the ABI read, pixel unpacking and Canvas2D submission. The trends file separately measures through the next animation callback, including refresh waits. This is an input-to-presentation proxy. It cannot verify when a pixel emits light. First playable includes validation, compilation, instantiation and the first rendering opportunity after draw. Repeated launches can benefit from engine caches.
- The workload is silent. The memory field measures guest linear memory. The fuel count is the fixed loop work per step. See the trends file for separate host metrics.
- Require the pinned digest after overwriting and restoring memory in every repetition. Require 120 executed, zero skipped, a successful strict check, and review the latency distribution and deadline misses. A missing comparable baseline is a first observation. It does not prove a regression-free comparison.
- Preserve sanitized output JSON and trends, host context and strict output under `evidence/31893/` in a review PR. Link the results on #32784 and #36101. A reviewer must confirm device provenance, budgets and reproducibility before replacing any pending rows. Leave unmeasured rows null.
