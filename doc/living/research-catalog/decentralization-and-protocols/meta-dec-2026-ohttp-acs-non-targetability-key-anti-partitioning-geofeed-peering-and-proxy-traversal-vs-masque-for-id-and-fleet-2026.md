# Meta Dec 2026 Production OHTTP + Chunked OHTTP + Anonymous Credential Service (ACS) Non-Targetability, Anti-Key-Partitioning, GeoFeed Peering, & Proxy Traversal vs. MASQUE for `id` & `fleet` (2026)

- **Lane**: `research-library-lane2` (Decentralization & Protocols)
- **Batch**: `research-library-lane2-b138-v1`
- **Date**: 2026-12-28
- **Status**: Living Research Reference
- **Related Tracking**: `Refs #20785`

## 1. Executive Summary

While **Oblivious HTTP (`RFC 9458`)** cleanly splits client IP identity (seen by the Oblivious Relay) from plaintext request content (seen by the Oblivious Gateway), deploying OHTTP at billion-user scale exposes subtle failure modes that the base RFC does not solve on its own: **key-partitioning attacks** (where a gateway serves unique key configs to single out a target user), **authenticated-but-unlinkable access control**, **streaming AI/incremental responses**, and **added multi-hop RTT**.

Two late-2026 milestones provide concrete architectural blueprints directly relevant to `developing-today/code` (`id`, `fleet`, and `launchpad` privacy-preserving relays):

