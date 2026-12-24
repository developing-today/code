# Research Supplement: Kubernetes KEP-4193 Bound ServiceAccount Token Improvements (Node Binding)

- **Track / Cells**: Track F (`F544-F546`)
- **Batch**: `21513-b411` (`offset-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [Kubernetes Documentation: Managing Service Accounts (Bound ServiceAccount Tokens)](https://v1-33.docs.kubernetes.io/docs/reference/access-authn-authz/service-accounts-admin/)
  - [Kubernetes Enhancements v1.31 Milestone (KEP-4193 `ServiceAccountTokenNodeBinding` Beta)](https://github.com/kubernetes/enhancements/milestone/33?closed=1)

## Overview

KEP-4193 (Bound Service Account Token Improvements, including the `ServiceAccountTokenNodeBinding` feature promoted to Beta in Kubernetes v1.31 and GA for creating new node-bound tokens in v1.33+) extends Kubernetes bound ServiceAccount tokens issued through the `TokenRequest` API so tokens can be cryptographically tied to a `Node` object lifecycle and carry node identity claims.

## Supported Bound Object Types

ServiceAccount tokens issued via `TokenRequest` can be bound to API objects in `kube-apiserver`, automatically invalidating the token when the bound object is deleted:

- **Pod**: Used for projected volume mounts (`serviceAccountToken` source); expires when the Pod is deleted or when its configured lifespan elapses (default 1 hour, refreshed proactively by kubelet).
- **Secret**: Allows revoking a token by deleting the bound Secret object.
- **Node** (`KEP-4193`, GA in v1.33+): Auto-revokes the token when its bound Node is deleted and enables kubelet-issued bound tokens to carry node identity claims.

## Verification and Revocation Semantics

- **Inspection via `TokenReview`**: Callers can verify bound tokens and extract private claims using the `authentication.k8s.io/v1` `TokenReview` API.
- **Lifecycle-Driven Revocation**: Because `TokenRequest` tokens have no separate revocation list, binding a token to a `Pod`, `Secret`, or `Node` makes object deletion the authoritative invalidation boundary alongside short token lifetimes.

## Specification and Security Takeaways

1. **Short-Lived, Audience-Scoped Credentials**: Replacing non-expiring Secret-based tokens with `TokenRequest` projected volumes limits blast radius on credential exfiltration.
2. **Node-Scoped Identity Binding**: Binding tokens to `Node` objects closes lifecycle gaps for node-level workloads and attestation flows when nodes are terminated or replaced.
