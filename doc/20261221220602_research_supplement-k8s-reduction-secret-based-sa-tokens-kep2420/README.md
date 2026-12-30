# Research Supplement: Kubernetes KEP-2420 -- Reduction of Secret-based Service Account Tokens

- **Primary source**: Kubernetes Enhancement Proposal KEP-2420, "Reduction of Secret-based Service Account Tokens" (`sig-auth`), graduated across Kubernetes 1.24-1.30.
- **Canonical URL**: `https://github.com/kubernetes/enhancements/tree/master/keps/sig-auth/2420-reduce-secret-based-service-account-tokens`
- **Track / Batch**: Track F (`F676-F678`) / `21513-b510`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Security Motivation: Legacy Secret Tokens vs. Bound Projected Tokens

Prior to Kubernetes 1.24, the `kube-controller-manager` token controller automatically created a permanent `kubernetes.io/service-account-token` Secret for every `ServiceAccount` in every namespace. These legacy tokens carried major security liabilities:

- **Non-expiring**: Legacy tokens remained valid indefinitely until the Secret or ServiceAccount was deleted.
- **Unbound**: They were not bound to a specific Pod lifecycle or audience, meaning a leaked token could be replayed from outside the cluster indefinitely.
- **Broad etcd footprint**: Every namespace accrued unused long-lived credential Secrets readable by any principal with `secrets` read access.

With `BoundServiceAccountTokenVolume` (KEP-1205) reaching GA in Kubernetes 1.22, Pods already receive short-lived, audience-bound, object-bound JWTs minted via the `TokenRequest` API and rotated automatically by `kubelet` through a `projected` volume. KEP-2420 eliminates the automatic generation of legacy Secrets and provides an orderly migration and cleanup lifecycle.

## 2. Behavioral Changes Introduced by KEP-2420

1. **No auto-generated Secrets (Kubernetes 1.24+)**: Creating a `ServiceAccount` no longer triggers automatic creation of a `kubernetes.io/service-account-token` Secret (`LegacyServiceAccountTokenNoAutoGeneration` gate, enabled by default in 1.24 and locked GA in 1.26).
2. **Explicit opt-in for legacy Secrets**: Workloads that genuinely cannot yet use `TokenRequest` (e.g., external CI systems before OIDC federation) can still create a Secret manually with `type: kubernetes.io/service-account-token` and annotation `kubernetes.io/service-account.name: <sa-name>`, and the token controller will populate `data.token`.
3. **Usage tracking (`LegacyServiceAccountTokenTracking`, GA in 1.28)**: The API server tracks the last-used date of legacy Secret tokens via the `kubernetes.io/legacy-token-last-used` label (updated at most once per day) and exposes Prometheus metrics (`apiserver_legacy_serviceaccount_token_uses_total`) so operators can audit which legacy tokens are still actively authenticating.
4. **Automated cleanup (`LegacyServiceAccountTokenCleanUp`, GA in 1.30)**: Auto-generated legacy Secrets that have not been used for a configurable retention window (default 1 year) are first marked with `kubernetes.io/legacy-token-invalid-since` (causing authentication rejection with a clear audit signal) and later garbage-collected if still unused.

## 3. Migration Patterns for Workload Authors and Platform Teams

- **In-cluster workloads**: Rely on the default `projected` service account token volume (`/var/run/secrets/kubernetes.io/serviceaccount/token`) and ensure client libraries reload tokens from disk before expiry (modern `client-go` and `kube-rs` handle reload automatically).
- **Short-lived out-of-cluster automation**: Request time-bounded tokens on demand via `kubectl create token <sa> --duration=1h --audience=<aud>` (calling the `TokenRequest` subresource) rather than scraping Secrets.
- **Audit before upgrade**: Query Secrets carrying `type: kubernetes.io/service-account-token` and inspect `kubernetes.io/legacy-token-last-used` labels to identify remaining legacy callers before cleanup invalidates them.
