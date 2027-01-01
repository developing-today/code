# CNCF SPIFFE & SPIRE (`1.13.0` – `1.15.2+`, 2025–2026): ML-DSA & `X25519MLKEM768` Post-Quantum SVIDs, ~2× OPA Partial-Eval Policy Speedup, `http_challenge` SSRF Hardening, and Trade-Offs vs. IETF WIMSE, UCAN 1.0 & OAuth DPoP for `id` and `fleet`

- **Catalog Lane**: Research Library Lane 2 — Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Tracking Reference**: `Refs #20785`
- **Research Date**: `2026-12-30`
- **Scope**: CNCF Graduated **SPIFFE** (Secure Production Identity Framework for Everyone) & **SPIRE** `1.13.0` (Aug 2025) through `1.15.2+` (Oct–Dec 2026); **ML-DSA** post-quantum signatures for X.509-SVID and JWT-SVID credentials; migration of `RequirePQKEM` TLS policy to standardized **`X25519MLKEM768`** (`#6703`); ~2× faster OPA Rego policy evaluation via partial evaluation (`#6633`); `http_challenge` node attestor SSRF remediation; automatic agent rebootstrap (`#5892`) & `k8s_configmap`/`gcp_cloudstorage`/`aws_s3` bundle publishers; X.509-SVID mTLS vs. JWT-SVID bearer replay risk; architectural comparison against IETF WIMSE, UCAN 1.0, OAuth DPoP, and ACME/Let's Encrypt for `fleet`, `id`, and `Launchpad`.

---

## 1. Executive Assessment

