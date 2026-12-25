# Kubernetes `ServiceCIDR` and `IPAddress` (`networking.k8s.io/v1`)

- **Batch**: `21513-b224` (`offset-producer-seat`, Track F `F295`-`F297`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - Kubernetes API Reference, _ServiceCIDR v1_ (`https://kubernetes.io/docs/reference/kubernetes-api/networking/service-cidr-v1/`)
  - Kubernetes Tasks, _Extend Service IP Ranges_ (`https://kubernetes.io/docs/tasks/network/extend-service-ip-ranges/`)

## 1. Dynamic Service ClusterIP Expansion

Historically, Kubernetes Service ClusterIP pools were fixed statically by `kube-apiserver`'s `--service-cluster-ip-range` flag, making IP-range expansion disruptive. The GA `ServiceCIDR` and `IPAddress` APIs (`networking.k8s.io/v1`, backed by the locked `MultiCIDRServiceAllocator` feature gate in Kubernetes v1.33+) replace that static bitmap with first-class, dynamically extensible cluster-scoped resources.

- **Default `kubernetes` ServiceCIDR**: Bootstrapped automatically from `--service-cluster-ip-range` (for example, `10.96.0.0/28`). The `kubernetes.default` Service receives the first usable IP (`10.96.0.1`), tracked by a matching `IPAddress` object named `10.96.0.1` whose `parentRef` points to `services/default/kubernetes`.
- **Non-disruptive expansion**: Operators create additional `ServiceCIDR` objects specifying one IPv4 and/or one IPv6 CIDR in `spec.cidrs`. New `Service` objects immediately draw ClusterIPs from all ready `ServiceCIDR` pools without restarting `kube-apiserver`.

## 2. Lifecycle, Conditions, and Finalizer Protection

- **`status.conditions`**: Reports readiness (`Ready=True`) via `metav1.Condition` entries (strategic merge key `type`).
- **Orphan-prevention finalizer**: Every `ServiceCIDR` carries a control-plane finalizer so deleting a `ServiceCIDR` cannot orphan active Service ClusterIPs. When `kubectl delete servicecidr <name>` is issued:
  1. The `ServiceCIDR` enters terminating state (`Ready=False`) and stops allocating new ClusterIPs.
  2. The control plane retains the finalizer until **either** zero `IPAddress` objects remain inside that subnet **or** another active `ServiceCIDR` covers all remaining `IPAddress` objects.
  3. Once safe, the control plane strips the finalizer and deletion completes.

## 3. Governance with `ValidatingAdmissionPolicy`

Because adding arbitrary `ServiceCIDR` ranges can conflict with corporate VPC routing or pod/node CIDRs, Kubernetes recommends governing `ServiceCIDR` creation and updates with a `ValidatingAdmissionPolicy` + `ValidatingAdmissionPolicyBinding` (for example, restricting non-default `ServiceCIDR` creation to approved platform subnets or blocking unauthorized callers beyond RBAC).

## 4. Operational Checklist

- Monitor `IPAddress` utilization per `ServiceCIDR` before exhaustion (a `/28` provides only `2^(32-28) - 2 = 14` usable IPs, leaving 13 after `kubernetes.default`).
- Coordinate CNI / kube-proxy / firewall route tables before creating a new `ServiceCIDR` so newly allocated ClusterIPs are routable across nodes.
- Never force-remove the `ServiceCIDR` finalizer while active Services still hold `IPAddress` objects in that range.
  - Kubernetes API Reference, *ServiceCIDR v1* (`https://kubernetes.io/docs/reference/kubernetes-api/networking/service-cidr-v1/`)
  - Kubernetes Tasks, *Extend Service IP Ranges* (`https://kubernetes.io/docs/tasks/network/extend-service-ip-ranges/`)
