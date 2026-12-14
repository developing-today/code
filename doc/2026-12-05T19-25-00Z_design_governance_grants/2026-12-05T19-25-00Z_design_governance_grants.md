# Explicit participant governance grants (#18842)

Lane oc-code-02; bounded foundation, not succession transfer.

## Intent and plan

Bind governance grants to existing participant bearer capabilities in WorldCore. Absence is empty (including old journals). The host-only `trusted_bootstrap_governance` operation requires process Admin and deliberately provisions an immutable root grant, including SUCCEED if explicitly requested. This is a trusted root bootstrap boundary, not authority inferred from Admin's governance mapping. Signed authority cannot bootstrap. No network route is added.

Bearer `delegate_governance` authenticates the issuer and requires DELEGATE and a subset. Each participant receives at most one explicit grant; delegation records the governance parent. A grant's effective actions intersect its ancestors and are usable only while every governance ancestor and its participant capability ancestry remains valid. Thus expiry/revocation disables descendants, even when the participant capability trees differ. Existing ordinary bearer delegation copies no governance authority. Assignment immutability prevents cycles, replacement escalation and ambiguous grant ancestry.

Journal grant facts before applying them. Use the existing journal version admission and checkpoint-entry mechanisms, with a new minimum version for the new event. Replay validates known bits, participant references, uniqueness, prior grant ancestry and attenuation; checkpoint emits grants in ancestry order after participant records, retaining revoked assignments so revocation remains effective. Root provisioning and ordinary delegation are distinct entry provenance. Legacy Authority mappings remain unchanged.

## Verified when

A behavioral journal-deserialization test first fails remotely on the missing event. Focused actor tests establish authenticated bootstrap/delegation/use, fail-closed persist failure, revocation and expiry, world isolation, legacy-empty restore, invalid replay rejection and checkpoint preservation. A generated model uses set inclusion and DELEGATE as its named oracle. Remote narrow id-worlds tests provide evidence; no local cargo build.

## Deferred

Succession transfer (holder replacement and journal fact), network exposure and converting existing action entry points to bearer governance authorization are separate slices. This foundation only authenticates, provisions, attenuates and checks explicit grants via WorldHandle. No claim that possessing SUCCEED already transfers a world.

## References

- [Tracking issue](https://github.com/developing-today/code/issues/18842)
- [Maintained governance design](../../pkgs/id/book/design/governance-capabilities.md)
- Source: `crates/id-worlds/src/world/{core,actor,handle,journal}.rs`.
