# Kubernetes KEP-5073: Declarative Validation of Kubernetes Native Types With `validation-gen`

- **Track**: Track F (`F769-F771`)
- **Batch**: `21513-b581` (`code-producer-seat`)
- **Primary Sources**:
  - Kubernetes Reference: _Declarative API Validation_ (`https://kubernetes.io/docs/reference/using-api/declarative-validation/`)
  - Kubernetes Enhancements Tracking Issue: _KEP-5073: Declarative Validation Of Kubernetes Native Types With `validation-gen`_ (`https://github.com/kubernetes/enhancements/issues/5073`, SIG API Machinery)
  - KEP Document: `https://www.kubernetes.dev/resources/keps/5073/`

## 1. Motivation and Code-Generation Model

Historically, Kubernetes native API types relied on hand-written Go validation functions scattered across versioned and internal packages, making rules hard to audit, prone to subtle drift across types, and opaque to machine-readable tooling. KEP-5073 introduces **`validation-gen`**, a code generator that compiles declarative `+k8s:` struct-tag annotations on API types into generated Go validation code, aligning native Kubernetes types with the declarative validation model used by CRDs.

Key capabilities added through the KEP-5073 rollout (Beta in 1.34, expanding across native types such as `ReplicationController` and `CertificateSigningRequest`):

- Structured tags for field constraints, enums (`+k8s:enum`), union rules, immutability, cross-field references, list/map element rules (`+k8s:listType=set`, `+k8s:listType=map`, `+k8s:unique`), and default validation ratcheting.
- Feature-gate-scoped conditional rules via `+k8s:ifEnabled`, `+k8s:ifDisabled`, and mode-discriminator rules via `+k8s:ifMode`.
- Subresource-scoped package tags so subresource validation remains isolated from the root object or sibling subresources.
- Escape hatch to hand-written custom validators (`ValidateCustom_<Type>_<Field>`), which are automatically skipped on update when the targeted field is unchanged.

## 2. Shadow Mode, Rollout Lifecycle, and Feature Gates

Migrating existing hand-written validation safely without breaking live clusters requires a phased rollout lifecycle:

1. **Alpha / Shadow Mode (`+k8s:alpha`)**:
   - Used strictly when migrating existing hand-written validation (not for brand-new fields).
   - Hand-written validation remains authoritative; the declarative rule executes alongside it in shadow mode, never rejecting requests regardless of feature gates.
   - The API server compares declarative errors against hand-written errors (tracking coverage via `CoveredByDeclarative` on field errors) and logs/counts mismatches and panics as metrics (`DeclarativeValidationMismatchMetric`).
2. **Beta Enforcement (`DeclarativeValidationBeta`)**:
   - Once shadow-mode telemetry confirms parity, rules promote to Beta.
   - When `DeclarativeValidationBeta` is enabled (default), the declarative rule becomes authoritative and the API server suppresses the hand-written errors it covers; disabling the gate cleanly reverts the rule to shadow mode.

## 3. Directional Dependencies and List Uniqueness Semantics

- **Set Semantics**: For directional sibling dependency tags (required-if-set / forbidden-if-set), a field counts as "set" when it is a non-nil pointer, a non-empty slice or map, or a non-zero builtin value. Dependencies are one-directional.
- **Custom Uniqueness Override**: When hand-written code handles list uniqueness, an explicit tag disables generated uniqueness checks that `+k8s:listType=set`, `+k8s:listType=map`, and `+k8s:unique` would otherwise emit.

## 4. Spec-Gen Invariants and Validation Checklist

- Never apply `+k8s:alpha` shadow-mode tags to net-new API fields; reserve shadow mode strictly for migrating pre-existing imperative validators.
- Verify that every migrated hand-written error sets `CoveredByDeclarative` so shadow-mode mismatch metrics accurately distinguish genuine regressions from intentional coverage overlaps.
- Validate existing manifests against upgraded clusters with `kubectl apply --dry-run=server` before promoting Beta enforcement gates.
