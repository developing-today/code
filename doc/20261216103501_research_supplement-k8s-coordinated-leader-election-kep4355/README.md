# Research Supplement: Kubernetes Coordinated Leader Election (LeaseCandidate, KEP-4355)

- **Batch**: `21513-b247` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F325`-`F327`)
- **Refs**: `#21513`, `#18437`, `#20785`

## Overview

Traditional Kubernetes control-plane leader election uses optimistic concurrency on `coordination.k8s.io/v1` `Lease` objects: whichever replica wins the race to update `holderIdentity` after expiry becomes leader. During mixed-version cluster upgrades or node-by-node rollbacks, a race-based election can pick a newer-version `kube-controller-manager` or `kube-scheduler` instance than desired, violating version-skew assumptions.

KEP-4355 (Coordinated Leader Election, Beta since Kubernetes v1.33, disabled by default behind `--feature-gates=CoordinatedLeaderElection=true` and `--runtime-config=coordination.k8s.io/v1beta1=true`) decouples candidacy from leadership assignment via the `LeaseCandidate` API (`coordination.k8s.io/v1beta1`).

## Core API & Protocol Mechanics

1. **Candidacy Declaration (`LeaseCandidate`)**:
   - Compatible control-plane components (`kube-controller-manager`, `kube-scheduler`) create a `LeaseCandidate` resource referencing the target `spec.leaseName`.
   - Each `LeaseCandidate` advertises `binaryVersion` (semver without leading `v`), `emulationVersion`, `strategy`, `pingTime`, and `renewTime`.
   - Candidate leases renew infrequently (default 300s / 5 minutes) to avoid multiplying API server write load, unlike leader leases (typically 2s renewal / 15s duration).
2. **Active Ping-Renew Liveness Handshake**:
   - Before running an election, the Coordinated Election Controller updates `pingTime` on eligible `LeaseCandidate` objects.
   - Each live candidate watches its own `LeaseCandidate`; seeing `pingTime > renewTime`, it responds by updating `renewTime` to prove liveness. Stale `LeaseCandidate` objects are garbage-collected after hours without renewal.
3. **Deterministic Selection Strategy (`OldestEmulationVersion`)**:
   - The built-in `OldestEmulationVersion` strategy prefers the candidate with the lowest `emulationVersion`, breaking ties by lowest `binaryVersion` and then earliest creation timestamp.
   - If multiple candidates for the same `Lease` specify conflicting `strategy` values, the strategy from the candidate with the latest `binaryVersion` wins; unresolved conflicts halt coordinated operation on that `Lease`.
4. **Controlled Preemption (`preferredHolder`)**:
   - When a strictly better candidate becomes available than the active leader, the controller sets `spec.preferredHolder` on the leader `Lease` to signal end-of-term.
   - The active leader stops renewing and yields leadership cleanly at lease expiry so the preferred candidate can take over without violating version-skew rules.

## Engineering Takeaways

- **Predictable Upgrade Transitions**: Separating candidacy (`LeaseCandidate`) from active lock ownership (`Lease`) eliminates random leadership flips during rolling upgrades.
- **API Server Write Budgeting**: Event-driven `pingTime` -> `renewTime` handshakes keep steady-state candidate renewal traffic low while still verifying candidate liveness before handover.
- **Graceful Yield Contract**: Custom controllers adopting `client-go/tools/leaderelection/leasecandidate` must watch `spec.preferredHolder` and exit or drop leadership cleanly rather than renewing past end-of-term.

## Primary Sources

- [Kubernetes Docs -- Coordinated Leader Election](https://kubernetes.io/docs/concepts/cluster-administration/coordinated-leader-election/)
- [Kubernetes API Reference -- LeaseCandidate v1beta1](https://kubernetes.io/docs/reference/kubernetes-api/coordination/lease-candidate-v1beta1/)
- [KEP-4355: Coordinated Leader Election](https://www.kubernetes.dev/resources/keps/4355/)
