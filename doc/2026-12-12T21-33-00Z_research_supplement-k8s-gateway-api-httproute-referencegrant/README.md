# Track F Supplement (F103-F105): Kubernetes Gateway API Role-Oriented Model, HTTPRoute & ReferenceGrant

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Containers, Orchestration & Cloud Infrastructure) -- `F103`, `F104`, `F105`
- **Created**: 2026-12-12T21:33:00Z

## 1. Scope & Motivation

Kubernetes `Ingress` collapsed infrastructure provisioning, TLS listener
configuration, and application-level HTTP routing into a single resource,
forcing teams to rely on vendor-specific annotations and coarse namespace RBAC.
The **Kubernetes Gateway API** (`gateway.networking.k8s.io/v1`) splits L4/L7
routing into composable, role-oriented CRDs that cleanly separate
infrastructure providers, cluster operators, and application developers across
both north-south ingress and east-west service mesh (GAMMA).

## 2. Three-Tier Role-Oriented Resource Model (`F103`)

| Resource                                                | Owner Persona           | Responsibility                                                                                                                                        |
| ------------------------------------------------------- | ----------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`GatewayClass`**                                      | Infrastructure Provider | Cluster-scoped template naming a `controllerName` (domain-prefixed) and reporting conformance via `status.supportedFeatures`                          |
| **`Gateway`**                                           | Cluster Operator        | Instantiates listeners (ports, protocols, downstream TLS) and controls which namespaces/route kinds may attach via `allowedRoutes`                    |
| **Routes (`HTTPRoute`, `GRPCRoute`, `TLSRoute`, etc.)** | Application Developer   | Attaches to a `Gateway` (or `ListenerSet`) via `parentRefs` and defines hostnames, path/header/method matches, filters, and backend `Service` targets |

- **Blast-Radius Isolation**: Changes to a `GatewayClass` or its parameters are
  not retroactively propagated to existing `Gateway` instances by default,
  limiting unintended cluster-wide outages.

## 3. Cross-Namespace Security, Hostnames & Status Conditions (`F104`)

- **Two-Way Handshake & `ReferenceGrant`**: Route attachment requires mutual
  consent (`Route.spec.parentRefs` + `Gateway.spec.listeners[].allowedRoutes`).
  Any cross-namespace reference (such as an `HTTPRoute` forwarding to a
  `Service` in another namespace, or a `Gateway` referencing a TLS object in
  another namespace) is **denied by default** unless an explicit
  `ReferenceGrant` exists in the _target_ namespace. `ReferenceGrant` is a
  mandatory **Core** feature across Gateway profiles.
- **Hostname Intersection & Precedence**: Controllers intersect `Gateway`
  listener hostnames with `Route.spec.hostnames` (ignoring pairs with an empty
  intersection). When multiple routes yield identical intersections, precedence
  follows the specificity of the original configured `spec.hostnames`, then
  oldest creation timestamp, then alphabetical name.
- **Standardized Status Conditions**: Routes must report `Accepted` and
  `ResolvedRefs` once observed, and Gateways report `Programmed` when
  configuration has been parsed and dispatched to the data plane.

## 4. Downstream vs Upstream TLS (`F105`)

- Gateway API manages downstream (client-to-Gateway) and upstream
  (Gateway-to-backend) TLS independently: listener `tls.mode` controls
  `Terminate` vs `Passthrough` (with `TLSRoute` GA in Standard Channel since
  v1.5.0), while `BackendTLSPolicy` configures upstream re-encryption to
  backend services uniformly across route types.

## 5. Primary References

- Kubernetes Gateway API -- Introduction & Resource Model:
  https://gateway-api.sigs.k8s.io/
- Kubernetes Gateway API -- Security Model, RBAC & `ReferenceGrant`:
  https://gateway-api.sigs.k8s.io/docs/concepts/security/
- Kubernetes Gateway API -- Implementer's Guide (`GatewayClass`, `HTTPRoute`, `ReferenceGrant`):
  https://gateway-api.sigs.k8s.io/guides/implementers-guide/
  | Resource | Owner Persona | Responsibility |
  | --- | --- | --- |
  | **`GatewayClass`** | Infrastructure Provider | Cluster-scoped template naming a `controllerName` (domain-prefixed) and reporting conformance via `status.supportedFeatures` |
  | **`Gateway`** | Cluster Operator | Instantiates listeners (ports, protocols, downstream TLS) and controls which namespaces/route kinds may attach via `allowedRoutes` |
  | **Routes (`HTTPRoute`, `GRPCRoute`, `TLSRoute`, etc.)** | Application Developer | Attaches to a `Gateway` (or `ListenerSet`) via `parentRefs` and defines hostnames, path/header/method matches, filters, and backend `Service` targets |
  `ReferenceGrant` exists in the _target_ namespace. `ReferenceGrant` is a
