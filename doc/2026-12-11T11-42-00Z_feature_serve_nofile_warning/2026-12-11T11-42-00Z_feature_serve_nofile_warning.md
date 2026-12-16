# Serve file-descriptor startup warning — #22035

## Intent and scope

Track H criterion (d) asks for low-`RLIMIT_NOFILE` startup protection and idle journal FD pooling. This slice delivers only the warning, before stores and listeners open. It does not refuse startup, raise process limits, implement pooling, or claim the complete criterion.

Current state: `IdBundleV1` remains buffered JSON (`crates/id-core/src/idbundle.rs`); whole-node backup/restore is not exposed as CLI verbs; periodic physical redb compaction is absent (`id compact` performs retention reclamation). The serve lock already checks PID incarnation and uses an OS-locked publication guard (`crates/id-cli/src/commands/serve.rs`); existing stale-PID tests do not prove a full SIGKILL/persistent-store drill. Streaming IDBUNDLE/2 and those other criteria remain outside this PR.

## Decision

On Unix, read the inherited soft `RLIMIT_NOFILE` without modifying it. Warn to stderr when a finite limit is below the estimate: **128 baseline descriptors plus two per configured maximum open world when `--world` is enabled**. The baseline reserves headroom for storage, listeners, runtime and transient operations; it is a conservative planning estimate, not a measured FD census or a guarantee against exhaustion. `FileJournal` holds a journal FD and a lock FD. QUIC sessions share sockets, so no invented per-session FD cost is charged. Saturating arithmetic prevents huge operator limits from wrapping into small estimates.

Infinite limits do not warn. A failed resource-limit probe warns but does not block startup. Non-Unix platforms retain existing behavior. Diagnostics name the observed soft limit, estimate, shell `ulimit -n`, systemd `LimitNOFILE`, and (for worlds) the option to reduce `--world-max-open`. Never automatically change a resource limit.

## Verified when

The CLI acceptance regression starts a hermetic real server with a child-only 64-FD limit, reaches readiness and shuts down, and requires the actionable warning. It must fail before implementation because the diagnostic is absent. Unit/property oracles check strict comparison (equality is sufficient), infinity, disabled worlds, and saturating budget arithmetic against a wider-integer reference. Existing integration and unit registry globs cover these tests. Remote dispatch records and final results are reported in the PR; a submitted dispatch is not successful verification.

## Provenance

- Issue: https://github.com/developing-today/code/issues/22035
- Track H: `doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md:697–702` (repository root).
- Atlas public-surface query `01a264e5-0c2b-752e-b7c5-0d035f164c7a`: shareable ceiling, no shareable hits; code and live issue determine this slice.
