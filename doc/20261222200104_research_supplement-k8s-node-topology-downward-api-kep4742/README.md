# Kubernetes KEP-4742: Expose Node Topology Labels via Downward API (`PodTopologyLabelsAdmission`)

- **Batch**: `21513-b550` (`offset-producer-seat`, Track F: `F730-F732`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## Scope and Primary Sources

This supplement documents the `PodTopologyLabelsAdmission` admission plugin introduced by Kubernetes SIG-Node KEP-4742, its release progression, and the bind-time race condition affecting early-bound DaemonSet pods, grounded in:

1. Kubernetes Enhancements Issue #4742 (_Expose Node Topology Labels via Downward API_): `https://github.com/kubernetes/enhancements/issues/4742`.
2. Kubernetes SIG-Node KEP-4742 README: `https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/4742-node-topology-downward-api/README.md`.
3. Kubernetes Issue #143308 (_PodTopologyLabels (KEP-4742): pods bound before their Node gets topology labels never receive them_): `https://github.com/kubernetes/kubernetes/issues/143308`.

## Mechanism and Release Lifecycle

- **Feature gate**: `PodTopologyLabelsAdmission` (Alpha in Kubernetes v1.33 via `kubernetes#127092`; alpha label-prefix fix from `topology.k8s.io` to `topology.kubernetes.io` via `kubernetes#132462`; Beta and enabled by default in v1.35 via `kubernetes#135158`).
- **Admission-time copy**: The admission plugin registers for `Create` operations on `pods/binding` and on Pods created directly with `spec.nodeName`. At binding time, it reads the target `Node` from the API server's node informer cache and copies standard `topology.kubernetes.io/*` labels onto the Pod so workloads can read them via the Downward API without querying the API server for Node objects.

## Operational Caveat: Bind-Time Race Condition (`kubernetes#143308`)

- Because label copying occurs **once at binding time** and no controller backfills missing labels afterward, any Pod bound before its Node receives topology labels from the cloud-controller-manager or node provisioner (such as Karpenter) silently receives no topology labels.
- **Affected workloads**: DaemonSet pods that tolerate all taints (`operator: Exists`) -- such as `kube-proxy`, `node-local-dns`, `node-exporter`, CSI node plugins, and security agents -- are frequently bound within 1-2 seconds of Node creation, before `topology.kubernetes.io/zone` is populated.
- **Downward API lifetime impact**: Because Downward API environment variables are resolved at container startup, a Pod that misses the bind-time copy exposes empty topology values for its entire container lifetime (even if a workaround controller later patches the Pod's labels, env vars do not update until restart).
