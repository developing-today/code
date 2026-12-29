# Research Supplement: Kubernetes KEP-3836 -- Kube-proxy Improved Ingress Connectivity Reliability

- **Batch**: `21513-b395` (Track F, cells `F523-F525`)
- **Primary Sources**:
  - Kubernetes Enhancements Issue #3836: <https://github.com/kubernetes/enhancements/issues/3836>
  - SIG Network KEP-3836 specification: <https://github.com/kubernetes/enhancements/tree/master/keps/sig-network/3836-kube-proxy-improved-ingress-connectivity-reliability>

## 1. Release Progression

Owned by SIG Network, KEP-3836 (_Kube-proxy improved ingress connectivity reliability_) progressed through Kubernetes release milestones:

- **Alpha**: Kubernetes v1.27
- **Beta**: Kubernetes v1.29
- **Stable / GA**: Kubernetes v1.31 (tracked under `kubernetes#125082`)

## 2. Graceful Node-Drain Signaling for `externalTrafficPolicy: Cluster`

External load balancers fronting `type: LoadBalancer` Services configured with `externalTrafficPolicy: Cluster` (`eTP:Cluster`) probe `kube-proxy`'s `/healthz` endpoint to determine whether a node can accept ingress traffic. Previously, a node being scaled down or terminated could continue passing `/healthz` until `kube-proxy` itself was killed, causing dropped connections during termination.

- **Taint-Driven Health Failure**: Under KEP-3836, `kube-proxy` watches for the `ToBeDeletedByClusterAutoscaler` node taint.
- **Connection Draining**: Once the taint is observed on the local node, `kube-proxy` intentionally fails its `/healthz` check while continuing to forward existing traffic, signaling external load balancers to remove the node from backend pools and drain connections gracefully before node shutdown.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the Kubernetes KEP URLs resolve.
