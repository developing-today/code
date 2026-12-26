# Cloudflare Tunnel & `cloudflared` (`2026.9.3`–`2026.12.2`, Dec 2026): ML-DSA-44 Post-Quantum Mode, URL-Normalization Access Hardening, Token-Rotation Replica Disconnect, and Talos Kubernetes / Homelab Ingress for `fleet` and `id`

- **Catalog lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Captured**: 2026-12-26
- **Upstream project**: [`cloudflare/cloudflared`](https://github.com/cloudflare/cloudflared/releases) & [Cloudflare One Tunnel](https://developers.cloudflare.com/cloudflare-one/changelog/tunnel/)
- **Tracked releases**: `2026.9.3` (Sep 2026), `2026.10.0`–`2026.10.7` (Oct 2026), `2026.11.0`–`2026.11.2` (Nov 2026), `2026.12.0`–`2026.12.2` (Dec 2026)
- **Relevance to `developing-today/code`**: Direct zero-inbound-port edge ingress, post-quantum origin transport, and ephemeral SSH/private-network AuthZ pattern for `fleet`, `launchpad`, and the Threadripper Talos Kubernetes homelab alongside [Cloudflare Workers VPC & Mesh](./cloudflare-containers-durable-object-api-sandboxes-10-and-workers-vpc-mesh-networks-for-fleet-and-homelab-2026.md) and [Talos Linux 1.15 P-384 / ML-DSA](./talos-linux-115-post-quantum-ca-p384-ml-dsa-and-cis-v2-2026-refresh.md)

## Executive Summary

Cloudflare Tunnel (`cloudflared`) eliminates public inbound firewall ports by establishing outbound QUIC (or HTTP/2 fallback) connections from Kubernetes pods or bare-metal hosts to the Cloudflare edge. Between September and December 2026, `cloudflared` (`2026.9.3`–`2026.12.2`) and the Cloudflare One control plane shipped five security and operational upgrades that materially change how `developing-today/code` should expose `fleet`, `launchpad`, and Talos homelab services:

1. **Opt-in ML-DSA-44 post-quantum certificate auth (`2026.12.2`, Dec 2026)**: `cloudflared 2026.12.2` adds opt-in **ML-DSA-44** certificate authentication with post-quantum mode and enforces **TLS 1.3** for edge connections ([Artifact Hub / upstream notes](https://artifacthub.io/packages/helm/helmforge/cloudflared); [GitHub Releases](https://github.com/cloudflare/cloudflared/releases)). Cloudflare's broader Project Quantum Leap roadmap opens a PQ certificate flag for Cloudflare Tunnel in January 2027 and plans general availability by default in February 2027, complementing ML-DSA Authenticated Origin Pulls (free on every plan since June 2026) ([Cloudflare PQ upgrade summary](https://noise.getoto.net/tag/cloudflare-tunnel/)).
2. **URL & semicolon-parameter normalization before Access ingress matching (`2026.10.0` & Dec 2026)**: Starting in `2026.10.0` (Oct 22, 2026) and extended in Dec 2026 to handle semicolon-delimited path parameters, `cloudflared` normalizes request URLs *before* matching ingress rules—closing path-confusion bypasses on rules protected by Cloudflare Access while leaving the origin-forwarded path unchanged ([Cloudflare Tunnel Changelog](https://developers.cloudflare.com/cloudflare-one/changelog/tunnel/)).
3. **Token rotation with forced replica disconnect & granular RBAC (Dec 2026)**: On December 18, 2026, Cloudflare added **Also disconnect existing replicas** during tunnel token rotation (previously, already-connected replicas stayed alive on a compromised token), **Disconnect all** in the dashboard (Dec 3), exact-vs-longest-suffix hostname route precedence (`match_type`), and the **Granular Connector `cloudflared` Read And Monitor** role for read-only log streaming without write privileges ([Cloudflare Tunnel Changelog](https://developers.cloudflare.com/cloudflare-one/changelog/tunnel/)).
4. **Access-protected Quick Tunnels (`2026.9.3`)**: `--allowed-mail` restricts ephemeral `trycloudflare.com` quick tunnels to designated emails/domains via Cloudflare Access one-time PINs without requiring a Cloudflare account on either side; `cloudflared` strips auth credentials before forwarding and never falls back to public mode ([Cloudflare Tunnel overview](https://noise.getoto.net/tag/cloudflare-tunnel/)).
5. **Cloudflare Access for Infrastructure (Dec 2026)**: Replaces long-lived SSH keys with ephemeral SSH certificates over Tunnel CIDR or private hostname routes (Beta) via Cloudflare One Client (`WARP`) with scoped RFC 1918 Split Tunnel ranges ([SSH with Access for Infrastructure](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-tunnel/use-cases/ssh/ssh-infrastructure-access/)).

**Bottom-line guidance for `developing-today/code`**: Upgrade homelab and `fleet` `cloudflared` deployments to `>= 2026.12.2` to pick up URL/semicolon normalization and QUIC bootstrap resilience, keep `replicas >= 2` with a `PodDisruptionBudget` and `/ready` probes, and pair Cloudflare Tunnel with [Cilium 1.20 Gateway API](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md) or [Envoy Gateway](./envoy-gateway-16-to-191-and-ai-gateway-2025-2026-cve-2026-47775-sds-timeout-ext-authz-and-policy-merging-vs-cilium-and-istio-on-talos-2026.md) for in-cluster east-west routing rather than exposing raw NodePorts.

## 2026 Release & Control-Plane Timeline

| Date / Release | Verified Capability or Change | Operational Impact |
| :--- | :--- | :--- |
| **2026-12-23 (`2026.12.2`)** | Opt-in ML-DSA-44 certificate auth with post-quantum mode; requires TLS 1.3 for edge connections; ships FIPS Linux amd64 builds (`cloudflared-fips-linux-amd64`) ([GitHub Releases](https://github.com/cloudflare/cloudflared/releases); [Artifact Hub](https://artifacthub.io/packages/helm/helmforge/cloudflared)) | Aligns tunnel edge transport with [Talos 1.15 P-384 / ML-DSA](./talos-linux-115-post-quantum-ca-p384-ml-dsa-and-cis-v2-2026-refresh.md) and [`cert-manager` v1.22](./cert-manager-v118-to-v122-2025-2026-p384-default-ari-mldsa-roadmap-csi-driver-spiffe-and-rfc8813-key-usages-2026.md) |
| **2026-12 (`2026.12.1` / `2026.12.0`)** | QUIC dependency & tunnel bootstrap updates; refreshes bootstrap metadata before reconnecting after account region changes over QUIC; adds rate-limit handling and bootstrap metrics ([Artifact Hub](https://artifacthub.io/packages/helm/helmforge/cloudflared)) | Prevents stale-region reconnect loops and improves Prometheus observability |
| **2026-12-18 (Control Plane)** | Token rotation with **Also disconnect existing replicas**; exact vs. longest-suffix hostname route precedence (`match_type`); **Granular Connector Read And Monitor** GA; self-serve additional tunnels at \$4.50/tunnel/month ([Tunnel Changelog](https://developers.cloudflare.com/cloudflare-one/changelog/tunnel/)) | Closes compromised-token persistence gap and enables least-privilege operator log streaming |
| **2026-12-03 & 2026-10-22 (`2026.10.0`+)** | URL normalization before ingress matching (Oct 22), extended in Dec to semicolon-delimited path parameters; dashboard replica **Disconnect all** ([Tunnel Changelog](https://developers.cloudflare.com/cloudflare-one/changelog/tunnel/)) | Blocks path-traversal / semicolon-parameter Access rule bypasses without breaking origin URL parsing |
| **2026-09 (`2026.9.3`)** | Quick Tunnel `--allowed-mail` email/domain OTP protection via Cloudflare Access; strips auth headers before forwarding; fail-closed ([Cloudflare Tunnel overview](https://noise.getoto.net/tag/cloudflare-tunnel/)) | Safe ephemeral preview URLs for agent/dev sessions without creating a permanent DNS record |
| **2026-03–05 (Control Plane)** | `wrangler tunnel` CLI management (`wrangler tunnel create`, Mar 19); granular per-tunnel and per-Mesh-node permissions (May 21) ([Tunnel Changelog](https://developers.cloudflare.com/cloudflare-one/changelog/tunnel/)) | Enables IaC/CLI automation alongside [OpenTofu](./opentofu-110-to-11311-2025-2026-client-side-state-encryption-openbao-gcp-kms-aad-oci-registries-ephemeral-values-and-vs-terraform-117-for-fleet-talos-and-cloudflare-2026.md) |

## Architecture, AuthZ & Kubernetes / Talos Integration

### 1. Kubernetes Deployment Contract

Cloudflare's current Kubernetes reference deployment runs `cloudflared` as a stateless `Deployment` with `replicas: 2` (plus a `PodDisruptionBudget` for HA), storing `TUNNEL_TOKEN` in a Kubernetes `Secret` and invoking:

```text
cloudflared tunnel --no-autoupdate --loglevel info --output json --metrics 0.0.0.0:2000 run
```

Key production details verified in the official guide ([Kubernetes — Cloudflare One](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-tunnel/deployment-guides/kubernetes/)):

- **Readiness/liveness**: Expose `--metrics 0.0.0.0:2000` and probe `GET /ready` (returns HTTP `200` only when active edge connections are established).
- **ICMP / ping support**: Set `securityContext.sysctls` with `net.ipv4.ping_group_range: "65532 65532"` when routing private-network ICMP diagnostics through `cloudflared`.
- **Service discovery**: Route published applications directly to in-cluster Kubernetes DNS names (for example, `http://envoy-gateway.gateway-system.svc.cluster.local:80`), keeping TLS termination at Cloudflare Edge + optional mTLS/ML-DSA Authenticated Origin Pulls inside the cluster.

### 2. Access for Infrastructure vs. Traditional Bastions

For administrative SSH to homelab nodes or bastion hosts, Cloudflare Access for Infrastructure replaces static SSH key distribution with **short-lived ephemeral SSH certificates** issued per identity policy ([SSH with Access for Infrastructure](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-tunnel/use-cases/ssh/ssh-infrastructure-access/)). Operators connect through the Cloudflare One Client (`WARP` in Traffic and DNS mode with Gateway TCP proxy enabled), targeting either a Tunnel CIDR route or a private hostname target (Beta). Note that `WARP` excludes RFC 1918 space by default, so operators must carve out the exact target subnet in Split Tunnels rather than deleting the entire RFC 1918 exclude block (which would break local LAN reachability).

### 3. Failure Modes & Security Caveats

- **Pre-`2026.10.0` URL-normalization bypass**: Older `cloudflared` binaries matching path-based ingress rules alongside path-scoped Cloudflare Access policies are vulnerable to unnormalized or semicolon-delimited path-parameter mismatches. Always enforce Access at the hostname level *and* run `cloudflared >= 2026.12.2`.
- **Token rotation without replica disconnect**: Rotating a tunnel token without selecting **Also disconnect existing replicas** leaves already-connected `cloudflared` processes online; incident response runbooks must explicitly trigger replica disconnection.
- **QUIC / UDP egress filtering**: Corporate or ISP firewalls blocking outbound UDP `7844` force HTTP/2 fallback or degraded reconnection; verify QUIC reachability and bootstrap metrics (`2026.12.0+`) before enabling opt-in PQ mode (`2026.12.2`).
- **Talos Linux is SSH-less by design**: Access for Infrastructure's SSH certificate flow applies to traditional Linux VMs (for example, XCP-ng guests or Debian/NixOS build hosts), whereas Talos nodes are managed via the mTLS Talos API / [Sidero Omni](./sidero-omni-114-to-1151-fips-etcd-ca-rotation-host-pools-and-siderolink-psk-2026.md) (`SideroLink` WireGuard).

## Comparison: Edge Ingress & Private Access for `fleet` and Homelab

| Mechanism | Inbound Firewall Ports | Post-Quantum Readiness | AuthZ Model | Best Fit in `developing-today/code` |
| :--- | :--- | :--- | :--- | :--- |
| **Cloudflare Tunnel (`cloudflared 2026.12.2`)** | None (outbound QUIC/TLS 1.3) | Opt-in ML-DSA-44 (`2026.12.2`); Tunnel PQ GA Feb 2027 | Cloudflare Access (OIDC, OTP, ephemeral SSH certs) + granular tunnel RBAC | Public HTTPS ingress for `launchpad`, `id`, and homelab services + `--allowed-mail` dev previews |
| **[Cloudflare Workers VPC / Mesh](./cloudflare-containers-durable-object-api-sandboxes-10-and-workers-vpc-mesh-networks-for-fleet-and-homelab-2026.md)** | None (Worker-to-origin private binding) | Cloudflare edge TLS 1.3 PQ | Worker service bindings + IAM | Direct Worker-to-homelab API/DB calls without public hostnames |
| **[Cilium 1.20 Gateway API](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md) / [Envoy Gateway](./envoy-gateway-16-to-191-and-ai-gateway-2025-2026-cve-2026-47775-sds-timeout-ext-authz-and-policy-merging-vs-cilium-and-istio-on-talos-2026.md)** | Requires LoadBalancer / BGP / Tunnel upstream | Depends on cluster cert CA (`cert-manager` P-384 / ML-DSA) | `ext_authz` ([Kanidm + SpiceDB/OpenFGA](./kanidm-112-oidc-plus-spicedb-openfga-and-spiffe-auth-boundary-for-fleet-and-homelab-2026.md)) | In-cluster L7 routing, rate limiting, and ReBAC authorization behind `cloudflared` |
| **[Sidero Omni `SideroLink`](./sidero-omni-114-to-1151-fips-etcd-ca-rotation-host-pools-and-siderolink-psk-2026.md)** | None (outbound WireGuard) | P-384 / ML-DSA Talos PKI | Omni RBAC + mTLS Talos API | Talos Linux node lifecycle and Kubernetes API control plane |

## Recommendations for `fleet` and Homelab

1. **Pin `cloudflared >= 2026.12.2` across Talos Kubernetes and NixOS hosts**: Enforce `--no-autoupdate`, `replicas: 2`, `PodDisruptionBudget`, `/ready` liveness probes on `:2000`, and JSON logging (`--output json`) so URL/semicolon normalization and QUIC bootstrap metrics are active everywhere.
2. **Adopt `cloudflared` → Cilium/Envoy Gateway → `ext_authz` layering**: Use Cloudflare Tunnel + Cloudflare Access for outer edge DDoS/identity filtering, and terminate application-level ReBAC inside the cluster via [Kanidm + SpiceDB/OpenFGA](./kanidm-112-oidc-plus-spicedb-openfga-and-spiffe-auth-boundary-for-fleet-and-homelab-2026.md).
3. **Prepare for Feb 2027 PQ Tunnel GA and enable incident-ready token rotation**: Test opt-in ML-DSA-44 PQ mode on a staging tunnel in January 2027, assign operators the **Granular Connector Read And Monitor** role instead of write roles, and document **Also disconnect existing replicas** in the tunnel compromise runbook.
4. **Use `cloudflared tunnel --url ... --allowed-mail` for ephemeral dev/agent previews**: Replace unauthenticated quick tunnels during local `id` or `launchpad` testing so preview links fail closed behind OTP verification.

## Related Catalog Entries

- [Cloudflare Containers, Sandboxes 1.0, and Workers VPC Mesh Networks](./cloudflare-containers-durable-object-api-sandboxes-10-and-workers-vpc-mesh-networks-for-fleet-and-homelab-2026.md)
- [Cloudflare Workers VPC, Hyperdrive, and D1 Sessions Consistency](./cloudflare-workers-vpc-hyperdrive-and-d1-sessions-consistency-2026.md)
- [Cilium 1.18–1.20 and Tetragon 1.8 on Talos](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md)
- [Envoy Gateway 1.6–1.9.1 and AI Gateway](./envoy-gateway-16-to-191-and-ai-gateway-2025-2026-cve-2026-47775-sds-timeout-ext-authz-and-policy-merging-vs-cilium-and-istio-on-talos-2026.md)
- [Talos Linux 1.15 Post-Quantum CA (P-384 / ML-DSA) and CIS v2](./talos-linux-115-post-quantum-ca-p384-ml-dsa-and-cis-v2-2026-refresh.md)
- [`cert-manager` v1.18–v1.22 (P-384, ARI, ML-DSA Roadmap, SPIFFE)](./cert-manager-v118-to-v122-2025-2026-p384-default-ari-mldsa-roadmap-csi-driver-spiffe-and-rfc8813-key-usages-2026.md)
- [Kanidm 1.12 OIDC + SpiceDB / OpenFGA and SPIFFE Auth Boundary](./kanidm-112-oidc-plus-spicedb-openfga-and-spiffe-auth-boundary-for-fleet-and-homelab-2026.md)
- [Sidero Omni 1.14–1.15.1 (FIPS, etcd CA Rotation, SideroLink PSK)](./sidero-omni-114-to-1151-fips-etcd-ca-rotation-host-pools-and-siderolink-psk-2026.md)
- [OpenTofu 1.10–1.13.11 for Fleet, Talos, and Cloudflare](./opentofu-110-to-11311-2025-2026-client-side-state-encryption-openbao-gcp-kms-aad-oci-registries-ephemeral-values-and-vs-terraform-117-for-fleet-talos-and-cloudflare-2026.md)

## References

- [`cloudflare/cloudflared` GitHub Releases](https://github.com/cloudflare/cloudflared/releases) — `2026.10.4`–`2026.12.2` tags, checksums, and FIPS binary artifacts
- [Cloudflare Tunnel Changelog](https://developers.cloudflare.com/cloudflare-one/changelog/tunnel/) — URL/semicolon normalization, token-rotation replica disconnect, granular Read And Monitor role, `wrangler tunnel`, and `$4.50/tunnel/mo` pricing
- [Cloudflare One: Kubernetes Deployment Guide](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-tunnel/deployment-guides/kubernetes/) — `Deployment` manifest, `TUNNEL_TOKEN`, `/ready` probe, and `ping_group_range` sysctl
- [Cloudflare One: SSH with Access for Infrastructure](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-tunnel/use-cases/ssh/ssh-infrastructure-access/) — Ephemeral SSH certificates, hostname targets (Beta), and WARP Split Tunnel CIDR carving
- [Artifact Hub: `cloudflared` 1.5.24 (`2026.12.2`) Upgrade Notes](https://artifacthub.io/packages/helm/helmforge/cloudflared) — `2026.12.0`–`2026.12.2` ML-DSA-44 PQ mode, TLS 1.3 requirement, and QUIC bootstrap changes
- [Cloudflare Post-Quantum Domain & Quick Tunnel `--allowed-mail` Coverage](https://noise.getoto.net/tag/cloudflare-tunnel/) — Project Quantum Leap PQ Tunnel timeline (Jan/Feb 2027), ML-DSA Authenticated Origin Pulls, and `2026.9.3` `--allowed-mail`
