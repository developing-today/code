# Research Supplement: Kubernetes `kube-proxy` `nftables` Mode -- Scaling, NodePort Defaults & Conntrack

- **Batch**: `21513-b157` (`code-producer-seat`)
- **Track / Cells**: Track F (`F205`-`F207`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Kubernetes documentation for [Virtual IPs and Service Proxies](https://kubernetes.io/docs/reference/networking/virtual-ips/), [`kube-proxy` CLI Reference](https://kubernetes.io/docs/reference/command-line-tools-reference/kube-proxy/), and [`kube-proxy` Configuration (`v1alpha1`)](https://kubernetes.io/docs/reference/config-api/kube-proxy-config.v1alpha1/), focusing on the Linux `nftables` proxy mode, behavioral differences from `iptables`/`ipvs`, and migration checks.

## 2. Kernel Prerequisites and Performance Profile (`F205`)

- **Linux-only, kernel >= 5.13**: `nftables` proxy mode uses the kernel netfilter `nftables` API directly (requiring Linux 5.13 or later; if kernel or userspace support is missing, `kube-proxy` exits with an error).
- **Endpoint churn & packet-path efficiency**: Compared to `iptables` mode, `nftables` processes Service endpoint updates faster and evaluates packet forwarding more efficiently in-kernel (most visible at scale in clusters with tens of thousands of Services).
- **Context on `ipvs` deprecation**: `ipvs` mode is deprecated (disabled by default in v1.40 behind `KubeProxyIPVS`, scheduled for removal in v1.43), making `nftables` the forward path for high-scale Linux `kube-proxy` deployments.

## 3. NodePort Binding Defaults and Localhost Restrictions (`F206`)

Migrating from `iptables` to `nftables` introduces two explicit NodePort behavioral changes:

- **`nodePortAddresses` default**: When unset, `nodePortAddresses` defaults to `'primary'` (only the Node object's primary IPv4/IPv6 addresses) in `nftables` mode, whereas `iptables` and `ipvs` default to `'all'`. Workloads reaching NodePorts via secondary node NICs or extra IPs will fail unless `nodePortAddresses` is configured explicitly.
- **Localhost NodePorts disabled**: Legacy IPv4 `127.0.0.1:<nodePort>` access (`--iptables-localhost-nodeports`) applies only to `iptables` mode; in `nftables` mode, loopback NodePorts are disabled by default (and only available for TCP if explicitly opted in via the `KubeProxyNFTablesLocalhostNodePorts` feature gate and `'localhost'` in `nodePortAddresses`).

## 4. Conntrack `INVALID` Drops and `KubeProxyNFTablesConfiguration` (`F207`)

- **No default conntrack `INVALID` workaround**: Unlike `iptables` mode, `nftables` mode does not install a workaround for out-of-window TCP packets marked `INVALID` by conntrack. Operators migrating should monitor `iptables_ct_state_invalid_dropped_packets_total` before cutover and set `--conntrack-tcp-be-liberal` (`conntrack.tcpBeLiberal: true`) if their cluster depends on liberal TCP window tracking.
- **Configuration knobs**: `KubeProxyNFTablesConfiguration` exposes `masqueradeBit` (`[0, 31]`), `masqueradeAll`, and `syncPeriod`, while node readiness is exposed at `${NODE_IP}:10256/healthz` (returning `503` if syncing stalls past `2 * syncPeriod` or the Node has a deletion timestamp).

## 5. Actionable Engineering & Lint Takeaways

1. **Audit NodePort consumers for `127.0.0.1` and secondary-NIC access before switching to `nftables`**: Set `nodePortAddresses` explicitly where secondary interfaces must accept NodePort traffic.
2. **Check `iptables_ct_state_invalid_dropped_packets_total` prior to migration**: Enable `conntrack.tcpBeLiberal: true` if asymmetric paths or middleboxes trigger `INVALID` TCP drops.
3. **Prefer `nftables` over `ipvs` on Linux 5.13+ clusters**: Avoid new `ipvs` dependencies given its deprecation timeline.

## 6. References

- [Kubernetes Docs: Virtual IPs and Service Proxies](https://kubernetes.io/docs/reference/networking/virtual-ips/)
- [Kubernetes Docs: `kube-proxy` CLI Reference](https://kubernetes.io/docs/reference/command-line-tools-reference/kube-proxy/)
- [Kubernetes Docs: `kube-proxy` Configuration (`v1alpha1`)](https://kubernetes.io/docs/reference/config-api/kube-proxy-config.v1alpha1/)
