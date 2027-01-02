# Pomerium `v0.31` to `v0.34` (2025–2026): Identity-Aware Proxy, PPL & MCP Tool-Level AuthZ, Upstream OAuth Bridging, Raft Databroker, Gateway API, and Comparison vs. Teleport, Envoy Gateway & Cloudflare Access

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Tracking Issue**: `Refs #20785`
- **Target Projects**: `fleet`, `id`, `launchpad`, Talos Kubernetes & homelab Zero Trust ingress / MCP gateways
- **Last Verified**: 2027-01-02
- **Status**: Active research reference (static audit complete; producer-side)

## Executive Summary

**Pomerium** is an Envoy-backed, identity- and context-aware Zero Trust access proxy that terminates TLS, authenticates users against an OIDC IdP, evaluates declarative **Pomerium Policy Language (PPL)** rules on every request, and forwards signed identity assertions (`X-Pomerium-Assertion` JWTs) to internal HTTP, TCP/UDP, SSH, Kubernetes (`kubectl`), and **Model Context Protocol (MCP)** services without requiring a VPN. Across **`v0.31`** (November 2025), **`v0.32`** (January 2026), and late-2026 hardening through **`v0.34`**, Pomerium expanded rapidly into **agentic/MCP access control** — adding downstream OAuth 2.1 refresh-token sessions, transparent upstream OAuth bridging (`RFC 9728` auto-discovery and pre-registered apps) with strict External/Internal token isolation, and per-tool `mcp_tool` authorization in PPL — while hardening its Raft/file/Postgres databroker and patching a downstream-client DoS vulnerability (`GHSA-pj2c-mjp8-p2m9`).

For `developing-today/code`, Pomerium occupies a pragmatic middle ground between full privileged-access suites like [Teleport 18–19](./teleport-18-to-19-dec-2026-identity-aware-access-proxy-machine-id-spiffe-mcp-tool-rbac-cve-2026-144488-150025-agpl-vs-enterprise-and-vs-boundary-tailscale-for-fleet-and-homelab-2026.md) and DIY [Envoy Gateway](./envoy-gateway-16-to-191-and-ai-gateway-2025-2026-cve-2026-47775-sds-timeout-ext-authz-and-policy-merging-vs-cilium-and-istio-on-talos-2026.md) + [Authelia/Authentik](./authentik-202611-and-authelia-43920-2025-2026-oidc-passkey-android-apk-key-hash-envoy-ext-authz-cve-2026-48794-and-vs-keycloak-zitadel-for-talos-and-fleet-2026.md) `ext_authz` wiring — though operators must audit the **`v0.34` official binary licensing change** before standardizing on upstream prebuilt images.

## Architecture & 2025–2026 Evolution (`v0.31` → `v0.34`)

