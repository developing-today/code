# Kubernetes KEP-4008: CRD Validation Ratcheting

- **Story**: developing-today/code #21513 (Refs #18437, Refs #20785)
- **Batch**: `21513-b566` (`offset-producer-seat`)
- **Cells**: `F751`, `F752`, `F753`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`; awaiting integrator source verification and landing)

## Overview

Kubernetes Enhancement Proposal **KEP-4008** (owned by `sig-api-machinery`, feature gate `CRDValidationRatcheting`) allows `kube-apiserver` to tolerate pre-existing validation errors on unchanged fields during `UPDATE` operations on Custom Resources (CRs) after a CustomResourceDefinition (CRD) author tightens OpenAPI v3 or CEL validation rules.

## Release Progression

- **Alpha**: Kubernetes v1.28 (KEP PR #4013, implementation PR `kubernetes#118990`, docs PR `website#41737`).
- **Beta**: Kubernetes v1.29/v1.30 (KEP PR #4246, beta promotion PR `kubernetes#121461`, CEL ratcheting PR `kubernetes#121016`, optional `oldSelf` PR `kubernetes#121034`, metrics PR `kubernetes#121462`).
- **Stable (GA)**: Kubernetes v1.33 (KEP PR #5082, GA PR `kubernetes#130013`, docs PR `website#49921`).

## Problem Solved

Without validation ratcheting, tightening a CRD schema (for example, adding a stricter format or CEL rule) immediately breaks existing CR workflows: controllers cannot even update `.status` or unrelated fields on already-stored invalid objects until every legacy object is manually repaired, discouraging CRD authors from shifting validation from controllers to the API server front-end.

## Conservative Ratcheting Semantics & Exclusions

- **Unchanged-Field Correlation**: During an `UPDATE`, the API server correlates old and new field values. If a field did not change (`DeepEqual(old, new)`), validation errors attributed to OpenAPI schema rules or CEL `x-kubernetes-validations` rules on that unchanged field are ignored ("ratcheted").
- **Unaffected `CREATE` Path**: Newly created CRs must always satisfy the full tightened schema; ratcheting applies strictly to `UPDATE` operations, meaning CRD authors testing for breaking schema changes must test with `CREATE` rather than poking an existing resource via `UPDATE`.
- **Non-Ratcheted Rules**: Certain structural and cross-state validations cannot be safely ratcheted without breaking Server-Side Apply or correlation semantics, including:
  - Structural schema changes to `x-kubernetes-list-map-keys` or changing list types to maps.
  - Nested combinator validations (`not`, `oneOf`, `allOf`, `anyOf`).
  - CEL transition rules that explicitly reference `oldSelf` (since they inherently evaluate old-to-new transitions).

## Primary Sources

- [Kubernetes Enhancements Tracking Issue #4008: CRD Validation Ratcheting](https://github.com/kubernetes/enhancements/issues/4008)
- [Kubernetes Contributors: KEP-4008 CRD Validation Ratcheting](https://www.kubernetes.dev/resources/keps/4008/)
