# Research Supplement: Kubernetes KEP-3488 -- CEL for Admission Control (`ValidatingAdmissionPolicy`)

- **Track / Cells**: Track F (`F652-F654`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - _KEP-3488: CEL for Admission Control_, SIG API Machinery, <https://github.com/kubernetes/enhancements/blob/master/keps/sig-api-machinery/3488-cel-admission-control/README.md>
  - Tracking issue: <https://github.com/kubernetes/enhancements/issues/3488>
- **API Group**: `admissionregistration.k8s.io` (`ValidatingAdmissionPolicy`, `ValidatingAdmissionPolicyBinding`)

## 1. Motivation & Architecture

Traditional `ValidatingWebhookConfiguration` admission controllers require deploying and operating out-of-process HTTPS servers, adding network hops, latency, and availability failure modes to every API server write. KEP-3488 embeds **Common Expression Language (CEL)** evaluation directly inside `kube-apiserver`, separating policy logic from deployment scope and configuration across three resources:

1. **`ValidatingAdmissionPolicy`**: Declares `spec.matchConstraints`, optional `spec.matchConditions`, `spec.paramKind` ("Bring Your Own CRD" parameterization), reusable `spec.variables`, and `spec.validations` CEL expressions (plus optional `messageExpression` and `auditAnnotations`).
2. **`ValidatingAdmissionPolicyBinding`**: Binds a policy to specific namespaces/resources (`spec.matchResources`), references a parameter object (`spec.paramRef`), and sets `spec.validationActions` (`Deny`, `Warn`, `Audit`) to support gradual canary/audit rollouts without duplicating policy definitions.
3. **Parameter Resource (Optional CRD/ConfigMap)**: Supplies shared typed configuration exposed to CEL expressions as `params` (for example, `params.maxReplicas`).

## 2. CEL Evaluation Context & Safety Guarantees

- **Bound Variables**: Expressions can inspect `object`, `oldObject`, `request` (GVR, `name`, `namespace`, `operation`, `userInfo`, `dryRun`, `options`), `params`, `namespaceObject`, and `authorizer` (for secondary authorization checks).
- **Bounded Cost & Type Checking**: CEL expressions are statically type-checked against OpenAPI schemas by the `ValidatingAdmissionPolicy` type-checking controller and bounded by per-expression and per-policy runtime cost budgets plus request context cancellation so malformed or expensive expressions cannot DoS `kube-apiserver`.
- **Brickable-Resource Safety**: GA safeguards exclude critical brickable resources so a misconfigured cluster-wide policy cannot permanently lock out cluster recovery.
