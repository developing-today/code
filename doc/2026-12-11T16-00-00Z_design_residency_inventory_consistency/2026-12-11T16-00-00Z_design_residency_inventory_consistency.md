# Residency inventory consistency — any-n, #22075

Intent: make residency declarations internally checkable before scoped admission. A resource class cannot simultaneously exist in the deployment inventory and be declared absent. Current admission checks missing categories and placement evidence but does not reject that contradiction.

Decision: reject contradictions as `OutOfPolicy` on the class's plane at world create/open/restore and managed work submission. Work admission checks declaration consistency for the whole inventory, even where the conflicting class is not itself a work hop: a contradictory deployment declaration is not trustworthy. This does not add placement requirements for non-work resources. Keep unscoped admission unchanged and continue collecting evidence failures. No new verifier, network integration, or public enum variant is required.

Verified when: `cargo test -p id-core --lib residency_inventory::tests` rejects every recorded/absent conflict across all eight resource classes and all four scoped admission operations, permits consistent declarations, and preserves unscoped admission. The oracle is the disjoint-set invariant: recorded resource kinds and declared-absent kinds must have an empty intersection. Property tests vary the conflicting class and operation, alongside exhaustive golden coverage of their finite product.

Framework criteria at the baseline: declarations and policy/evidence evaluation exist in `id-core/src/residency.rs`; deployment admission exists in `residency_inventory.rs`; server configuration exists in `id-cli/src/server_config/boundaries.rs`. This slice adds declaration consistency only. Automated federation/relay enforcement and audit/appeals remain unfinished; #22075 remains open.

Prior-work search: Atlas query `01a265ca-c707-7abf-ac4f-3e61b5f61483`, context `public-surface`, disclosure ceiling shareable/public, caller ceiling personal: no disclosed results, 198 candidates withheld. This is not evidence that no prior decisions exist.

References: [framework chapter](../../book/design/residency-jurisdiction.md), [inventory entry](../../book/research/idea-inventory.toml) IDEA-0020, [issue #22075](https://github.com/developing-today/code/issues/22075).
