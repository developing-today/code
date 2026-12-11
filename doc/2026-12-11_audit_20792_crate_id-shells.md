# Behavioural Drift Audit: `id-hw-shell`, `id-native-shell`, and `id-tui-shell`

- **Story**: `developing-today/code#20792` (ID docs-versus-code drift audit)
- **Parent / Epic**: `developing-today/code#18437`, `developing-today/code#20785`
- **Audited commit**: `9516b6a85e28984cdfbb9231431f9ccb57b84031`
- **Crate scope**:
  - `pkgs/id/contract/shell-contract.v1.json`
  - `pkgs/id/crates/id-hw-shell/src/lib.rs`
  - `pkgs/id/crates/id-native-shell/src/lib.rs`
  - `pkgs/id/crates/id-tui-shell/src/lib.rs` and `capability-statement.json`
- **Summary**: **7 holds**, **2 drifted**, **1 unverifiable**

## Evidence Table

| # | Behavioural Claim | Doc Location | Code Location | Verdict | Evidence / Notes |
|---|---|---|---|---|---|
| 1 | All three shells speak the F13.1 shell contract (`pkgs/id/contract/shell-contract.v1.json`) and declare its `CONTRACT_NAME`. | `pkgs/id/crates/id-hw-shell/src/lib.rs:59-60`, `id-native-shell/src/lib.rs:65-66`, `id-tui-shell/src/lib.rs:40-41` | `pkgs/id/contract/shell-contract.v1.json:2`, `id-hw-shell/src/lib.rs:60, 79`, `id-native-shell/src/lib.rs:66`, `id-tui-shell/src/lib.rs:41` | `drifted` | **Contract (`shell-contract.v1.json:2`) and `id-tui-shell` (`lib.rs:41`, `capability-statement.json:2`)** name the contract `"id-shell"`, whereas **`id-hw-shell/src/lib.rs:60` and `id-native-shell/src/lib.rs:66`** both define `pub const CONTRACT_NAME: &str = "shell"` (which `id-hw-shell::capability_statement()` also emits at `lib.rs:79`). |
| 2 | `id-native-shell` "emits only the client frames the contract already names (`input`, `paste`, `resize`, `chat`)". | `pkgs/id/crates/id-native-shell/src/lib.rs:7-8` | `pkgs/id/crates/id-native-shell/src/lib.rs:43, 45, 52-60` | `drifted` | **Doc lists only** `input`, `paste`, `resize`, `chat`; **code** also includes `join` (`join_frame`, `join_frame_with_module_identity` at `57`), `form` (`pub mod form;` at `43`), and F13.7 client provider responses (`pub mod providers;` at `45, 52-55`). |
| 3 | `id-hw-shell::capability_statement()` declares `frames_sent: ["join", "form_result"]`, `providers_declared: []`, and names all four exclusions (`rich_rendering`, `free_text_entry`, `world_hosting`, `provider_offers`). | `pkgs/id/crates/id-hw-shell/src/lib.rs:22-29, 64-67` | `pkgs/id/crates/id-hw-shell/src/lib.rs:74-125` | `holds` | All frame lists, empty providers, posture, and four named exclusions match (`82-125`). |
| 4 | All three shells implement `CONTRACT_VERSION = 1`, matching `shell-contract.v1.json`. | `pkgs/id/contract/shell-contract.v1.json:3` | `id-hw-shell/src/lib.rs:62`, `id-native-shell/src/lib.rs:68`, `id-tui-shell/src/lib.rs:45` | `holds` | All three crates define `pub const CONTRACT_VERSION: u64 = 1;`. |
| 5 | `id-native-shell` bounds `MAX_PASTE_BYTES = 4096`, `MAX_RESIZE_WIDTH = 500`, and `MAX_RESIZE_HEIGHT = 200`, surfacing violations via `FrameError`. | `pkgs/id/crates/id-native-shell/src/lib.rs:70-75, 77-92` | `pkgs/id/crates/id-native-shell/src/lib.rs:71-75, 79-111` | `holds` | Constants and `FrameError::{PasteTooLarge, ResizeOutOfRange}` formatting match (`71-111`). |
| 6 | `id-native-shell` exposes `scene`, `audio`, `widget`, and `directory` render/application surfaces. | `pkgs/id/crates/id-native-shell/src/lib.rs:23-37` | `pkgs/id/crates/id-native-shell/src/lib.rs:39, 41, 47, 50` | `holds` | All four modules are declared `pub mod` at crate root. |
| 7 | `id-tui-shell` embeds `capability-statement.json` verbatim in `CAPABILITY_STATEMENT_JSON` and parses it in `capability_statement()`. | `pkgs/id/crates/id-tui-shell/src/lib.rs:14-15, 47-58` | `pkgs/id/crates/id-tui-shell/src/lib.rs:54, 66-68` | `holds` | Uses `include_str!("../capability-statement.json")` (`54`) and `serde_json::from_str(CAPABILITY_STATEMENT_JSON)` (`67`). |
| 8 | `id-tui-shell/capability-statement.json` declares contract `"id-shell"` v1, `providers: []`, 8 sent frames, 6 presented frames, and `/id-world/1` iroh transport. | `pkgs/id/crates/id-tui-shell/src/lib.rs:47-53` | `pkgs/id/crates/id-tui-shell/capability-statement.json:2, 21-28` | `holds` | Every declared field in `capability-statement.json` matches the crate doc (`2, 21-28`). |
| 9 | `id-tui-shell::world_mux` is gated behind the `world-mux` feature. | `pkgs/id/crates/id-tui-shell/src/lib.rs:37` | `pkgs/id/crates/id-tui-shell/src/lib.rs:37-38` | `holds` | `#[cfg(feature = "world-mux")] pub mod world_mux;` (`37-38`). |
| 10 | `id-native-shell/tests/live_session.rs` and `id-tui-shell/tests/capability_statement.rs` pass against a live host and the embedded contract. | `pkgs/id/crates/id-native-shell/src/lib.rs:22-23`, `id-tui-shell/src/lib.rs:16-18` | Runtime integration tests (outside static doc audit) | `unverifiable` | Requires runtime `cargo test` execution in CI/integrator environment. |

## Actionable Drift Summary

1. **`id-hw-shell/src/lib.rs:60` & `id-native-shell/src/lib.rs:66` vs `shell-contract.v1.json:2`**: Align `CONTRACT_NAME` to `"id-shell"` (matching `shell-contract.v1.json:2` and `id-tui-shell/src/lib.rs:41`), or document why hw/native shells use `"shell"` instead of `"id-shell"`.
2. **`id-native-shell/src/lib.rs:7-8`**: Update the client-frame parenthetical to include `join`, `form_result`, and F13.7 provider frames alongside `input`, `paste`, `resize`, and `chat`.
