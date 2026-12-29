# IETF `QUIC-LB` (`draft-ietf-quic-load-balancers-22`, Oct–Nov 2026): Routable Connection IDs, 4-Pass Feistel / Single-Pass AES-128-ECB, WGLC Status, AWS NLB Passthrough, and HTTP/3 & Iroh L4 Routing for `fleet` and `id`

- **Catalog lane**: Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Tracking issues**: Refs #20785
- **Last verified**: 2026-12-29
- **Primary targets**: `fleet` edge L4/HTTP/3 load balancing, `id` QUIC/Iroh relay pools, mobile NAT-rebinding resilience on Android, and stateless anycast/ECMP routing without TLS termination

## 1. Executive Summary

Unlike TCP—where Layer-4 load balancers hash the `(src_ip, src_port, dst_ip, dst_port)` 4-tuple—**QUIC (`RFC 9000`)** explicitly decouples connection identity from IP addresses using **Connection IDs (CIDs)** so mobile and Wi-Fi-to-cellular clients survive NAT rebinding and network migration without tearing down sessions. Without coordination between QUIC servers and L4 load balancers, anycast shifts or client IP changes send Short Header UDP packets to the wrong backend, triggering handshake storms and connection resets.

**IETF `QUIC-LB` (`draft-ietf-quic-load-balancers-22`, published October 23, 2026; expiring April 26, 2027)** standardizes a stateless, server-encoded **Server ID** inside QUIC Connection IDs so L4 load balancers can route packets without terminating TLS ([IETF Datatracker `draft-ietf-quic-load-balancers-22`](https://datatracker.ietf.org/doc/draft-ietf-quic-load-balancers/), [QUIC WG HTML](https://quicwg.org/load-balancers/draft-ietf-quic-load-balancers.html)). At **IETF 127 (November 18, 2026)**, the QUIC Working Group chairs instructed **Working Group Last Call (WGLC)** alongside early Security and YANG Doctors reviews, while formally retiring the expired Retry Offload draft ([IETF 127 QUIC WG Minutes](https://datatracker.ietf.org/meeting/127/materials/minutes-127-quic-00)). Production adoption has already crossed into hyperscale cloud infrastructure, exemplified by **AWS Network Load Balancer QUIC Passthrough Mode** (November 2026) steering end-to-end mTLS-over-QUIC fleets by encoded Server ID without touching TLS keys ([AWS Networking Blog, Nov 3, 2026](https://aws.amazon.com/blogs/networking-and-content-delivery/securing-autonomous-fleet-communications-at-scale-with-mtls-over-quic-using-network-load-balancer-passthrough/)).

## 2. Wire Format & CID Routing Algorithms (`draft-ietf-quic-load-balancers-22`)

Every `QUIC-LB` Connection ID reserves its **first octet** for mandatory **3-bit Configuration Rotation (`CR`)**—allowing a pool to run multiple routing algorithms, parameter sets, or encryption keys simultaneously during zero-downtime key rotation—plus **5 bits** for optional length self-description or random bits. Because QUIC v1 and v2 cap CIDs at **`20` octets**, `len(Server ID) + len(Nonce)` MUST be `<= 19` octets (leaving room for internal server bytes when `< 19`) ([QUIC WG `draft-ietf-quic-load-balancers-22`](https://quicwg.org/load-balancers/draft-ietf-quic-load-balancers.html)).

| Algorithm                     | Wire Block Size                                                                  | Cryptographic Primitive                                 | Per-Packet LB Compute                                               | Privacy / Unlinkability                                | Notable Trade-Offs                                                                                                                            |
| ----------------------------- | -------------------------------------------------------------------------------- | ------------------------------------------------------- | ------------------------------------------------------------------- | ------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------- |
| **Plaintext CID**             | `Server ID + Nonce <= 19` octets                                                 | None                                                    | Zero crypto (bit-slice read)                                        | **None** (exposes server mapping to on-path observers) | Simplest debugging; leaks backend topology and allows targeted backend DoS                                                                    |
| **Single-Pass Block Cipher**  | **Exactly `16` octets** (`len(Server ID) + len(Nonce) == 16`, total `17+` bytes) | **AES-128-ECB** (`1` block)                             | **1 AES decrypt** per packet                                        | Strong server-ID confidentiality & unlinkability       | Mandatory when `Server ID + Nonce == 16`; `nghttpx` uses `17`-byte CIDs following this mode                                                   |
| **Four-Pass Feistel Network** | Any `Server ID + Nonce != 16` (`<= 19` octets)                                   | **4-round Feistel** with **AES-128-ECB** round function | **3 AES ops** if `len(Nonce) >= len(Server ID)`, else **4 AES ops** | Good practical obfuscation for shorter CIDs            | Enables compact CIDs (e.g., `8–12` bytes) at 3–4× LB AES cost; 4-round Feistel carries documented distinguishing-attack trade-offs (Sec. 8.7) |

Sources: [IETF `draft-ietf-quic-load-balancers-22`](https://datatracker.ietf.org/doc/html/draft-ietf-quic-load-balancers), [QUIC WG HTML](https://quicwg.org/load-balancers/draft-ietf-quic-load-balancers.html), and [`nghttpx` HOW-TO](https://nghttp2.org/v2/nghttpx-howto.html).

## 3. Architectural Mechanics, Security Considerations & Failure Modes

### 3.1 Short-Circuit 3-Pass Decryption & Odd-Length Nibble Splitting

- **3-pass LB optimization**: In the Four-Pass Feistel algorithm (Section 5.5.2), because the load balancer only needs the `Server ID` (not the nonce), it can stop after **3 AES-128-ECB passes** whenever `len(Nonce) >= len(Server ID)`—cutting per-packet L4 compute by `25%` without sacrificing shorter CIDs.
- **Odd-length plaintext handling**: When `plaintext_len` is odd, `left_0` and `right_0` split on a 4-bit nibble boundary (clearing the last 4 bits of `left_0` and first 4 bits of `right_0`), requiring exact nibble-masking parity between server CID generators and L4 eBPF/DPDK/Envoy decoders.

### 3.2 Unroutable CIDs, Fallback State Tables & NAT Rebinding

- **Baseline 4-tuple fallback (Section 4.3)**: Every `QUIC-LB` load balancer MUST implement a 4-tuple fallback hash for unroutable DCIDs (such as client-generated Initial packets before the server issues a routable CID).
- **Short-Header-only state caching**: To survive backend pool resizing and NAT rebinding without blowing up memory during handshakes, the draft recommends storing 4-tuple and unroutable-DCID fallback mappings **only for Short Header packets** (with per-flow expiry timers), since Long Header handshake packets typically transition to routable server CIDs immediately.
- **Long-Header inspection safety**: Even when a client Long Header packet's CID happens to decrypt cleanly under a valid `CR`, robust LBs should inspect Long Header packets when no flow entry exists to avoid misrouting Initial/0-RTT packets that collide with a valid config ID prefix.

### 3.3 Security Boundaries (Section 8)

- **4-round Feistel distinguishing attacks (Section 8.7)**: The draft explicitly acknowledges that modern cryptographic Feistel constructions normally use more than four rounds; `QUIC-LB` caps rounds at 4 to bound L4 packet-forwarding latency, assuming periodic key rotation via the 3-bit `CR` field and noting cryptographic agility (`RFC 7696`) for future cipher suites.
- **Stateless Reset Oracle (Section 8.5) & CID Entropy (Section 8.6)**: Poor nonce entropy or uncoordinated stateless-reset tokens across backends can let off-path or on-path attackers correlate connections or force resets; servers MUST generate cryptographically unpredictable nonces and coordinate stateless-reset secrets independently of CID routing keys.
- **Retry Offload retired (IETF 127)**: Because the QUIC WG formally retired the expired Retry Offload draft in November 2026 ([IETF 127 Minutes](https://datatracker.ietf.org/meeting/127/materials/minutes-127-quic-00)), stateless address-validation Retry token coordination remains deployment-specific (e.g., shared token keys across edge proxies).

### 3.4 Cloud & Proxy Implementations (2025–2026)

- **AWS NLB QUIC Passthrough Mode (Nov 2026)**: On Amazon EKS, `aws-load-balancer-controller` injects `AWS_LBC_QUIC_SERVER_ID` into opt-in pods (via namespace label `elbv2.k8s.aws/quic-server-id-inject: enabled` and container annotation `service.beta.kubernetes.io/aws-load-balancer-quic-enabled-containers`), allowing AWS NLB to forward UDP/443 passthrough traffic by Server ID while backends terminate mTLS directly ([AWS Networking Blog, Nov 3, 2026](https://aws.amazon.com/blogs/networking-and-content-delivery/securing-autonomous-fleet-communications-at-scale-with-mtls-over-quic-using-network-load-balancer-passthrough/)).
- **`nghttpx`**: Implements `17`-byte Connection IDs following the `QUIC-LB` single-pass Block Cipher layout (3-bit config ID + 5 random/reserved bits + 16-byte AES-128-ECB block) ([`nghttpx` HOW-TO](https://nghttp2.org/v2/nghttpx-howto.html)).

## 4. Cross-Platform, Wasm, Android & `developing-today/code` Relevance

1. **Zero-TLS-termination L4 scaling for `fleet` QUIC / HTTP/3 & `id` relay pools**: Instead of terminating TLS at every edge load balancer (forcing TLS private-key sprawl and extra handshake hops), `fleet` can run a stateless `QUIC-LB` single-pass AES-128-ECB (`17`-byte CID: 1-byte `CR` + 16-byte `Server ID || Nonce`) L4 forwarder in front of `quinn` / `quiche` / `s2n-quic` / Iroh relay backends—preserving end-to-end mTLS while keeping sessions pinned across mobile Android Wi-Fi/5G migrations.
2. **Prefer 17-byte Single-Pass AES-128-ECB over 4-Pass Feistel by default**: Unless strict packet-overhead budgets demand `<= 12`-byte CIDs (e.g., tiny high-rate `roc-arcade` UDP game datagrams), using `len(Server ID) + len(Nonce) == 16` cuts L4 CPU cost by 3–4× (1 AES-NI instruction sequence per packet) and avoids odd-length nibble-splitting bugs and 4-round Feistel distinguishing trade-offs.
3. **Zero-downtime `CR` key rotation & graceful draining**: Use the 3-bit `CR` field (`0..6`, reserving `7` for unroutable) to stage new AES keys and drain departing `fleet` backends during rolling Talos upgrades without triggering mass client re-handshakes.
4. **Wasm & Android client transparency**: Because `QUIC-LB` operates purely on server-issued CIDs, browser HTTP/3/WebTransport clients and Android `id` apps get seamless NAT-rebinding survival automatically with zero client protocol changes.

## 5. Related Catalog Articles

- [AWS `s2n-quic` `1.93` Kani Harnesses vs. `quinn-rs` and Cloudflare `quiche` for `id` and `fleet`](./aws-s2n-quic-193-kani-harnesses-vs-quinn-rs-and-cloudflare-quiche-for-id-and-fleet-2026.md)
- [Cloudflare Pingora `0.9.0` + `quiche` `0.30.2` Rust Edge Proxy for `fleet` and Homelab](./cloudflare-pingora-090-plus-quiche-0302-rust-edge-proxy-for-fleet-and-homelab-2026.md)
- [Cloudflare `quiche` `0.26` to `0.30.2`: BoringSSL 5 PQ, Zero-Copy Datagrams, and FFI Hardening](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)
- [HTTP/3, MASQUE, Cloudflare Privacy Proxy Mesh, and Envoy Hardening (Late-2026 Refresh)](./http3-masque-cloudflare-privacy-proxy-mesh-and-envoy-hardening-late-2026-refresh.md)
- [Hyperium `h3` (2025–2026): Rust HTTP/3 QPACK Header Accordions, DoS Frame Panics, and WebTransport Gaps vs. `quiche`, `neqo`, and `wtransport`](./hyperium-h3-2025-2026-rust-http3-qpack-header-accordions-dos-frame-panics-and-h3-webtransport-gaps-vs-quiche-neqo-and-wtransport-for-id-and-fleet-2026.md)
- [IETF Happy Eyeballs v3 (`draft-06`) and RFC 9460 SVCB/HTTPS (2025–2026): QUIC/HTTP/3 ECH Racing, `getaddrinfo` Limits, and Hickory DNS](./ietf-happy-eyeballs-v3-draft-06-and-rfc-9460-svcb-https-2025-2026-quic-http3-ech-racing-getaddrinfo-limits-and-hickory-dns-for-id-fleet-and-cloudflare-2026.md)
- [Iroh `1.0` Modular Protocols, Gossip, Blobs, and Docs (2026 Refresh)](./iroh-10-modular-protocols-gossip-blobs-docs-2026-refresh.md)

## 6. Primary Sources

- IETF QUIC Working Group — `draft-ietf-quic-load-balancers-22` (_QUIC-LB: Generating Routable QUIC Connection IDs_, Oct 23, 2026; expires Apr 26, 2027) — [datatracker.ietf.org/doc/draft-ietf-quic-load-balancers/](https://datatracker.ietf.org/doc/draft-ietf-quic-load-balancers/), [HTML](https://datatracker.ietf.org/doc/html/draft-ietf-quic-load-balancers), and [quicwg.org HTML](https://quicwg.org/load-balancers/draft-ietf-quic-load-balancers.html)
- IETF 127 QUIC Working Group Session Minutes (Nov 18, 2026 — WGLC decision, early Security/YANG Doctors reviews, Retry Offload retirement) — [datatracker.ietf.org/meeting/127/materials/minutes-127-quic-00](https://datatracker.ietf.org/meeting/127/materials/minutes-127-quic-00)
- IETF QUIC Working Group Active Documents Index — [datatracker.ietf.org/wg/quic/](https://datatracker.ietf.org/wg/quic/)
- AWS Networking & Content Delivery Blog (Nov 3, 2026) — _Securing autonomous fleet communications at scale with mTLS over QUIC using Network Load Balancer passthrough_ (`AWS_LBC_QUIC_SERVER_ID`) — [aws.amazon.com/blogs/networking-and-content-delivery/...](https://aws.amazon.com/blogs/networking-and-content-delivery/securing-autonomous-fleet-communications-at-scale-with-mtls-over-quic-using-network-load-balancer-passthrough/)
- `nghttp2` (`nghttpx` HOW-TO — 17-byte `QUIC-LB` Block Cipher CID implementation) — [nghttp2.org/v2/nghttpx-howto.html](https://nghttp2.org/v2/nghttpx-howto.html)
