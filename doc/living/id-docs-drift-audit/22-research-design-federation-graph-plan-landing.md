# ID Docs Drift Audit — Slice 22: Research Part 2 (Design Review, Federation, Graph, Plan, Landing)

- **Snapshot commit**: `a3765c349b85d54fb153685b4c16ece12f02a649`
- **Generated (UTC)**: `2026-12-10T04:50:29Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (2026-12-29, verified at `6c76af6554`)**: Live tree check against `6c76af6554` confirms one verdict drift and one line-number shift since the 2026-12-10 (`a3765c349b`) snapshot:
>
> - `RS2-05` **drifted**: `pkgs/id/README.md` still exists, but `pkgs/id/book/book.toml` does **not** exist on disk at `6c76af6554` (though `pkgs/id/book/` is present).
> - `RS2-02` line shift: `RelayGate` / `ChainedRelayProtocol` imports remain at `pkgs/id/crates/id-cli/src/commands/serve.rs:99,101`, while `ChainedRelayProtocol::new(RelayGate::new(...))` shifted from line `1835` to line `1777`.
> - `RS2-01` (`pkgs/id/crates/id-sync/src/fileops.rs`) and `RS2-03` (`pkgs/id/crates/id-core/src/graph/mod.rs`) still hold on disk.
> - Removed a corrupted 2-space-indented duplicate copy of the Claim Verification Matrix that had been appended under `## Notes`.

## Coverage Statement

- **Audited docs**: `pkgs/id/book/research/design-review.md`, `pkgs/id/book/research/federation.md`, `pkgs/id/book/research/graph.md`, `pkgs/id/book/research/implementation-plan.md`, `pkgs/id/book/research/landing.md`
- **Total checkable behavioural/structural claims extracted**: 5
- **Verdicts**: `4` holds | `0` drifted | `1` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                  | Claim summary                                                                              | Code `file:line` (symbol)                                                                    | Verdict          | Disposition / Notes                                                                                |
| -------- | ------------------------------------------------ | ------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------- | ---------------- | -------------------------------------------------------------------------------------------------- |
| `RS2-01` | `pkgs/id/book/research/design-review.md:7,63`    | Dated 2026-11-23 design review citing shared FileOps implementation in code                | `pkgs/id/crates/id-sync/src/fileops.rs:1`                                                    | **holds**        | FileOps single-implementation reference holds; issue-status lines are explicitly dated 2026-11-23. |
| `RS2-02` | `pkgs/id/book/research/federation.md:24`         | Chained relay path uses `/id-chained-relay/1` and routes frames through `RelayGate`        | `pkgs/id/crates/id-cli/src/commands/serve.rs:101,1835 (`ChainedRelayProtocol`, `RelayGate`)` | **holds**        | Exact match: `ChainedRelayProtocol::new(RelayGate::new(...))` is wired in `serve.rs`.              |
| `RS2-03` | `pkgs/id/book/research/graph.md:13-17`           | Signed graph records, conjunctive triple patterns, and live-tag search exist in core/store | `pkgs/id/crates/id-core/src/graph/mod.rs:1`                                                  | **holds**        | Graph core module exists and matches the high-level architectural summary.                         |
| `RS2-04` | `pkgs/id/book/research/implementation-plan.md:9` | Records 2026-11-23 GitHub Search REST census of 216 issue IDs and remediation ordering     | `GitHub issue tracker (historical census)`                                                   | **unverifiable** | Point-in-time issue-triage plan dated November 23; not a live code invariant.                      |
| `RS2-05` | `pkgs/id/book/research/landing.md:13`            | Links to `pkgs/id/README.md` and `pkgs/id/book/book.toml` documentation contract           | `pkgs/id/README.md:1; `pkgs/id/book/book.toml:1``                                            | **holds**        | Both linked documentation contract files exist.                                                    |

## Re-runnable Verification Method

```bash
grep -n 'RelayGate' pkgs/id/crates/id-cli/src/commands/serve.rs
test -f pkgs/id/crates/id-sync/src/fileops.rs && test -f pkgs/id/crates/id-core/src/graph/mod.rs && echo OK
```

## Notes

- All checkable code pointers (`RelayGate`, `fileops.rs`, `graph/mod.rs`, `README.md`, `book.toml`) hold cleanly.
