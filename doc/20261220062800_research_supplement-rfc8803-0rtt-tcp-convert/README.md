# Research Supplement: IETF RFC 8803 -- 0-RTT TCP Convert Protocol

- **Batch**: `21513-b430` (`code-producer-seat`)
- **Track / Cells**: Track B (`B571-B573`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - RFC 8803 (O. Bonaventure, M. Boucadair, S. Gundavelli, S. Seo, B. Hesmans, July 2020, Experimental, DOI: `10.17487/RFC8803`): https://www.rfc-editor.org/info/rfc8803/

## 1. Motivation and Explicit Proxy Model

Deploying new TCP extensions (such as Multipath TCP / RFC 8684 or `tcpcrypt` / RFC 8548) across the Internet is slow when both endpoints must be upgraded simultaneously. RFC 8803 specifies an explicit, operator-deployed application proxy called a **Transport Converter** and the **0-RTT TCP Convert Protocol (`Convert`)** to bridge an extension-capable Client to an unmodified Server with:

- **Zero Extra RTT**: Connection conversion adds no extra handshake round-trip compared to direct connections.
- **No Tunneling / Encapsulation**: Packets are proxied across two standard TCP legs rather than encapsulated inside tunnels.
- **Explicit Host Configuration**: Clients are explicitly configured with the Transport Converter's address and listening TCP port (unlike transparent middleboxes).

## 2. Dual-Leg Architecture and 0-RTT Handshake

The Transport Converter joins two TCP connections via a transport session entry `(C, c) <--> (T, t), (S, s), Lifetime`:

- **Upstream Connection**: Between Client `(C, c)` and the Transport Converter (using the desired TCP extension, e.g., MPTCP).
- **Downstream Connection**: Between the Transport Converter `(T, t)` and target Server `(S, s)` (standard TCP).

Handshake flow:

1. The Client sends a `SYN` to the Transport Converter whose payload carries Convert TLVs specifying the destination Server's IP address and port `(S, s)`.
2. Rather than immediately returning `SYN+ACK`, the Transport Converter initiates the downstream TCP handshake to `(S, s)` first.
3. Convert messages may appear **only** in `SYN`, `SYN+ACK`, or `ACK` segments. Absent local policy, the Transport Converter SHOULD silently ignore `SYN` segments carrying no Convert TLVs.
4. Once `Lifetime` expires or the session closes, the transport session entry is deleted.

## 3. Applicability

- **Multipath TCP (MPTCP) & 3GPP**: RFC 8803 is the foundational proxy mechanism referenced by 3GPP for MPTCP proxy deployments (enabling multi-access Wi-Fi + cellular aggregation to legacy single-path servers).

## 4. Verification Checklist (Integrator)

- Confirm the RFC Editor URL above resolves cleanly.
- Confirm ASCII cleanliness (`git diff --check`) and zero forbidden closing keywords.
