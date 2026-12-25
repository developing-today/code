# Research Supplement: Kubernetes KEP-4633 -- Fine-Grained Anonymous Authentication (`AuthenticationConfiguration`)

- **Batch**: `21513-b474` (`code-producer-seat`, Track F, cells `F628-F630`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Kubernetes Documentation, _Authenticating (`AuthenticationConfiguration`)_ (`https://kubernetes.io/docs/reference/access-authn-authz/authentication/`)
  - Kubernetes v1.34 Release Blog, _Kubernetes v1.34: Of Wind & Will_ (`https://kubernetes.io/blog/2025/08/27/kubernetes-v1-34-release/`)

## 1. Motivation and Lifecycle

Historically, Kubernetes `kube-apiserver` exposed a coarse global boolean flag (`--anonymous-auth=true|false`) for anonymous requests. Clusters that needed unauthenticated health probes (`/livez`, `/readyz`, `/healthz`) had to enable anonymous authentication cluster-wide and rely exclusively on RBAC to prevent unintended exposure of other API endpoints.

**KEP-4633** (SIG Auth, graduated to **GA / stable in Kubernetes v1.34**) adds fine-grained anonymous authentication controls directly to the structured `AuthenticationConfiguration` resource (`apiserver.config.k8s.io/v1`), allowing cluster administrators to enable anonymous authentication **only for explicitly listed endpoint paths**.

## 2. Configuration Schema (`anonymous` Block)

Within `AuthenticationConfiguration`, the `anonymous` stanza defines whether anonymous authentication is active and which request paths are permitted:

```yaml
apiVersion: apiserver.config.k8s.io/v1
kind: AuthenticationConfiguration
anonymous:
  enabled: true
  conditions:
    - path: /livez
    - path: /readyz
    - path: /healthz
```

Key behavioral rules:

1. **Path-scoped enablement**: When `anonymous.enabled: true` is paired with a non-empty `conditions` list, only incoming requests matching one of the configured `path` entries are eligible for anonymous authentication (`system:anonymous` / `system:unauthenticated`).
2. **Default-deny for unlisted paths**: Requests to any API endpoint not matched by `conditions` are rejected at the authentication layer with `401 Unauthorized` before authorization/RBAC is even evaluated, eliminating blast radius from overly permissive `system:unauthenticated` ClusterRoleBindings.
3. **Structured config precedence**: Configuring anonymous authentication via `AuthenticationConfiguration` replaces the legacy `--anonymous-auth` CLI flag so JWT authenticators and anonymous path restrictions live in a single auditable API config file.

## 3. Relevance to Cluster Security and Schema Verification

For Kubernetes security-policy and API-config validators (`developing-today/code`):

- Validate `apiserver.config.k8s.io/v1` `AuthenticationConfiguration` schemas with `anonymous.enabled` and `anonymous.conditions[].path`.
- Flag clusters with `anonymous.enabled: true` and an empty `conditions` list (or legacy `--anonymous-auth=true`) when only probe endpoints (`/livez`, `/readyz`, `/healthz`) require unauthenticated access.
