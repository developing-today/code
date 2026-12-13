# PooledHubV1 turn hibernation primitive — first slice (#22004)

## Intent

Add one opt-in, recoverable hibernation boundary for `RuntimeProfile::PooledHubV1`. A live `WorldInstance` should be able to snapshot its guest model, release its Wasmtime `Store`/pooled instance slot, and later wake from the same `Sandbox` profile with byte-identical guest view. LegacyV1 stays unchanged.

This is the next bounded slice of #22004 after the pooled engine/cache separation, shared `InstancePre`, matched startup/reopen measurements, and pool-isolation regression have merged. It is not the full 10,000-world acceptance.

## Design

- `WorldInstance::try_hibernate(self)` is explicit and available only for PooledHubV1 guests with the paired `plaza_snapshot` / `plaza_restore` exports. It calls the existing snapshot path under the instance's fuel and account/burn accounting.
- A refusal returns the original `WorldInstance` with a reason; LegacyV1, poisoned guests, guests without snapshot support, and failed snapshots must not silently lose their live state.
- Success produces an in-memory `HibernatedWorld` that holds the snapshot bytes, the same profile-isolated `Sandbox`, seed, metrics and per-world accounting context. It holds no `Store`, `Instance`, or linear memory, so the pooled slot is released. World actor/session state remains outside this value and is not changed.
- `HibernatedWorld::wake` obtains a fresh pooled slot, reinstalls the carried accounting context, and restores the snapshot before returning an active `WorldInstance`. If allocation or restore fails, return the hibernated value with the error so the host can retry or report the failure without losing the snapshot.
- The snapshot is memory-only. It is not a journal checkpoint, durable backup, compression format, timer, or automatic idle policy. No existing caller is switched to it in this slice.

## Verification oracle

`cargo test -p id-worlds pooled_hibernation_releases_slot_then_wakes_with_byte_identical_view -- --exact` uses a one-slot PooledHubV1 engine and a deterministic guest whose update changes its model and whose snapshot/restore serialize that model. After hibernation, a second world must occupy the sole slot; wake while occupied must return the still-usable hibernated value; after releasing the other world, wake must succeed and return exactly the pre-hibernation view. The oracle is the saved output bytes plus pool admission/refusal. A separate refusal test proves LegacyV1 returns its active instance unchanged.

## Explicitly not established here

- No actor turn timer or automatic sleeping/waking; live client/session preservation through a `WorldHandle` is a follow-up integration slice.
- No 1,000/10,000-world `VmRSS`/`VmSize`/VMA/FD measurements, 256-slot configuration, 15-second churn workload, or wake p99 claim.
- No production profile/default change, host deployment, or durable snapshot change.

**Next slice:** integrate the explicit sleep/wake value with an opt-in turn-based host lifecycle while keeping actor/session metadata resident; then profile the 1,000/10,000-world churn matrix and report each OS metric separately.
