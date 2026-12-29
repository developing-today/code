# Research Supplement: Kubernetes KEP-2595 -- Expanded DNS Configuration

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track F (`F703-F705`)
- **Primary Standard**: Kubernetes Enhancement Proposal KEP-2595 (_Expanded DNS Configuration_), Feature Gate `ExpandedDNSConfig` (Alpha v1.22, Beta v1.26, GA v1.28)
- **Related Standards**: `PodSpec.dnsConfig`, POSIX/glibc `resolv.conf` (`MAXDNSRCH`, `MAXRESOLVSORT`)
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and Motivation

Historically, Kubernetes enforced legacy `glibc < 2.26` limits on `PodSpec.dnsConfig.searches`: a maximum of **6 search domains** and **256 total characters** in `/etc/resolv.conf`. In multi-cluster service meshes and enterprise hybrid clouds (where Kubernetes already consumes 3 search entries for `<ns>.svc.cluster.local`, `svc.cluster.local`, and `cluster.local`), leaving only 3 remaining slots forced operators into fragile workarounds. Because `glibc >= 2.26` (2017) removed both the 6-domain and 256-character caps, KEP-2595 expanded Kubernetes DNS validation limits to **32 search domains** and **2048 characters**.

## 2. Before vs. After Validation Limits

| Constraint (`PodSpec.dnsConfig`)     | Legacy Limit (Pre-KEP-2595)     | Expanded Limit (KEP-2595 GA v1.28+) |
| :----------------------------------- | :------------------------------ | :---------------------------------- |
| Max DNS search paths (`searches`)    | `6`                             | **`32`**                            |
| Max DNS search list total characters | `256`                           | **`2048`**                          |
| Max DNS nameservers (`nameservers`)  | `3`                             | `3` (unchanged)                     |
| Max length of a single search domain | `63` per label / `253` per FQDN | `253` per FQDN (unchanged)          |

## 3. Kubelet Merge and Runtime Compatibility Behavior

1. **API Validation vs. Kubelet Merging**:
   - The kube-apiserver validates `Pod.spec.dnsConfig.searches` against the expanded 32-path / 2048-char limits.
   - At pod sandbox creation, kubelet merges cluster/host search paths (depending on `dnsPolicy`: `ClusterFirst`, `Default`, `None`) with `spec.dnsConfig.searches`, deduplicating entries while preserving order, and truncates/omits excess entries if the merged result exceeds 32 paths or 2048 characters (emitting a kubelet warning event).
2. **Legacy Container Image Caveat (`glibc < 2.26` / `musl`)**:
   - Containers running **ancient `glibc < 2.26`** silently ignore search domains beyond the 6th entry or 256th character in `/etc/resolv.conf`.
   - Containers running **`musl` libc** (Alpine Linux) historically had a 256-byte line/search buffer in older releases (`musl < 1.2.x` had different `resolv.conf` parsing limits). Workloads relying on > 6 search paths should verify their base image's `libc` resolver behavior.
3. **DNS Amplification / Lookup Latency Warning**:
   - With `ndots: 5` (Kubernetes default) and up to 32 search paths, an unqualified or non-FQDN external hostname (e.g., `api.example.com`) can trigger **up to 32+ sequential A/AAAA DNS queries** before resolving the absolute name unless trailing dots (`api.example.com.`) or lower `ndots` are configured.

## 4. Implementation & Audit Checklist for Spec-Gen

- Update Pod DNS validation schemas to allow up to `32` search domains and `2048` total characters (instead of hardcoding legacy `6` / `256`).
- Preserve the `3`-nameserver ceiling on `PodSpec.dnsConfig.nameservers`.
- Warn operators when combining large `dnsConfig.searches` lists (> 6 entries) with default `ndots: 5` due to multiplicative CoreDNS query amplification.
- Verify deduplication order when kubelet merges `ClusterFirst` search domains with user-supplied `dnsConfig.searches`.
