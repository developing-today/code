# ExternalDNS (`v0.21.0`–`v0.24.0`, 2025–2026): Annotation-Prefix Cutover, `crd` Registry, Gateway API, Cloudflare `TLSA`, and Webhook Hardening for Talos & `fleet`

- **Category:** Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Lane / Series:** Research Library Lane 4 — `research-library-lane4-b250-v1`
- **Researched:** 2027-01-02 (covers releases through `v0.24.0`, Nov 19, 2026)
- **Tracking:** `Refs #20785`

## Executive Summary

`kubernetes-sigs/external-dns` bridges Kubernetes routing primitives (Gateway API, `Ingress`, `Service`, and `DNSEndpoint` CRDs) to authoritative DNS providers such as Cloudflare, Google Cloud DNS, AWS Route 53, Azure DNS, and CoreDNS. Between `v0.21.0` and `v0.24.0` (August–November 2026), upstream shipped a wave of breaking safety, API, and security changes that make blind minor upgrades hazardous in production clusters—most notably the `v0.22.0` annotation-prefix cutover (`#6424`) and mandatory `--policy` flag (`#6508`), the `v0.24.0` Gateway API `HTTPRoute` listener-fallback suppression (`#6746`), and the transition away from unmaintained in-tree providers toward localhost webhook sidecars hardened under the Kubernetes Restricted Pod Security Standard (`#6785`).

For Talos Linux clusters running Cilium, Envoy Gateway, or Traefik alongside Cloudflare DNS and `cloudflared` tunnels, `external-dns` `v0.23.1+` / `v0.24.0` provides a clean, single-replica (`replicaCount <= 1`) DNS control plane—provided upgrades stage through `--enable-legacy-annotation-prefix` (`#6703`) and `--policy=upsert-only` before re-enabling `--policy=sync`.

## Core Architecture & Operational Invariants

