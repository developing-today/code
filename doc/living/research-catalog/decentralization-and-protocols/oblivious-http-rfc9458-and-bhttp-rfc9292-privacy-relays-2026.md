# Oblivious HTTP (RFC 9458) & Binary HTTP (RFC 9292): Double-Blind HPKE Privacy Relays (2026)

- **Slug**: `oblivious-http-rfc9458-and-bhttp-rfc9292-privacy-relays-2026`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b052`
- **Status**: `r2` (deep-dive)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Privacy Pass (RFC 9576–RFC 9578): Anonymous Blind-Signature Tokens (2026)](./privacy-pass-rfc9576-to-rfc9578-anonymous-tokens-for-edge-and-moq-2026.md)
  - [Veilid 0.5 to 0.6 (2025-2026): Rust Onion-Routed P2P Private Routes & Iroh Hybrid](./veilid-05-to-06-2025-2026-rust-onion-routed-p2p-private-routes-dht-vld1-ml-dsa-and-iroh-hybrid-2026.md)
  - [Cloudflare quiche 0.26 to 0.30.2: BoringSSL 5, PQ & Zero-Copy Datagrams](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)
  - [Starter: Oblivious HTTP (OHTTP) Telemetry & Private API Proxy for id & Fleet](./ohttp-privacy-relay-and-chunked-ohttp-for-id-and-fleet-starter.md)

## Executive Summary

**Oblivious HTTP (OHTTP, `RFC 9458`, January 2024)** pairs **Binary Representation of HTTP Messages (`RFC 9292`, August 2022)** with **HPKE** public-key encryption to let a Client send HTTP requests to a Target Resource without the Target ever learning the Client's IP address or correlating multiple requests — at a fraction of the latency and operational cost of multi-hop onion networks like Tor ([RFC 9458](https://www.rfc-editor.org/info/rfc9458/), [draft-ietf-ohai-ohttp-10 / RFC 9292 ref](https://datatracker.ietf.org/doc/draft-ietf-ohai-ohttp/10/)).

By late 2026, OHTTP has moved into mainstream production across Apple, Google, Mozilla, and Meta (e.g., WhatsApp "Private Processing" via Fastly's OHTTP relay), and **Cloudflare's Oblivious HTTP Suite** supports both **regular and chunked OHTTP** with strict single-role enforcement between Relay and Gateway ([Cloudflare OHTTP Suite Docs](https://developers.cloudflare.com/ohttp/), [Oblivious HTTP Overview](https://en.wikipedia.org/wiki/Oblivious_HTTP)).

## Architecture & Trust Split (Verified)

### Double-Blind 1-to-1 Relay -> Gateway Model

1. **Client**: Serializes an HTTP request as Binary HTTP (`RFC 9292`), encrypts it with the **Oblivious Gateway Resource's HPKE public key**, and POSTs the encapsulated blob over HTTPS to an **Oblivious Relay Resource**.
2. **Oblivious Relay Resource**: Sees the Client's IP address and the fixed 1-to-1 Gateway destination, forwards the opaque ciphertext, and returns the encapsulated response — **never seeing HTTP headers, URLs, or payloads** ([RFC 9458](https://www.rfc-editor.org/info/rfc9458/)).
3. **Oblivious Gateway Resource**: Decrypts the HPKE payload, dispatches the inner HTTP request to the **Target Resource**, and HPKE-encapsulates the response back through the Relay — **never seeing the Client's IP address**.

### Cloudflare OHTTP Suite Enforcement (Verified Dec 11, 2026)

- **Strict Role Separation**: Cloudflare enforces the non-collusion boundary technically: you must choose **either** Cloudflare's OHTTP Relay (closed beta, paired with a third-party gateway/backend) **or** Cloudflare's OHTTP Gateway (paid add-on on Pro/Business/Enterprise, paired with a third-party relay such as Fastly) — Cloudflare's Gateway **explicitly rejects** requests forwarded from a Cloudflare-operated relay, including Workers subrequests and O2O domains ([Cloudflare OHTTP Suite Docs](https://developers.cloudflare.com/ohttp/)).
- **Chunked OHTTP**: Supports streaming requests/responses incrementally rather than buffering entire payloads before HPKE encryption.

## Design Trade-Offs & Failure Modes

| Dimension               | Oblivious HTTP (`RFC 9458`)                                                                                       | Onion Routing (Tor / Veilid)        | Standard HTTPS            |
| ----------------------- | ----------------------------------------------------------------------------------------------------------------- | ----------------------------------- | ------------------------- |
| **Latency & Cost**      | Low (1 extra HTTP hop + HPKE)                                                                                     | High (3+ hops, circuit setup)       | Baseline                  |
| **Threat Model**        | Non-colluding Relay + Gateway (two independent operators)                                                         | Resists single/multi-node collusion | Origin sees client IP     |
| **Streaming Support**   | Chunked OHTTP (incremental encapsulation)                                                                         | Full TCP/stream tunneling           | Native                    |
| **Metadata Leak Risks** | Initial DNS/key-config lookup can leak client IP if not fetched via relay; app-level auth tokens re-link requests | Traffic timing correlation          | Full IP + TLS fingerprint |

- **Key Failure Modes**:
  1. **Accidental Re-Linkability**: Including a persistent user ID, cookie, or API key inside the inner OHTTP request defeats unlinkability — pair OHTTP with **Privacy Pass (`RFC 9576`–`9578`)** when authentication or rate limiting is needed.
  2. **Key-Config Bootstrap Leak**: Fetching the Gateway's HPKE key configuration directly from the Origin exposes the Client's IP unless distributed out-of-band or via a neutral CDN/relay.

## Relevance to `developing-today/code` (`id`, Fleet, Cloudflare)

- **Privacy-Preserving Crash Reports, Telemetry & AI Queries**: Running a Cloudflare OHTTP Gateway (or self-hosted Rust OHTTP gateway in Fleet) behind an independent relay lets **id** clients submit opt-in crash telemetry or private inference prompts without our servers ever seeing user IP addresses.
- **Chunked OHTTP for Streaming**: Chunked OHTTP makes IP-blind streaming responses viable for interactive **id** / agent queries without paying Tor-level latency.

## Primary Citations

1. [RFC 9458: Oblivious HTTP (RFC Editor, Jan 12, 2024)](https://www.rfc-editor.org/info/rfc9458/) — Relay/Gateway/Target architecture, HPKE encapsulation, non-collusion trust model, 1-to-1 relay mapping.
2. [draft-ietf-ohai-ohttp-10 (Datatracker)](https://datatracker.ietf.org/doc/draft-ietf-ohai-ohttp/10/) — `RFC 9292` Binary Representation of HTTP Messages normative reference.
3. [Cloudflare Oblivious HTTP Suite Docs (updated Dec 11, 2026)](https://developers.cloudflare.com/ohttp/) — Regular + chunked OHTTP, strict Relay vs. Gateway separation (rejects Cloudflare-to-Cloudflare relay flows), Pro/Business/Enterprise Gateway add-on, closed-beta Relay.
4. [Oblivious HTTP (Wikipedia)](https://en.wikipedia.org/wiki/Oblivious_HTTP) — Industry deployments (Apple, Google, Mozilla, Meta WhatsApp Private Processing over Fastly OHTTP relay).
