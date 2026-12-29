# Track F Research Supplement: Kubernetes `SelfSubjectRulesReview` (`authorization.k8s.io/v1`)

- **Cells**: `F271`, `F272`, `F273`
- **Batch**: `21513-b206` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Resource Purpose and API Endpoint (F271)

`SelfSubjectRulesReview` (`apiVersion: authorization.k8s.io/v1`, `kind: SelfSubjectRulesReview`) is a non-persisted review resource submitted via `POST /apis/authorization.k8s.io/v1/selfsubjectrulesreviews` to enumerate the set of actions the **currently authenticated user** can perform within a specified `spec.namespace`:

- **Primary Consumers**: Interactive clients and UIs -- most notably `kubectl auth can-i --list` and cluster dashboards -- that want to display available actions or hide unavailable controls.
- **No Arbitrary Impersonation**: Unlike `SubjectAccessReview`, `SelfSubjectRulesReview` derives identity from the caller's own authentication context rather than arbitrary `spec.user`/`spec.groups` fields.

## 2. Response Structure and `incomplete` Semantics (F272)

The API server populates `status` (`SubjectRulesReviewStatus`):

- **`status.resourceRules`** (`[]ResourceRule`): Allowed actions on Kubernetes API resources (`verbs`, `apiGroups`, `resources`, `resourceNames`). Ordering is not significant and duplicates may appear.
- **`status.nonResourceRules`** (`[]NonResourceRule`): Allowed actions on non-resource URLs (`verbs`, `nonResourceURLs`).
- **`status.incomplete`** (`bool`) & **`status.evaluationError`** (`string`): Set when one or more configured authorizers (such as an external webhook authorizer) cannot enumerate rules or encounters an error during evaluation.
- **Additive Guarantee**: Because Kubernetes authorization rules are additive, any rule present in `resourceRules` or `nonResourceRules` is safe to treat as allowed even when `incomplete: true`, whereas absence from an incomplete list does NOT prove denial.

## 3. Non-Authoritative Enforcement Warning (F273)

Kubernetes API documentation explicitly warns that `SelfSubjectRulesReview` **MUST NOT** be used by external systems to drive security-critical authorization decisions:

- **Failure Modes**: Caching or re-evaluating enumerated rules externally introduces confused-deputy vulnerabilities, stale revocation windows, and incorrect denial/allow behavior when webhook/ABAC authorizers return `incomplete: true`.
- **Correct Delegation Pattern**: External services deferring authorization decisions to the Kubernetes API server MUST submit `SubjectAccessReview` or `LocalSubjectAccessReview` (`authorization.k8s.io/v1`) for each concrete `(subject, verb, resource)` check.

## Sources

- Kubernetes API Reference, _SelfSubjectRulesReview (`authorization.k8s.io/v1`)_: https://kubernetes.io/docs/reference/kubernetes-api/definitions/self-subject-rules-review-v1-authorization/
- OKD API Reference, _SelfSubjectRulesReview [`authorization.k8s.io/v1`]_: https://docs.okd.io/4.20/rest_api/authorization_apis/selfsubjectrulesreview-authorization-k8s-io-v1.html
- Kubernetes API Reference, _SelfSubjectRulesReview (`authorization.k8s.io/v1`)_: https://kubernetes.io/docs/reference/kubernetes-api/definitions/self-subject-rules-review-v1-authorization/
- OKD API Reference, _SelfSubjectRulesReview [`authorization.k8s.io/v1`]_: https://docs.okd.io/4.20/rest_api/authorization_apis/selfsubjectrulesreview-authorization-k8s-io-v1.html
