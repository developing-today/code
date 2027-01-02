# ID Docs Drift Audit -- Slice 37: Crate `id-firmware` Docs and Book Contract

- **Snapshot commit**: `9d7a80ca5f0e7a5e30979a03ab1d30f947dff1a7` (prior snapshot `6e270406dee5f2f5ae78588df1dc1462d2368582`)
- **Generated (UTC)**: `2027-01-02T14:38:00Z` (prior `2027-01-02T08:35:00Z`)
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**:
  - `pkgs/id/firmware/Cargo.toml:1-38`
  - `pkgs/id/firmware/src/lib.rs:1-38`
  - `pkgs/id/book/library/crates.md:19,23,75`
  - `pkgs/id/book/development/layout.md:60`
  - `pkgs/id/book/library/facade.md:100,119`
- **Claims extracted**: `8`
- **Verdicts**: `8` holds | `0` drifted | `0` unverifiable

## Behavioural and Contract Claims

| ID      | Doc `file:line`                                                  | Claim Summary                                                                                                                                                                                                                                                                               | Code Evidence (`file:line`)                                                                                                                                                                               | Verdict   | Disposition |
| ------- | ---------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------- | ----------- |
| `FW-01` | `pkgs/id/book/library/crates.md:75`; `layout.md:60`              | `id-firmware` lives at `pkgs/id/firmware/` outside `crates/` and declares `3` public modules (`device`, `target`, `thin_profile`).                                                                                                                                                          | `pkgs/id/firmware/src/lib.rs:28-30` (`pub mod device;`, `pub mod target;`, `pub mod thin_profile;`); `pkgs/id/firmware/src/device.rs` (302 lines), `target.rs` (30 lines), `thin_profile.rs` (854 lines). | **holds** | None        |
| `FW-02` | `pkgs/id/book/library/crates.md:75`                              | Crate root re-exports `FirmwareDevice`, `JitteredBackoff`, `ThinClient`, `DeviceManifest` (from `id-caps`), and the broker contract (`Authenticator`, `BrokerError`, `Credential`, `FakeBroker`, `MIN_TIME_TICK_MS`, `PROTOCOL_VERSION`, `RECONNECT_CAP_MS`, `backoff_delay_ms`, `topics`). | `pkgs/id/firmware/src/lib.rs:32-38` matches every named re-export verbatim.                                                                                                                               | **holds** | None        |
| `FW-03` | `pkgs/id/book/library/crates.md:23,75`; `facade.md:119`          | Production dependencies include root `id` with `default-features = false, features = ["world"]`, `id-caps`, and `id-wire` (plus `anyhow` and `serde_json`).                                                                                                                                 | `pkgs/id/firmware/Cargo.toml:25-30` (`anyhow`, `id` with `default-features = false, features = ["world"]`, `id-caps`, `id-wire`, `serde_json`).                                                           | **holds** | None        |
| `FW-04` | `pkgs/id/book/library/crates.md:75`; `firmware/Cargo.toml:21-23` | Single Cargo feature `host-test = []` enables the FakeDevice conformance suite in `tests/conformance.rs`.                                                                                                                                                                                   | `pkgs/id/firmware/Cargo.toml:21-23` (`host-test = []`); `pkgs/id/firmware/tests/conformance.rs` (278 lines); `src/lib.rs:24-26`.                                                                          | **holds** | None        |
| `FW-05` | `pkgs/id/book/library/crates.md:23,75`; `layout.md:60`           | `id-firmware` is a workspace member outside `default-members` with zero workspace dependents.                                                                                                                                                                                               | `pkgs/id/Cargo.toml:51` (`"firmware"` in `workspace.members`), absent from `default-members` (`pkgs/id/Cargo.toml:69-95`), no workspace manifest depends on `id-firmware`.                                | **holds** | None        |
| `FW-06` | `pkgs/id/book/library/facade.md:100`                             | Nothing from `id-firmware` is re-exported at `id::` paths on the root facade crate.                                                                                                                                                                                                         | `pkgs/id/Cargo.toml` does not depend on `id-firmware`.                                                                                                                                                    | **holds** | None        |
| `FW-07` | `pkgs/id/book/getting-started/shape.md:49`                       | `id-firmware` includes a binary entrypoint `src/main.rs`.                                                                                                                                                                                                                                   | `pkgs/id/firmware/src/main.rs` exists in the repository.                                                                                                                                                  | **holds** | None        |
| `FW-08` | `pkgs/id/firmware/Cargo.toml:32-38`                              | Clippy `correctness` lint group is pinned at `deny` with `priority = -1` (workspace audit `#25105`).                                                                                                                                                                                        | `pkgs/id/firmware/Cargo.toml:38` (`correctness = { level = "deny", priority = -1 }`).                                                                                                                     | **holds** | None        |

