# Caddy (`v2.11.0` – `v2.11.8`, 2025–2026): Automatic HTTPS, Encrypted ClientHello (ECH), ACME ARI (RFC 9773), RFC 10036 `Incremental`, 2026 Security CVEs & Comparison vs. Envoy Gateway, Cilium, Traefik, and Pingora for `fleet`, Talos, and Homelab

- **Slug**: `caddy-v211-to-v2118-2025-2026-automatic-https-ech-acme-ari-rfc9773-rfc10036-incremental-2026-cves-and-vs-envoy-cilium-traefik-pingora-for-fleet-talos-and-homelab-2026`
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Status**: Completed (`r2` deep dive, `2026-12-30`)
- **Next Refresh**: `2027-06-30`
- **Related Epic / Issue**: `Refs #20785`
- **Related Catalog Articles**:
  - [Traefik v3.5–v3.7 Gateway API & Ingress NGINX Migration](./traefik-v35-to-v37-gateway-api-2025-2026-ingress-nginx-migration-pq-tls-cve-2026-54765-and-71324-vs-envoy-gateway-19-and-cilium-120-on-talos-2026.md)
  - [Envoy Gateway 1.6–1.9.1 & AI Gateway on Talos](./envoy-gateway-16-to-191-and-ai-gateway-2025-2026-cve-2026-47775-sds-timeout-ext-authz-and-policy-merging-vs-cilium-and-istio-on-talos-2026.md)
  - [Cilium 1.18–1.20 & Tetragon 1.8 eBPF Gateway API](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md)
  - [Cloudflare Pingora 0.6–0.9.1 Rust Proxy vs. Envoy/Cilium/Traefik](./cloudflare-pingora-06-to-091-2025-2026-rust-proxy-cve-2026-2833-105299-tokio-154-and-vs-envoy-cilium-traefik-for-fleet-and-launchpad-2026.md)
  - [Cloudflare Tunnel (`cloudflared` 2026.12.2) & Talos Ingress](./cloudflare-tunnel-cloudflared-2026-12-2-ml-dsa-44-post-quantum-url-normalization-access-for-infrastructure-and-k8s-talos-ingress-for-fleet-and-homelab-2026.md)
  - [cert-manager v1.22 & `csi-driver-spiffe` vs. SPIRE on Talos](./cert-manager-v122-and-csi-driver-spiffe-vs-spire-on-talos-kubernetes-for-fleet-and-launchpad-2026.md)
  - [Authentik 2026.11 & Authelia 4.39.20 OIDC / `ext_authz`](./authentik-202611-and-authelia-43920-2025-2026-oidc-passkey-android-apk-key-hash-envoy-ext-authz-cve-2026-48794-and-vs-keycloak-zitadel-for-talos-and-fleet-2026.md)
  - [Kubernetes 1.35 Timbernetes & Ingress NGINX Phaseout](./kubernetes-135-timbernetes-2025-2026-stable-in-place-pod-resize-memory-decrease-gang-scheduling-kyaml-and-ingress-nginx-cgroup-v1-phaseout-2026.md)
  - [Bare-Metal Kubernetes Load Balancing on Talos & Homelab](./bare-metal-kubernetes-load-balancing-2025-2026-cilium-bgp-v2-l2-announcements-metallb-frr-k8s-kube-vip-and-talos-native-vip-for-fleet-and-homelab-2026.md)

## Executive Summary

