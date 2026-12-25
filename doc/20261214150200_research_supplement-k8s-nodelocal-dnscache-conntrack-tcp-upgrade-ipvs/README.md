# Research Supplement: Kubernetes NodeLocal DNSCache -- `conntrack` Relief, TCP Upgrade & IPVS Rules

- **Batch**: `21513-b163` (`code-producer-seat`)
- **Track / Cells**: Track F (`F214`-`F216`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Using NodeLocal DNSCache in Kubernetes Clusters - Kubernetes Documentation](https://kubernetes.io/docs/tasks/administer-cluster/nodelocaldns/), analyzing how running a node-local DNS caching DaemonSet eliminates cross-node DNS hops, mitigates Linux `conntrack` races and table exhaustion, upgrades upstream lookups to TCP, and differs between `iptables` and `IPVS` `kube-proxy` modes.

## 2. Eliminating DNAT & UDP `conntrack` Races (`F214`)

- **Default `ClusterFirst` bottleneck**: Normally, Pods send DNS queries to the CoreDNS `ClusterIP` (`kube-dns`), which `kube-proxy` translates via `iptables` DNAT and connection tracking (`nf_conntrack`) to a potentially remote CoreDNS Pod.
- **Node-local bypass**: NodeLocal DNSCache runs a caching agent on every node as a `DaemonSet`. Pods query the local agent directly without hitting `iptables` DNAT or connection tracking, reducing `conntrack` races and preventing high-QPS UDP DNS entries from saturating the `conntrack` table.
- **Memory scaling independence**: Because `node-local-dns` Pods do not watch Kubernetes API objects (Services or EndpointSlices), their memory usage depends on DNS query patterns rather than cluster size.

## 3. Upstream TCP Upgrade & Tail-Latency Reduction (`F215`)

- **Transparent UDP-to-TCP upgrade**: Applications continue sending standard UDP DNS queries to the local agent with zero code changes, while the local agent upgrades cache-miss queries (for `cluster.local` and external domains) to **TCP** when talking to upstream CoreDNS.
- **Cleaner connection lifecycle**: TCP `conntrack` entries are removed on connection close rather than lingering until the default 30-second UDP timeout (`nf_conntrack_udp_timeout`), and TCP avoids dropped-UDP-packet tail latencies (which otherwise stall up to 30s across 3 retries with 10s timeouts). Node-local negative caching also reduces query load on CoreDNS.

## 4. `kube-proxy` `iptables` vs. `IPVS` Listen-Address Rules (`F216`)

- **`iptables` mode**: `node-local-dns` Pods listen on **both** the CoreDNS `ClusterIP` (`__PILLAR__DNS__SERVER__`) and the chosen `<node-local-address>` (`__PILLAR__LOCAL__DNS__`), allowing Pods to benefit without changing `/etc/resolv.conf`.
- **`IPVS` mode**: `node-local-dns` Pods MUST listen **only** on `<node-local-address>` (stripping `,__PILLAR__DNS__SERVER__`), because the interface used for IPVS load balancing already binds the CoreDNS `ClusterIP`.
- **IPv6 bracket requirement**: On IPv6 clusters, `IP:Port` entries in the CoreDNS config (such as `health [__PILLAR__LOCAL__DNS__]:8080`) must enclose the address in square brackets.

## 5. Actionable Engineering & Cluster Ops Takeaways

1. **Deploy NodeLocal DNSCache on high-DNS-QPS clusters**: It is the primary Kubernetes-native mitigation for 5s/10s/30s UDP `conntrack` DNS timeout spikes.
2. **Match the manifest substitution to your `kube-proxy` mode**: Never bind the CoreDNS `ClusterIP` inside `node-local-dns` on IPVS clusters.
3. **Monitor per-node DNS metrics**: Use the node-local agent's metrics endpoint to isolate noisy-neighbor Pods driving excessive DNS QPS or NXDOMAIN storms.

## 6. References

- [Using NodeLocal DNSCache in Kubernetes Clusters - Kubernetes Documentation](https://kubernetes.io/docs/tasks/administer-cluster/nodelocaldns/)