Pomerium runs either as a single all-in-one binary or split into four services (**Proxy** on Envoy, **Authenticate**, **Authorize**, and **Databroker**). The **Databroker** holds authoritative session, user, and route state (removing cookie-size limits and stale group membership), with local streaming caches in `Authorize` ([Persistence & Data Storage](https://www.pomerium.com/docs/internals/data-storage)).

| Release | Date | Key Architectural & Security Changes |
| :--- | :--- | :--- |
| **`v0.31`** | Nov 19, 2025 | Self-healing file-based databroker (`file:///var/pomerium/databroker`), fine-grained zero-downtime health checks, and initial MCP support in Pomerium Zero ([v0.31 announcement](https://www.pomerium.com/blog/announcing-pomerium-v031)). |
| **`v0.32.0`** | Jan 30, 2026 | Native SSH migrated from OAuth device-code to standard **OAuth Authorization Code flow** + reverse tunnel/port-forward improvements; **Hosted Authenticate Service** (zero-IdP quickstart); automated **MCP OAuth refresh-token** support; expanded DNS resolver/timeout tuning; gRPC `channelz` debug endpoint ([v0.32 announcement](https://www.pomerium.com/blog/announcing-pomerium-v032)). |
| **Late-2026 Hardening** | Nov 2026 | Fixed **`GHSA-pj2c-mjp8-p2m9`** (performance degradation / DoS from high counts of unique downstream clients / bot traffic); fixed Envoy readiness admin socket & memory leaks (`#7029`, `#7030`); fixed unused MCP tracer provider goroutine/memory leak on config reload (`#7043`); fixed Raft-clustered databroker health checks using startup probes (`#7066`); rejected configs where `address == grpc_address` ([GitHub Releases](https://github.com/pomerium/pomerium/releases)). |
| **`v0.34`** | Late 2026 | **Breaking licensing change for official Pomerium Core binaries** — evaluate source-build vs. official binary license terms before upgrading production clusters ([GitHub Releases](https://github.com/pomerium/pomerium/releases)). |

## MCP Gateway, Upstream OAuth Bridging & PPL Tool-Level AuthZ

Pomerium's late-2026 MCP architecture is documented in [MCP Support](https://www.pomerium.com/docs/capabilities/mcp), [MCP Full Reference](https://www.pomerium.com/docs/capabilities/mcp/reference), [Delegate MCP Access to an LLM](https://www.pomerium.com/docs/capabilities/mcp/delegate-mcp-to-llm), and [Limit MCP Tool Calling](https://www.pomerium.com/docs/capabilities/mcp/limit-mcp-tools):

1. **External (`TE`) vs. Internal (`TI`) Token Isolation**: Downstream MCP clients and LLM backends only receive a Pomerium-issued External Bearer Token (`TE`). Pomerium independently acquires, caches, and auto-refreshes upstream OAuth Internal Tokens (`TI`) via pre-registered credentials or `RFC 9728` Protected Resource Metadata auto-discovery, injecting `TI` on proxied calls so external clients and LLMs never touch upstream credentials.
2. **Per-User Discovery & Delegation**: Routes marked `mcp: client` expose `/.pomerium/mcp/routes` for discovering connected upstream MCP servers and `/.pomerium/mcp/connect?redirect_url=...` to hydrate per-user OAuth consent independently. URL-based OAuth Client ID Metadata Documents are gated by an explicit allowed-domain list.
3. **Fine-Grained `mcp_tool` Authorization in PPL**: [Pomerium Policy Language (PPL)](https://www.pomerium.com/docs/internals/ppl) evaluates `allow` and `deny` rules where **`deny` always takes precedence**. The `mcp_tool` string matcher (`is`, `in`, `starts_with`, `not_in`) inspects the `name` field of MCP `tools/call` payloads, and `authorize_log_fields` records `mcp-method`, `mcp-tool`, and `mcp-tool-parameters` for every agent invocation.
4. **Critical PPL Gotcha**: **`mcp_tool` evaluates to `false` on non-`tools/call` methods** (such as `tools/list` or `resources/list`). Placing `mcp_tool` inside `allow` breaks discovery; always keep identity checks under `allow` and enforce tool blocklists (`in`/`starts_with`) or allowlists (`not_in`) under `deny`.

## Kubernetes Integration, Failure Modes & Trade-Offs

- **Gateway API & `PolicyFilter` CRD**: Pomerium supports Kubernetes Gateway API (`gateway.networking.k8s.io/v1` `Gateway` + `HTTPRoute`) paired with `gateway.pomerium.io/v1alpha1` `PolicyFilter` ([Gateway API docs](https://www.pomerium.com/docs/deploy/k8s/gateway-api)). Routes without an explicit `PolicyFilter` are **denied by default**. Current documented gaps: HTTPS-only listeners, `HTTPRoute` only (no `GRPCRoute`), no `HTTPHeaderMatch`, and no `HTTPHeaderFilter.add` (only `set`).
- **Zero Trust `kubectl` Access**: Proxies the Kubernetes API server using Kubernetes user impersonation backed by IdP SSO via `pomerium-cli`, eliminating static kubeconfig tokens ([Zero Trust Kubernetes guide](https://www.pomerium.com/blog/how-to-achieve-zero-trust-in-kubernetes-with-pomerium)).
- **Operational Failure Modes**:
  - **Split-Service Upgrade Order**: Proxy services must be upgraded **before** Authorize services, and MCP upgrades may invalidate previously issued MCP access/refresh tokens requiring client re-authorization.
  - **Databroker HA Selection**: In-memory and file backends are strictly single-instance; production multi-replica clusters require **PostgreSQL** (recommended dedicated instance) or clustered **Raft** (with `>=` late-2026 startup-probe fix `#7066`).
  - **Rego vs. PPL**: Pomerium supports OPA Rego as an escape hatch, but explicitly warns against mixing or misconfiguring Rego when PPL covers the policy.
  - **Cross-Platform / Android / Wasm**: Server-side Go + Envoy proxy (`x86_64`/`arm64`); browser/Android clients authenticate via standard OIDC/OAuth 2.1 web flows or `pomerium-cli` TCP/UDP tunnels without native Wasm embedding.

## Comparative Fit for `developing-today/code`

| Platform | Primary Strength | MCP / Agentic AuthZ | Licensing & Trade-Offs |
| :--- | :--- | :--- | :--- |
| **Pomerium (`v0.31`–`v0.34`)** | Clientless Zero Trust proxy (HTTP, SSH, `kubectl`, TCP/UDP) + PPL + Envoy | Native MCP gateway, `TE`/`TI` upstream OAuth bridging, `mcp_tool` PPL deny/allowlists, audit logs | Audit **`v0.34` official binary licensing change**; Gateway API lacks `GRPCRoute` |
| **[Teleport 18–19](./teleport-18-to-19-dec-2026-identity-aware-access-proxy-machine-id-spiffe-mcp-tool-rbac-cve-2026-144488-150025-agpl-vs-enterprise-and-vs-boundary-tailscale-for-fleet-and-homelab-2026.md)** | Full PAM + SPIFFE Machine ID + session recording | MCP tool RBAC in Teleport 18–19 | AGPLv3 vs. Enterprise feature boundary; heavier footprint |
| **[Envoy Gateway](./envoy-gateway-16-to-191-and-ai-gateway-2025-2026-cve-2026-47775-sds-timeout-ext-authz-and-policy-merging-vs-cilium-and-istio-on-talos-2026.md) + [Authelia/Authentik](./authentik-202611-and-authelia-43920-2025-2026-oidc-passkey-android-apk-key-hash-envoy-ext-authz-cve-2026-48794-and-vs-keycloak-zitadel-for-talos-and-fleet-2026.md)** | Full Gateway API (`GRPCRoute`, traffic splitting) + FOSS IdP | Requires custom `ext_authz` / [AuthZEN](./openid-authzen-10-final-jan-2026-coaz-mcp-obligations-and-rfc8693-spiffe-pep-pdp-architecture-with-envoy-gateway-spicedb-openfga-and-cerbos-on-talos-2026.md) + [SpiceDB](./spicedb-1572-and-1580-dec-2026-ghsa-4342-cache-collision-signal-query-planner-batched-lookup-and-pg-crdb-hardening-for-fleet-and-id-2026.md) | More moving parts, no built-in upstream MCP OAuth token broker |
| **[Cloudflare Tunnel & Access](./cloudflare-tunnel-cloudflared-2026-12-2-ml-dsa-44-post-quantum-url-normalization-access-for-infrastructure-and-k8s-talos-ingress-for-fleet-and-homelab-2026.md)** | Zero inbound firewall ports + PQ ML-DSA-44 + edge DDoS | Edge-enforced OAuth/Access | Managed SaaS edge dependency; less customizable local MCP token bridging |

### Concrete Relevance to `fleet`, `launchpad` & Homelab

1. **MCP Gateway Pattern for `fleet` & `launchpad`**: Pomerium's `TE`/`TI` token split (LLM/client sees only `TE`, gateway manages `RFC 9728` upstream OAuth `TI` + `mcp_tool` `deny: not_in` allowlists + structured tool-call audit logs) is a clean reference architecture for securing internal MCP servers on Talos Kubernetes—whether deployed directly via Pomerium or replicated over Envoy Gateway + SpiceDB/AuthZEN.
2. **Audit `v0.34` Binary License Before Pinning**: Verify the exact `v0.34` official binary license terms vs. building from source in Nix before adopting Pomerium Core on `fleet` or homelab clusters.
3. **Use Dedicated Postgres Databroker on CNPG**: If deploying Pomerium in HA on Talos, back the Databroker with a dedicated CloudNativePG database rather than single-instance file storage.

## Related Research Catalog Entries

- [Teleport 18 to 19: Identity-Aware Access Proxy, SPIFFE Machine ID & MCP Tool RBAC](./teleport-18-to-19-dec-2026-identity-aware-access-proxy-machine-id-spiffe-mcp-tool-rbac-cve-2026-144488-150025-agpl-vs-enterprise-and-vs-boundary-tailscale-for-fleet-and-homelab-2026.md)
- [Envoy Gateway 1.6 to 1.9.1 & AI Gateway: `ext_authz` & Policy Merging on Talos](./envoy-gateway-16-to-191-and-ai-gateway-2025-2026-cve-2026-47775-sds-timeout-ext-authz-and-policy-merging-vs-cilium-and-istio-on-talos-2026.md)
- [Authentik 2026.11 & Authelia 4.39.20: OIDC, Passkeys & Envoy `ext_authz`](./authentik-202611-and-authelia-43920-2025-2026-oidc-passkey-android-apk-key-hash-envoy-ext-authz-cve-2026-48794-and-vs-keycloak-zitadel-for-talos-and-fleet-2026.md)
- [Cloudflare Tunnel (`cloudflared` 2026.12.2): ML-DSA-44 & Access for Infrastructure on Talos](./cloudflare-tunnel-cloudflared-2026-12-2-ml-dsa-44-post-quantum-url-normalization-access-for-infrastructure-and-k8s-talos-ingress-for-fleet-and-homelab-2026.md)
- [OpenID AuthZEN 1.0 Final: CoAz, MCP Obligations & SPIFFE PEP/PDP Architecture](./openid-authzen-10-final-jan-2026-coaz-mcp-obligations-and-rfc8693-spiffe-pep-pdp-architecture-with-envoy-gateway-spicedb-openfga-and-cerbos-on-talos-2026.md)
- [SpiceDB 1.57.2 & 1.58.0: Query Planner, Batched Lookup & Hardening](./spicedb-1572-and-1580-dec-2026-ghsa-4342-cache-collision-signal-query-planner-batched-lookup-and-pg-crdb-hardening-for-fleet-and-id-2026.md)

## Sources

- [Pomerium GitHub Releases (`v0.32`–`v0.34`, `GHSA-pj2c-mjp8-p2m9`, Raft & MCP Fixes)](https://github.com/pomerium/pomerium/releases)
- [Announcing Pomerium v0.31 (Nov 19, 2025)](https://www.pomerium.com/blog/announcing-pomerium-v031)
- [Announcing Pomerium v0.32 (Jan 30, 2026)](https://www.pomerium.com/blog/announcing-pomerium-v032)
- [Pomerium Docs — Pomerium Policy Language (PPL)](https://www.pomerium.com/docs/internals/ppl)
- [Pomerium Docs — Model Context Protocol (MCP) Support](https://www.pomerium.com/docs/capabilities/mcp)
- [Pomerium Docs — MCP Full Reference](https://www.pomerium.com/docs/capabilities/mcp/reference)
- [Pomerium Docs — Delegate MCP Access to an LLM](https://www.pomerium.com/docs/capabilities/mcp/delegate-mcp-to-llm)
- [Pomerium Docs — Limit MCP Tool Calling](https://www.pomerium.com/docs/capabilities/mcp/limit-mcp-tools)
- [Pomerium Docs — Persistence & Data Storage (Databroker)](https://www.pomerium.com/docs/internals/data-storage)
- [Pomerium Docs — Kubernetes Gateway API & `PolicyFilter`](https://www.pomerium.com/docs/deploy/k8s/gateway-api)
- [How To Achieve Zero Trust In Kubernetes With Pomerium](https://www.pomerium.com/blog/how-to-achieve-zero-trust-in-kubernetes-with-pomerium)
- [`github.com/pomerium/pomerium/config` Go Package Docs (Dec 2026)](https://pkg.go.dev/github.com/pomerium/pomerium/config)