According to the upstream [`external-dns` repository architecture guide (`AGENTS.md`)](https://github.com/kubernetes-sigs/external-dns/blob/master/AGENTS.md), the controller is built around four decoupled abstractions:

1. **Sources (`source/`)** watch Kubernetes resources (`Ingress`, `Service`, Gateway API `HTTPRoute`/`TLSRoute`/`GRPCRoute`/`TCPRoute`/`UDPRoute`, `DNSEndpoint` CRD, `Pod`, or `Connector`) and project them into desired `Endpoint` structs.
2. **Providers (`provider/`)** translate DNS record mutations to upstream APIs (Cloudflare, Google Cloud DNS, AWS Route 53, Azure DNS, CoreDNS, or the out-of-tree `provider/webhook/` bridge), wrapped by `cached_provider.go` to reduce redundant zone reads.
3. **Registries (`registry/`)** track record ownership so ExternalDNS only mutates records it owns. Ownership backends include `txt` (TXT markers keyed by `--txt-owner-id`), `awssd`, `dynamodb`, `noop`, and the newer Kubernetes-native `crd` registry (`#5372`).
4. **Controller (`controller/controller.go`)** executes a deterministic `RunOnce()` reconciliation loop: `Records()` (current provider state) -> `Endpoints()` (desired source state) -> `AdjustEndpoints()` (provider-specific normalization) -> `plan.Plan{}` (diff calculation filtered by policy) -> `ApplyChanges()`.

Reconciliation runs on a periodic interval (default 1 minute) and optionally reacts to Kubernetes watch events via `--update-events`, rate-limited by `--min-event-sync-interval`.

Two operational invariants govern deployment topology:

- **No leader election (`replicaCount <= 1`):** ExternalDNS does not implement Kubernetes leader election. Running multiple active replicas causes concurrent zone writes and ownership races, so the official Helm chart strictly bounds `replicaCount` to `0` or `1` (`#6503`). High availability relies on fast pod rescheduling rather than active-passive replicas.
- **Explicit reconciliation policies:** ExternalDNS supports three policies—`sync` (`SyncPolicy`, creates/updates/deletes), `upsert-only` (`UpsertOnlyPolicy`, creates/updates without deleting), and `create-only` (`CreateOnlyPolicy`, creates only).
- **In-tree provider freeze (`#4347`):** Upstream no longer accepts new in-tree DNS providers and is actively migrating existing in-tree providers out of tree to webhook sidecars, starting with unmaintained implementations.

## Breaking Releases (`v0.21.0`–`v0.24.0`, Aug–Nov 2026)

| Release       | Date / Scope                                                                                       | Breaking Changes & Risks                                                                                                                                                                                                                      | Key Additions & Hardening                                                                                                                                                                                                                                                                            |
| :------------ | :------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v0.21.0`** | Mid-2026 ([F5 NGINX upgrade notes](https://docs.f5.com/nginx-ingress-controller/install/upgrade/)) | Reads `DNSEndpoint` strictly from `externaldns.k8s.io/v1alpha1`; drops legacy `externaldns.nginx.org/v1`.                                                                                                                                     | Standardizes CRD source group across ingress/gateway ecosystems.                                                                                                                                                                                                                                     |
| **`v0.22.0`** | Aug 19, 2026 ([GitHub Releases](https://github.com/kubernetes-sigs/external-dns/releases))         | Default annotation prefix switched to `external-dns.kubernetes.io/` with **no fallback** (`#6424`); `--policy` now **required** with no default (`#6508`); Pi-hole v5 removed (v6+ only, `#6406`); Akamai, Plural, TransIP removed (`#6485`). | New `crd` registry (`#5372`, Helm `dnsrecords` RBAC `#6513`); Gateway API `TLSRoute` `v1` (`#6367`); `DNAME` record support (`#6553`).                                                                                                                                                               |
| **`v0.23.1`** | Oct 23, 2026 ([GitHub Releases](https://github.com/kubernetes-sigs/external-dns/releases))         | In-tree Gandi provider removed (`#6654`).                                                                                                                                                                                                     | Adds `--enable-legacy-annotation-prefix` (`#6703`) to read both `external-dns.alpha.kubernetes.io/` and `external-dns.kubernetes.io/` during migration; Cloudflare `TLSA` records (`#6616`).                                                                                                         |
| **`v0.24.0`** | Nov 19, 2026 ([GitHub Releases](https://github.com/kubernetes-sigs/external-dns/releases))         | Gateway API `HTTPRoute` annotation/FQDN-template hostname now **suppresses listener hostname fallback** (`#6746`); Cloudflare `DNSEndpoint` `providerSpecific` names become prefix-free (`#6731`).                                            | FIPS 140-3 Docker build (`#6657`); CRD admission validation (`#6620`); Restricted PSS default for webhook sidecar (`#6785`); `hostUsers` user-namespace support (`#6827`); CoreDNS TXT cleanup (`#6747`); multi-namespace `--namespace` (`#6763`, `#6764`); targetless endpoint crash fix (`#6752`). |

### High-Risk Upgrade Hazards

1. **Mass DNS Deletion on `v0.22.0` Prefix Cutover (`#6424`):** Upstream explicitly warns that switching the default annotation prefix from `external-dns.alpha.kubernetes.io/` to `external-dns.kubernetes.io/` _"can delete all your DNS records"_ under `--policy=sync` if manifests still carry the legacy `.alpha.` prefix. Clusters upgrading from `<= v0.21` should either pin `--annotation-prefix=external-dns.alpha.kubernetes.io/` temporarily or jump directly to `v0.23.1+` / `v0.24.0` with `--enable-legacy-annotation-prefix` (`#6703`) enabled while migrating annotations across GitOps repos.
2. **Mandatory `--policy` Flag (`#6508`):** Starting in `v0.22.0`, omitting `--policy` fails startup rather than defaulting silently. During any major upgrade or Gateway API migration, temporarily switching to `--policy=upsert-only` prevents accidental deletion while verifying planned diffs.
3. **Gateway API `HTTPRoute` Listener-Fallback Suppression (`#6746`):** In `v0.24.0`, if an `HTTPRoute` specifies a hostname via annotation or FQDN template, ExternalDNS no longer falls back to generating records from parent `Gateway` listener hostnames. Under `--policy=sync`, previously created listener or wildcard records will be deleted on the first reconciliation loop. Gateway sources also moved to indexer-based filtering (`#6545`), reducing watch overhead in large clusters.
4. **Cloudflare `DNSEndpoint` `providerSpecific` Normalization (`#6731`):** In `v0.24.0`, Cloudflare `providerSpecific` keys on `DNSEndpoint` resources are prefix-free (e.g., `cloudflare-proxied`), deprecating annotation-style `external-dns.*kubernetes.io/cloudflare-*` keys.

## `crd` Registry vs. TXT Registry

The `v0.22.0` introduction of the Kubernetes-native `crd` registry (`#5372`, with Helm RBAC on `dnsrecords` in `#6513` and CRD admission validation added in `v0.24.0` `#6620`) changes how ownership metadata is stored:

| Dimension                        | `txt` Registry (`--registry=txt`)                                                                     | `crd` Registry (`--registry=crd`)                                                                                       |
| :------------------------------- | :---------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------- |
| **Ownership store**              | Companion TXT records in the authoritative DNS zone (`--txt-owner-id`).                               | Kubernetes `DNSRecord` CRDs stored in etcd.                                                                             |
| **DNS zone clutter & API quota** | Doubles record count in Cloudflare/Cloud DNS zones; consumes zone record limits and API write budget. | Zero TXT clutter in upstream DNS zones; halves external API mutations.                                                  |
| **Multi-cluster safety**         | Strong cross-cluster visibility because every cluster sees the same TXT markers in DNS.               | Cluster-local by default; requires disjoint domain filters or careful coordination if multiple clusters share one zone. |
| **CoreDNS parity**               | Fixed in `v0.24.0` (`#6747`) so CoreDNS deletes TXT registry entries alongside deleted records.       | Avoids CoreDNS TXT bookkeeping altogether when cluster-local.                                                           |

For single-cluster zones or homelab zones where clean Cloudflare dashboards and lower API chatter matter, `--registry=crd` is attractive; for multi-cluster `fleet` zones sharing a single parent domain across clusters, `--registry=txt` (with unique `--txt-owner-id` per cluster) remains the safer default.

## Webhook Provider Architecture & Security Hardening

As upstream retires in-tree providers (`#4347`), the [ExternalDNS webhook provider architecture](https://kubernetes-sigs.github.io/external-dns/latest/docs/tutorials/webhook-provider/) serves as the extension boundary:

- **Localhost sidecar model:** Webhook providers run as a co-located container inside the ExternalDNS pod over localhost HTTP, avoiding network exposure of provider credentials.
- **Payload & connection-pool limits:** ExternalDNS enforces a **32 MiB default request/response body cap** (`#6484`, configurable via `--webhook-provider-max-body-size`), sufficient for roughly 60,000 records before returning `413 Request Entity Too Large`. On HTTP errors, ExternalDNS drains up to **1 MiB** of error response bodies so the underlying TCP connection can be reused in the pool; error payloads above 1 MiB force connection teardown.
- **Pod security hardening (`v0.24.0`):** The Helm chart now defaults `provider.webhook.securityContext` to the **Restricted Pod Security Standard** (no privilege escalation, all Linux capabilities dropped, read-only root filesystem, `#6785`) and exposes `hostUsers` (`#6827`) so pods can opt into Kubernetes user namespaces (`hostUsers: false`) on compatible nodes. A **FIPS 140-3 Docker build target (`#6657`)** is also available for regulated deployments.

## Integration with Cloudflare, Gateway API & Talos `fleet` / Homelab

- **Cloudflare Tunnel + Gateway API synergy:** Pairing `external-dns` (`sources: [gateway-httproute]`) with the [`cloudflare-tunnel-gateway-controller` (`v2.0.0`)](https://artifacthub.io/packages/helm/cloudflare-tunnel-gateway-controller/cloudflare-tunnel-gateway-controller/2.0.0) lets standard `GatewayClass`, `Gateway`, and `HTTPRoute` manifests drive both Cloudflare Tunnel routing and automated DNS CNAME/A reconciliation ([upstream issue `#4768`](https://github.com/kubernetes-sigs/external-dns/issues/4768)).
- **Cloudflare `TLSA` & DANE (`#6616`):** Native `TLSA` record support in `v0.23.1+` pairs cleanly with `cert-manager` P-384 / ACME ARI certificate management when publishing DANE records for non-HTTP or mTLS services.
- **Gateway API `TLSRoute` `v1` (`#6367`):** Upgrading `TLSRoute` support to `v1` (Gateway API `v1.5.0` standard channel) aligns ExternalDNS with Cilium, Envoy Gateway, and Traefik v3.7 TLS passthrough routes.
- **Multi-namespace scoping (`#6763`, `#6764`):** Comma-separated `--namespace` lists let a single ExternalDNS instance watch only ingress/gateway namespaces (`gateway-system,apps`) without requiring cluster-wide read scope on every namespace, while `#6752` prevents reconciliation crashes when a newly created `Service` or `Gateway` has not yet been assigned an external IP by Cilium BGP/L2 or MetalLB.

### Recommended Rollout Pattern for Talos & `fleet`

1. Pin `--policy=upsert-only` and `--enable-legacy-annotation-prefix` (`v0.23.1+` / `v0.24.0`) during initial cutover; confirm zero unexpected deletions in dry-run logs before enabling `--policy=sync`.
2. Audit all `HTTPRoute` manifests for annotation/FQDN-template overrides before enabling `v0.24.0` (`#6746`), and strip annotation prefixes from Cloudflare `DNSEndpoint` `providerSpecific` fields (`#6731`).
3. Keep `replicaCount: 1` (`#6503`), enable Restricted PSS (`#6785`) and `hostUsers: false` (`#6827`) on Talos nodes where user namespaces are enabled, and restrict watch scope via comma-separated `--namespace` flags (`#6763`).

## Related Research Catalog Entries

- [Cloudflare Tunnel (`cloudflared` `2026.12.2`), ML-DSA-44 Post-Quantum, URL Normalization, Access for Infrastructure & K8s/Talos Ingress](./cloudflare-tunnel-cloudflared-2026-12-2-ml-dsa-44-post-quantum-url-normalization-access-for-infrastructure-and-k8s-talos-ingress-for-fleet-and-homelab-2026.md)
- [Cilium `1.18`–`1.20` & Tetragon `1.8` (2025–2026): eBPF Gateway API, ExternalAuth, `TCPRoute`, Multi-Pool IPAM & Stateful Runtime Policies](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md)
- [`cert-manager` `v1.18`–`v1.22` (2025–2026): P-384 Default, ACME ARI, ML-DSA Roadmap, `csi-driver-spiffe` & RFC 8813 Key Usages](./cert-manager-v118-to-v122-2025-2026-p384-default-ari-mldsa-roadmap-csi-driver-spiffe-and-rfc8813-key-usages-2026.md)
- [Envoy Gateway `1.6`–`1.9.1` & AI Gateway (2025–2026): `CVE-2026-47775`, SDS Timeout, `ext_authz` & Policy Merging vs. Cilium and Istio on Talos](./envoy-gateway-16-to-191-and-ai-gateway-2025-2026-cve-2026-47775-sds-timeout-ext-authz-and-policy-merging-vs-cilium-and-istio-on-talos-2026.md)
- [Bare-Metal Kubernetes Load Balancing (2025–2026): Cilium BGP v2, L2 Announcements, MetalLB `frr-k8s`, `kube-vip` & Talos Native VIP](./bare-metal-kubernetes-load-balancing-2025-2026-cilium-bgp-v2-l2-announcements-metallb-frr-k8s-kube-vip-and-talos-native-vip-for-fleet-and-homelab-2026.md)
- [Traefik `v3.5`–`v3.7` Gateway API (2025–2026): `ingress-nginx` Migration, PQ TLS, `CVE-2026-54765`/`71324` vs. Envoy Gateway `1.9` & Cilium `1.20` on Talos](./traefik-v35-to-v37-gateway-api-2025-2026-ingress-nginx-migration-pq-tls-cve-2026-54765-and-71324-vs-envoy-gateway-19-and-cilium-120-on-talos-2026.md)
