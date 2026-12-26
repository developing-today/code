# Research Supplement: Kubernetes `Ingress` (`networking.k8s.io/v1`), `IngressClass` & `pathType`

- **Batch**: `21513-b136` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F178`-`F180`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes `networking.k8s.io/v1` `Ingress` path matching (`pathType`), `defaultBackend` and resource backends, and `IngressClass` controller binding from the official [Kubernetes Ingress Concepts](https://kubernetes.io/docs/concepts/services-networking/ingress/) and [Ingress v1 API Reference](https://kubernetes.io/docs/reference/kubernetes-api/networking/ingress-v1/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Mandatory `pathType` Matching Rules

- **Validation Requirement**: In `networking.k8s.io/v1`, every HTTP path rule in an `Ingress` MUST specify an explicit `pathType`; omitting `pathType` fails API validation.
- **Three Supported `pathType` Values**:
  - `Exact`: Matches the URL path **literally and case-sensitively**.
  - `Prefix`: Matches case-sensitively on a **path element-by-element basis** split by `/`. A request matches path `p` only if every path element of `p` is an element-wise prefix of the request path (for example, `/foo` matches `/foo/` and `/foo/bar`, but does **not** match `/foobar`).
  - `ImplementationSpecific`: Delegates matching semantics to the `IngressClass` controller, which may implement custom matching (such as regex) or treat it identically to `Prefix` or `Exact`.

### 2.2 `IngressClass` Transitive Binding & Backends

- **Controller -> `IngressClass` -> `Ingress` Binding**: `spec.ingressClassName` binds an `Ingress` resource to an `IngressClass` object (whose `spec.controller` names the controller implementation and optional `spec.parameters` references a controller-specific CRD). This replaces the deprecated `kubernetes.io/ingress.class` annotation, which had no formal schema.
- **Default `IngressClass`**: Cluster administrators can designate a cluster-wide default `IngressClass` with the annotation `ingressclass.kubernetes.io/is-default-class: "true"`.
- **Service vs. Resource Backends & `defaultBackend`**: Each rule backend (and `spec.defaultBackend` for unmatched host/path requests) can route either to a Kubernetes `Service` or to a custom `resource` backend (specifying `apiGroup`, `kind`, and `name`, such as an object storage bucket CRD).

## 3. Architecture & Operational Guardrails

| Hazard                                                            | Root Cause                                                                                  | Guardrail                                                                                                                                |
| ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| Silent routing divergence when switching Ingress controllers      | Relying on `pathType: ImplementationSpecific` whose semantics vary across controllers       | Prefer `pathType: Prefix` or `Exact` for portable routing; document controller assumptions whenever `ImplementationSpecific` is required |
| Ambiguous controller ownership during multi-controller migrations | Mixing the deprecated `kubernetes.io/ingress.class` annotation with `spec.ingressClassName` | Standardize on `spec.ingressClassName` and explicit `IngressClass` objects across all `networking.k8s.io/v1` manifests                   |
| Unexpected 404s on partial segment prefixes                       | Assuming `Prefix: /api` matches `/apiv2` as a raw string prefix                             | Remember `Prefix` matches whole `/`-delimited path elements; add separate rules for distinct top-level segments                          |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Ingress -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/services-networking/ingress/)
- [Ingress (`networking.k8s.io/v1`) -- Kubernetes API Reference](https://kubernetes.io/docs/reference/kubernetes-api/networking/ingress-v1/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent routing divergence when switching Ingress controllers | Relying on `pathType: ImplementationSpecific` whose semantics vary across controllers | Prefer `pathType: Prefix` or `Exact` for portable routing; document controller assumptions whenever `ImplementationSpecific` is required |
  | Ambiguous controller ownership during multi-controller migrations | Mixing the deprecated `kubernetes.io/ingress.class` annotation with `spec.ingressClassName` | Standardize on `spec.ingressClassName` and explicit `IngressClass` objects across all `networking.k8s.io/v1` manifests |
  | Unexpected 404s on partial segment prefixes | Assuming `Prefix: /api` matches `/apiv2` as a raw string prefix | Remember `Prefix` matches whole `/`-delimited path elements; add separate rules for distinct top-level segments |