## Re-runnable Verification Method

- `grep -cE '^pub mod [a-zA-Z0-9_]+;' pkgs/id/firmware/src/lib.rs`
- `cargo test -p id-firmware --features host-test`
- `python3 scripts/docs-check/check_books.py --book id --strict-no-baseline`

## Fleet Schedule Registry & CI Cross-Reference

Recurring documentation, drift, and verification cadences governing this repository are tracked in [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (re-verified at `9d7a80ca5f0e`, `2027-01-02T14:38:00Z`: `Surface 4` GitHub Actions schedules `104/105` registered across `201` workflows with `1` unregistered — [`.github/workflows/tofu-cloudflare.yml`](../../../.github/workflows/tofu-cloudflare.yml), cron `23 9 * * *` UTC — and the registry Surface 4 heading at `L768` still reads `(98 entries)`; `.github/workflows/pm-scheduled.yml` triggers on `workflow_call` and `workflow_dispatch` with no `on.schedule`, and [`.github/workflows/id-mark-assets.yml`](../../../.github/workflows/id-mark-assets.yml) is registered).

Relevant scheduled workflows:

- [`drift-census.yml`](../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *`, `workflow_dispatch`)
- [`id-check.yml`](../../../.github/workflows/id-check.yml) (`name: id`, cron `41 8 * * *`, `workflow_dispatch`)
- [`id-docs.yml`](../../../.github/workflows/id-docs.yml) (`name: id docs`, `workflow_call`, `push` to `main`, cron `17 7 * * *`, `workflow_dispatch` — no `pull_request` trigger)
- [`code-book-docs.yml`](../../../.github/workflows/code-book-docs.yml) (`name: code book docs`, `push` to `main`, cron `17 7 * * *`, `workflow_dispatch`)

## Current-main verification and living-spec pointers

Verified at `9d7a80ca5f0e7a5e30979a03ab1d30f947dff1a7` (`2027-01-02T14:38:00Z`, `compiled_by_producer: false` / `statically_audited_only`; all `FW-01`–`FW-08` anchors confirmed unchanged):

- **Holding `id-firmware` contract (`8` holds | `0` drifted | `0` unverifiable)**: [`pkgs/id/firmware/src/lib.rs`](../../../pkgs/id/firmware/src/lib.rs) (`38` lines, `3` `pub mod` declarations: `device` `302` lines, `target` `30` lines, `thin_profile` `854` lines), [`pkgs/id/firmware/src/main.rs`](../../../pkgs/id/firmware/src/main.rs) (`17` lines), [`pkgs/id/firmware/tests/conformance.rs`](../../../pkgs/id/firmware/tests/conformance.rs) (`278` lines), [`pkgs/id/firmware/Cargo.toml`](../../../pkgs/id/firmware/Cargo.toml) (`host-test = []` at `:23`, `id-caps`/`id-wire` at `:28-29`, `correctness = { level = "deny", priority = -1 }` at `:38`), and [`pkgs/id/Cargo.toml`](../../../pkgs/id/Cargo.toml) (`"firmware"` at `:51`, outside `default-members`) all hold verbatim.
- **Canonical living specifications**: [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md), [`ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md), [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md), and [`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml).