1. **Meta Engineering's Production OHTTP + ACS Architecture (Dec 10, 2026)**: Details how WhatsApp and Messenger Private Processing combine **Chunked OHTTP** (for incremental delivery) with an **Anonymous Credential Service (ACS)** and **third-party-fetched, signed key configurations** to enforce _non-targetability_ — preventing the gateway operator from handing individual users distinct OHTTP/ACS keys or endpoints — while using **GeoFeed** and **internet peering** (and moving toward a multi-provider relay mesh) to minimize relay-hop latency ([Engineering at Meta, Dec 10, 2026](https://engineering.fb.com/2026/12/10/security/oblivious-http-ohttp-raising-the-bar-for-privacy-at-meta/)).
2. **IETF OHAI Working Group Conclusion & OHTTP vs. MASQUE Proxy Traversal (Oct–Dec 2026)**: The IETF **OHAI Working Group concluded on October 24, 2026**, leaving **`draft-ietf-ohai-chunked-ohttp-08`** in the **RFC Editor Queue** (`Awaiting Formatting` / `Awaiting Reference` as of Dec 18, 2026) ([IETF Datatracker](https://datatracker.ietf.org/doc/search/?activeDrafts=on&activedrafts=on&name=HTTP&rfcs=on&sort=-date); [Safeguard Security Team, Oct 24, 2026](https://safeguard.sh/resources/blog/oblivious-http-explained-relays-gateways-and-what-ohttp-hides-from-whom)). Practical deployment analyses also underscore a key advantage of OHTTP over MASQUE: because each OHTTP exchange is an ordinary HTTP `POST` (`Content-Type: message/ohttp-req`) to the relay, it traverses **restrictive enterprise forward proxies** far more reliably than `CONNECT` or MASQUE UDP/IP tunnels.

## 2. Non-Targetability: Defeating Key-Partitioning & Identity Correlation

### 2.1 The Key-Partitioning Threat Model

Under `RFC 9458`, the client encrypts a Binary HTTP (`RFC 9292`) request with **HPKE base mode** (deliberately unauthenticated on the sender side, with a fresh HPKE context per request and a 7-byte header: 1-byte key ID + 2-byte KEM + 2-byte KDF + 2-byte AEAD) under the gateway's public key ([Safeguard Security Team, Oct 24, 2026](https://safeguard.sh/resources/blog/oblivious-http-explained-relays-gateways-and-what-ohttp-hides-from-whom)).

However, if clients fetch OHTTP key configurations directly from the gateway operator, a malicious or compelled gateway can hand User A a unique `key_id` or endpoint URL, immediately re-identifying User A when requests arrive via the third-party relay.

### 2.2 Meta's Dec 2026 Two-Plane Separation (`ACS` + Third-Party Key Fetch + Chunked OHTTP)

Meta's Private Processing deployment enforces non-targetability in four steps ([Engineering at Meta, Dec 10, 2026](https://engineering.fb.com/2026/12/10/security/oblivious-http-ohttp-raising-the-bar-for-privacy-at-meta/)):

1. **Third-Party Signed Key Fetch**: Clients retrieve **both OHTTP and ACS key configurations from the third-party relay provider** rather than directly from Meta. Meta signs the key material so clients verify authenticity and integrity, while the third-party intermediary prevents Meta from serving user-specific keys or endpoints.
2. **Separate Authenticated Credential Issuance (ACS)**: Clients authenticate over a standard authenticated connection to obtain unlinkable anonymous credentials from Meta's open-source **Anonymous Credential Service (ACS)**.
3. **Unlinkable Execution Over Chunked OHTTP**: For actual Private Processing requests, clients attach the ACS credential inside the HPKE-encrypted Binary HTTP payload and send it through the third-party OHTTP relay. Meta's gateway decrypts the request, validates the ACS credential without learning the user's IP or account identity, and streams encrypted incremental responses back via **Chunked OHTTP**.
4. **RTT & Availability Mitigation (GeoFeed + Peering + Multi-Provider)**: Adding an independent third-party relay hop increases end-to-end latency; Meta worked directly with relay providers using **GeoFeed** and **internet peering** to keep relay-to-gateway paths short, and is investing in a **multi-provider relay architecture** across apps to eliminate single-relay availability and trust bottlenecks.

## 3. OHTTP / Chunked OHTTP vs. MASQUE & Direct Relays

| Dimension                                         | OHTTP (`RFC 9458`) + Chunked OHTTP (`draft-08`)                                                                                                                                                                  | MASQUE (`CONNECT-UDP` / `CONNECT-IP`)                            | Direct Authenticated TLS / QUIC  |
| ------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------- | -------------------------------- |
| **Wire Appearance**                               | Ordinary HTTP `POST` (`message/ohttp-req`)                                                                                                                                                                       | HTTP/3 `CONNECT` tunnel                                          | Standard HTTPS / QUIC            |
| **Restrictive Corporate Forward Proxy Traversal** | **High** — passes mandatory HTTP forward proxies that block `CONNECT` / UDP ([Safeguard, Oct 2026](https://safeguard.sh/resources/blog/oblivious-http-explained-relays-gateways-and-what-ohttp-hides-from-whom)) | Moderate/Low — often blocked or downgraded by enterprise proxies | High (TCP/443)                   |
| **Trust Model**                                   | Strict **non-collusion** between independent relay and gateway (`RFC 9458` forbids same-entity operation)                                                                                                        | Proxy sees destination IP/port; requires E2EE + non-collusion    | Server sees client IP + identity |
| **Auth Without IP/Account Linkage**               | Pair with **ACS** / Privacy Pass inside HPKE payload                                                                                                                                                             | Separate token layer needed                                      | Direct session/JWT               |
| **Best Fit Workload**                             | Small independent lookups, telemetry, AI inference streaming (Chunked OHTTP), k-anonymity                                                                                                                        | Full bidirectional L3/L4 tunneling, P2P ICE fallback, gaming     | Logged-in stateful sessions      |

## 4. Failure Modes & Operational Boundaries

1. **Non-Collusion Is Absolute**: As the OHAI charter and `RFC 9458` state bluntly, if the relay and gateway operators collude (or are operated by the same entity), **neither IP-hiding nor content-hiding holds** ([Safeguard, Oct 2026](https://safeguard.sh/resources/blog/oblivious-http-explained-relays-gateways-and-what-ohttp-hides-from-whom)).
2. **Draft Status of Chunked OHTTP**: Although `draft-ietf-ohai-chunked-ohttp-08` is in the RFC Editor Queue (as of Dec 18, 2026) and already deployed in production by Meta, it does not yet have a final RFC number — pin exact draft wire framing (`draft-08`) until publication.
3. **Key-Distribution Consistency Audits**: Serving signed OHTTP keys through a third-party provider mitigates naive per-user key targeting, but high-assurance deployments still need consistency/transparency checks (or multi-provider fetch) to detect relay-level equivocation.
4. **Unsuitable for General Stateful Browsing**: Standard OHTTP is designed for independent requests (and Chunked OHTTP for request/response streaming), not cookies, multi-request browser sessions, or full Tor/VPN anonymity.

## 5. Concrete Recommendations for `id` & `fleet`

1. **Never Fetch OHTTP Key Configs Directly from the Gateway in `id` / `fleet`**: Mirror Meta's Dec 2026 architecture by serving signed OHTTP (and Privacy Pass / anonymous-credential) key configurations through an independent third-party relay/CDN origin rather than directly from the `fleet` gateway, eliminating per-user key-partitioning attacks.
2. **Pair Chunked OHTTP (`draft-08`) with Anonymous Credentials for Privacy-Sensitive AI / Lookup Endpoints**: For `id` or `launchpad` features that need rate-limiting or abuse prevention without logging user IPs or account IDs (e.g., AI inference, telemetry, relay discovery), separate authenticated credential issuance from Chunked OHTTP execution.
3. **Keep OHTTP as the Enterprise-Proxy Fallback Alongside MASQUE / Iroh Relays**: When `id` runs behind restrictive corporate forward proxies that block UDP/QUIC and `CONNECT` tunnels, ordinary `POST message/ohttp-req` requests provide a resilient privacy-preserving fallback.
4. **Plan Multi-Provider Relay Selection & GeoFeed/Peering**: Avoid hardcoding a single third-party OHTTP relay in `id`; support multi-provider relay pools with latency-aware selection so added privacy hops do not degrade tail RTT.

## 6. Related Catalog Entries

- [Chunked OHTTP (`draft-08`), Cloudflare Managed OHTTP Gateway GA, & Post-Quantum Privacy Pass (`UOV`/`VOLEitH`) Dec 2026 Refresh](./chunked-ohttp-draft08-cloudflare-managed-ohttp-gateway-ga-and-post-quantum-privacy-pass-uov-voleith-dec-2026-refresh-for-id-fleet-and-workers-2026.md)
- [Oblivious HTTP (`RFC 9458`) & Binary HTTP (`RFC 9292`) Privacy Relays (2026)](./oblivious-http-rfc9458-and-bhttp-rfc9292-privacy-relays-2026.md)
- [OHTTP Privacy Relay & Chunked OHTTP for `id` & `fleet` (Starter)](./ohttp-privacy-relay-and-chunked-ohttp-for-id-and-fleet-starter.md)
- [MASQUE `CONNECT-UDP` (`RFC 9298`), `CONNECT-IP` (`RFC 9484`), & HTTP/3 Tunneling (2026)](./masque-connect-udp-rfc9298-connect-ip-rfc9484-and-http3-tunneling-2026.md)
- [HTTP/3 MASQUE, Cloudflare Privacy Proxy Mesh, & Envoy Hardening Late-2026 Refresh](./http3-masque-cloudflare-privacy-proxy-mesh-and-envoy-hardening-late-2026-refresh.md)
- [`rustls` `0.23`–`0.24` & ECH (`RFC 9849`) (2025–2026): PQ `X25519MLKEM768`, `ML-DSA`, Split Mode, & External Buffering](./rustls-023-to-024-and-ech-rfc9849-2025-2026-pq-x25519mlkem768-mldsa-split-mode-external-buffering-and-crl-cves-for-iroh-id-and-fleet-2026.md)

## 7. Primary Sources

- [Engineering at Meta — Oblivious HTTP (OHTTP): Raising the Bar for Privacy at Meta (Dec 10, 2026)](https://engineering.fb.com/2026/12/10/security/oblivious-http-ohttp-raising-the-bar-for-privacy-at-meta/)
- [IETF Datatracker — `draft-ietf-ohai-chunked-ohttp-08` (RFC Editor Queue status, Dec 18, 2026)](https://datatracker.ietf.org/doc/search/?activeDrafts=on&activedrafts=on&name=HTTP&rfcs=on&sort=-date)
- [Safeguard Security Team — Oblivious HTTP Explained: Relays, Gateways and What OHTTP Hides (Oct 24, 2026)](https://safeguard.sh/resources/blog/oblivious-http-explained-relays-gateways-and-what-ohttp-hides-from-whom)
