# Kubernetes KEP-4828: Component Flagz (`/flagz`)

- Story: `developing-today/code#21513` (Track F, cells `F784-F786`; parent `#18437`, epic `#20785`)
- Primary Source: Kubernetes Enhancements `KEP-4828` (SIG Instrumentation), "Component Flagz" (`https://github.com/kubernetes/enhancements/blob/master/keps/sig-instrumentation/4828-component-flagz/README.md`, tracking issue `https://github.com/kubernetes/enhancements/issues/4828`)
- Supporting Reference: Kubernetes v1.35 Blog, "Enhanced Debugging with Versioned z-pages APIs" (`https://kubernetes.io/blog/2025/12/31/kubernetes-v1-35-structured-zpages/`)

## 1. Purpose and Component Coverage

Diagnosing configuration drift across Kubernetes control-plane and node binaries historically required SSH access to nodes or inspecting pod manifests/static YAML files, which can diverge from effective runtime flags. KEP-4828 introduces a standardized **`/flagz`** HTTP endpoint across core Kubernetes components (built on `k8s.io/component-base/zpages`):

- `kube-apiserver`
- `kube-controller-manager`
- `kube-scheduler`
- `kubelet`
- `kube-proxy`

Lifecycle: introduced as Alpha in Kubernetes v1.32 behind the `ComponentFlagz` feature gate, extended with versioned structured responses in v1.35, and graduated to Beta in v1.36.

## 2. Content Negotiation: Plain Text vs. Versioned Structured API

`/flagz` serves two formats via HTTP `Accept` header negotiation:

1. **Human-Readable Plain Text (Default)**:
   - `GET /flagz` with `Accept: text/plain` (or omitted `Accept` header) returns `200 OK` with a plain-text listing of active command-line flags.
2. **Versioned Structured Response (`config.k8s.io`)**:
   - Clients requesting machine-readable output MUST specify explicit GVK parameters in the `Accept` header:
     - JSON: `Accept: application/json;as=Flagz;v=v1alpha1;g=config.k8s.io` (or `v=v1beta1` in Beta)
     - YAML: `Accept: application/yaml;as=Flagz;v=v1alpha1;g=config.k8s.io`
     - CBOR: `Accept: application/cbor;as=Flagz;v=v1alpha1;g=config.k8s.io` (when CBOR is enabled)
   - **Strict Negotiation Rule**: Sending bare `Accept: application/json` _without_ `as`, `v`, and `g` parameters returns **`406 Not Acceptable`**, preventing clients from accidentally coupling to an unversioned schema.
   - Although `/flagz` reuses Kubernetes Group/Version/Kind (`config.k8s.io`, `Flagz`) for predictable unmarshaling, `Flagz` is **not** a persisted etcd API resource.

## 3. Security, Performance, and Operational Guardrails

| Dimension            | KEP-4828 Guarantee / Constraint                                                                                                         |
| -------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| **Authorization**    | Access gated to `system:monitoring` (same posture as `/metrics` and `/statusz`), served over TLS                                        |
| **Secret Redaction** | Sensitive flag values (tokens, passwords, keys) are redacted/omitted; only non-sensitive CLI flag state is exposed                      |
| **Performance**      | Serves static, in-memory parsed flag state with negligible CPU/memory overhead; instrumented via `apiserver_request_duration_seconds`   |
| **Intended Scope**   | Designed for debugging, compliance auditing, and drift detection -- not as a runtime control-plane dependency for application workloads |

## 4. Relevance to `developing-today/code`

In `fleet`/`atlas` Kubernetes cluster operations, `/flagz` (paired with KEP-4827 `/statusz`) enables automated, read-only configuration drift audits across `kube-apiserver`, `kubelet`, and `kube-scheduler` without granting node shell access or brittle text scraping.
