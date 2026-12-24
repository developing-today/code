# Kubernetes KEP-2799: Reduction of Secret-Based Service Account Tokens Research Supplement

- **Batch**: `21513-b494` (`code-producer-seat`)
- **Track / Cells**: Track F (`F655-F657`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [Kubernetes KEP-2799 -- Reduction of Secret-based Service Account Tokens](https://github.com/kubernetes/enhancements/blob/master/keps/sig-auth/2799-reduction-of-secret-based-service-account-token/README.md) (SIG Auth)

## 1. Motivation & Threat Model

Historically, the Kubernetes Token Controller automatically created a long-lived, non-expiring `kubernetes.io/service-account-token` Secret for every `ServiceAccount` object. Even after projected bound ServiceAccount tokens (`TokenRequest` API) became the default for Pods, those auto-generated Secrets persisted indefinitely in etcd, expanding credential blast radius (non-expiring bearer tokens readable by anyone with Secret list/get RBAC) and inflating control-plane storage.

KEP-2799 reduces this attack surface in three coordinated phases:

1. Stop auto-generating Secret-based tokens for new ServiceAccounts.
2. Track usage of existing auto-generated legacy tokens.
3. Mark unused auto-generated tokens invalid and subsequently delete them.

## 2. Feature Gates & Control Loops

- **`LegacyServiceAccountTokenNoAutoGeneration`**: Stops the Token Controller from auto-creating a token Secret when a ServiceAccount is created. Workloads should obtain short-lived, audience-bound tokens via the `TokenRequest` API (or projected volumes); workflows that genuinely require a static token can still create a `kubernetes.io/service-account-token` Secret explicitly.
- **`LegacyServiceAccountTokenTracking`**: When enabled across all `kube-apiserver` instances, maintains the `kube-apiserver-legacy-service-account-token-tracking` ConfigMap in `kube-system` recording the tracking start date (`since`). Whenever an auto-generated legacy token authenticates a request, the API server emits a warning, records a metric, and stamps the `kubernetes.io/legacy-token-last-used` label on the Secret at date granularity.
- **`LegacyServiceAccountTokenCleanUp`**: Purges auto-generated token Secrets that remain unused past `--legacy-service-account-token-clean-up-period` (default: one year). Tokens are first marked invalid (allowing operators to re-activate them within a grace window) before final deletion. Explicitly created token Secrets are never auto-deleted.

## 3. Migration & Operational Safeguards

1. **Audit before cleanup**: Monitor API server legacy-token warnings and the `kubernetes.io/legacy-token-last-used` label to locate external CI/CD systems or controllers still reading auto-generated Secrets.
2. **Prefer `TokenRequest` / projected volumes**: Migrate in-cluster clients to projected ServiceAccount tokens with bounded lifetimes and scoped audiences.
3. **Explicit opt-in for static tokens**: Where short-lived tokens are infeasible, explicitly create a `Secret` of type `kubernetes.io/service-account-token` annotated with `kubernetes.io/service-account.name`; KEP-2799's cleanup controller exempts explicitly requested Secrets.

## 4. References

- Kubernetes Enhancements, SIG Auth, KEP-2799: https://github.com/kubernetes/enhancements/blob/master/keps/sig-auth/2799-reduction-of-secret-based-service-account-token/README.md
