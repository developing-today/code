# Research Supplement: Kubernetes KEP-1860 - `spec.loadBalancerClass`

- **Batch / Track**: `21513-b517` / Track F (`F685-F687`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: Kubernetes Enhancements SIG-Network KEP-1860, "Make LoadBalancerClass a field on Service", https://github.com/kubernetes/enhancements/tree/master/keps/sig-network/1860-load-balancer-class

## 1. Motivation and Graduation Timeline

Before KEP-1860, running multiple LoadBalancer controllers in a single Kubernetes cluster (for example, a cloud-provider CCM alongside MetalLB, Cilium, or the AWS Load Balancer Controller) required provider-specific annotations such as `service.beta.kubernetes.io/load-balancer-class` to prevent controllers from fighting over the same `Service`. KEP-1860 promoted this selector to a first-class API field `spec.loadBalancerClass` (Alpha in v1.21, Beta in v1.22, GA in v1.24).

## 2. API Semantics and Validation Rules

- **Field Scope**: `spec.loadBalancerClass` is an optional string field on `v1.Service` and is valid only when `spec.type` is `LoadBalancer`.
- **Naming Convention**: Must follow qualified-name format (`<domain>/<name>`, e.g., `service.k8s.aws/nlb` or `io.cilium/l2-announcer`). Values prefixed with `kubernetes.io/` are reserved for core Kubernetes implementations.
- **Immutability**: Once `spec.loadBalancerClass` is set to a non-empty value, it is immutable for the lifetime of the `Service` -- it cannot be modified or cleared. Switching a `Service` to a different LoadBalancer controller requires deleting and recreating the `Service`.

## 3. Controller Reconciliation Contract

- **Default Cloud Controller Manager (CCM)**: MUST ignore any `Service` whose `spec.loadBalancerClass` is set to a value it does not own. When `spec.loadBalancerClass` is `nil`/unset, the cluster's default LoadBalancer controller handles it.
- **Custom LoadBalancer Controllers**: MUST filter watched `Service` objects by `spec.loadBalancerClass` matching their configured class string, avoiding unintended provisioning, status overwrites, or finalizer contention.
