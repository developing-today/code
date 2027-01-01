# ID Docs Drift Audit — Slice 27: Research Part 7 (Media, Messaging, Operations, Platform Composition, Platforms)

- **Snapshot commit**: `a50b4008451fe3a546f9d844d3752f12407415e4` (prior snapshot `684bdde9c1`)
- **Generated (UTC)**: `2027-01-01T02:36:00Z` (prior `2026-12-28T00:00:00Z`)
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`a50b400845`, 2027-01-01 UTC):** Re-audited statically against `a50b4008451fe3a546f9d844d3752f12407415e4` (`compiled_by_producer: false`). All cited files and code line anchors (`RS7-02`–`RS7-05`) continue to **hold**: `ChainedRelayProtocol` (`RS7-02`) at `pkgs/id/crates/id-cli/src/commands/serve.rs:1777`, `pub mod envelope_outbox` (`RS7-03`) at `pkgs/id/src/lib.rs:303`, the three `id-platform-*` workspace members (`RS7-04`) at `pkgs/id/Cargo.toml:53-55` (`:83-85` in `default-members`), and `platform_declaration.rs` / `preflight.rs` (`RS7-05`). Reconciled shifted doc line anchors (`research-messaging.md:11,37`, `research-platform-composition.md:7,20,126`).

## Coverage Statement

- **Audited docs**: `pkgs/id/book/research/research-media.md`, `pkgs/id/book/research/research-messaging.md`, `pkgs/id/book/research/research-operations.md`, `pkgs/id/book/research/research-platform-composition.md`, `pkgs/id/book/research/research-platforms.md`
- **Total checkable behavioural/structural claims extracted**: 5
- **Verdicts**: `4` holds | `0` drifted | `1` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                                   | Claim summary                                                                                                                                                 | Code `file:line` (symbol)                                                                                        | Verdict          | Disposition / Notes                                                                              |
| -------- | ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- | ---------------- | ------------------------------------------------------------------------------------------------ |
| `RS7-01` | `pkgs/id/book/research/research-media.md:9,11`                    | Documents `media.put` / `MediaRef` and historical `MediaStream::push_frame` finding (marked resolved)                                                         | `N/A (historical research note)`                                                                                 | **unverifiable** | Explicitly framed as a historical finding at `7310a957` and marked resolved.                     |
| `RS7-02` | `pkgs/id/book/research/research-messaging.md:11,37`               | Summarises signed world announcements, curator lists, directory friend requests, and chained-message envelopes                                                | `pkgs/id/crates/id-cli/src/commands/serve.rs:1777` (`ChainedRelayProtocol`)                                      | **holds**        | Matches shipped chained-relay and registry architecture.                                         |
| `RS7-03` | `pkgs/id/book/research/research-operations.md:21,34`              | Native outbox and residency/port refusal primitives exist in code                                                                                             | `pkgs/id/src/lib.rs:303` (`pub mod envelope_outbox`), `pkgs/id/crates/id-cli/src/server_config/boundaries.rs:79` | **holds**        | Exact match: `envelope_outbox` and `server_config/boundaries.rs` ship in the workspace.          |
| `RS7-04` | `pkgs/id/book/research/research-platform-composition.md:7,20,126` | Cites `crates/id-caps/src/composition_purity.rs`, `cap_expr.rs`, platform crates (`id-platform-html`, `id-platform-gemini`, `id-platform-gopher`), and shells | `pkgs/id/crates/id-caps/src/{composition_purity,cap_expr}.rs`, `pkgs/id/Cargo.toml:53-55`                        | **holds**        | Exact match: both `id-caps` modules and all three `id-platform-*` crates exist in the workspace. |
| `RS7-05` | `pkgs/id/book/research/research-platforms.md:5`                   | Status update states `platform_declaration.rs` (#18876) and `preflight.rs` (#18877) landed upstream                                                           | `pkgs/id/crates/id-caps/src/platform_declaration.rs:1`, `pkgs/id/crates/id-caps/src/preflight.rs:1`              | **holds**        | Exact match: both files exist in `crates/id-caps/src/`.                                          |

## Re-runnable Verification Method

```bash
test -f pkgs/id/crates/id-caps/src/composition_purity.rs && test -f pkgs/id/crates/id-caps/src/platform_declaration.rs && test -f pkgs/id/crates/id-caps/src/preflight.rs && echo OK
```

## Notes

- All Phase 4 platform-composition and preflight status updates hold against current code.

## Fleet Schedule Governance Cross-Reference

- **Canonical schedule registry:** [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 8 Codex desktop scheduled tasks L967–L981 audited at `68629b9228fe`: 4 app-local automations `codex-fleet-lane-a`..`d`, 0 repository-checked-in schedule files, 0 broken path pointers; companion Surface 4 GitHub Actions schedules L732–L841 verified 95/96 matched with 0 cron mismatches, with [`.github/workflows/id-mark-assets.yml`](../../../.github/workflows/id-mark-assets.yml) `17 7 * * *` unregistered while the registry is locked).
- **Scheduled drift and docs verification workflows:** [`.github/workflows/drift-census.yml`](../../../.github/workflows/drift-census.yml) (`17 8 * * *` UTC) and [`.github/workflows/code-book-docs.yml`](../../../.github/workflows/code-book-docs.yml) (`17 7 * * *` UTC).
