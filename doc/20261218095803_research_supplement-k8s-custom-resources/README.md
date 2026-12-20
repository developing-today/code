# Research Supplement: Kubernetes Custom Resources, CRDs, and API Aggregation

- Track / Cells: Track F (F451-F453)
- Batch: 21513-b341 (`offset-producer-seat`)
- Refs: #21513, #18437, #20785
- Primary Source: [Custom Resources | Kubernetes](https://kubernetes.io/docs/concepts/extend-kubernetes/api-extension/custom-resources/)

## Custom Resources and the Declarative API Model

A **custom resource** extends the Kubernetes API dynamically at runtime without modifying core cluster binaries. Once registered, objects of the new type are managed through `kubectl`, the Kubernetes dynamic client, generated typed clients, or direct REST calls just like built-in resources.

- **Data-only vs. Declarative API**: On their own, custom resources store and retrieve structured data. Pairing a custom resource with a **custom controller** forms a declarative API (and the **Operator pattern**), separating desired state declaration from continuous reconciliation of observed cluster state.

## Extension Mechanisms: CRDs vs. API Aggregation

Kubernetes provides two mechanisms for adding custom resources:

1. **CustomResourceDefinitions (`CustomResourceDefinition`, `apiextensions.k8s.io/v1`)**:
   - Require no custom server programming; the primary `kube-apiserver` serves the new API endpoints and persists objects according to the CRD's OpenAPI v3 schema and designated `storage: true` version.
   - Best suited when standard etcd-backed CRUD storage, schema validation, and declarative reconciliation suffice.
2. **API Aggregation (Aggregated API Servers)**:
   - Subordinate API servers sit behind the primary `kube-apiserver`, which proxies requests to them.
   - Require programming and operating an additional API server, but provide full control over custom storage backends, subresources, and version conversion logic.

## Storage, RBAC, and Field Selectors

- **Storage footprint**: Custom resources consume API server storage similarly to `ConfigMap` objects; excessive object volume can overload etcd storage. Objects are persisted using the current storage version defined in the CRD spec.
- **Access control**: New custom resources require explicit RBAC grants (typically bundled as ClusterRoles/Roles). Aggregated API servers may or may not share the primary API server's authentication, authorization, and auditing pipeline.
- **Custom resource field selectors**: All custom resources support `metadata.name` and `metadata.namespace` field selectors. Additional selectable fields can be declared under `spec.versions[*].selectableFields` in a CRD so clients can filter server-side on domain fields.

## Producer Audit Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Static verification checks: strict ASCII, zero forbidden tokens, clean `git apply --check` against base `a2a2cd7dbc279ba991d9318d1f9cb096dccc3100`.
