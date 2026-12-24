# Research Supplement: Kubernetes KEP-2258 -- Node Log Query (`NodeLogQuery`) (F619-F621)

- **Batch / Track**: `21513-b467` / Track F (`F619-F621`)
- **Primary Sources**:
  - Kubernetes Enhancements Issue #2258: Node log query (`https://github.com/kubernetes/enhancements/issues/2258`)
  - Kubernetes Documentation: System Logs (`https://kubernetes.io/docs/concepts/cluster-administration/system-logs/`)
  - Kubernetes v1.27 Blog: Query Node Logs Using The Kubelet API (`https://kubernetes.io/blog/2023/04/21/node-log-query-alpha/`)
  - Kubernetes v1.36 Release Blog (`https://kubernetes.io/blog/2026/04/22/kubernetes-v1-36-release/`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Motivation and Lifecycle

Led by **SIG Windows**, KEP-2258 adds a kubelet API capability for retrieving logs of system services running on cluster nodes without requiring SSH or WinRM access to the node host. This is particularly valuable when a node reports `Ready` while containers fail to start due to CNI, runtime, or host service misconfigurations that are not visible from Pod status alone.

### Feature Gate Graduation History

| Stage       | Kubernetes Release | Default (`NodeLogQuery`) | Notes                                                         |
| ----------- | ------------------ | ------------------------ | ------------------------------------------------------------- |
| Alpha       | `v1.27`            | `false`                  | Initial kubelet query endpoint (`k/k#96120`)                  |
| Beta        | `v1.30`            | `false`                  | Promoted to Beta (`k/k#123205`); Linux + Windows e2e coverage |
| Stable (GA) | `v1.36`            | `true` (locked)          | Feature gate locked to `true` (`k/k#137544`)                  |

Even after GA in v1.36, node log querying remains **explicitly opt-in per node** via kubelet configuration: both `enableSystemLogHandler` and `enableSystemLogQuery` must be set to `true`.

## 2. API Endpoint and Query Parameters

Cluster administrators with appropriate RBAC permissions on the node proxy subresource query logs via:

```text
GET /api/v1/nodes/<node-name>/proxy/logs/?query=<service-or-path>[&<filters>]
```

For example:

```text
kubectl get --raw "/api/v1/nodes/node-1.example/proxy/logs/?query=kubelet&pattern=error"
kubectl get --raw "/api/v1/nodes/node-1.example/proxy/logs/?query=/<log-file-name>"
```

### Supported Filter Parameters

- `query`: System service name (resolved via `journald` on Linux or Windows Event Logs / service logs on Windows) or a file path under `/var/log/` (leading `/`).
- `pattern`: Regular expression filter applied to returned log lines.
- `sinceTime`: Inclusive RFC 3339 timestamp marking the start of the log window.
- `untilTime`: RFC 3339 timestamp marking the end of the log window.
- `tailLines`: Maximum number of trailing lines to return.
- `boot`: Show messages from a specific system boot (Linux `journald`).

## 3. Security and Operational Guardrails

1. **Dual Opt-In Posture**: Locking the feature gate to `true` at GA does not silently expose host logs; cluster operators must still enable `enableSystemLogQuery` (alongside `enableSystemLogHandler`) in `KubeletConfiguration`.
2. **RBAC Enforcement**: Access flows through the API server's `nodes/proxy` subresource, centralizing authentication, authorization, and audit logging instead of handing out SSH/RDP credentials.
3. **Bounded Queries**: Callers should combine `sinceTime`/`untilTime` and `tailLines` to prevent unbounded log streaming from destabilizing kubelet memory or API server proxy connections.

## 4. Specification and Design Implications for `developing-today/code`

1. **Two-Layer Feature Enablement**: Sensitive diagnostic endpoints benefit from separating binary capability availability (feature gate) from explicit runtime opt-in configuration (`enableSystemLogQuery`).
2. **Structured Filter Contracts**: Remote log inspection APIs should standardize RFC 3339 time bounds (`sinceTime`/`untilTime`), line caps (`tailLines`), and regex filters (`pattern`) to keep diagnostic queries bounded and auditable.
