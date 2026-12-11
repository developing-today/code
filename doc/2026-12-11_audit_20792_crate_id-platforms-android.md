# Behavioural Drift Audit: `id-android-remote`, `id-platform-gopher`, and `id-platform-html`

- **Story**: `developing-today/code#20792` (ID docs-versus-code drift audit)
- **Parent / Epic**: `developing-today/code#18437`, `developing-today/code#20785`
- **Audited commit**: `4c1979d68f908db00e1e55ae05c36d4fea9fe5a8`
- **Crate scope**:
  - `pkgs/id/crates/id-android-remote/src/{lib,android_input,android_jni}.rs`
  - `pkgs/id/crates/id-platform-gopher/src/lib.rs`
  - `pkgs/id/crates/id-platform-html/src/lib.rs`
- **Summary**: **8 holds**, **1 drifted**, **1 unverifiable**

## Evidence Table

| # | Behavioural Claim | Doc Location | Code Location | Verdict | Evidence / Notes |
|---|---|---|---|---|---|
| 1 | `dot_stuff_gopher_text` encodes plain-text Gopher documents with "zero control/ESC bytes". | `pkgs/id/crates/id-platform-gopher/src/lib.rs:34-36` | `pkgs/id/crates/id-platform-gopher/src/lib.rs:41-44` | `drifted` | **Doc says** `dot_stuff_gopher_text` emits zero control/ESC bytes; **code** filters `.filter(|&c| !c.is_control() || c == '\t')` (`43`), explicitly preserving horizontal tab (`\t`, ASCII `0x09`, a control character). |
| 2 | `ActiveModule::from_module_info` reads `active_module_hash` and computes `release_identity` via `release_manifest_identity` only when `active_module_provenance.origin == "bundle"`. | `pkgs/id/crates/id-android-remote/src/lib.rs:22-35` | `pkgs/id/crates/id-android-remote/src/lib.rs:38-52` | `holds` | Reads `active_module_hash` (`39-42`) and gates `release_manifest_identity` on `provenance["origin"] == "bundle"` (`44-47`). |
| 3 | `INITIAL_VIEW_TIMEOUT` is 30s, `TAP_CLICK_THRESHOLD_MS` is 250ms, and `tap_pointer_frames` emits a `press` followed by a `release` whose `is_click` is `held_duration_ms < TAP_CLICK_THRESHOLD_MS`. | `pkgs/id/crates/id-android-remote/src/lib.rs:55-80` | `pkgs/id/crates/id-android-remote/src/lib.rs:56, 66, 81-103` | `holds` | Constants (`56, 66`) and the two-frame `press`/`release` sequence (`82-102`) match exactly. |
| 4 | `AndroidInputQueue` bounds capacity at `MAX_INPUT_SAMPLES = 256` (`MAX_FLING_SAMPLES = 32`, `MAX_FLING_DELTA = 32`); overflow refuses further samples and appends sorted `TouchInput::Cancel` for open contacts on `drain()`. | `pkgs/id/crates/id-android-remote/src/android_input.rs:7-12, 24-25` | `pkgs/id/crates/id-android-remote/src/android_input.rs:8-12, 26-37, 91-103` | `holds` | Overflow sets `overflowed = true` (`30-36`), refusing further pushes (`27-29`), and `drain()` emits sorted `TouchInput::Cancel` for all open contacts (`93-102`). |
| 5 | `push_fling` queues a finite 16ms / 0.75-decay fling atomically or refuses it when overflowed, contacts are open, multitouch occurred, velocities are non-finite, or capacity would be exceeded. | `pkgs/id/crates/id-android-remote/src/android_input.rs:9-10, 57-58` | `pkgs/id/crates/id-android-remote/src/android_input.rs:59-88` | `holds` | Clamps velocity to `[-2000.0, 2000.0]` (`71`), generates up to `MAX_FLING_SAMPLES` steps (`73-82`), and refuses atomically before `extend` (`63-69, 83-85`). |
| 6 | JNI `nativeTouch` action codes map `TOUCH_DOWN = 0`, `TOUCH_MOVE = 1`, `TOUCH_UP = 2`, `TOUCH_CANCEL = 3`. | `pkgs/id/crates/id-android-remote/src/android_jni.rs:59` | `pkgs/id/crates/id-android-remote/src/android_jni.rs:60-63` | `holds` | All four constants match (`60-63`). |
| 7 | `dot_stuff_gopher_text` applies RFC 1436 §3.6 leading-dot stuffing, strict `\r\n` line endings, and a terminating `.\r\n` sentinel. | `pkgs/id/crates/id-platform-gopher/src/lib.rs:34-36` | `pkgs/id/crates/id-platform-gopher/src/lib.rs:38-53` | `holds` | Doubles leading `.` (`45-47`), appends `\r\n` per line (`49`), and terminates with `.\r\n` (`51`). |
| 8 | `id-platform-html::render_view_to_html` lowers `WorldSurface::Semantic` with `wasm_embed_script: Some("/static/roc-web-wasm/embed.mjs")` and falls back to `render_text_view_to_html` (`wasm_embed_script: None`) for non-semantic/plain-text views. | `pkgs/id/crates/id-platform-html/src/lib.rs:1-7, 72-73` | `pkgs/id/crates/id-platform-html/src/lib.rs:75-91, 139-146` | `holds` | Semantic views pass `Some("/static/roc-web-wasm/embed.mjs")` (`84`), while fallback text views pass `None` (`144`). |
| 9 | `to_render_doc` converts a validated `id-core` `SemanticSurface` into `id-render`'s target-neutral `SemanticDoc`. | `pkgs/id/crates/id-platform-html/src/lib.rs:27-28` | `pkgs/id/crates/id-platform-html/src/lib.rs:30-70` | `holds` | Recursively converts `title`, `root` (`convert_node`), and `actions` (`convert_action`) (`30-70`). |
| 10 | `nativeTouch` action codes (`0..=3`) match the Kotlin `NativeBridge.kt` mirror. | `pkgs/id/crates/id-android-remote/src/android_jni.rs:59` | Kotlin Android shell (`NativeBridge.kt`, outside Rust crate) | `unverifiable` | Cross-language parity with `NativeBridge.kt` lies outside the Rust crate scope audited here. |

## Actionable Drift Summary

1. **`id-platform-gopher/src/lib.rs:34-36` vs `41-44`**: Update the doc comment on `dot_stuff_gopher_text` to state "zero control/ESC bytes other than horizontal tab (`\t`)" — or strip `\t` if strict zero-control-byte output is intended.
