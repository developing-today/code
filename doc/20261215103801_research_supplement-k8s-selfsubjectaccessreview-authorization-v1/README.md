# Kubernetes `SelfSubjectAccessReview` (`authorization.k8s.io/v1`)

- **Track / Cells**: Track F (`F265`, `F266`, `F267`)
- **Batch**: `21513-b202` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Self-Service Authorization Introspection

`SelfSubjectAccessReview` (`apiVersion: authorization.k8s.io/v1`) is a non-persisted virtual resource that lets any authenticated caller ask `kube-apiserver` whether **the caller itself** is authorized to perform a specific action (backing `kubectl auth can-i` and UI/controller preflight checks):

- **Caller-bound identity**: Unlike `SubjectAccessReview` (which checks arbitrary users or groups and requires elevated authorization), `SelfSubjectAccessReview` always evaluates the requesting user's own identity; `user` and `groups` fields cannot be spoofed or populated on `SelfSubjectAccessReviewSpec`.
- **Mutual exclusivity**: Exactly one of the following must be set on `spec`:
  1. **`spec.resourceAttributes`**: Evaluates Kubernetes API resource operations (`namespace`, `verb`, `group`, `version`, `resource`, `subresource`, `name`). Omitting `namespace` evaluates permission **across all namespaces** (cluster-wide).
  2. **`spec.nonResourceAttributes`**: Evaluates non-resource URL paths (such as `/healthz` or `/metrics`) with `path` and HTTP `verb`.

## 2. Server-Populated Decision Status

`kube-apiserver` runs the request through its configured authorizer chain (e.g., RBAC, Node, Webhook) and returns the decision in `status` (`SubjectAccessReviewStatus`) without storing an object in etcd:

- **`status.allowed`** (boolean, required): `true` if the action would be permitted.
- **`status.denied`** (boolean, optional): `true` if an authorizer explicitly denied the action (distinct from merely no-opinion / not-allowed).
- **`status.reason`** and **`status.evaluationError`**: Human-readable explanation of the policy match or authorizer evaluation error for diagnostics and audit trails.

## 3. Primary Sources

- Kubernetes API Reference -- `SelfSubjectAccessReview` (`authorization.k8s.io/v1`): https://kubernetes.io/docs/reference/kubernetes-api/definitions/self-subject-access-review-v1-authorization/
