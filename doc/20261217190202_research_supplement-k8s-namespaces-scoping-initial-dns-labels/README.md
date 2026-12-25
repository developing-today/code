# Kubernetes Namespaces: Resource Scoping, Initial Namespaces, and Service DNS

- **Batch**: `21513-b312` (`Track F`, cells `F412`-`F414`)
- **Primary Source**: https://kubernetes.io/docs/concepts/overview/working-with-objects/namespaces/
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Scoping Model and Structural Constraints

Kubernetes `Namespace` objects partition resources within a single cluster for multi-team, multi-project, or quota-isolated environments:

- **Name Uniqueness**: Resource names must be unique within a namespace, but identical names may exist across different namespaces.
- **No Nesting**: Namespaces cannot be nested inside one another, and every namespaced resource belongs to exactly one namespace.
- **Namespaced vs. Cluster-Wide Objects**: Namespace scoping applies to namespaced resources (such as `Pod`, `Deployment`, `Service`, and `ResourceQuota`), whereas cluster-wide objects (such as `Node`, `PersistentVolume`, and `StorageClass`) do not belong to any namespace.
- **When Not to Split**: Avoid creating separate namespaces merely to distinguish minor versions or variants of the same workload; use labels within a single namespace instead.

## 2. Initial System Namespaces

A fresh Kubernetes cluster initializes four built-in namespaces:

1. **`default`**: Default target namespace so workloads can be created immediately without declaring a custom namespace.
2. **`kube-system`**: Namespace for objects created and managed by the Kubernetes control plane and system add-ons.
3. **`kube-public`**: Conventionally readable by all clients (including unauthenticated requests) for cluster-wide public metadata; public visibility is a convention rather than a hard API enforcement.
4. **`kube-node-lease`**: Holds `Lease` objects associated with each `Node`, enabling Kubelet heartbeats for lightweight node failure detection.

Avoid creating custom namespaces prefixed with `kube-`, which is reserved for Kubernetes system namespaces.

## 3. DNS Resolution and RFC 1123 Naming

When a `Service` is created inside a namespace, cluster DNS publishes an entry of the form:

```text
<service-name>.<namespace-name>.svc.cluster.local
```

- **Local vs. Cross-Namespace Lookups**: A container referencing only `<service-name>` resolves to the service within its own namespace, allowing identical application configurations to run unchanged across `dev`, `staging`, and `prod` namespaces. Reaching a service in another namespace requires the qualified name (`<service-name>.<namespace-name>` or full FQDN).
- **Label Validation**: Because namespace names appear directly as DNS labels, every namespace name must be a valid **RFC 1123 DNS label**.

## 4. Operational Invariants for Spec-Gen Tooling

- Validate generated namespace names against RFC 1123 DNS label rules and reject the reserved `kube-` prefix for user workloads.
- Set explicit `--namespace` flags (or context defaults via `kubectl config set-context --current --namespace=...`) in automation scripts so commands never accidentally mutate `default`.
