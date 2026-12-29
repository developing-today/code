# Track F Supplement (F79-F81): Kubernetes NetworkPolicy -- Default-Deny, Additive Union & DNS Egress

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Linux, Containers, Kubernetes & Runtime Infrastructure) -- `F79`, `F80`, `F81`
- **Created**: 2026-12-12T12:51:00Z

## 1. Scope & Motivation

By default in Kubernetes, every Pod in a namespace accepts all ingress and can
initiate all egress traffic. `networking.k8s.io/v1` `NetworkPolicy` resources
control L3/L4 (IP and port) flows using an **additive allowlist** model: once
any policy selects a Pod for `Ingress` or `Egress`, all other traffic in that
direction is denied unless explicitly permitted by at least one policy.

## 2. Default-Deny Patterns & Selector Semantics (`F79`)

| Pattern / Construct          | YAML Structure                                                                                             | Enforcement Behavior                                                                                                                       |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| **Default Deny All Ingress** | `podSelector: {}` + `policyTypes: [Ingress]` (no `ingress:` rules)                                         | Isolates every Pod in the namespace for ingress; leaves egress unaffected                                                                  |
| **Default Deny All Egress**  | `podSelector: {}` + `policyTypes: [Egress]` (no `egress:` rules)                                           | Isolates every Pod in the namespace for egress -- **including DNS** unless explicitly allowed                                              |
| **Default Deny All (Both)**  | `podSelector: {}` + `policyTypes: [Ingress, Egress]`                                                       | Baseline zero-trust posture per namespace; requires additive allow policies for app flows and DNS                                          |
| **Namespace Targeting**      | `namespaceSelector: { matchLabels: { kubernetes.io/metadata.name: <ns> } }`                                | Uses the immutable control-plane namespace label since NetworkPolicy has no raw namespace-name field                                       |
| **AND vs. OR Selectors**     | Single list item (`- namespaceSelector: ...` + `podSelector: ...`) = **AND**; two `- ` list items = **OR** | A misplaced YAML dash widens an intended pod-in-namespace rule to allow all pods in that namespace OR matching pods in the local namespace |

Protocol & enforcement boundaries:

- **CNI Enforcement Prerequisite**: Applying a `NetworkPolicy` to the API server
  has zero effect unless the cluster CNI plugin (e.g., Cilium, Calico) supports
  NetworkPolicy enforcement.
- **L4 Protocol Scope**: Deny-all policies are guaranteed for TCP, UDP, and
  SCTP (with SCTP-capable CNI); ARP/ICMP behavior is undefined, and Pods cannot
  use NetworkPolicy to block `localhost` loopback or traffic from their own
  resident node.

Primary references:

- Kubernetes Official Docs -- Network Policies (`default-deny-ingress`, `default-deny-egress`, `default-deny-all`, DNS caution, `kubernetes.io/metadata.name`): https://kubernetes.io/docs/concepts/services-networking/network-policies/

## 3. Common Deployment Pitfalls (`F80`)

- **Breaking Service Discovery With Default-Deny Egress**: Applying
  `default-deny-egress` without a companion DNS allow policy immediately blocks
  UDP/TCP port 53 to `kube-dns`/CoreDNS in `kube-system`, causing widespread
  name-resolution timeouts.
- **YAML Dash Typo Turning AND Into OR**: Writing `- namespaceSelector:` and
  `- podSelector:` as two separate list elements under `from:`/`to:` creates a
  logical OR instead of restricting to specific pods inside a specific
  namespace.
- **Assuming Explicit Deny Rules Exist**: Standard Kubernetes `NetworkPolicy`
  is strictly additive allow-only; an `allow-all` policy overrides narrower
  policies on the same selected Pods.

## 4. Namespace Isolation Guidelines for ID (`F81`)

1. **Apply `default-deny-all` + Explicit DNS Egress to Every Workload Namespace**:
   Pair `default-deny-all` with a scoped egress policy allowing UDP/TCP 53 to
   `kube-system` DNS pods (matching `kubernetes.io/metadata.name: kube-system`).
2. **Lint `namespaceSelector` + `podSelector` Combinations in CI**: Add static
   YAML policy checks to catch accidental list-item splits (`- podSelector:`)
   that turn AND filters into OR filters.
3. **Verify Active CNI Enforcement in Cluster Smoke Tests**: Run a dedicated
   blocked-port connectivity probe during cluster bootstrap so a misconfigured
   CNI never leaves policies silently unenforced.
   | Pattern / Construct | YAML Structure | Enforcement Behavior |
   | --- | --- | --- |
   | **Default Deny All Ingress** | `podSelector: {}` + `policyTypes: [Ingress]` (no `ingress:` rules) | Isolates every Pod in the namespace for ingress; leaves egress unaffected |
   | **Default Deny All Egress** | `podSelector: {}` + `policyTypes: [Egress]` (no `egress:` rules) | Isolates every Pod in the namespace for egress -- **including DNS** unless explicitly allowed |
   | **Default Deny All (Both)** | `podSelector: {}` + `policyTypes: [Ingress, Egress]` | Baseline zero-trust posture per namespace; requires additive allow policies for app flows and DNS |
   | **Namespace Targeting** | `namespaceSelector: { matchLabels: { kubernetes.io/metadata.name: <ns> } }` | Uses the immutable control-plane namespace label since NetworkPolicy has no raw namespace-name field |
   | **AND vs. OR Selectors** | Single list item (`- namespaceSelector: ...` + `podSelector: ...`) = **AND**; two `- ` list items = **OR** | A misplaced YAML dash widens an intended pod-in-namespace rule to allow all pods in that namespace OR matching pods in the local namespace |
