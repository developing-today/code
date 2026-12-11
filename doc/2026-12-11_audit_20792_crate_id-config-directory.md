# Behavioural Drift Audit: `id-config` and `id-directory`

- **Story**: `developing-today/code#20792` (ID docs-versus-code drift audit)
- **Parent / Epic**: `developing-today/code#18437`, `developing-today/code#20785`
- **Audited commit**: `997aca18c49d0f431ba9bc88b1196b500a976a02`
- **Crate scope**:
  - `pkgs/id/crates/id-config/src/{lib,storage,tiers,negotiation,rollout}.rs`
  - `pkgs/id/crates/id-directory/src/{directory_auth,invite,recovery}.rs`
- **Summary**: **9 holds**, **0 drifted**, **1 unverifiable**

## Evidence Table

| # | Behavioural Claim | Doc Location | Code Location | Verdict | Evidence / Notes |
|---|---|---|---|---|---|
| 1 | Storage adapters advertise only `redb` with `fsync`, advertise no object-store adapters (`&[]`), and default to `DEFAULT_STORE_ADAPTER = "redb"` and `DEFAULT_DURABILITY = "fsync"` in `resolved()`. | `pkgs/id/crates/id-config/src/storage.rs:18-20, 38-53` | `pkgs/id/crates/id-config/src/storage.rs:38-53, 174-206` | `holds` | `ADVERTISED_STORE_ADAPTERS` lists only `redb`/`fsync`, `ADVERTISED_OBJECT_STORE_ADAPTERS` is `&[]`, and `resolved()` fills both defaults (`174-206`). |
| 2 | Tier defaults use `DEFAULT_TIER = "default"`, `RETENTION_INDEFINITE = "indefinite"`, `MAX_TIER_ID_LEN = 64`; unknown tiers resolve to `TierLookup::HeldInDefault`, and `allows_placement_dependent_operation()` returns `true` only for `TierLookup::Mapped`. | `pkgs/id/crates/id-config/src/tiers.rs:13-20` | `pkgs/id/crates/id-config/src/tiers.rs:13-20, 147-149, 171-176` | `holds` | `ResolvedTiers::lookup()` returns `TierLookup::HeldInDefault` on unknown tier IDs (`171-176`); `allows_placement_dependent_operation()` matches `TierLookup::Mapped` exclusively (`147-149`). |
| 3 | Admission negotiation fixes 5 gate IDs in `FIXED_GATE_IDS`. | `pkgs/id/crates/id-config/src/lib.rs:12-14`, `negotiation.rs:20-23` | `pkgs/id/crates/id-config/src/lib.rs:99` | `holds` | `FIXED_GATE_IDS` defines the 5 fixed admission gates at `lib.rs:99`. |
| 4 | Config rollout exposes two-phase `stage`, `commit`, and `rollback` operations. | `pkgs/id/crates/id-config/src/rollout.rs:14-41` | `pkgs/id/crates/id-config/src/rollout.rs:452, 503, 547` | `holds` | `stage` (`452`), `commit` (`503`), and `rollback` (`547`) implement the documented two-phase lifecycle. |
| 5 | `id-directory` session auth enforces `SESSION_TTL_MS = 12h`, `SESSION_LIMIT = 4096`, and `SESSION_PER_PRINCIPAL = SESSION_LIMIT / 16`. | `pkgs/id/crates/id-directory/src/directory_auth.rs:23-55` | `pkgs/id/crates/id-directory/src/directory_auth.rs:23-55` | `holds` | Constants match the documented 12-hour TTL, 4096 total session cap, and `SESSION_LIMIT / 16` per-principal cap. |
| 6 | `id-directory` verification codes and signed requests enforce `CODE_TTL_MS = 15m`, `CODE_RESEND_MS = 60s`, `CODE_ATTEMPTS = 5`, `CODE_PENDING_LIMIT = 4096`, `CODE_PENDING_PER_ACCOUNT = 16`, `SIGNED_WINDOW_MS = 5m`, and `SIGNED_NONCE_LIMIT = 4096`. | `pkgs/id/crates/id-directory/src/directory_auth.rs:23-55` | `pkgs/id/crates/id-directory/src/directory_auth.rs:23-55` | `holds` | All seven verification-code and signed-request constants match the documented values. |
| 7 | `Invite::new` checks control and format characters on the raw `name` *before* calling `trim()`, then enforces non-empty and `<= 64` characters. | `pkgs/id/crates/id-directory/src/invite.rs:29-34` | `pkgs/id/crates/id-directory/src/invite.rs:35-55` | `holds` | Raw `name` is validated for control/format characters prior to `trim()`, followed by emptiness and 64-character bounds checks (`35-55`). |
| 8 | Recovery uses `RECOVERY_DELAY_SECONDS = 259_200` (72h) in `check_rotation` and forbids unknown fields on `AnnexEntry` via `#[serde(deny_unknown_fields)]`. | `pkgs/id/crates/id-directory/src/recovery.rs:39-48` | `pkgs/id/crates/id-directory/src/recovery.rs:39-54, 340` | `holds` | `RECOVERY_DELAY_SECONDS = 259_200` is enforced in `check_rotation` (`340`); `AnnexEntry` carries `#[serde(deny_unknown_fields)]` (`54`). |
| 9 | `CANCELLED_BY_SURVIVING_KEY` is the only cancellation basis accepted by `check_rotation`, while `CANCELLED_BY_GUARDIAN_PROCESS` is accepted structurally but not treated as an active cancellation. | `pkgs/id/crates/id-directory/src/recovery.rs:39-48` | `pkgs/id/crates/id-directory/src/recovery.rs:201, 427` | `holds` | Structural parsing accepts `CANCELLED_BY_GUARDIAN_PROCESS` (`201`), while `check_rotation` accepts only `CANCELLED_BY_SURVIVING_KEY` (`427`). |
| 10 | `ConfigDocument` stays in lockstep parity with `pkgs/id/config/id-config-v1.schema.json`, enforced by `pkgs/id/tests/config_invariants.rs`. | `pkgs/id/crates/id-config/src/lib.rs:7-9` | `pkgs/id/tests/config_invariants.rs` (runtime execution required) | `unverifiable` | Verifying JSON-schema lockstep requires executing `cargo test` for `config_invariants.rs` in CI/integrator environment. |

## Follow-Up Findings

No behavioural drift was found in `id-config` or `id-directory`. All 9 statically checkable claims match the implementation at `997aca18c49d`.
