# Kubernetes KEP-4420: Retry Generate Name (RetryGenerateName)

- **Story**: developing-today/code #21513 (Refs #18437, Refs #20785)
- **Batch**: `21513-b564` (`offset-producer-seat`)
- **Cells**: `F748`, `F749`, `F750`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`; awaiting integrator source verification and landing)

## Overview

Kubernetes Enhancement Proposal **KEP-4420** (owned by `sig-api-machinery`) introduces automatic server-side retry handling in `kube-apiserver` for create requests that specify `.metadata.generateName` when a randomly generated object name collides with an already existing resource name.

## Release Progression

- **Alpha**: Kubernetes v1.30 (KEP PR #4421, implementation PR `kubernetes#122887`).
- **Beta**: Kubernetes v1.31 (KEP PR #4592, promotion PR `kubernetes#124673`, docs PR `website#46983`).
- **Stable (GA)**: Kubernetes v1.32 (KEP PR #4821, GA PR `kubernetes#127093`, docs PR `website#47770`).

## Name Generation & Collision Math

- Kubernetes constructs generated names by taking the `.metadata.generateName` prefix (truncated to at most 58 characters to respect the 63-character DNS label limit) and appending a 5-character random suffix drawn from the 27-character alphabet `bcdfghjklmnpqrstvwxz2456789` (vowels and ambiguous characters omitted).
- Because the suffix space is fixed (`27^5 = 14,348,907`), clusters with large object populations sharing a prefix experience birthday-paradox collisions on single-attempt creation.
- Retrying automatically on `AlreadyExists` conflicts dramatically reduces collision probability: with iterative retries, after 7 attempts the probability of a conflict even at 1 million existing entries drops below 0.1%.

## Design Decisions & Non-Goals

- **Preserve 5-Character Suffix Length**: Increasing the suffix length beyond 5 characters was explicitly ruled a non-goal because it would force shorter truncation of `.metadata.generateName` (breaking callers expecting up to 58 preserved prefix characters) and break downstream tooling using `{5}` regular expressions against generated suffixes.
- **Avoid Re-Invoking Full Admission Chain**: Rather than inserting an HTTP retry filter around the entire apiserver filter chain (which would re-run mutating/validating admission webhooks and increase request latency), retries occur within the storage/creation path when a generated name conflicts.
- **Bounded Retries & Error Semantics**: If all retry attempts collide (or when the feature gate is disabled), the API server returns the standard `AlreadyExists` error. Unit and integration tests mock the name generator with monotonically increasing values to verify retry exhaustion and feature-gate behavior.

## Primary Sources

- [Kubernetes Enhancements: KEP-4420 Retry Generate Name README](https://github.com/kubernetes/enhancements/blob/master/keps/sig-api-machinery/4420-retry-generate-name/README.md)
- [Kubernetes Enhancements Tracking Issue #4420](https://github.com/kubernetes/enhancements/issues/4420)
