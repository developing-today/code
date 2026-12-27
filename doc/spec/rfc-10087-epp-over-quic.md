# RFC 10087: Extensible Provisioning Protocol (EPP) Transport over QUIC

- **Document:** RFC 10087 (Proposed Standard, November 2026)
- **Authors:** J. Yao, H. Li, M. Zhang, D. Keathley, J. Gould
- **Working Group / Area:** Registration Protocols Extensions (REGEXT) / Operations and Management Area (OPS)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10087/
- **DOI:** https://doi.org/10.17487/RFC10087
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 10087 specifies EPP over QUIC (`EoQ`), a pluggable transport mapping of the Extensible Provisioning Protocol (RFC 5730) onto QUIC (RFC 9000) secured with TLS 1.3 (RFC 9001). Traditional EPP over TCP (`EoT`, RFC 5734) requires a dedicated TCP connection per concurrent EPP session between domain registries and registrars. EoQ exploits QUIC stream multiplexing so multiple independent EPP sessions can share a single persistent QUIC connection while preserving strict per-session sequential command ordering.

A server MAY deploy EoQ alongside EoT or as a replacement for EoT, and clients MAY fall back to EoT if EoQ establishment fails.

## 2. Core Terminology and Session Mapping

- **EoQ connection:** A client-initiated, bidirectional QUIC stream opened on a QUIC connection negotiated with the `"EoQ"` ALPN token (RFC 7301). Maps 1-to-1 to an RFC 5730 client-server connection where the server sends an EPP `<greeting>`. EoQ supports ONLY client-initiated bidirectional streams (none of the other three QUIC stream types).
- **EoQ session:** An authenticated EoQ connection established after a successful EPP `<login>` command.
- **Port:** By default, an EoQ server MUST listen on UDP port `700` unless mutually agreed otherwise.
- **Idle timeout parameter:** Neither client nor server MUST set the QUIC `max_idle_timeout` transport parameter (RFC 9000 Section 18.2) to a non-zero value; session inactivity and lifetime limits are governed by EPP-level timers instead.

### 2.1 Session Lifecycle

1. Client establishes a QUIC connection with ALPN `"EoQ"` on UDP/700.
2. Client opens a bidirectional QUIC stream by transmitting the 24-octet **EoQ Connection Start Packet** (Section 3.2).
3. Server validates the Start Packet and responds with an EPP `<greeting>` on the same stream.
4. Client sends `<login>` and subsequent EPP commands; server returns each response on the same stream following the RFC 5730 EPP Server State Machine.
5. Client terminates cleanly via `<logout>`; upon receiving `<logout>`, the server MUST end the session and close the QUIC stream. Either peer closing the QUIC stream ends the EoQ session.
6. After the last QUIC stream closes, the server MAY close the underlying QUIC connection immediately or retain it according to local policy.

## 3. Wire Format and Framing

### 3.1 EPP Data Unit Format (Section 5)

To preserve transport pluggability with EoT (RFC 5734), every EPP data unit consists of:

- **Total Length (32 bits, unsigned big-endian network byte order):** Total length of the data unit in octets, INCLUDING the 4-octet header itself. The XML payload length equals `Total Length - 4`.
- **EPP XML Instance (variable length):** Exactly one complete EPP XML message. Batching multiple EPP commands in a single data unit is forbidden.

### 3.2 EoQ Connection Start Packet (Section 6)

Because QUIC streams are instantiated when data is sent, the client initializes an EoQ connection by sending an EoQ Connection Start Packet formatted as a Section 5 data unit whose payload is the exact 20-octet ASCII constant `"EoQ Connection Start"`:

| Field            | Length                | Value                    |
| ---------------- | --------------------- | ------------------------ |
| Total Length     | 4 octets (big-endian) | `0x00000018` (24 octets) |
| Constant Payload | 20 octets (ASCII)     | `"EoQ Connection Start"` |

If the received Start Packet is invalid (for example, `Total Length != 24` or payload mismatch), the server MUST close that QUIC stream (and MAY send an error indication first).

## 4. Message Exchange, Pipelining, and Error Handling

- **Command-response semantics:** Except for the initial `<greeting>`, all exchanges are client-initiated. Every response MUST be returned on the same QUIC stream as its command.
- **Pipelining:** Allowed over a QUIC stream, provided the server processes commands independently and strictly in the order sent.
- **Connection management errors:** A well-formed EPP packet yielding an EPP `x5zz` Connection Management error (RFC 5730 Section 3) causes the server to return the error response and then close the EoQ connection. A malformed packet causes the server to close the EoQ connection without returning an error response; any subsequent pipelined commands on that stream are not processed.
- **Command-arrival timeout:** Servers SHOULD enforce an idle timeout for receiving a well-formed EPP command (for example, 10-minute server idle timeout with 8-minute client keep-alive) and MUST close the stream if exceeded.
- **Stream closed mid-command:** If a stream closes after the server processes a command but before the response is delivered, the server MAY attempt to undo the command to maintain client-server consistency.

## 5. Operational Requirements

- **Discovery:** RFC 10087 defines no in-band EoQ discovery mechanism; operators advertise EoQ availability out-of-band.
- **Limits:** Servers SHOULD cap maximum concurrent QUIC streams per connection and configure idle session timeout, command processing timeout, and maximum session timeout. Client limits SHOULD be configured lower than server limits for graceful teardown.
- **Address validation and MTU:** Implementations MUST follow RFC 9000 Section 8 (address validation against amplification) and RFC 9000 Section 14 (MTU and fragmentation).
- **Authentication:** EoQ uses QUIC TLS 1.3 authentication (RFC 9001) with the same mutual/client-server credential practices established for EoT (RFC 5734).
- **Logging:** Operators SHOULD distinguish QUIC transport errors from EPP protocol failures in logs and MUST redact sensitive data (such as credentials and authorization info values).

## 6. 0-RTT and Session Resumption Rules (Section 8.8)

EPP commands fall into three classes: session management, queries, and transform commands.

- **Strict 0-RTT restriction:** ONLY read-only EPP query commands MAY be sent in 0-RTT STREAM frames. Session management and transform commands MUST NOT use 0-RTT.
- **Replay and privacy hygiene:** Clients SHOULD use TLS 1.3 resumption tickets only once (RFC 9846). Servers SHOULD issue tickets with a reasonable lifetime (for example, 6 hours) and SHOULD implement anti-replay protections per RFC 9846 Section 8.

## 7. Security Considerations

- **Stream exhaustion DoS:** Servers MUST bound concurrent QUIC streams per connection to prevent resource exhaustion (RFC 9000 Section 4.6).
- **4 GiB frame allocation attack:** Because the 32-bit `Total Length` field can advertise frames up to ~4 GiB, implementations MUST validate `Total Length` against a locally configured maximum frame size BEFORE allocating memory or buffering the frame.

## 8. IANA Considerations

- **TLS ALPN Protocol IDs (`tls-extensiontype-values`):**
  - Protocol: `EoQ`
  - Identification Sequence: `0x45 0x6F 0x51` (`"EoQ"`)
  - Reference: RFC 10087
- **Service Name and Transport Protocol Port Number Registry:**
  - Service Name: `epp`, Port: `700`, Transport: `UDP`
  - Description updated to: `"EPP running over QUIC"`
  - Reference: `[RFC5734] RFC 10087`
