# Design: signed platform performance evidence

## Decision

Measured workload performance is a separately versioned, domain-separated signed
extension bound to the SHA-256 digest of an existing `PlatformDeclaration` v1.
The platform identity signs the extension. The extension does not add fields to
the v1 declaration, alter its reserved extension set, or change its canonical
bytes or signatures.

The v1 extension uses the domain `id.platform-performance-evidence.v1` and an
explicit `format_version`. Its canonical bytes bind:

- the exact base declaration digest;
- the guest identity and pinned guest and runtime versions;
- a deterministic workload fixture name, version and digest, with entity and
  update counts;
- the query and component access profiles exercised by that fixture;
- the measured host profile, CPU model, core count, memory and OS release; and
- the minimum observed updates per second, sample count and measurement window.

Presentation cadence is deliberately absent. Refresh rate describes how a
result is displayed; it does not change the guest's canonical state or measured
update throughput.

## Verification and meaning

An absent sidecar is `Unknown`. A reader must not infer a performance class or
guarantee from functional capability compatibility alone. A present sidecar is
usable only when the base declaration's v1 shape and signature validate, its
typed fields validate, its base digest matches the exact declaration, and the
sidecar signature verifies against that declaration's platform identity. The
measured bound applies only to the named guest/runtime, fixture, access profile
and host profile.

The first implementation slice defines and verifies this wire boundary. The
preflight integration keeps its functional `PreflightReport` separate from a
`PerformanceBudgetStatus`: absent evidence is `Unknown`; verified evidence on
the requested host is `MeetsBudget` when its signed minimum updates/second
reaches the requested rate, otherwise `BelowBudget` names `update_throughput`
and reports required and observed rates. Invalid signatures, base-declaration
mismatches, and host-profile mismatches are `Refused` and cannot pass the
budget check. Functional compatibility can therefore remain true while the
measured budget is unknown or below threshold. Presentation cadence is not an
input to this check, and the sidecar never changes PlatformDeclaration v1.

This slice does not select a universal performance class or benchmark multiple
hosts. Results remain host/workload-specific until each additional profile is
measured and signed.

## Reference fixture

The deterministic `entity-iteration-query` fixture models one query that reads
velocity and writes position across a fixed entity set. Its versioned digest
binds the entity count, update steps, query profile and component access profile.
The measurement runner repeats the same batch for each minimum-duration sample
window and signs the lowest observed updates/second with the named guest/runtime
and host profile. These observations apply to that fixture and host profile;
they do not imply a bound for other ECS workloads.

## Reproducible measured-profile evidence (slice 4)

The next evidence slice uses the existing repeated-sample runner with identical
fixture/build settings on two actual hosts: the Fleet laptop and an automatically
placed GitHub Actions runner. Host names alone are not evidence: each output must
include CPU/OS/resource observations, the exact signed base declaration and its
digest, raw sample rates, and the budget-aware preflight result. Signing uses an
explicitly nonproduction ephemeral example identity. No production trust or
cross-workload guarantee is implied. Commands and measured results are recorded
below after the hosts actually execute them; unavailable profiles remain gaps.

## Compatibility

`PlatformDeclaration::canonical_bytes()` and all v1 signatures remain unchanged.
The stable Gemini declaration digest and signature are pinned by the
`existing_platform_declaration_v1_fixture_stays_byte_stable` test. Future
changes to the sidecar's signed fields require a new evidence format version and
domain separator.
