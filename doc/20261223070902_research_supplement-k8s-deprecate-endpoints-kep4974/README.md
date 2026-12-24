# Kubernetes KEP-4974: Deprecate `v1.Endpoints` and Associated Controllers

- **Batch**: `21513-b585` (`Track F`, cells `F775-F777`)
- **Primary Reference**:
  - SIG Network KEP-4974 (`4974-deprecate-endpoints`): `https://github.com/kubernetes/enhancements/blob/master/keps/sig-network/4974-deprecate-endpoints/README.md`

## Scope and Motivation

The legacy `v1.Endpoints` API stores all backend endpoints for a Kubernetes `Service` inside a single monolithic object, creating etcd storage pressure, API-server watch amplification, and scaling bottlenecks on large clusters. `discovery.k8s.io/v1` `EndpointSlice` replaced it as the scalable representation, yet clusters continued paying the CPU, memory, and etcd cost of running `endpoints-controller` and `endpointslice-mirroring-controller` for backward compatibility. KEP-4974 formally deprecates `v1.Endpoints` and establishes the supported path for clusters to run without the legacy Endpoints controllers.

## Core Goals and Phased Execution

1. **Formal API Deprecation and Warnings**: Mark `v1.Endpoints` deprecated in the Kubernetes API and emit HTTP `Warning:` headers on `Endpoints` create/update operations to alert clients and operators.
2. **Core Codebase and Documentation Migration**: Ensure all core Kubernetes components and official documentation use `EndpointSlice` rather than `Endpoints` (removing `kubectl get endpoints` and manual `Endpoints` creation examples outside explicit deprecation notes).
3. **Conformance and E2E Decoupling**:
   - Rewrite or feature-tag E2E tests so clusters can pass tests in a "no Endpoints controller" configuration.
   - Update Kubernetes conformance suites so `endpoints-controller` and `endpointslice-mirroring-controller` are no longer required for conformance.
   - Promote dual-stack and multi-EndpointSlice Service proxy tests (e.g., `EndpointSlice should support a Service with multiple ports specified in multiple EndpointSlices` and `...multiple endpoint IPs...`) to conformance to verify service proxies consume `EndpointSlice` directly.
4. **Supported Controller Disablement**: Explicitly document that disabling `endpoints-controller` and/or `endpointslice-mirroring-controller` via `kube-controller-manager`'s `--controllers` flag is a supported, conforming cluster configuration.
5. **Ownership Labeling for Future Cleanup**: Update the `Endpoints` controller to label generated objects with `endpoints.kubernetes.io/managed-by` so operators can later identify and safely garbage-collect stale `Endpoints` objects even long after disabling the controller (when they no longer map 1-to-1 with active `Service` objects).

## Upgrade, Downgrade, and Resource Impact

| Operational Aspect                   | Behavior Under KEP-4974                                                                                                                                            |
| ------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Automatic behavior change on upgrade | None -- `v1.Endpoints` is marked deprecated, but disabling controllers is an explicit administrator action.                                                        |
| Controller opt-out mechanism         | `kube-controller-manager --controllers=-endpoints,-endpointslice-mirroring` (per operator choice).                                                                 |
| Control-plane resource impact        | Disabling the controllers reduces `kube-controller-manager`, `kube-apiserver`, and `etcd` CPU usage and significantly reduces etcd database size.                  |
| Rollback / downgrade safety          | Re-enabling the controllers restores mirroring; `endpoints.kubernetes.io/managed-by` labels distinguish controller-managed objects from custom/manual `Endpoints`. |

## Operational Takeaways

Cluster operators and controller authors should audit watches and RBAC rules for `v1.Endpoints`, migrate service-discovery clients to `discovery.k8s.io/v1` `EndpointSlice`, and verify third-party CNI/ingress/service-mesh components before disabling `endpoints-controller` in production.
