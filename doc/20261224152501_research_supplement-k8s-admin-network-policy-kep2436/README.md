# Research Supplement: Kubernetes KEP-2436 -- AdminNetworkPolicy API

- **Batch / Cells**: `21513-b637` (Track F: `F841-F843`)
- **Primary Sources**:
  - Kubernetes SIG Network, _Network Policy API Reference (`policy.networking.k8s.io/v1alpha1`)_ -- https://network-policy-api.sigs.k8s.io/reference/spec/
  - Kubernetes SIG Network, _Getting started with the AdminNetworkPolicy API_ -- https://network-policy-api.sigs.k8s.io/blog/2024/01/30/getting-started-with-the-adminnetworkpolicy-api/
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Multi-Tenant Gap

Standard Kubernetes `NetworkPolicy` objects are namespace-scoped and additive-only (implicit deny once selected, with only `Allow` rules). Cluster administrators cannot enforce non-overridable cluster-wide guardrails (such as blocking cross-tenant traffic or guaranteeing monitoring access) or define cluster-wide default baselines when tenants have not created policies.

KEP-2436 introduces two cluster-scoped resources under `policy.networking.k8s.io`:

- **`AdminNetworkPolicy` (ANP)**: High-precedence administrative rules evaluated _before_ namespace-scoped `NetworkPolicy`.
- **`BaselineAdminNetworkPolicy` (BANP)**: Low-precedence fallback rules evaluated _after_ namespace-scoped `NetworkPolicy` when no higher-tier policy isolates or decides the traffic.

## 2. Evaluation Hierarchy and Precedence

Packet evaluation follows a strict three-tier hierarchy:

1. **Tier 1 -- `AdminNetworkPolicy` (ANP)**:
   - Ordered by `spec.priority` (smaller integer = higher precedence; avoid duplicate priorities across ANP objects).
   - Within a single ANP, `ingress` rules are evaluated in written order (top-to-bottom), and `egress` rules are evaluated in written order independently.
   - Supported actions:
     - `Allow`: Permits matching traffic immediately; cannot be overridden by lower-priority ANPs, `NetworkPolicy`, or BANP.
     - `Deny`: Drops matching traffic immediately; cannot be overridden by tenants.
     - `Pass`: Skips all remaining lower-priority ANPs and delegates the verdict to namespace-scoped `NetworkPolicy` (and BANP if unselected).
2. **Tier 2 -- Namespace-Scoped `NetworkPolicy`**:
   - Preserves standard implicit isolation: if a pod is selected by a `NetworkPolicy` in a given direction (ingress or egress), unmatched traffic is dropped and does **not** fall through to BANP.
3. **Tier 3 -- `BaselineAdminNetworkPolicy` (BANP)**:
   - Applies only when neither ANP nor `NetworkPolicy` determined the packet's fate.
   - Supported actions: `Allow` and `Deny`.
   - If no BANP rule matches, Kubernetes default allow-all pod networking applies.

## 3. Selectors, Ports, and Experimental Extensions

- **`spec.subject`**: Selects target pods via cluster-wide namespace selectors or combined namespace + pod selectors.
- **Peers (`from` / `to`)**: Match namespaces, pods within namespaces, or CIDRs; a rule matches only when subject, peer, and optional port/protocol criteria all match.
- **`AdminNetworkPolicyPort`**: Selects a single port or an inclusive `PortRange` (`start`..`end`).
- **`DomainNames` (experimental)**: Egress peer matcher supporting up to 25 domain names per rule, restricted to `Allow` rules (paired with a lower-priority egress `Deny` to build an explicit allowlist).

## 4. Implementation and Audit Checklist

- **Priority hygiene**: Enforce unique numeric `spec.priority` values across ANP manifests in admission or CI policy checks.
- **Explicit `Pass` delegation**: Use `Pass` rather than omitting rules when a higher-priority ANP should hand off a subset of namespaces to tenant-managed `NetworkPolicy`.
- **CNI conformance**: Verify the active CNI plugin (e.g., OVN-Kubernetes, Cilium, Calico) implements tiered ACLs for `policy.networking.k8s.io/v1alpha1` before relying on ANP/BANP enforcement.
