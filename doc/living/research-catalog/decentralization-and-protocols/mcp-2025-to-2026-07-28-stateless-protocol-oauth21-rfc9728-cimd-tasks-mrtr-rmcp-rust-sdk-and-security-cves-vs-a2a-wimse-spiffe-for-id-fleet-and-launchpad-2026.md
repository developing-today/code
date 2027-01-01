# Model Context Protocol (`MCP`, `2025-03-26` – `2026-07-28`) & Official Rust SDK (`rmcp`): Stateless Protocol Overhaul, OAuth 2.1 / RFC 9728 / CIMD, Tasks & MRTR, Security CVEs, and Trade-Offs vs. A2A, WIMSE & SPIFFE for `id`, `fleet` & `Launchpad`

- **Catalog Lane**: Research Library Lane 2 — Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Tracking Reference**: `Refs #20785`
- **Research Date**: `2026-12-30`
- **Scope**: **Model Context Protocol (MCP)** specification evolution from `2024-11-05` → `2025-03-26` → `2025-06-18` → `2025-11-25` → **`2026-07-28`** (stateless protocol removing protocol-level sessions/handshake, mandatory `server/discover`, Multi Round-Trip Requests `MRTR`, long-running Tasks, Elicitation, `SEP-2577` deprecations of Sampling/Roots/Logging); **OAuth 2.1 + RFC 9728 Protected Resource Metadata + Client ID Metadata Documents (CIMD)** deprecating Dynamic Client Registration (DCR); **Official Rust SDK (`rmcp` / `rmcp-macros`, Dec 2026)** OAuth & transport hardening; 2025–2026 MCP vulnerability landscape (`CVE-2025-6514`, `CVE-2026-46555`, `CVE-2026-97662`, tool poisoning, DNS rebinding); architectural comparison against A2A over MoQT, IETF WIMSE, SPIFFE/SPIRE, and NATS for `id`, `fleet`, and `Launchpad`.

---

## 1. Executive Assessment

