# Research Supplement: Kubernetes KEP-3716 -- Admission Webhook Match Conditions

- **Batch / Track**: `21513-b447` / Track F (`F592-F594`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - KEP-3716 specification: `https://www.kubernetes.dev/resources/keps/3716/`
  - Tracking issue: `https://github.com/kubernetes/enhancements/issues/3716`

## 1. Problem Statement and Graduation History

Prior to KEP-3716, `ValidatingWebhookConfiguration` and `MutatingWebhookConfiguration` (`admissionregistration.k8s.io`) could only filter requests using coarse API group/resource/operation rules and object/namespace label selectors. Webhooks that could not migrate to `ValidatingAdmissionPolicy` (KEP-3488) still received high volumes of irrelevant requests (such as system-component traffic or wildcard exclusions).

- **Graduation**: Introduced as Alpha in Kubernetes v1.27 (`AdmissionWebhookMatchConditions`), graduated to Beta in v1.28, and reached Stable/GA in Kubernetes v1.30 (feature gate removed and e2e tests promoted to conformance).

## 2. API Design and Evaluation Semantics

- **Field Addition**: Adds `matchConditions` (list of `{name, expression}`) to both `ValidatingWebhook` and `MutatingWebhook`.
- **Conjunction (AND) Semantics**: Every `matchCondition` is a CEL expression that must evaluate to `true` for the admission request to be dispatched to the webhook. If any `matchCondition` evaluates to `false`, the webhook is skipped for that request (implicitly allowed).
- **Available CEL Variables**: Exposes `AdmissionRequest` contents including `request` (such as `request.userInfo.groups`), `object` (`null` on `DELETE`), `oldObject` (`null` on `CREATE`), and `authorizer` (enabling breakglass authorization checks such as `authorizer.resource(...).check('breakglass').denied()`).
- **Monotonic Narrowing**: Enabling `matchConditions` can only keep the set of requests sent to a webhook the same or reduce it; it never increases webhook traffic.

## 3. Resource Budgets and Observability

- **Evaluation Budgets**: Shares the per-expression CEL evaluation call limit with `ValidatingAdmissionPolicy` (~0.1s per expression call), with a tighter total budget per webhook (~0.25s, one-fourth of the `ValidatingAdmissionPolicy` budget).
- **Rollback and Monitoring Metrics**:
  - `webhook_admission_match_condition_evaluation_errors_total`
  - `webhook_admission_match_condition_exclusions_total`
  - `webhook_admission_match_condition_evaluation_seconds`

## 4. Specification and Architecture Relevance

- **Blast-Radius Reduction**: Cluster operators can append system-exclusion conditions (for example, `!("system:nodes" in request.userInfo.groups)`) to prevent misbehaving webhooks from blocking kubelet or control-plane leases.
- **Composable Guardrails**: Combining `matchConditions` with `failurePolicy` gives fine-grained control over fail-open vs. fail-closed behavior without modifying webhook server binaries.
