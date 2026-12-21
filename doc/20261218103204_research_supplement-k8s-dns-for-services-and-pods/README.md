# Research Supplement: Kubernetes -- DNS for Services and Pods

- Track / Cells: Track F (F454-F456)
- Batch: 21513-b343 (`offset-producer-seat`)
- Refs: #21513, #18437, #20785
- Primary Source: [DNS for Services and Pods | Kubernetes](https://kubernetes.io/docs/concepts/services-networking/dns-pod-service/)

## Service DNS Records

Kubernetes publishes DNS records for Services and Pods so workloads discover endpoints by stable names rather than IP addresses, and `kubelet` configures each Pod's `/etc/resolv.conf` accordingly:

- **Normal (ClusterIP) Services**: Assigned `A`/`AAAA` records of the form `<my-svc>.<my-namespace>.svc.<cluster-domain>`, resolving to the Service's ClusterIP.
- **Headless Services** (`clusterIP: None`): Assigned `A`/`AAAA` records under `<my-svc>.<my-namespace>.svc.<cluster-domain>` resolving directly to the set of backing Pod IPs.
- **SRV Records**: Created for named ports on normal and headless Services (`_<port-name>._<port-proto>.<my-svc>.<my-namespace>.svc.<cluster-domain>`).

## Pod DNS Policies (`spec.dnsPolicy`)

Kubernetes supports four per-Pod DNS policies:

1. **`Default`**: The Pod inherits name resolution configuration directly from the node it runs on (not the default policy despite its name).
2. **`ClusterFirst`** (default): Queries that do not match the configured cluster domain suffix are forwarded to an upstream nameserver by the cluster DNS server (with optional cluster-configured stub domains).
3. **`ClusterFirstWithHostNet`**: Required explicitly for Pods running with `hostNetwork: true` that still need cluster DNS resolution; otherwise `hostNetwork: true` with `ClusterFirst` falls back to `Default`. Not supported on Windows nodes.
4. **`None`**: Ignores Kubernetes environment DNS settings; all resolver settings MUST be supplied in `spec.dnsConfig`.

## Pod DNS Config (`spec.dnsConfig`, Stable since v1.14)

`spec.dnsConfig` works with any `dnsPolicy` (merging with policy-generated defaults and deduplicating entries) and is mandatory when `dnsPolicy: "None"`:

- **`nameservers`**: Up to 3 IP addresses (at least 1 required when `dnsPolicy: "None"`).
- **`searches`**: Up to 32 DNS search domains merged into the Pod's search list.
- **`options`**: Optional list of `{name, value}` resolver options (for example, overriding `ndots:5` to `ndots:2` or enabling `edns0` to reduce unnecessary search-domain lookups for external FQDNs).

## Producer Audit Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Static verification checks: strict ASCII, zero forbidden tokens, clean `git apply --check` against base `62e56de6369d992b701800d5f8236aa4639dd336`.
