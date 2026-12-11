# Requested and discovered capability disclosure — slice 1

Lane oc-code-01; tracks #22045 / IDEA-0001.

## Intent and verified-when

Pair an author's requested capability names with the existing static `UsedCaps`
result without representing missing, partial or uncertified scans as empty usage.
Verified when `cargo test -p id-caps --lib cap_disclosure` proves the schema and
set invariants, including generated subsets of the catalog.

## Acceptance census at base 663867b6902b

- Checked: static call-graph derivation exists in `crates/id-caps/src/used_caps.rs`
  (`derive`, `UsedCaps::new`, `UsedCaps::certified`).
- Checked: capability vocabulary exists in `crates/id-caps/src/world_caps.rs`
  (`PROVIDER_REGISTRY`, `is_known`).
- Unchecked: one typed disclosure pairs requested with derived-used names while
  distinguishing certified-empty from unknown. This PR supplies that boundary.
- Unchecked: release-keyed registry persistence, analyzed release identity and
  analyzer provenance; stale-analysis invalidation; world admission wiring.
- Unmeasured: end-to-end publication/admission against a persisted release record.

## Decisions

The new record is a **disclosure fragment**, not the full registry record, and
never grants authority. It consumes `UsedCaps`, not a caller's hand-written used
set. Requested names must be catalog names. Certified usage must be a subset of
requested; under-declarations return the deterministic set difference. Unknown
or uncertified usage has no authoritative `caps` field. Diagnostic subsets remain
explicitly non-authoritative. Serialize-only private fields prevent callers
constructing invalid fragments via deserialization or struct literals.

No runtime permission policy, filesystem/network tier, grant or ceiling changes.
Next slice: bind this fragment and scan provenance to an immutable release
identity and persist it before admission.

## References

- [Capability model design](../2026-11-08T09-15-00Z_design_id_capability_model/2026-11-08T09-15-00Z_design_id_capability_model.md), §§3–4.
- [Inventory](../../pkgs/id/book/research/idea-inventory.toml), IDEA-0001.