The **Model Context Protocol (MCP)** has evolved rapidly from a stateful JSON-RPC 2.0 stdio/SSE connector (`2024-11-05`) into a **stateless, cloud- and edge-friendly HTTP protocol (`2026-07-28`)** with standardized OAuth 2.1 resource-server discovery and an actively hardened official Rust SDK (**`rmcp`**) ([MCP Specification Index](https://modelcontextprotocol.info/specification/), [MCP `2026-07-28` Authorization Spec](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization), [rmcp on crates.io](https://crates.io/crates/rmcp)). Four late-2025 through December 2026 shifts define production MCP engineering:

1. **The `2026-07-28` Stateless Overhaul**: MCP `2026-07-28` **removed protocol-level sessions and the initialization handshake**, replacing them with per-request version/capability metadata, mandatory `server/discover`, standard HTTP routing headers, response caching, transport-neutral subscriptions, and **Multi Round-Trip Requests (MRTR)** ([MCP Spec History](https://modelcontextprotocol.info/specification/), [rmcp on crates.io](https://crates.io/crates/rmcp)). This eliminates sticky-session load-balancing pain on serverless edges (Cloudflare Workers / Durable Objects) and Kubernetes ingress.
2. **OAuth 2.1 + RFC 9728 + CIMD (Deprecating DCR)**: HTTP MCP servers MUST advertise **OAuth 2.0 Protected Resource Metadata (RFC 9728)** with exact URL matching (§3.3) and support step-up `WWW-Authenticate` scope challenges (RFC 6750 §3.1). As of **`2026-07-28`**, **Dynamic Client Registration (DCR) is deprecated** in favor of **Client ID Metadata Documents (CIMD)** ([MCP Authorization Tutorial](https://modelcontextprotocol.io/docs/2026-07-28/tutorials/security/authorization)).
3. **Long-Running Tasks, Elicitation & `SEP-2577` Pruning**: Experimental **Tasks** (`2025-11-25`, states `working`/`input_required`/`completed`/`failed`/`cancelled` with `tasks/get` and `tasks/result`) and **Elicitation** (JSON Schema form mode & URL mode) replace ad-hoc long-lived SSE hangs, while **`SEP-2577`** formally deprecated **Sampling**, **Roots**, and **Logging** for future removal ([MCP Tasks Spec](https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/tasks), [rmcp on crates.io](https://crates.io/crates/rmcp)).
4. **Hardened Official Rust SDK (`rmcp` `3.1+`, Dec 2026)**: `modelcontextprotocol/rust-sdk` (`rmcp` + `rmcp-macros`) supports `2026-07-28` stateless semantics (`#1256`, `#1665`) and shipped a major December 2026 OAuth/transport security sweep—verifying issuer metadata URLs (`#1645`), binding code exchanges to the initiating server (`#1703`), rejecting malformed CIMD client IDs (`#1626`), rejecting duplicate `Mcp-Session-Id`/`MCP-Protocol-Version`/`Last-Event-Id` headers (`#1668`, `#1715`), and catching panicking handlers cleanly (`#1756`) ([rmcp GitHub Releases](https://github.com/modelcontextprotocol/rust-sdk/releases)).

**Bottom Line for `developing-today/code`**:

- **Target MCP `2026-07-28` (stateless) via `rmcp` for any `Launchpad`, `Super`, or `fleet` tool-serving endpoints**: Stateless per-request routing fits Cloudflare Workers and `fleet` Kubernetes ingress cleanly without session-affinity hacks.
- **Treat MCP as a client-to-tool boundary, NOT a service mesh or peer-to-peer sync protocol**: Keep east-west service identity on [SPIFFE & SPIRE 1.13–1.15.2+](./spiffe-and-spire-113-to-1152-2025-2026-ml-dsa-x25519mlkem768-pq-svids-opa-partial-eval-http-challenge-ssrf-and-vs-wimse-ucan-dpop-for-id-and-fleet-2026.md), L7 workload proof-of-possession on [IETF WIMSE](./ietf-wimse-2025-2026-wit-wpt-http-signatures-aims-and-gnap-rfc9635-rfc9767-vs-spiffe-and-ucan-for-id-and-fleet-2026.md), user token binding on [OAuth DPoP](./oauth-dpop-rfc9449-fapi-20-and-atproto-sender-constrained-tokens-2025-2026-nonce-rotation-browser-storage-paradox-and-edge-mobile-binding-for-id-launchpad-and-fleet-2026.md), and streaming agent-to-agent federation on [A2A over MoQT](./http-sync-draft-chauhan-dec-2026-rfc10008-query-braid-versions-and-multimoq-a2a-over-moqt-cloudflare-relay-for-id-and-fleet-2026.md).

---

## 2. Specification Evolution (`2024-11-05` → `2026-07-28`)

| Spec Version     | Headline Changes                                                                                                                                                                  | Operational & Wire Impact                                                                                                                                                                                                                                                                           |
| ---------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`2024-11-05`** | Initial legacy spec (stdio + HTTP+SSE, stateful sessions)                                                                                                                         | Required long-lived SSE connections and sticky routing; no standardized auth.                                                                                                                                                                                                                       |
| **`2025-03-26`** | Introduced OAuth 2.1 authorization framework & Streamable HTTP                                                                                                                    | Unified POST/SSE endpoint; early DCR-heavy client registration.                                                                                                                                                                                                                                     |
| **`2025-06-18`** | Removed JSON-RPC batching support                                                                                                                                                 | Simplified server parsing, per-request error isolation, and telemetry.                                                                                                                                                                                                                              |
| **`2025-11-25`** | OpenID Connect Discovery support; experimental **Tasks** utility                                                                                                                  | Added async `working`/`input_required`/`completed`/`failed`/`cancelled` task lifecycle with `nextCursor` pagination and TTLs ([MCP Tasks](https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/tasks)).                                                                         |
| **`2026-07-28`** | **Stateless protocol** (removed sessions & init handshake); mandatory `server/discover`; **MRTR**; **CIMD** replaces deprecated DCR; `SEP-2577` deprecates Sampling/Roots/Logging | Directly deployable behind stateless CDNs, Cloudflare Workers, and L7 proxies; closes session-fixation and sticky-state failure modes ([MCP Spec](https://modelcontextprotocol.info/specification/), [MCP Auth](https://modelcontextprotocol.io/docs/2026-07-28/tutorials/security/authorization)). |

---

## 3. Security Architecture, Real-World CVEs & `rmcp` Hardening

### 3.1 Real-World MCP Vulnerability Classes (2025–2026)

MCP's rapid adoption exposed four recurring failure modes across client bridges and local/remote servers ([eSEOspace MCP Security Incidents](https://eseospace.com/blog/mcp-security-incidents/), [Securing AI Agents: MCP & A2A](https://blog.muralikannan.com/securing-ai-agents-for-production-mcp-a2a-security-architecture/)):

- **Command Injection & Bridge RCE**: `CVE-2025-6514` (`mcp-remote` command injection via malicious server response) and `CVE-2026-46555` (`whatsapp-mcp` bridge path traversal & host validation flaw) showed that untrusted remote MCP servers can pivot into local client execution if wrapper bridges pass server strings unsanitized.
- **Tool Poisoning & Confused-Deputy Flows**: Malicious tool descriptions or schema metadata can hijack agent reasoning ("toxic agent flows") or trick hosts into invoking privileged tools with ambient credentials (`CVE-2026-97662` in `awslabs.security-agent-mcp-server`).
- **Localhost DNS Rebinding & Header Smuggling**: Local HTTP MCP servers bound without `Origin`/Host validation are vulnerable to browser DNS rebinding; duplicate `Mcp-Session-Id`, `MCP-Protocol-Version`, or `Last-Event-Id` headers can desynchronize proxies from backends.
- **Token Passthrough & Weak Introspection**: MCP `2026-07-28` explicitly warns that RFC 7662 introspection makes `aud`, `scope`, and `exp` optional—servers MUST reject any token whose introspection response omits `aud` or `exp`, and production architectures prohibit static `.env` admin keys or unattenuated token passthrough.

### 3.2 `rmcp` (Official Rust SDK) Security & Ergonomics

The official Rust SDK (`rmcp` + `rmcp-macros`, upgraded through `3.1+` in 2026 while preserving `#[tool]`/`#[prompt]` macro ergonomics) enforces strict protocol hygiene ([rmcp Releases](https://github.com/modelcontextprotocol/rust-sdk/releases), [Rust MCP Updates](https://medium.com/rustaceans/mcp-development-updates-with-rust-and-claude-code-3a11bae6a31d)):

- **Clear Error Separation**: Distinguishes caller-visible tool errors (`Ok(CallToolResult::error(...))`) from opaque transport/JSON-RPC protocol errors (`Err(McpError)`).
- **December 2026 Auth & Framing Fixes**: Validates issuer across every authorization metadata URL (`#1645`), requires callback issuer on cross-origin auth (`#1717`), rejects CIMD client IDs containing userinfo/fragments/dot segments (`#1626`), discards tokens on unconfirmed issuers (`#1677`), rejects duplicate protocol/session/SSE headers (`#1668`, `#1715`), rejects server-to-client requests on `2026-07-28` (`#1665`), and prevents panicking handlers from dropping responses (`#1756`).

---

## 4. Comparison: MCP `2026-07-28` vs. A2A over MoQT, NATS & UCAN/WIMSE

| Dimension                               | MCP (`2026-07-28` / `rmcp`)                                | A2A over MoQT (MultiMoQ)                            | NATS JetStream (`async-nats`)           | SPIFFE / WIMSE / UCAN                                    |
| --------------------------------------- | ---------------------------------------------------------- | --------------------------------------------------- | --------------------------------------- | -------------------------------------------------------- |
| **Primary Role**                        | LLM/client-to-tool & resource invocation                   | Streaming peer-to-peer agent collaboration          | High-throughput pub/sub & KV/queue mesh | Cryptographic workload & capability identity             |
| **Transport**                           | Stateless HTTP (Streamable HTTP/SSE) or local stdio        | QUIC / Media-over-QUIC Transport (Cloudflare relay) | TCP / WebSocket / Leaf nodes            | mTLS (`X.509-SVID`), HTTP Sig (`WPT`), DAG-CBOR (`UCAN`) |
| **Auth Model**                          | OAuth 2.1 + RFC 9728 + **CIMD** (DCR deprecated)           | Signed JWS Agent Cards + mTLS/OAuth                 | NKeys / JWT accounts                    | Native identity & attenuation layer                      |
| **Best Fit in `developing-today/code`** | Exposing `Launchpad`, `Super`, and `fleet` tools to agents | Real-time streaming multi-agent media/data hops     | Internal `fleet`/`Super` event bus      | AuthN/AuthZ foundation underneath MCP & A2A              |

Cross-references in this catalog:

- [HTTP Sync (`draft-chauhan`), RFC 10008 & MultiMoQ A2A over MoQT Cloudflare Relay](./http-sync-draft-chauhan-dec-2026-rfc10008-query-braid-versions-and-multimoq-a2a-over-moqt-cloudflare-relay-for-id-and-fleet-2026.md)
- [CNCF SPIFFE & SPIRE 1.13–1.15.2+ (ML-DSA, `X25519MLKEM768`, OPA Partial Eval)](./spiffe-and-spire-113-to-1152-2025-2026-ml-dsa-x25519mlkem768-pq-svids-opa-partial-eval-http-challenge-ssrf-and-vs-wimse-ucan-dpop-for-id-and-fleet-2026.md)
- [IETF WIMSE (2025–2026): WIT, WPT, HTTP Signatures & GNAP vs. SPIFFE and UCAN](./ietf-wimse-2025-2026-wit-wpt-http-signatures-aims-and-gnap-rfc9635-rfc9767-vs-spiffe-and-ucan-for-id-and-fleet-2026.md)
- [OAuth DPoP (RFC 9449), FAPI 2.0 & ATProto Sender-Constrained Tokens](./oauth-dpop-rfc9449-fapi-20-and-atproto-sender-constrained-tokens-2025-2026-nonce-rotation-browser-storage-paradox-and-edge-mobile-binding-for-id-launchpad-and-fleet-2026.md)
- [async-nats 0.45–0.53 & 2027 NATS Release Policy for `fleet` and `Super`](./async-nats-045-to-053-orbit-rs-cargo-feature-unification-and-2027-nats-release-policy-for-fleet-and-super-2026.md)

---

## 5. Concrete Recommendations for `developing-today/code` (`id`, `fleet`, `Launchpad`, `Super`)

1. **Build Rust MCP Servers on `rmcp` (`2026-07-28` Stateless Mode)**: Skip legacy stateful `2024-11-05`/`2025-03-26` session scaffolding; use `rmcp`'s stateless `2026-07-28` HTTP handler (`server/discover`, `Tasks` for long-running builds/queries, and `CallToolResult::error` for caller-facing errors) so `Launchpad` and `fleet` MCP endpoints scale horizontally behind Cloudflare and Kubernetes without sticky sessions.
2. **Enforce Zero-Trust Auth on Every HTTP MCP Server**: Implement **RFC 9728** Protected Resource Metadata with exact URL matching, adopt **CIMD** instead of deprecated DCR, enforce mandatory `aud`/`exp` checks on token validation, forbid static `.env` admin tokens or token passthrough, and back internal service hops with **SPIFFE/SPIRE mTLS** or **OpenBao** dynamic leases.
3. **Avoid Deprecated `SEP-2577` Primitives**: Do not build new `developing-today/code` integrations around MCP `Sampling`, `Roots`, or `Logging` (deprecated under `SEP-2577`); use **Elicitation** for structured human-in-the-loop prompts and standard OpenTelemetry/NATS telemetry for server observability.

---

## 6. Primary Sources

- [MCP `2026-07-28` Authorization Specification (RFC 9728, RFC 8414, Step-Up `WWW-Authenticate`)](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization)
- [MCP `2026-07-28` Authorization Tutorial (CIMD Replaces Deprecated DCR, RFC 7662 `aud`/`exp` Checks)](https://modelcontextprotocol.io/docs/2026-07-28/tutorials/security/authorization)
- [MCP Specification Version History (`2024-11-05` → `2026-07-28` Stateless Overhaul & MRTR)](https://modelcontextprotocol.info/specification/)
- [MCP `2025-11-25` Tasks Specification (`working`/`input_required`/`completed`/`failed`/`cancelled`)](https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/tasks)
- [crates.io: `rmcp` Official Rust SDK (`2026-07-28` Features, Elicitation & `SEP-2577` Deprecations)](https://crates.io/crates/rmcp)
- [modelcontextprotocol/rust-sdk GitHub Releases (Dec 2026 Auth, CIMD & Header Hardening `#1256`–`#1777`)](https://github.com/modelcontextprotocol/rust-sdk/releases)
- [MCP Development Updates with Rust (`rmcp` `0.14` → `3.1.0`, Aug 2026)](https://medium.com/rustaceans/mcp-development-updates-with-rust-and-claude-code-3a11bae6a31d)
- [eSEOspace: MCP Security Incidents & Vulnerabilities (`CVE-2025-6514`, `CVE-2026-97662`, DNS Rebinding, Nov 2026)](https://eseospace.com/blog/mcp-security-incidents/)
- [Securing AI Agents for Production: MCP & A2A Security Architecture (`CVE-2026-46555`, SPIFFE/OpenBao, Dec 2026)](https://blog.muralikannan.com/securing-ai-agents-for-production-mcp-a2a-security-architecture/)
