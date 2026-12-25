# MASQUE `Connect-UDP-Bind` Firewalling, Context Caps & DPLPMTUD Behavior

- **Slug**: `masque-connect-udp-bind-firewall-and-dplpmtud-for-id-starter`
- **Category**: HTTP/3 Bound UDP Proxying & NAT Traversal
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [MASQUE `CONNECT-UDP-Listen` (`draft-ietf-masque-connect-udp-listen`)](./masque-connect-udp-listen-bound-udp-proxying-and-ice-traversal-2026.md)
  - [Quinn (`quinn-rs`) QUIC Protocol Transport for Iroh & HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)
  - [wtransport 0.6–0.7.2 Rust WebTransport over HTTP/3](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

**`draft-ietf-masque-connect-udp-listen-16`** (_Proxying Bound UDP in HTTP_, IETF MASQUE WG, revision `-16` dated August 24, 2026, in the **RFC Editor Queue** as of October 12, 2026) extends RFC 9298 `CONNECT-UDP` so a single HTTP/3 request binds one or more stable public UDP `(IP, port)` tuples on the proxy and exchanges datagrams with arbitrary remote peers ([IETF Datatracker](https://datatracker.ietf.org/doc/draft-ietf-masque-connect-udp-listen/)). Beyond replacing standalone TURN relays, the specification defines three operational guardrails critical for real-world QUIC/P2P tunnels: (1) **proxy-side firewalling** by closing (or never opening) the uncompressed Context ID, (2) **mandatory Context ID and capsule-buffer caps** with stream-abort semantics to prevent memory-exhaustion DoS, and (3) **DPLPMTUD (RFC 8899) MTU shift hazards** when migrating traffic from uncompressed to compressed Context IDs.

## 2. Architecture & Wire Protocol

### 2.1 Negotiation & URI Template Semantics

| Header / Field                    | Structured Type (RFC 9651)                  | Semantics                                                                                   | Failure / Edge Rule                                                                                            |
| --------------------------------- | ------------------------------------------- | ------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| `Connect-UDP-Bind`                | Boolean (`?1`)                              | Enabled only when **both** client and proxy send `?1`                                       | Any non-Boolean type (including duplicate headers becoming a List) MUST be ignored as absent                   |
| URI `target_host` / `target_port` | Percent-encoded `*` (`%2A`) or valid target | `%2A`/`%2A` = bind-only (no fallback); valid target = bind preferred with RFC 9298 fallback | Only one set to `*` is malformed → `400 Bad Request`; with `*`, Context ID `0` MUST NOT be used (abort stream) |
| `Proxy-Public-Address`            | List of Strings                             | `"ipv4:port"` or `"[ipv6]:port"` bound by proxy                                             | Single tuple MUST stay stable for tunnel lifetime; unlisted IP families will be dropped/rejected               |

### 2.2 Capsule State Machine (`0x11` / `0x12` / `0x13`)

| Capsule              | Type ID | Fields                                                                                          | Normative Rules                                                                                                                                                  |
| -------------------- | ------- | ----------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `COMPRESSION_ASSIGN` | `0x11`  | `Context ID (i)`, `IP Version (8)` (`0`/`4`/`6`), optional `IP (32..128)`, optional `Port (16)` | Clients allocate **even** IDs (`>=2`), proxies **odd** (`>=1`); ID `0` forbidden; duplicate ID or duplicate peer-opened tuple = malformed Capsule Protocol error |
| `COMPRESSION_ACK`    | `0x12`  | `Context ID (i)`                                                                                | Confirms registration; receiving ACK for an unregistered Context ID is malformed                                                                                 |
| `COMPRESSION_CLOSE`  | `0x13`  | `Context ID (i)`                                                                                | Rejects `COMPRESSION_ASSIGN` or closes an active context; closed IDs MUST NOT be reused; reordered datagrams for closed IDs MUST be silently discarded           |

## 3. History & Evolution

- **IETF 123 (July 2025) → Revision -16 (August 2026)**: Working-group last call resolved key implementation hazards: limiting active uncompressed contexts to **at most one** (issue #29), requiring `%2A` percent-encoding (issue #30), replacing full-tuple echo with compact `COMPRESSION_ACK` carrying only `Context ID` (issue #40), adding explicit MTU/DPLPMTUD considerations (issue #36), and forbidding proxies from opening compressed contexts once the uncompressed context is closed (issue #34). Early interop was verified between **Marius Kleidl's `quic-go` (`go-quic`)** and **Google QUICHE** ([IETF 123 Slides](https://datatracker.ietf.org/meeting/123/materials/slides-123-masque-connect-udp-bind-00)).
- **IESG & RFC Editor Queue (Oct 2026)**: Passed SECDIR, ARTART, GENART, OPSDIR, HTTPDIR, and IANA expert reviews and entered the RFC Editor Queue awaiting first editor ([IETF Datatracker](https://datatracker.ietf.org/doc/draft-ietf-masque-connect-udp-listen/)).
- **Follow-on Extensions (Dec 2026)**: `draft-shkret-masque-bound-udp-ext-00` (December 7, 2026) proposes proxy-side hostname resolution with address-family hints layered on top of `Connect-UDP-Bind: ?1` ([draft-shkret-masque-bound-udp-ext-00](https://www.ietf.org/archive/id/draft-shkret-masque-bound-udp-ext-00.html)).

## 4. Mechanics: Firewalling, Caps & DPLPMTUD

### 4.1 Proxy-Side Firewalling (Section 8.1 & Section 3.1)

- Only the **client** may register an uncompressed Context ID (`IP Version = 0`); if a client receives `COMPRESSION_ASSIGN` with `IP Version = 0` from a proxy, it MUST treat it as malformed.
- After discovering authorized peer `(IP, port)` tuples (via ICE/discovery or out-of-band signaling), the client registers compressed Context IDs (`IP Version = 4` or `6`) and sends `COMPRESSION_CLOSE` for the uncompressed Context ID (or never opens an uncompressed context at all).
- Once the uncompressed Context ID is closed, the proxy **MUST NOT** open new compressed Context IDs for unsolicited packets, and any inbound UDP datagram not matching an existing compressed Context ID is dropped (or briefly buffered per RFC 9298 Section 5). Existing compressed Context IDs remain active.
- **Race resolution**: If both client and proxy simultaneously send `COMPRESSION_ASSIGN` for the same `(IP, port)` tuple, both endpoints MUST close the **proxy-opened (odd)** Context ID, leaving the client-opened (even) Context ID authoritative.

### 4.2 Context ID & Capsule Buffer Caps (Section 9)

- **Active context cap**: Endpoints MUST enforce an upper bound on simultaneously open Context IDs and reject registrations beyond the limit via `COMPRESSION_CLOSE`.
- **Flow/congestion-control buffer cap**: If `COMPRESSION_ACK` or `COMPRESSION_CLOSE` responses cannot be transmitted immediately due to HTTP/3 stream flow or congestion control, the endpoint MUST cap buffered responses and **MUST abort the request stream** when that limit is hit. Clients must therefore treat stream aborts as a recoverable tunnel-reset event (re-issuing `CONNECT-UDP` with `Connect-UDP-Bind: ?1` and re-registering active peers).

### 4.3 Effective MTU Shift & Inner DPLPMTUD (Section 10)

- Uncompressed datagrams prepend `IP Version (1 B)` + `IP Address (4 B IPv4 / 16 B IPv6)` + `UDP Port (2 B)` = **7 bytes (IPv4)** or **19 bytes (IPv6)** on top of the HTTP Datagram `Quarter Stream ID` and `Context ID` varints.
- Compressed datagrams carry only `Context ID` + raw `UDP Payload`, reclaiming **7 bytes (IPv4)** or **19 bytes (IPv6)** per packet (while still avoiding `CONNECT-IP`'s full 20/40-byte IP header overhead per Appendix B).
- **DPLPMTUD hazard**: If an inner QUIC connection (e.g., Iroh/Quinn) runs RFC 8899 DPLPMTUD _before_ compression is active, it locks onto a smaller PMTU (`-7 B` / `-19 B`), or conversely if a compressed context is closed and traffic falls back to uncompressed, previously validated inner QUIC packets suddenly exceed the outer QUIC datagram budget and black-hole until DPLPMTUD's probe/error timer triggers a shrink. Section 10 therefore recommends requesting compressed Context IDs **as early as possible**.

## 5. Trade-Offs, Failure Modes & Benchmarks

- **Pre-emptive send vs. packet drop**: Section 3.1 permits sending datagrams on a compressed Context ID before `COMPRESSION_ACK` arrives, at the risk of silent drops if datagrams overtake the reliable HTTP/3 capsule stream or if the proxy rejects the registration.
- **Per-packet overhead comparison**:
  - `CONNECT-IP` (RFC 9484): `+20 B` (IPv4) or `+40 B` (IPv6) full IP header + UDP header (`+8 B`) per packet.
  - `Connect-UDP-Bind` uncompressed: `+7 B` (IPv4) or `+19 B` (IPv6) + Context ID varint.
  - `Connect-UDP-Bind` compressed: `+0 B` address overhead + Context ID varint (1–2 bytes for IDs `< 16384`).
- **Address-family mismatch**: Attempting to register or send IPv6 targets when `Proxy-Public-Address` only advertised IPv4 causes silent drops or capsule rejections.
- **Shared-IP abuse surface**: Because clients share proxy IP addresses (RFC 6269), proxies MUST validate every target `(IP, port)` in both uncompressed datagrams and `COMPRESSION_ASSIGN` capsules against SSRF/private-range allow/deny lists.

## 6. Cross-Platform, Wasm & Android Implications

- **Native Rust / Android (`quinn` / `quiche`)**: Full HTTP/3 DATAGRAM + Capsule framing works over standard port 443 UDP/TCP fallback, bypassing enterprise firewalls that block standalone STUN/TURN ports (3478/5349). On Android, combining `Connect-UDP-Bind` with early compressed Context IDs reduces cellular battery wakeups by dropping unsolicited NAT-scan packets at the edge proxy.
- **Browser / Wasm**: Browsers cannot open raw UDP sockets or craft custom HTTP/3 `CONNECT-UDP` capsules directly from JS/Wasm (WebTransport exposes datagrams/streams to an origin, not arbitrary MASQUE bind capsules); browser peers therefore continue using WebTransport or WebRTC ICE while native/server peers terminate `Connect-UDP-Bind`.

## 7. Evidence Classification

### Verified Facts

- `draft-ietf-masque-connect-udp-listen-16` (24 Aug 2026, updated 12 Oct 2026) is in the **RFC Editor Queue** (`Awaiting First editor`) with IANA Expert Reviews OK ([IETF Datatracker](https://datatracker.ietf.org/doc/draft-ietf-masque-connect-udp-listen/)).
- Capsule types are `0x11` (`COMPRESSION_ASSIGN`), `0x12` (`COMPRESSION_ACK`), and `0x13` (`COMPRESSION_CLOSE`); headers are `Connect-UDP-Bind` (Boolean `?1`) and `Proxy-Public-Address` (List of Strings); closing uncompressed Context ID blocks proxy-initiated compressed contexts and drops unknown senders; buffer-cap exhaustion MUST abort the request stream; uncompressed-to-compressed transitions shift effective MTU and can hinder RFC 8899 DPLPMTUD.
- Interop between `go-quic` and Google QUICHE was demonstrated by IETF 123 ([IETF 123 Slides](https://datatracker.ietf.org/meeting/123/materials/slides-123-masque-connect-udp-bind-00)).

### Vendor / Author Claims

- `draft-shkret-masque-bound-udp-ext-00` (Dec 7, 2026) asserts that proxies and tunnels additionally require proxy-side hostname resolution with address-family hints atop `Connect-UDP-Bind` ([draft-shkret-masque-bound-udp-ext-00](https://www.ietf.org/archive/id/draft-shkret-masque-bound-udp-ext-00.html)).

### Speculation & Open Prototype Questions

- Exact `quinn` inner-DPLPMTUD convergence latency under a `-19 B` IPv6 compressed→uncompressed fallback needs empirical measurement in a local `quinn`/`quiche` test harness before production rollout.
- Whether Cloudflare's production edge exposes `Connect-UDP-Bind: ?1` to third-party Workers/tunnels (beyond internal WARP/Privacy Proxy) is not publicly confirmed in the IETF draft.

## 8. Primary Citations

1. [IETF Datatracker: `draft-ietf-masque-connect-udp-listen-16` — Proxying Bound UDP in HTTP](https://datatracker.ietf.org/doc/draft-ietf-masque-connect-udp-listen/) — Full normative specification, capsule formats, Section 8.1 firewalling, Section 9 caps/stream abort, Section 10 DPLPMTUD, IANA tables, and RFC Editor Queue status.
2. [IETF 123 MASQUE Slides: CONNECT-UDP Bind](https://datatracker.ietf.org/meeting/123/materials/slides-123-masque-connect-udp-bind-00) — Design rationale, `go-quic` / Google QUICHE interop, and Last Call issue resolutions (#29, #30, #34, #36, #40).
3. [`draft-shkret-masque-bound-udp-ext-00` (Dec 7, 2026)](https://www.ietf.org/archive/id/draft-shkret-masque-bound-udp-ext-00.html) — Follow-on hostname-target and address-family extension.

## Supplemental: Relevance to `developing-today/code`

- **`id` (Iroh / Quinn P2P Transport)**: Native `id` nodes behind symmetric NATs can use a `Connect-UDP-Bind: ?1` edge proxy with `%2A/%2A` bind-only mode to obtain a stable `Proxy-Public-Address` for Iroh hole-punching, then immediately register compressed Context IDs for known peers and close the uncompressed Context ID so unsolicited internet UDP traffic is dropped at the edge. To avoid inner QUIC DPLPMTUD black-holing, `id`'s transport adapter should cap inner initial MTU to `outer_datagram_max - 19` (IPv6) until `COMPRESSION_ACK` is received, and treat a proxy stream abort (Section 9) as an automatic reconnect-and-rebind trigger.
- **Fleet & Super**: Fleet edge relays (running QUICHE/Quinn) can replace custom UDP relay protocols with standard HTTP/3 MASQUE endpoints while enforcing strict per-session Context ID caps (e.g., 64–256 active peers) and private-CIDR egress filters.
- **Launchpad (Android) & Roc**: Launchpad's native Rust core can share the exact same MASQUE bind client over port 443 to traverse hostile mobile carrier NATs without opening extra firewall ports; Roc apps remain transport-agnostic above `id`'s host ABI.