**SPIFFE** defines a vendor-neutral cryptographic workload identity standard (`spiffe://<trust-domain>/<workload-path>`) delivered via short-lived **X.509-SVIDs** (for mTLS) or **JWT-SVIDs** (for L7/HTTP/gRPC boundaries) over a local Workload API socket, and **SPIRE** is its CNCF Graduated reference runtime ([SPIFFE Official Site](https://spiffe.io/), [Aembit SPIFFE/SPIRE 2026 Guide](https://aembit.io/blog/spiffe-and-spire-your-questions-answered/)). Between August 2025 and December 2026 (`1.13.0` → `1.15.2+`), SPIRE matured along three axes directly relevant to `developing-today/code`'s multi-cloud `fleet` and `id` architecture:

1. **Cryptographic Agility & Standardized Post-Quantum Support**: SPIRE now supports **ML-DSA** signatures for both X.509-SVID and JWT-SVID credentials—allowing workloads to retain identical `spiffe://` URIs while migrating from ECDSA to ML-DSA—and upgraded its `RequirePQKEM` agent-to-server TLS policy from draft `x25519Kyber768Draft00` to standardized **`X25519MLKEM768`** (`#6703`) ([SPIFFE Official Site](https://spiffe.io/), [SPIRE CHANGELOG.md](https://github.com/spiffe/spire/blob/main/CHANGELOG.md), [IETF `draft-uppalapati-wimse-pq-agent-identity-01`](https://www.ietf.org/archive/id/draft-uppalapati-wimse-pq-agent-identity-01.html)).
2. **Control-Plane Scalability & Resilience (`1.13`–`1.15`)**: SPIRE added **automatic agent rebootstrap** when a server CA becomes invalid (`#5892`), periodic expired-agent purging (`#6152`), attested-node RPC caching (`#6176`), `UpstreamAuthority.SubscribeToLocalBundle` streaming (`#6090`), `k8s_configmap`/`gcp_cloudstorage`/`aws_s3` bundle publisher refresh hints (`#6276`), file-sourced join tokens (`#6330`), and **~2× faster OPA Rego policy evaluation** via partial evaluation (`#6633`) ([SPIRE CHANGELOG.md](https://github.com/spiffe/spire/blob/main/CHANGELOG.md)).
3. **Hardening Against Attestation & Cache Edge Cases**: Late-2026 releases patched an **SSRF vulnerability in the `http_challenge` server node attestor plugin** (which previously allowed an unauthenticated attacker to redirect `spire-server` to issue a GET request and leak the first 64 bytes of the response), fixed JWT-SVID cache staleness when entry IDs change (`#6501`), and fixed key disposal in the `aws_kms` KeyManager plugin (`#6525`).

**Bottom Line for `developing-today/code`**:

- **Use SPIFFE/SPIRE (`1.15.2+`) for `fleet` east-west service-to-service mTLS and multi-cloud workload attestation** (Talos Linux Kubernetes pods, GCP/Cloudflare federation, and OpenBao secret brokering), preferring **X.509-SVIDs** everywhere mTLS can run end-to-end.
- **Do NOT use SPIFFE/SPIRE for offline user-to-user P2P capabilities in `id`**: SPIFFE relies on centralized trust-domain CAs and online node attestation. Keep **`id`'s local-first offline authorization on UCAN 1.0 / Meadowcap** ([UCAN 1.0 Delegation & Invocation](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md), [Meadowcap vs. Keyhive & UCAN](./meadowcap-capabilities-vs-keyhive-and-ucan-for-id.md)), and bridge `fleet` backend workloads to HTTP/L7 edge boundaries via **IETF WIMSE** ([IETF WIMSE vs. SPIFFE & UCAN](./ietf-wimse-2025-2026-wit-wpt-http-signatures-aims-and-gnap-rfc9635-rfc9767-vs-spiffe-and-ucan-for-id-and-fleet-2026.md)) and **OAuth DPoP** ([OAuth DPoP RFC 9449](./oauth-dpop-rfc9449-fapi-20-and-atproto-sender-constrained-tokens-2025-2026-nonce-rotation-browser-storage-paradox-and-edge-mobile-binding-for-id-launchpad-and-fleet-2026.md)).

---

## 2. SPIRE Release Evolution (`1.13.0` – `1.15.2+`, 2025–2026)

| Version / Milestone                      | Date         | Key Changes & Operational Impact                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| ---------------------------------------- | ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`1.13.0` – `1.13.1`**                  | Aug–Sep 2025 | Automatic agent rebootstrap on invalid server CA (`#5892`); periodic expired-agent purging (`#6152`); `k8s_configmap` BundlePublisher (`#6105`) & refresh hints for `aws_s3`/`gcp_cloudstorage`/`k8s_configmap` (`#6276`); `UpstreamAuthority.SubscribeToLocalBundle` streaming RPC (`#6090`); attested-node caching (`#6176`); ARM64 integration tests (`#6059`); OIDC Discovery Provider file-based trust bundles (`#6025`) ([SPIRE CHANGELOG.md](https://github.com/spiffe/spire/blob/main/CHANGELOG.md)).                        |
| **`1.14.0` – `1.14.1`**                  | Jan 2026     | `spire-agent` file-sourced join tokens (`#6330`); caller-path filtering in `spire-server` Rego authorization policies (`#6320`); absolute X.509 CA expiration metric (`#6303`); JWT-SVID cache keyed by server-returned SPIFFE ID (`#6501`); `aws_kms` KeyManager key-disposal fix (`#6525`); cgroup `root == /` ignore fix for k8s/docker workload attestors (`#6462`).                                                                                                                                                             |
| **`1.15.1` – `1.15.2` & Late-2026 Main** | Oct–Dec 2026 | **`RequirePQKEM` migrated to standardized `X25519MLKEM768`** (`#6703`); **~2× faster OPA policy evaluation** via partial evaluation (`#6633`); **`http_challenge` node attestor SSRF fix**; Go `1.26.3` → `1.26.9` & `google.golang.org/grpc v1.84.0` dependency hardening; `spire-controller-manager` `0.6.3` ([SPIRE CHANGELOG.md](https://github.com/spiffe/spire/blob/main/CHANGELOG.md), [Kuma Changelog](https://kuma.io/docs/changelog/), [Tenable Chainguard 0.6.3](https://www.tenable.com/plugins/cloud-security/493960)). |

---

## 3. Protocol Architecture, Post-Quantum Migration & Failure Modes

### 3.1 SPIFFE IDs, SVID Formats & The Bearer-Replay Hazard

A SPIFFE ID is a strict URI (`spiffe://<trust-domain>/<workload-path>`, ≤ 2,048 bytes, no query/fragment/port/userinfo, no trailing slash or `.`/`..` segments) ([Aembit 2026 Guide](https://aembit.io/blog/spiffe-and-spire-your-questions-answered/)). Workloads retrieve short-lived credentials over the local Unix-domain-socket **Workload API** without ever storing static bootstrap secrets:

- **X.509-SVID (Preferred)**: Short-lived leaf certificate carrying the SPIFFE ID in the SAN URI extension, rotated automatically by `spire-agent` for mutual TLS. Because possession of the private key is proven during every TLS handshake, intercepted certificates cannot be replayed.
- **JWT-SVID (L7 Fallback Only)**: Audience-scoped bearer JWT for HTTP/gRPC hops traversing L7 load balancers where end-to-end mTLS terminates. **Failure Mode**: Any intermediary or compromised proxy that captures a JWT-SVID can replay it until expiration; SPIFFE explicitly recommends X.509-SVIDs wherever possible and short TTLs when JWT-SVIDs are unavoidable.

### 3.2 Post-Quantum Cryptography (`ML-DSA` & `X25519MLKEM768`)

SPIFFE's URI-based identity decouples _who_ a workload is from _which_ signature algorithm signs its SVID. In 2026, SPIRE operationalized two PQ upgrades:

- **Hybrid PQ Transport (`X25519MLKEM768`)**: `RequirePQKEM` (`#6703`) protects agent-to-server CSR/SVID exchanges against harvest-now-decrypt-later interception using standardized NIST ML-KEM-768 hybrid key exchange.
- **ML-DSA SVIDs**: SPIRE supports ML-DSA signatures for X.509 and JWT SVIDs ([SPIFFE Official Site](https://spiffe.io/)), directly aligning with emerging IETF WIMSE post-quantum workload and AI-agent identity work ([`draft-uppalapati-wimse-pq-agent-identity-01`](https://www.ietf.org/archive/id/draft-uppalapati-wimse-pq-agent-identity-01.html)).

### 3.3 Operational & Security Failure Modes

1. **Node Attestor SSRF (`http_challenge`)**: Unauthenticated attestation endpoints are internet- or VPC-exposed attack surfaces; the `http_challenge` SSRF bug (fixed in late-2026 SPIRE) leaked 64 bytes from arbitrary server-initiated GET requests. Prefer platform-native attestors (`k8s_psat`, `gcp_iit`, `tpm_devid`) over `http_challenge` and keep SPIRE on `1.15.2+`.
2. **CA Expiry / Split-Brain Outages**: Historically, an expired or rotated server CA could strand agents until manual intervention; `1.13.0`'s automatic `rebootstrapMode` (`#5892`) and `1.14`'s absolute X.509 CA expiration metric (`#6303`) close this operational cliff, but operators must still monitor `agent_ttl` vs. `ca_ttl` alignment (`#6178`).
3. **AI Agent / MCP / A2A Token Passthrough**: Recent 2025–2026 MCP/A2A security analyses emphasize pairing rotating **SPIFFE/SPIRE mTLS** workload identities with audience-bound OAuth 2.1 tokens and OpenBao dynamic leases—strictly forbidding static `.env` admin tokens or unattenuated token passthrough across agent hops ([Securing AI Agents: MCP & A2A](https://blog.muralikannan.com/securing-ai-agents-for-production-mcp-a2a-security-architecture/)).

---

## 4. Comparison: SPIFFE/SPIRE vs. IETF WIMSE, UCAN 1.0, OAuth DPoP & ACME

| Dimension                           | SPIFFE / SPIRE `1.15.2+`                                       | IETF WIMSE (`WIT`/`WPT`)                                                 | UCAN 1.0 / Meadowcap                                      | OAuth DPoP (`RFC 9449`)                                  | ACME / Let's Encrypt (`RFC 9773`)                                  |
| ----------------------------------- | -------------------------------------------------------------- | ------------------------------------------------------------------------ | --------------------------------------------------------- | -------------------------------------------------------- | ------------------------------------------------------------------ |
| **Primary Domain**                  | East-west service/pod mTLS & multi-cloud workload identity     | L7 HTTP/proxy-traversing proof-of-possession workload tokens             | Local-first, offline-verifiable P2P capability delegation | Sender-constrained user/client OAuth tokens (web/mobile) | Public internet domain/IP TLS server certificates                  |
| **Trust Model**                     | Centralized trust-domain CA + federated trust bundles          | Trust-domain issuer + HTTP Message Signatures (`WPT`)                    | Decentralized self-certifying DIDs / Ed25519 keys         | Authorization server + client key pair                   | Public WebPKI (6-day IP / 45-day domain certs; client EKU removed) |
| **Post-Quantum Status (2026)**      | **`X25519MLKEM768` + ML-DSA SVIDs** in SPIRE                   | PQ agent-identity drafts (`draft-uppalapati-wimse-pq-agent-identity-01`) | Algorithm-agile (`varsig`), Ed25519 default today         | Depends on JWS/TLS layer                                 | WebPKI PQ transition via ACME profiles                             |
| **Offline / Mobile / Wasm Fit**     | Poor (requires local Workload API daemon + online attestation) | Moderate (L7 HTTP verification)                                          | **Excellent** (zero-server offline attenuation)           | Good (mobile/browser key binding)                        | Server-side only                                                   |
| **Role in `developing-today/code`** | **`fleet` internal mTLS, Talos/GCP federation, OpenBao auth**  | `fleet` L7/Cloudflare edge workload-to-workload hops                     | **`id` P2P / Willow / Automerge offline capabilities**    | `id` & `Launchpad` browser/Android user sessions         | Public ingress TLS for `fleet` & `Launchpad`                       |

Cross-references in this catalog:

- [IETF WIMSE (2025–2026): WIT, WPT, HTTP Signatures & GNAP vs. SPIFFE and UCAN](./ietf-wimse-2025-2026-wit-wpt-http-signatures-aims-and-gnap-rfc9635-rfc9767-vs-spiffe-and-ucan-for-id-and-fleet-2026.md)
- [UCAN 1.0 Delegation & Invocation (DAG-CBOR, Varsig, Offline Capabilities)](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md)
- [OAuth DPoP (RFC 9449), FAPI 2.0 & ATProto Sender-Constrained Tokens](./oauth-dpop-rfc9449-fapi-20-and-atproto-sender-constrained-tokens-2025-2026-nonce-rotation-browser-storage-paradox-and-edge-mobile-binding-for-id-launchpad-and-fleet-2026.md)
- [ACME ARI (RFC 9773), `dns-persist-01` & Let's Encrypt 2025–2026 (TLS Client EKU Removal)](./acme-ari-rfc9773-dns-persist-01-and-lets-encrypt-2025-2026-6-day-ip-certs-45-day-lifetimes-tls-client-eku-removal-and-rust-acme-clients-for-fleet-launchpad-and-id-2026.md)

---

## 5. Concrete Recommendations for `developing-today/code` (`fleet`, `id`, `Launchpad`)

1. **Replace Static Service Credentials & Public-CA Client Certs in `fleet`**: With Let's Encrypt removing the TLS Client Auth EKU (documented in [ACME ARI & Let's Encrypt 2025–2026](./acme-ari-rfc9773-dns-persist-01-and-lets-encrypt-2025-2026-6-day-ip-certs-45-day-lifetimes-tls-client-eku-removal-and-rust-acme-clients-for-fleet-launchpad-and-id-2026.md)), **SPIRE `1.15.2+`** with `spire-controller-manager` is the cleanest private mTLS authority for `fleet` workloads on Talos Linux and GCP.
2. **Hardened SPIRE Baseline for `fleet`**:
   - Enable `RequirePQKEM` (`X25519MLKEM768`) on agent-to-server links and evaluate ML-DSA SVIDs on non-latency-critical control paths.
   - Use `k8s_psat` / `gcp_iit` / `tpm_devid` node attestors—disable `http_challenge`.
   - Enable automatic agent rebootstrap (`rebootstrapMode`) and alert on the new absolute X.509 CA expiration metric (`#6303`).
   - Use **X.509-SVIDs** for direct pod/NATS/database mTLS; restrict JWT-SVIDs to short-lived L7 proxy hops or bridge to **WIMSE `WPT`** where proof-of-possession is required across Cloudflare/L7 edges.
3. **Keep Identity Layers Cleanly Separated**: Use **SPIFFE/SPIRE** for infrastructure workloads (`fleet`), **OAuth DPoP / WebAuthn PRF** for user sessions (`id`/`Launchpad`), and **UCAN 1.0 / Meadowcap** for offline local-first P2P delegation (`id`/Willow/Iroh).

---

## 6. Primary Sources

- [SPIFFE Official Site (X.509-SVID, JWT-SVID, ML-DSA & Hybrid PQ Key Exchange)](https://spiffe.io/)
- [SPIRE Upstream `CHANGELOG.md` (`1.13.0` – `1.15.x`, `#6703` `X25519MLKEM768`, `#6633` OPA Partial Eval, `http_challenge` SSRF)](https://github.com/spiffe/spire/blob/main/CHANGELOG.md)
- [Kuma Changelog (SPIRE `1.15.1` → `1.15.2`, Oct 2026)](https://kuma.io/docs/changelog/)
- [IETF `draft-uppalapati-wimse-pq-agent-identity-01`: Post-Quantum Requirements for Software and AI Agent Identity (Oct 27, 2026)](https://www.ietf.org/archive/id/draft-uppalapati-wimse-pq-agent-identity-01.html)
- [Aembit: What Is a SPIFFE Protocol? 2026 Guide (X.509-SVID vs. JWT-SVID Replay Risk)](https://aembit.io/blog/spiffe-and-spire-your-questions-answered/)
- [Tenable / Chainguard Advisory (`spire-controller-manager 0.6.3`, Dec 2026)](https://www.tenable.com/plugins/cloud-security/493960)
- [Securing AI Agents for Production: MCP & A2A Security Architecture (SPIFFE/SPIRE mTLS + OpenBao, Dec 2026)](https://blog.muralikannan.com/securing-ai-agents-for-production-mcp-a2a-security-architecture/)
