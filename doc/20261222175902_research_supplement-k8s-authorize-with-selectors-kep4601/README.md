# Research Supplement: Kubernetes KEP-4601 -- Authorize with Field and Label Selectors

- **Programme**: `developing-today/code #20785` / `#21513` (`Refs #18437`)
- **Track / Items**: Track F (`F724-F726`)
- **Batch**: `21513-b546` (`offset-producer-seat`)
- **Primary Sources**:
  - Kubernetes SIG-Auth KEP-4601 README: https://github.com/kubernetes/enhancements/blob/master/keps/sig-auth/4601-authorize-with-selectors/README.md
  - Kubernetes Enhancements Issue #4601: https://github.com/kubernetes/enhancements/issues/4601

## 1. Motivation, Lifecycle, and Non-Goals (F724)

Kubernetes SIG-Auth `KEP-4601` (_Authorize with Selectors_) extends the Kubernetes authorization pipeline so authorizers can inspect **field selectors** and **label selectors** attached to API requests (primarily `list`, `watch`, and `deletecollection`) rather than making all-or-nothing decisions across an entire resource collection.

- **Graduation Timeline**: Introduced as Alpha in Kubernetes `v1.31`, promoted to Beta in `v1.32` under the `AuthorizeWithSelectors` and `AuthorizeNodeWithSelectors` feature gates, and graduated to Stable in `v1.34`.
- **Explicit Non-Goals**:
  1. Do **not** create a generic in-tree RBAC/ABAC authorizer managing arbitrary selectors.
  2. Do **not** expand the audit event surface area (`requestURI` already records query parameters).
  3. Do **not** expand admission (`admission.Attributes` / `AdmissionReview`), as admission verbs do not accept field/label selectors.

## 2. API and Authorizer Architecture (F725)

`KEP-4601` wires selector parsing and evaluation across four surfaces:

1. **`authorization.Attributes` Interface**:
   - Exposes lazy, thread-safe accessors (`GetFieldSelector()` and corresponding label selector accessor) that parse and cache both the parsed selector and any parse error.
   - Because field selector schemas vary by API version, lazy parsing avoids unnecessary work when an authorizer does not inspect selectors.
2. **`SubjectAccessReview` (SAR) API**:
   - Adds structured selector fields so SAR clients and authorization webhooks can evaluate selector-scoped requests cleanly.
   - Incoming `SubjectAccessReview` objects are **not** modified before calling the kube-apiserver authorizer, preserving version-skew compatibility across mixed apiservers.
3. **Node Authorizer (`AuthorizeNodeWithSelectors`)**:
   - Enables tighter least-privilege enforcement for kubelets -- for example, restricting a node in `system:nodes` to read only its own `Node` object or `list`/`watch` pods filtered by its own `spec.nodeName` field selector.
4. **CEL Authorizer**:
   - Exposes selector functions to CEL `matchConditions` in authorization webhook configurations so clusters can scope or short-circuit webhook calls based on request selectors.

## 3. Fail-Closed Safety, Edge Cases, and Observability (F726)

`KEP-4601` enforces strict fail-closed semantics under every downgrade, skew, or malformed-input condition:

- **Legacy Authorizer Fallback**: If an older webhook authorizer or in-cluster authorizer does not understand the new selector fields, it evaluates the request as requiring permission on the **entire collection** and fails closed (potentially denying more requests, never escalating privilege).
- **Spurious Selectors on Unsupported Verbs**: If a client manually sends a field or label selector on an unsupported verb (such as `Update`), `ResolveRequestInfo` does not populate selectors in `requestInfo` or `authorization.Attributes`, preventing unexpected authorizer behavior.
- **Unparseable Selectors**: Integration tests explicitly verify fallback behavior when a client supplies a malformed field or label selector so parsing errors never bypass authorization checks.
- **Monitoring & Troubleshooting**:
  - Unexpected kubelet denials surface via increases in `authorization_attempts_total{result=denied}` and audit events for `system:nodes` carrying `authorization.k8s.io/decision=forbid`.
  - Operators diagnosing latency regressions can isolate whether webhook latency or CEL `matchConditions` using selector functions accounts for added authorization overhead.

## 4. Engineering Takeaways for Authorization Specs

- **Always Fail Closed on Unknown Scopes**: When adding narrowing predicates (selectors, tenant filters, field masks) to an authorization contract, older evaluators must interpret the request as requesting full-collection access.
- **Validate Verb-Predicate Coupling Early**: Strip or ignore query predicates on verbs where the API contract forbids them before constructing authorization attributes.
- **Memoize Expensive Parsing Lazily**: Cache parsed selector ASTs and errors thread-safely on the request attribute object so multi-authorizer chains parse at most once.
