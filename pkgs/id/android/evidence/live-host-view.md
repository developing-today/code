# Android live-host view proof

Captured on the `id-relay` Android 35 x86_64 AVD after connecting the APK to a
local `/id-world/1` host over Iroh using the direct `node-id@10.0.2.2:port`
address form. The host served the tic-tac-toe view `------- plays=0 next=X`.

- Cargo tests: [Fleet run 45579858842](https://github.com/developing-today-forks/fleet/actions/runs/45579858842) — two unit tests and one live-session integration test passed after the review fixes.
- Host demo build: [Fleet run 45574035360](https://github.com/dezren39/fleet/actions/runs/45574035360).
- APK build command: [Fleet run 45580132007](https://github.com/developing-today-forks/fleet/actions/runs/45580132007) passed Gradle `assembleDebug` and `check-android-shell.sh`; the APK artifact was published.
- Pressing Home and returning stops the session and polling; the shell shows its disconnected prompt and requires an explicit reconnect. A UI hierarchy dump confirmed the status and host-view `TextView`s expose their current text without overriding it with `contentDescription`.

This demonstrates the live view path. Android tap, drag, and scroll relay are
not part of this slice.

![Connected Android live-host view](live-host-view.png)

## Plaza, Web Wasm, and Stdio ABI Cross-References

The Android client receives rendered world frames over `/id-world/1`, while the hosted guest module itself executes on the world host under the pinned platform ABI contracts (audited at `45e7768a214b`):

- **Plaza Wasm ABI (`roc-world`):** [`examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) specifies exported linear `memory` and the 16 `plaza_*` host/guest symbols implemented across [`examples/roc-world/host/src/host.zig`](../../examples/roc-world/host/src/host.zig), [`examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc), and [`crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI (`roc-web-wasm`):** [`examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) specifies exported linear `memory` and the 14 `web_*` exports implemented across [`examples/roc-web-wasm/host/src/host.zig`](../../examples/roc-web-wasm/host/src/host.zig) and [`examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc).
- **Stdio platform (`roc-stdio`):** [`examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) exposes the 3 pure guest entrypoints (`roc_init`, `roc_update`, `roc_view`).
- **Wasm32 linker stack globals (`roc-world` & `roc-web-wasm`):** Built Wasm32 guest modules export linker-managed stack globals (`__stack_pointer`, `__stack_low`, `__stack_high`) alongside linear `memory`, matching the `wasm32-freestanding` host build contract in [`roc-world/ABI.md`](../../examples/roc-world/ABI.md) and [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
