# Kubernetes KEP-4827: Component Statusz Endpoint

- **Track / Cells**: Track F (`F787-F789`)
- **Batch**: `21513-b594` (`offset-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [Kubernetes KEP-4827 -- Component Statusz](https://github.com/kubernetes/enhancements/tree/master/keps/sig-instrumentation/4827-component-statusz)

## 1. Motivation and Background

Operators debugging core Kubernetes control-plane and node components (`kube-apiserver`, `kube-controller-manager`, `kube-scheduler`, `kubelet`, `kube-proxy`) historically lacked a uniform, low-overhead HTTP endpoint to inspect basic runtime identity and health metadata (such as process start time, uptime, Go runtime version, binary version, and compatibility emulation version) without scraping Prometheus `/metrics` or inspecting container command lines.

KEP-4827 (SIG Instrumentation), paired with KEP-4828 (`/flagz`), introduces a standardized `/statusz` read-only debugging endpoint across Kubernetes components.

## 2. Endpoint Contract and Output Formats

When enabled, `/statusz` is served on each component's existing secure HTTP/HTTPS serving port alongside `/healthz`, `/livez`, `/readyz`, and `/metrics`.

### 2.1 Core Fields Reported

- **Component name**: Canonical component identifier (e.g., `kube-apiserver`, `kube-scheduler`).
- **Start time and uptime**: RFC 3339 process start timestamp and elapsed uptime duration.
- **Go version**: Go toolchain version used to compile the binary.
- **Binary version**: Semantic version of the running Kubernetes binary.
- **Emulation version**: Effective API/behavior emulation version (when versioned compatibility emulation is configured, enabling safe skew-aware upgrades and rollbacks).
- **Paths**: Listed debug/status paths registered on the component server (such as `/healthz`, `/livez`, `/readyz`, `/metrics`, `/flagz`).

### 2.2 Content Negotiation (Plain Text vs. Structured)

- **Plain text (`text/plain`)**: Default human-readable summary intended for quick `curl` or `kubectl get --raw /statusz` inspection.
- **Structured response (`application/json` / CBOR via `Accept` header)**: Versioned Kubernetes API object (`Statusz` in `config.k8s.io/v1alpha1` / `v1beta1`) enabling machine-readable tooling and cluster-wide version/skew auditing without brittle text parsing.

## 3. Feature Gate, Security, and RBAC

- **Feature gate**: Controlled by `ComponentStatusz` (introduced in alpha in Kubernetes 1.32 and progressed through beta with structured content negotiation in subsequent releases).
- **Read-only surface**: `/statusz` never mutates component state and avoids exposing sensitive configuration values, credentials, or flag secrets (flag inspection is delegated separately to `/flagz` under KEP-4828 with explicit redaction).
- **Authorization**: Protected by the component's standard authentication and authorization chain. In `kube-apiserver`, read access to `/statusz` is granted to the `system:monitoring` ClusterRole (non-resource URL `/statusz`) alongside `/healthz` and `/metrics`, preventing unauthenticated disclosure of binary versions or uptime.

## 4. Operational and Architectural Patterns

- **Uniform observability introspection**: Exposing a small, schema-backed `/statusz` endpoint (start time, uptime, build/binary version, compatibility version, registered diagnostic paths) gives fleet operators an immediate sanity check during rolling upgrades and incident triage.
- **Separation of concerns**: Keeping `/statusz` strictly to static/runtime identity metadata while separating liveness/readiness probes (`/livez`, `/readyz`), quantitative telemetry (`/metrics`), and redacted configuration (`/flagz`) avoids overloading health probes with expensive or sensitive payloads.

## 5. Verification Notes (Integrator Side)

- Confirm Markdown renders cleanly and the primary KEP URL resolves (`https://github.com/kubernetes/enhancements/tree/master/keps/sig-instrumentation/4827-component-statusz`).
- Confirm `git apply --check` and `sha256sum -c SHA256SUMS` pass cleanly on the target commit.
