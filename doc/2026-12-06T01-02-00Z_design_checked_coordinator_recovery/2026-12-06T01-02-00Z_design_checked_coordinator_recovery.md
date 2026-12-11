# Checked coordinator recovery seam — #3898

## Intent and decision

Add opt-in `Coordinator::recover_for_world` alongside `new_for_world`.
Validate the requested coordinator jurisdiction against the supplied catalog
`WorldRecord::jurisdiction()` before replay or consuming the initial owners.
An unassigned catalog record fails with `WorldJurisdictionUnassigned`; unequal
labels fail with `PartitionMismatch`. Successful recovery delegates to the
existing replay algorithm and retains the validated catalog label.

Legacy `recover` remains unbound. Journal entries contain no jurisdiction and
are neither extended nor used to infer one. There is no production lifecycle
wiring in this slice. Callers must obtain the world record from their authoritative
catalog: label equality authenticates neither world identity nor catalog
provenance, the initial owners, epoch, journal, destinations, or receipts.

## Verified when

The `checked_recovery_` tests compare all replayed state against legacy recovery
(with only the checked binding added), including every nonempty handoff prefix
through completion. A generated equality model covers assigned, mismatched and
unassigned labels and epochs. Invalid bindings must fail before owner iterator
conversion and before an invalid journal can mask the binding error. Valid
bindings must still propagate journal integrity errors unchanged.

Test-first history retains a compiling delegation-only stub and regression tests
before implementation. Remote dispatch handles and actual outcomes are recorded
in the PR; dispatch alone is not passing evidence.

## References

- [Coordinator implementation and executable contract](../../pkgs/id/crates/id-worlds/src/world/coordinator.rs)
- [Issue #3898](https://github.com/developing-today/code/issues/3898)
