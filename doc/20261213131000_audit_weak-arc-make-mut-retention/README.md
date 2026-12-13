# Audit — long-lived `Weak<T>` caches and `Arc::make_mut` call sites (#24828)

- Date: 2026-12-13 (lane 0637-H, alpha DRIVE)
- Issue: developing-today/code#24828 — "Audit long-lived Weak<T> caches and
  Arc::make_mut call sites for backing-store retention"
- Source supplement: `doc/20261213064100_research_supplement-rust-arc-weak-make-mut-get-mut-cycles/README.md`
  (batch 21513-b98, Track D follow-up suggestion 1)
- Method: GitHub code search over `developing-today/code` at main
  `b101b64b1c5c7c791518918d7aa346151e39913b`, followed by firsthand reads of
  every Rust file the searches surfaced. Queries: `Weak<` (language:rust),
  `sync::Weak`, `downgrade()`, `upgrade()`, `make_mut`.

## Question

Do any Rust registries hold `Weak<T>` entries long-term without sweeping dead
entries (retaining the `ArcInner<T>` backing store after `T` drops), and can
lingering `Weak` handles force `Arc::make_mut` hot paths into clones?

## Findings

### 1. The only long-lived `Weak` registry already sweeps — PASS

`pkgs/id/crates/id-worlds/src/world/metrics.rs` holds the repo's only
long-lived `Weak` collection:

- `Inner::session_outbound: Mutex<Vec<Weak<SessionQueueMetrics>>>` (line 514),
  capped at `MAX_SESSION_METRIC_SNAPSHOTS = 1024` (line 27), overflow counted
  in `session_outbound_overflow`.
- `WorldMetrics::register_session_outbound` (line 560) runs
  `sessions.retain(|session| session.strong_count() > 0)` before every push,
  so dead entries are swept on the registration path.
- `WorldMetrics::session_outbound_snapshot` (line 577) retains only entries
  whose `upgrade()` succeeds, sweeping on the read path as well.

Dead entries therefore survive at most until the next registration or
snapshot, and the vector is hard-bounded. No retained-backing-store leak.

### 2. `world_hub.rs` Weak handles are task-scoped, not registered — PASS

`pkgs/id/crates/id-worlds/src/world_hub.rs` creates `Weak<HubInner>` twice
(lines 1212, 1232), each moved into a single spawned periodic task
(`spawn_evictor`, `spawn_outbox_flush`). Each task returns as soon as
`weak.upgrade()` yields `None`. Nothing stores these handles in a collection;
they cannot accumulate.

### 3. `Arc::make_mut` has zero production call sites — PASS

Code search for `make_mut` returns exactly one file,
`pkgs/id/crates/id-core/src/localization.rs`, with three call sites
(lines 849, 857, 863) — all inside the test
`validated_overlay_cannot_cross_catalog_trust_boundaries`, each applied to a
fresh `original.clone()` catalog the test owns uniquely. No production hot
path calls `make_mut`, so no lingering `Weak` can force a production clone.

### 4. Remaining `downgrade` hits are not `Arc::downgrade`

- `pkgs/id/crates/id-worlds/src/world/replication.rs` — snapshot
  header-version downgrade guard (protocol versioning).
- `pkgs/fleet/crates/fleet/src/id_proxy.rs` and
  `pkgs/fleet/crates/fleet-transport/src/lib.rs` — the fleet
  no-silent-downgrade connection policy (prose and tests).
- `pkgs/id/tests/config_downgrade.rs` — configuration downgrade tests.

None involve `Weak` or `Arc` reference counts.

## Verdict

No fix is owed. The one long-lived `Weak` registry sweeps dead entries on
both its write and read paths and is size-capped; the remaining `Weak` uses
are task-scoped and self-terminating; `Arc::make_mut` appears only in tests
on uniquely-owned values. The retention hazard the issue names does not
exist in the current tree. Recorded by lane 0637-H; closes #24828.
