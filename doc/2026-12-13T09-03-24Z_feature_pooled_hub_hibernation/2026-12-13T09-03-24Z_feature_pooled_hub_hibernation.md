# PooledHubV1 turn hibernation primitive — first slice (#22004)

## Intent

Add one opt-in, recoverable hibernation boundary for `RuntimeProfile::PooledHubV1`. A live `WorldInstance` should be able to snapshot its guest model, release its Wasmtime `Store`/pooled instance slot, and later wake from the same `Sandbox` profile with byte-identical guest view. LegacyV1 stays unchanged.

This is the next bounded slice of #22004 after the pooled engine/cache separation, shared `InstancePre`, matched startup/reopen measurements, and pool-isolation regression have merged. It is not the full 10,000-world acceptance.

## Design

- `WorldInstance::try_hibernate(self)` is explicit and available only for PooledHubV1 guests with the paired `plaza_snapshot` / `plaza_restore` exports. It calls the existing snapshot path under the instance's fuel and account/burn accounting.
- A refusal returns the original `WorldInstance` with a reason; LegacyV1, poisoned guests, guests without snapshot support, and failed snapshots must not silently lose their state. A snapshot trap can poison the returned instance, so the host must use its normal journal/recovery path rather than resume serving it.
- Success produces an in-memory `HibernatedWorld` that holds the snapshot bytes, the same profile-isolated `Sandbox`, seed, metrics and per-world accounting context. It holds no `Store`, `Instance`, or linear memory, so the pooled slot is released. World actor/session state remains outside this value and is not changed.
- `HibernatedWorld::wake` obtains a fresh pooled slot, reinstalls the carried accounting context, and restores the snapshot before returning an active `WorldInstance`. If allocation or restore fails, return the hibernated value with the error so the host can retry or report the failure without losing the snapshot.
- The snapshot is memory-only. It is not a journal checkpoint, durable backup, compression format, timer, or automatic idle policy. No existing caller is switched to it in this slice.

## Verification oracle

`cargo test -p id-worlds pooled_hibernation_releases_slot_then_wakes_with_byte_identical_view -- --exact` uses a one-slot PooledHubV1 engine and a deterministic guest whose update changes its model and whose snapshot/restore serialize that model. After hibernation, a second world must occupy the sole slot; wake while occupied must return the still-usable hibernated value; after releasing the other world, wake must succeed and return exactly the pre-hibernation view. The oracle is the saved output bytes plus pool admission/refusal, and it checks prior init metrics and per-world account/burn context survive the round trip. `hibernation_wake_installs_saved_accounting_before_start_and_abi` separately makes the Wasm start function and ABI getter trap, then proves the failed entries were admitted under the saved world key and account before either guest entry. A refusal test proves LegacyV1 and guests without snapshot support return their active instance unchanged.

## Explicitly not established here

- No actor turn timer or automatic sleeping/waking; live client/session preservation through a `WorldHandle` is a follow-up integration slice.
- No 1,000/10,000-world `VmRSS`/`VmSize`/VMA/FD measurements, 256-slot configuration, 15-second churn workload, or wake p99 claim.
- No production profile/default change, host deployment, or durable snapshot change.

**Next slice:** integrate the explicit sleep/wake value with an opt-in turn-based host lifecycle while keeping actor/session metadata resident; then profile the 1,000/10,000-world churn matrix and report each OS metric separately.

---

## 2026-12-13T09-03-24Z Clarification: snapshot verification and retry

The hibernation primitive does not allocate a second probe instance to validate every guest snapshot before releasing the live slot: when the pool is full, that extra instance cannot be allocated, which would make hibernation impossible at the point it is needed. This slice verifies the round-trip with deterministic guest fixtures and preserves the snapshot across any wake/restore failure. A later actor integration must connect hibernation to the host's verified checkpoint lifecycle (or otherwise establish the guest-specific snapshot contract) before using arbitrary guests; this API alone is not evidence that every guest snapshot is valid.

---

## 2026-12-13T09-51-33Z Update: restore without rerunning initialization

Wake now creates a restore-only instance: any Wasm start/ABI fuel is merged into `GuestCall::Init`, but `plaza_init` is not rerun before `plaza_restore`. As with first-world construction, module start and ABI setup are fuel-capped and recorded as initialization, but are outside per-world burn/rate admission; the restore call itself runs after the saved fuel/account/burn context is installed. Saved call metrics are merged with fresh setup metrics, so wake does not discard prior or setup fuel evidence.
