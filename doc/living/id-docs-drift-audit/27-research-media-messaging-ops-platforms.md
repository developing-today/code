# ID Docs Drift Audit — Slice 27: Research Part 7 (Media, Messaging, Operations, Platform Composition, Platforms)

- **Snapshot commit**: `ea24b05fad95e692669a22507f349934cbcc8c7c` (prior snapshot `37942e92da6e59f5c97718506af173dcdd4568a2`)
- **Generated (UTC)**: `2027-01-02T16:42:00Z` (prior `2027-01-02T11:18:00Z`)
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`ea24b05fad95`, 2027-01-02T16:42:00Z):** Re-audited statically against `ea24b05fad95e692669a22507f349934cbcc8c7c` (`compiled_by_producer: false`). All cited files and code line anchors (`RS7-02`–`RS7-05`) continue to **hold**: `ChainedRelayProtocol` (`RS7-02`) at `pkgs/id/crates/id-cli/src/commands/serve.rs:1777`, `pub mod envelope_outbox` (`RS7-03`) at `pkgs/id/src/lib.rs:303`, `Boundaries` at `server_config/boundaries.rs:79`, the three `id-platform-*` workspace members (`RS7-04`) at `pkgs/id/Cargo.toml:53-55` (`:83-85` in `default-members`), and `platform_declaration.rs` / `preflight.rs` (`RS7-05`). Reconciled Surface 4 parity (`doc/fleet-schedule-registry.md`, `1071` lines, heading at `L792`): `105/106` top-level `on.schedule` workflows registered across `202` workflows (`.github/workflows/tofu-cloudflare.yml` unregistered), `.github/workflows/pm-scheduled.yml` triggers (`workflow_call` at `L24`, `workflow_dispatch` at `L41`), and `id-mark-assets.yml` registry anchor (`L911`, previously `L874`).

## Coverage Statement

- **Audited docs**: `pkgs/id/book/research/research-media.md`, `pkgs/id/book/research/research-messaging.md`, `pkgs/id/book/research/research-operations.md`, `pkgs/id/book/research/research-platform-composition.md`, `pkgs/id/book/research/research-platforms.md`
- **Total checkable behavioural/structural claims extracted**: 5
- **Verdicts**: `4` holds | `0` drifted | `1` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                                    | Claim summary                                                                                                                                                 | Code `file:line` (symbol)                                                                                        | Verdict          | Disposition / Notes                                                                               |
| -------- | ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- | ---------------- | ------------------------------------------------------------------------------------------------- |
| `RS7-01` | `pkgs/id/book/research/research-media.md:9,11`                     | Documents `media.put` / `MediaRef` and historical `MediaStream::push_frame` finding (marked resolved)                                                         | `N/A (historical research note)`                                                                                 | **unverifiable** | Explicitly framed as a historical finding at `7310a957` and marked resolved.                      |
| `RS7-02` | `pkgs/id/book/research/research-messaging.md:11,37`                | Summarises signed world announcements, curator lists, directory friend requests, and chained-message envelopes                                                | `pkgs/id/crates/id-cli/src/commands/serve.rs:1777` (`ChainedRelayProtocol`)                                      | **holds**        | Matches shipped chained-relay and registry architecture.                                          |
| `RS7-03` | `pkgs/id/book/research/research-operations.md:21,34`               | Native outbox and residency/port refusal primitives exist in code                                                                                             | `pkgs/id/src/lib.rs:303` (`pub mod envelope_outbox`), `pkgs/id/crates/id-cli/src/server_config/boundaries.rs:79` | **holds**        | Exact match: `envelope_outbox` and `server_config/boundaries.rs` ship in the workspace.           |
| `RS7-04` | `pkgs/id/book/research/research-platform-composition.md:20,27,126` | Cites `crates/id-caps/src/composition_purity.rs`, `cap_expr.rs`, platform crates (`id-platform-html`, `id-platform-gemini`, `id-platform-gopher`), and shells | `pkgs/id/crates/id-caps/src/{composition_purity,cap_expr}.rs`, `pkgs/id/Cargo.toml:53-55`                        | **holds**        | Exact match: both `id-caps` modules and all three `id-platform-*` crates exist in the workspace.  |
| `RS7-05` | `pkgs/id/book/research/research-platforms.md:5`                    | Historically cited `platform_declaration.rs` (#18876) and `preflight.rs` (#18877); L5 now holds the `#32083` terminology update                               | `pkgs/id/crates/id-caps/src/platform_declaration.rs:1`, `pkgs/id/crates/id-caps/src/preflight.rs:1`              | **holds**        | Both files exist in `crates/id-caps/src/`; `research-platforms.md:5` text shifted under `#32083`. |

## Re-runnable Verification Method

```bash
test -f pkgs/id/crates/id-caps/src/composition_purity.rs && test -f pkgs/id/crates/id-caps/src/platform_declaration.rs && test -f pkgs/id/crates/id-caps/src/preflight.rs && echo OK
```

## Notes

- All Phase 4 platform-composition and preflight status updates hold against current code.

## Fleet Schedule Governance Cross-Reference

- **Canonical schedule registry:** [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 4 GitHub Actions schedules at `L792`, `1071` lines, re-verified at `ea24b05fad95`: `105/106` top-level `on.schedule` workflows registered across `202` `.github/workflows/*.yml` files, with `.github/workflows/tofu-cloudflare.yml` unregistered; [`.github/workflows/pm-scheduled.yml`](../../../.github/workflows/pm-scheduled.yml) declares `workflow_call` at line `24` and `workflow_dispatch` at line `41`, and [`.github/workflows/id-mark-assets.yml`](../../../.github/workflows/id-mark-assets.yml) is registered at line `911`, previously `874`).
- **Scheduled drift and docs verification workflows:** [`.github/workflows/drift-census.yml`](../../../.github/workflows/drift-census.yml) (`17 8 * * *` UTC and `workflow_dispatch`) and [`.github/workflows/code-book-docs.yml`](../../../.github/workflows/code-book-docs.yml) (`push` to `main`, `17 7 * * *` UTC, and `workflow_dispatch`).
