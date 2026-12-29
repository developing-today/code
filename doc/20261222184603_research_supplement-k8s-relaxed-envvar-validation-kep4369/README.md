# Kubernetes KEP-4369: Relaxed Environment Variable Validation

- **Batch**: `21513-b548` (`offset-producer-seat`, Track F: `F727-F729`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## Scope and Primary Sources

This supplement documents the API validation changes, feature-gate lifecycle, downgrade semantics, and risk mitigations introduced by Kubernetes SIG-Node KEP-4369:

1. Kubernetes SIG-Node KEP-4369 README (_Allow special characters in environment variables_): `https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/4369-allow-special-characters-environment-variable/README.md`.
2. Kubernetes Enhancements Issue #4369: `https://github.com/kubernetes/enhancements/issues/4369`.

## Feature Gate and Validation Rule

- **Feature gate**: `RelaxedEnvironmentVariableValidation` (Alpha in Kubernetes v1.30; Beta tracked via `#126897`; GA tracked via `#132054`).
- **Relaxed character set**: When enabled, Kubernetes environment variable name validation permits all printable ASCII characters in code-point range `32-126` **except `=`**, expressed as the pattern `^[ -<>-~]+$` with minimum length 1.
- Previously, stricter C-identifier-style validation rejected common characters (such as dots, hyphens, colons, or slashes) that runtimes and containerized frameworks expect in environment variable names.

## Create vs. Update Transition Semantics

To preserve compatibility during feature-gate rollbacks or cluster downgrades, KEP-4369 defines asymmetric create/update validation rules when `RelaxedEnvironmentVariableValidation` is disabled:

1. **Create requests**: Always enforce strict validation when the feature gate is off.
2. **Update requests**: Enforce strict validation only if the feature gate is off **and** the existing stored object already passes strict validation. Existing workloads that already carry special-character environment variable names continue to run and remain updatable on unrelated fields after a downgrade, while writes adding or modifying environment variables must satisfy strict rules.

## Risks and Policy Mitigations

- **Filesystem-path assumptions in third-party tooling**: Tools or controllers that map environment variable names directly onto filenames can fail when names contain characters such as `:` or `/`.
- **Cluster-level restriction via CEL**: Cluster administrators who need tighter character constraints can attach optional admission-time Pod-selector CEL validation policies to restrict allowed environment variable keys or values per namespace or workload class.
