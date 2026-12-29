# Research Supplement: Google Zanzibar (USENIX ATC 2019) -- Global Authorization & Zookies

- **Batch**: `21513-b137` (`code-producer-seat`)
- **Track / Cells**: Track A (`A181`-`A183`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the relation-tuple ACL model, `zookie` consistency protocol for preventing the "new enemy" problem, optimistic lock-tuple mutations, and distributed evaluation architecture from [Pang et al., _Zanzibar: Google's Consistent, Global Authorization System_ (USENIX ATC 2019)](https://www.usenix.org/system/files/atc19-pang.pdf).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Relation Tuples & Unified ACL Evaluation

- **Data Model**: Zanzibar models both object-user permissions and object-object/group memberships uniformly as **relation tuples** stored across dozens of globally replicated locations (multiple replicas per region).
- **Core API (`aclservers`)**: Clustered `aclservers` serve `Check`, `Read`, `Expand`, and `Write` requests, converting `Check` queries into boolean expression trees over userset rewrite rules. Over 3 years of production deployment, Zanzibar sustained **p95 latency under 10 ms** and **availability above 99.999%**.
- **Optimistic Read-Modify-Write via Lock Tuples**: Safe concurrent ACL updates read all relation tuples for an object including a per-object **lock tuple**, compute tuple writes/deletes, and submit them alongside a conditional touch on the lock tuple -- committing only if the lock tuple has not changed since the read, and retrying otherwise.

### 2.2 `Zookie` Consistency Tokens & Preventing the "New Enemy" Problem

- **The "New Enemy" Hazard**: If an ACL revocation (`A1` at `T_A1`) is followed by a content update (`A2` at `T_A2 > T_A1`), evaluating a permission check against a stale replica snapshot older than `T_A1` can mistakenly grant a revoked user access to the newly modified content.
- **Zookie Protocol**: Before saving a content modification, a client obtains an opaque consistency token called a **`zookie`** via a content-change ACL check. Zanzibar encodes a globally meaningful timestamp in the `zookie` guaranteed to be greater than all prior ACL writes. Clients store the `zookie` with the content version and pass it on subsequent `Check` calls, forcing Zanzibar to evaluate the ACL at a snapshot **at least as fresh as the `zookie` timestamp** (while still allowing fast local-replica reads whenever the replica has caught up to that timestamp).
- **Denormalized Indexing & Snapshot/Watch Pipeline**: Background servers periodically dump per-namespace relation-tuple snapshots at known timestamps and watch subsequent changelog updates to maintain denormalized indices for low-latency deep group expansion.

## 3. Architecture & Operational Guardrails

| Hazard                                                 | Root Cause                                                                                                  | Guardrail                                                                                                                                |
| ------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| Revoked user reads newly written content ("new enemy") | Checking ACLs on eventually consistent replicas without bounding staleness to the content's write timestamp | Persist a `zookie` (or causal commit timestamp) alongside every mutable object version and enforce `snapshot_ts >= zookie_ts` on `Check` |
| Lost updates during concurrent ACL edits               | Blindly issuing non-conditional tuple writes without conflict detection                                     | Gate read-modify-write ACL mutations with a per-object lock tuple / CAS version check and retry loop                                     |
| Unbounded latency from recursive group lookups         | Traversing deep nested group graphs synchronously on every `Check`                                          | Maintain snapshot+watch denormalized group-membership indices queried by `aclservers`                                                    |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Pang et al., _Zanzibar: Google's Consistent, Global Authorization System_ (USENIX ATC 2019)](https://www.usenix.org/system/files/atc19-pang.pdf)
  This supplement synthesizes the relation-tuple ACL model, `zookie` consistency protocol for preventing the "new enemy" problem, optimistic lock-tuple mutations, and distributed evaluation architecture from [Pang et al., _Zanzibar: Google's Consistent, Global Authorization System_ (USENIX ATC 2019)](https://www.usenix.org/system/files/atc19-pang.pdf).
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Lost updates during concurrent ACL edits | Blindly issuing non-conditional tuple writes without conflict detection | Gate read-modify-write ACL mutations with a per-object lock tuple / CAS version check and retry loop |
  | Unbounded latency from recursive group lookups | Traversing deep nested group graphs synchronously on every `Check` | Maintain snapshot+watch denormalized group-membership indices queried by `aclservers` |
- [Pang et al., _Zanzibar: Google's Consistent, Global Authorization System_ (USENIX ATC 2019)](https://www.usenix.org/system/files/atc19-pang.pdf)