**Caddy** ([caddyserver.com](https://caddyserver.com/docs/automatic-https), [`github.com/caddyserver/caddy/v2`](https://github.com/caddyserver/caddy/releases)) is a single-binary, zero-libc, memory-safe Go HTTP/1.1, HTTP/2, and HTTP/3 web server and reverse proxy powered by CertMagic for default-on Automatic HTTPS. Across **2026 (`v2.11.0` through `v2.11.8`, requiring Go `1.26.0+`)**, Caddy shipped major protocol and TLS capabilities—including **default-on ACME Renewal Information (ARI, RFC 9773)**, **automated Encrypted ClientHello (ECH) with cluster key sharing and retry-config recovery**, **RFC 10036 `Incremental: ?1` streaming** (replacing NGINX's proprietary `X-Accel-Buffering`), and a **~2× faster CertMagic TLS handshake lookup path** ([`caddyserver/caddy` releases](https://github.com/caddyserver/caddy/releases), [Open Source Insights `v2.11.7` / `v2.11.8`](https://deps.dev/go/github.com%2Fcaddyserver%2Fcaddy%2Fv2/v2.11.7), [ARI Readiness Guide](https://fixmycert.com/guides/ari-readiness/)).

At the same time, 2026 exposed a dense wave of reverse-proxy, placeholder, and timeout regressions (`GHSA-7r4p-vjf4-gxv4`, `CVE-2026-52844`, `CVE-2026-77281`, `CVE-2026-92284`, `CVE-2026-92700`, `CVE-2026-55458`, plus the `v2.11.6` idle-timeout panic/SSE cutoff regression fixed in `v2.11.7` and `v2.11.8`). Following the **March 31, 2026 retirement of community Ingress NGINX** ([YuSMP Group](https://yusmpgroup.com/blog/what-is-an-api-gateway)), Caddy's Kubernetes controller still lacks production-scale Gateway API CRD, gRPC routing, and OIDC plugin parity ([kubernetes-retired discussion #9932](https://github.com/kubernetes-retired/dashboard/discussions/9932)). For `developing-today/code`, Caddy `v2.11.8+` is an outstanding **edge/homelab/single-host reverse proxy and automated TLS/ECH terminator**, while **Cilium Gateway API or Envoy Gateway** should remain the primary north-south ingress plane on Talos Kubernetes clusters.

## Architecture & Evolution (`v2.11.0` – `v2.11.8`, 2026)

- **Single JSON Config + Dynamic Admin API**: Caddy compiles its human-friendly `Caddyfile` (or other config adapters) into a single canonical JSON document managed live via its HTTP/Unix-socket admin endpoint, with zero-downtime reloads and no external runtime dependencies (not even `libc`) ([`pkg.go.dev/github.com/caddyserver/caddy/v2`](https://pkg.go.dev/github.com/caddyserver/caddy/v2)).
- **Modular Plugin Build (`xcaddy`)**: Third-party DNS-01 providers, WAF modules, and L4/storage backends are statically compiled into custom binaries via `xcaddy` or `go build` (Caddy maintainers have an open proposal, `caddyserver/caddy#7010`, to move the runtime `add-package`/`upgrade` commands out of core because they depend on Caddy's shared build server; CI/CD should always build with `xcaddy` or Nix/Docker) ([`caddy-waf` docs](https://pkg.go.dev/github.com/fabriziosalmi/caddy-waf)).
- **2026 Release Cadence (`v2.11` Branch)**:
  - **`v2.11.0` – `v2.11.1` (Feb 2026)**: Added `BufferedLog()` and `ClearLastConfigIfDifferent()` APIs; bumped Go baseline to `Go 1.26.0+`.
  - **`v2.11.4` – `v2.11.5` (Jun–Nov 2026)**: Patched critical Windows path-matcher bypass (`CVE-2026-52844`), `rewrite` placeholder re-expansion (`CVE-2026-77281`), `{http.request.body}` unbounded memory DoS (`CVE-2026-92284`), `fileHidden()` case-sensitivity bypass (`CVE-2026-92700`), and `101 Switching Protocols` hop-by-hop header leaks (`CVE-2026-55458`).
  - **`v2.11.6` (Sep 30, 2026) → `v2.11.7` (Oct 3, 2026)**: `v2.11.6` introduced default idle read/write timeouts, triggering an HTTP/2 reverse-proxy nil-pointer panic (`#8101`), HTTP/1.1 POST-opened SSE 60-second cutoffs (`#8103`), and quiet HTTP/2 SSE stream resets (`#8118`, `#8119`). `v2.11.7` shipped three days later fixing those regressions and adding **RFC 10036 `Incremental: ?1`** (`#8020`), **CertMagic ~2× faster handshake lookup** (`#8010`, 10 allocations vs. 15 when event subscribers and debug logging are off), immediate Unix socket cleanup on reload (`#8061`), and proper multi-header `Set-Cookie` emission (`#8080`) ([`caddyserver/caddy` releases](https://github.com/caddyserver/caddy/releases)).
  - **`v2.11.8` (Nov 3, 2026) & Late-2026 Maintenance**: Shipped round-two idle-timeout precedence fixes (`#8121`, `#8125`, `#8145`, `#8178`, `#8284`), ECH retry-config responses (`#8142`), ECH public-name TLS policy preservation (`#8156`), `client_auth` `request`/`verify_if_given` fixes (`#8251`), and a subsequent fix (`#8352`) for a `v2.11.8` regression on PHP/trailing-slash directory indexes ([`caddyserver/caddy` releases](https://github.com/caddyserver/caddy/releases), [mirror release notes](https://github.com/alexandzors/caddy/releases)).

## Key Standards, Protocols & TLS Capabilities

### 1. Automatic HTTPS, Multi-Issuer Fallback & ACME ARI (RFC 9773)

- **Multi-CA Resilience**: Caddy defaults to Let's Encrypt with automatic fallback to ZeroSSL (and an internal local PKI at `pki/authorities/local` for `localhost`, IP addresses, and internal hostnames), testing storage writability/capacity before starting ACME transactions to avoid cluster lock contention ([Caddy Automatic HTTPS](https://caddyserver.com/docs/automatic-https)).
- **Default-On ACME Renewal Information (RFC 9773)**: Caddy enables **ARI** automatically with zero configuration, polling the CA's `renewalInfo` endpoint (`GET {directory.renewalInfo}/{ARI-CertID}`) so mass-revocation events or shortening certificate lifetimes trigger early automated renewal—unlike Kubernetes `cert-manager`, which still lacked native ARI support as of late 2026 (tracking `cert-manager#6010`) ([ARI Readiness Guide](https://fixmycert.com/guides/ari-readiness/)).

### 2. Automated Encrypted ClientHello (ECH)

- Caddy automates the full ECH lifecycle when configured with a DNS provider module and an `ech <public-name>` global option: generating ECH keys, publishing HTTPS DNS records, rotating keys with metadata sidecars to avoid hammering DNS APIs on reload, and coordinating ECH configs across clustered Caddy instances ([Caddy Automatic HTTPS](https://caddyserver.com/docs/automatic-https)).
- Late-2026 `v2.11` patches added **ECH retry configs** on rejection (`#8142`) so clients holding stale DNS ECH keys recover cleanly, and fixed TLS policy isolation when an ECH public name also has its own site block (`#8156`) ([release notes](https://github.com/alexandzors/caddy/releases)).

### 3. RFC 10036 `Incremental: ?1` & Streaming Proxy Semantics

- Starting in `v2.11.7`, Caddy implements **RFC 10036 (`Incremental`)** (`#8020`): when an upstream returns `Incremental: ?1`, `reverse_proxy` flushes immediately (equivalent to `flush_interval -1`) and `encode` streams without buffering—ideal for SSE, LLM token streaming, and Mercure. If explicit `request_buffers` or `response_buffers` prevent incremental forwarding, Caddy returns `501 Not Implemented` with an optional `Proxy-Status` header (`proxy_status_name`) rather than silently buffering ([`caddyserver/caddy` releases](https://github.com/caddyserver/caddy/releases)).

## 2026 Security Advisories & Failure Modes

| Advisory / CVE                                                                                            | Affected Versions      | Fixed In      | Root Cause & Operational Impact                                                                                                                      |
| :-------------------------------------------------------------------------------------------------------- | :--------------------- | :------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------- |
| **[`GHSA-7r4p-vjf4-gxv4`](https://github.com/caddyserver/caddy/security/advisories/GHSA-7r4p-vjf4-gxv4)** | `v2.11.1` (Mar 2026)   | Post-`2.11.1` | `forward_auth` `copy_headers` did not strip client-supplied headers, risking identity-header spoofing if upstream auth didn't overwrite every header |
| **[`CVE-2026-52844`](https://www.sentinelone.com/vulnerability-database/cve-2026-52844/)**                | `< 2.11.4` (Windows)   | `2.11.4`      | Divergent `/` vs. `\` path interpretation between matchers (`/private/*`) and `file_server` on Windows (CWE-22 auth bypass)                          |
| **[`CVE-2026-77281`](https://app.opencve.io/cve/?vendor=caddyserver)**                                    | `<= 2.11.3` (CVSS 6.5) | `2.11.4`      | `rewrite` URI ending in literal `?` passed replacement bytes through `buildQueryString` for second placeholder expansion (env/file disclosure)       |
| **[`CVE-2026-92284`](https://app.opencve.io/cve/?vendor=caddyserver)**                                    | `<= 2.11.3` (CVSS 6.9) | `2.11.4`      | `{http.request.body}` placeholder ran unbounded `io.Copy` before request-body limits (memory exhaustion DoS)                                         |
| **[`CVE-2026-92700`](https://app.opencve.io/cve/?vendor=caddyserver)**                                    | `<= 2.11.3` (CVSS 6.3) | `2.11.4`      | `fileHidden()` used case-sensitive `filepath.Match`, bypassing hide rules on case-insensitive filesystems                                            |
| **[`CVE-2026-55458`](https://nvd.nist.gov/vuln/detail/CVE-2026-55458)**                                   | `< 2.11.5` (CVSS 2.9)  | `2.11.5`      | `101 Switching Protocols` early return skipped `removeConnectionHeaders` and hop-by-hop stripping (`Alt-Svc`, `Keep-Alive`, `Proxy-Authenticate`)    |

**Operational Lesson**: Never treat Caddy's `v2.11.x` minor/patch releases as risk-free auto-upgrades on streaming workloads—`v2.11.6` broke quiet SSE/HTTP/2 streams and `v2.11.8` regressed trailing-slash PHP directory indexes. Pin explicit patched versions (`>= v2.11.8` plus any post-`8352` fix if serving PHP/index files) and run an integration test covering SSE, WebSocket upgrades, and `forward_auth` header stripping before rolling to production.

## Comparison vs. Envoy Gateway, Cilium, Traefik & Cloudflare Pingora

| Dimension                     | Caddy (`v2.11.8`)                                                         | Traefik (`v3.7`)                                   | Envoy Gateway (`v1.9`)                                 | Cilium Gateway API (`v1.20`)             | Cloudflare Pingora (`0.9.1`)              |
| :---------------------------- | :------------------------------------------------------------------------ | :------------------------------------------------- | :----------------------------------------------------- | :--------------------------------------- | :---------------------------------------- |
| **Language / Runtime**        | Go (`1.26+`, GC)                                                          | Go (GC)                                            | C++ (Envoy) + Go control plane                         | eBPF + Envoy data plane                  | Rust (Tokio, non-GC)                      |
| **Automatic TLS / ARI / ECH** | **Best-in-class** (default-on ARI RFC 9773 + automated ECH + multi-CA)    | ACME built-in; weaker ECH/ARI automation           | Delegates to `cert-manager` (no native ARI yet)        | Delegates to `cert-manager`              | Library (bring your own ACME/TLS)         |
| **Kubernetes Gateway API**    | **Weak** (standard Ingress only; lacks production Gateway CRDs/gRPC/OIDC) | Full Gateway API + Ingress                         | Full Gateway API + AI Gateway + `ext_authz`            | Native eBPF + Gateway API + BGP L2/L3    | Not a K8s controller (proxy framework)    |
| **Streaming / SSE / H3**      | HTTP/1–2–3 + RFC 10036 `Incremental: ?1`                                  | HTTP/1–2–3                                         | HTTP/1–2–3 + gRPC/ext-proc                             | HTTP/1–2–3 + eBPF socket LB              | Custom Rust async streaming               |
| **Best Fit**                  | Single-host / VM / homelab edge proxy, dev HTTPS, zero-ops TLS/ECH        | Mixed Docker/K8s teams migrating off Ingress NGINX | Multi-tenant K8s API/AI Gateway with ReBAC/`ext_authz` | Talos bare-metal K8s with CNI + BGP + L7 | Ultra-high-throughput custom Rust proxies |

## Cross-Platform, Wasm & Android Implications

- **Cross-Platform Portability**: Caddy builds to static Go binaries across Linux, macOS, Windows, FreeBSD, Plan 9, and even Android (`AppDataDir()` explicitly maps Android to `$HOME/caddy` and respects XDG paths on Unix) ([`pkg.go.dev/github.com/caddyserver/caddy/v2`](https://pkg.go.dev/github.com/caddyserver/caddy/v2)).
- **Windows Path Hygiene**: Because Windows accepts `\` as a path separator, any Windows deployment must run `>= v2.11.4` and avoid relying solely on path-scoped matchers for filesystem confidentiality (`CVE-2026-52844`).
- **Wasm Extensibility**: Unlike Envoy (Proxy-Wasm) or Traefik (Yaegi/Wasm plugins), Caddy's primary extension model remains compile-time Go modules via `xcaddy`, which avoids runtime interpreter overhead and keeps binaries self-contained, at the cost of requiring a rebuild to add plugins.

## Relevance to `developing-today/code` (`fleet`, Talos, Homelab, `Launchpad`, `id`)

1. **Homelab & Non-K8s Edge (Threadripper / XCP-ng / Bare Metal)**: Use **Caddy `v2.11.8+`** (built reproducibly via Nix + `xcaddy` with the Cloudflare DNS-01 module) as the default TLS/ECH edge reverse proxy for standalone services, devboxes, and homelab admin UIs where Kubernetes Gateway API overhead isn't warranted. Enable **ECH** with Cloudflare DNS and take advantage of default-on **ACME ARI (RFC 9773)** for zero-touch emergency cert rotation.
2. **Talos Kubernetes North-South Ingress**: Do **not** use `caddy-ingress-controller` as the post-Ingress-NGINX replacement on Talos clusters; stick with **Cilium Gateway API** or **Envoy Gateway** (paired with Authentik/Authelia `ext_authz` and SPIRE/cert-manager) for full Gateway API CRDs, gRPC routing, and ReBAC/OIDC integration.
3. **`Launchpad` & `id` Streaming Endpoints**: When proxying SSE or MCP/agent streaming responses through Caddy, emit `Incremental: ?1` (RFC 10036) from upstream Rust services so Caddy `v2.11.7+` streams immediately without custom `flush_interval -1` Caddyfile hacks, and always strip untrusted client identity headers before `forward_auth`.

## Primary Citations & References

1. [Caddy Releases (`caddyserver/caddy`)](https://github.com/caddyserver/caddy/releases) — Official `v2.11.6`, `v2.11.7`, and `v2.11.8` release notes (RFC 10036 `Incremental`, CertMagic handshake speedup, idle-timeout fixes, PHP index fix `#8352`).
2. [Caddy Automatic HTTPS Documentation](https://caddyserver.com/docs/automatic-https) — Multi-CA fallback (Let's Encrypt/ZeroSSL), local PKI, ECH automation, cluster coordination, and DNS key rotation.
3. [ARI Readiness Guide — ACME Renewal Information (RFC 9773)](https://fixmycert.com/guides/ari-readiness/) — Default-on ARI support in Caddy vs. `cert-manager#6010` gap.
4. [Open Source Insights — `github.com/caddyserver/caddy/v2`](https://deps.dev/go/github.com%2Fcaddyserver%2Fcaddy%2Fv2/v2.11.7) — Verified `v2.11.6` (Sep 30, 2026), `v2.11.7` (Oct 3, 2026), and `v2.11.8` (Nov 3, 2026) module timestamps.
5. [Go Packages — `github.com/caddyserver/caddy/v2`](https://pkg.go.dev/github.com/caddyserver/caddy/v2) — `v2.11.0` API additions (`BufferedLog`, `ClearLastConfigIfDifferent`) and cross-platform `AppDataDir` behavior.
6. [GitHub Security Advisory `GHSA-7r4p-vjf4-gxv4`](https://github.com/caddyserver/caddy/security/advisories/GHSA-7r4p-vjf4-gxv4) — `forward_auth` `copy_headers` client-header stripping issue.
7. [OpenCVE — Caddyserver Vulnerabilities](https://app.opencve.io/cve/?vendor=caddyserver) — `CVE-2026-55458`, `CVE-2026-92284`, `CVE-2026-92700`, and `CVE-2026-77281` technical details and CVSS scores.
8. [NVD — `CVE-2026-55458`](https://nvd.nist.gov/vuln/detail/CVE-2026-55458) — RFC 7230 §6.1 hop-by-hop header leak on `101 Switching Protocols`.
9. [SentinelOne — `CVE-2026-52844`](https://www.sentinelone.com/vulnerability-database/cve-2026-52844/) — Windows `/` vs. `\` path-matcher auth bypass fixed in `v2.11.4`.
10. [Caddy `v2.11` TLS & ECH Patch Notes (`alexandzors/caddy` mirror)](https://github.com/alexandzors/caddy/releases) — ECH retry configs (`#8142`), site TLS policy preservation (`#8156`), and `client_auth` fixes (`#8251`).
11. [Kubernetes Ingress NGINX Retirement & Gateway API Transition](https://yusmpgroup.com/blog/what-is-an-api-gateway) — March 31, 2026 community Ingress NGINX retirement.
12. [Kubernetes Dashboard Discussion `#9932`](https://github.com/kubernetes-retired/dashboard/discussions/9932) — Caddy Kubernetes controller Gateway API/gRPC/OIDC limitations.
