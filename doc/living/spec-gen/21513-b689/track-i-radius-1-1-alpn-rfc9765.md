# RFC 9765: RADIUS/1.1: Leveraging Application-Layer Protocol Negotiation (ALPN) to Remove MD5 (Track I, I910-I912)

- **Batch:** `21513-b689` (Track I: `I910`, `I911`, `I912`)
- **Primary Source:** RFC 9765, _RADIUS/1.1: Leveraging Application-Layer Protocol Negotiation (ALPN) to Remove MD5_ (A. DeKok, IETF RADEXT WG, April 2025, Experimental; updates RFC 2865, RFC 2866, RFC 5176, RFC 6613, RFC 6614, RFC 7360) - https://www.rfc-editor.org/info/rfc9765/
- **Issue References:** Refs #21513, Refs #18437, Refs #20785

## 1. ALPN Negotiation, TLS 1.3+, and Session Resumption (I910)

RFC 9765 defines **RADIUS/1.1**, a transport profile for RADIUS over TLS (`2083/tcp`) and DTLS (`2083/udp`) that eliminates the RADIUS shared secret and all MD5-based packet authentication and attribute obfuscation (aiding FIPS 140-3 compliance). RADIUS/UDP and RADIUS/TCP are unchanged.

### 1.1 IANA ALPN Protocol IDs and Negotiation Matrix (Sections 3 & 10)

- **Registered ALPN strings:**
  - `"radius/1.0"` (`0x72 0x61 0x64 0x69 0x75 0x73 0x2f 0x31 0x2e 0x30`) -- historic RADIUS/(D)TLS.
  - `"radius/1.1"` (`0x72 0x61 0x64 0x69 0x75 0x73 0x2f 0x31 0x2e 0x31`) -- RADIUS/1.1 transport profile.
- **TLS version requirement:** Implementations MUST require **TLS 1.3 or later** (Section 3.4).
- **Default configuration:** Implementations supporting both versions MUST default `Version` to `"1.0, 1.1"`. Implementations supporting only `1.1` MUST default to `"1.1"` (NOT RECOMMENDED until ecosystem migration completes).
- **No silent activation:** Where ALPN is not configured or not received, systems MUST NOT use RADIUS/1.1.
- **Mismatch handling:** When client sends ALPN and server has no compatible protocol, server MUST send TLS alert `no_application_protocol` (`120`) and close the connection. When a TLS alert cannot be sent and one end requires ALPN while the other omits it, the requiring end MAY send a `Protocol-Error` (RFC 7930) packet inside the tunnel with `Token = 0x00000000`, `Error-Cause = 406` (`Unsupported Extension`), and `Reply-Message`, then MUST close the connection.

### 1.2 Session Resumption Anti-Downgrade (Section 3.5)

- If `"radius/1.1"` was negotiated on a session, both client and server MUST bind that requirement to the session ticket and behave as if `Version = "1.1"` (require) on resumption.
- Resuming clients MUST advertise only `"radius/1.1"` for that ticket; if a client attempts to resume a `"radius/1.1"` ticket without signaling `"radius/1.1"`, the server MUST close the connection with an appropriate TLS error.
- Upgrading from historic RADIUS/TLS to `"radius/1.1"` on a resumed session IS permitted.

## 2. RADIUS/1.1 Packet Header and Token Semantics (I911)

### 2.1 20-Octet Header Layout (Section 4.1)

| Offset  | Length    | Field        | RADIUS/1.1 Rules                                                               |
| :------ | :-------- | :----------- | :----------------------------------------------------------------------------- |
| `0`     | 1 octet   | `Code`       | Unchanged from RFC 2865.                                                       |
| `1`     | 1 octet   | `Reserved-1` | Replaces legacy `Identifier`. MUST be `0` on send; MUST be ignored on receive. |
| `2..3`  | 2 octets  | `Length`     | Unchanged (default 4096-octet max; RFC 7930 larger packets still usable).      |
| `4..7`  | 4 octets  | `Token`      | Replaces `Identifier` + Authenticator correlation across all packet codes.     |
| `8..19` | 12 octets | `Reserved-2` | MUST be `0` on send; MUST be ignored on receive.                               |

### 2.2 Token Generation and Deduplication (Section 4.2)

- **Sender:** MUST generate `Token` from a per-connection 32-bit counter (SHOULD initialize to a random 32-bit value per connection), incremented for every new unique packet regardless of `Code`. Retransmissions over DTLS MUST keep the exact same `Token`; any modified retransmission (e.g., updated `Acct-Delay-Time`) MUST use a new `Token`. Counter wrap-around requires no special action.
- **Receiver:** Treats `Token` as an opaque 4-octet blob and deduplicates **only** on `(connection, Token)` (SHOULD NOT deduplicate on reliable TLS; MUST deduplicate on UDP-based DTLS, caching replies 5-30 seconds per RFC 5080). If a sender reuses a `Token` for a distinct outstanding packet on the same connection, the receiver MUST close the connection.
- **Status-Server (Section 6.2):** Reserving `Identifier = 0` as a watchdog MUST NOT be used in RADIUS/1.1.

## 3. Attribute Handling, Error Signaling, and Verification Assertions (I912)

### 3.1 De-Obfuscated and Forbidden Attributes (Section 5)

- **De-obfuscated attributes:** Shared-secret MD5 obfuscation is removed; encode directly using base data types:
  - `User-Password`: `string` (`1..128` octets, no MD5 XOR).
  - `Tunnel-Password`: tagged `string` directly (no Salt or Data-Length fields).
  - Vendor-Specific obfuscated keys (`MS-MPPE-Send-Key`, `MS-MPPE-Recv-Key`): plain `string`.
- **`CHAP-Challenge` (Section 5.1.2):** Clients sending `CHAP-Password` over RADIUS/1.1 MUST include `CHAP-Challenge` (Request Authenticator no longer exists). Proxies translating from legacy transport without `CHAP-Challenge` MUST populate `CHAP-Challenge` from the incoming Request Authenticator.
- **Forbidden attributes (MUST NOT send; treat as invalid attribute per RFC 6929 Section 2.8 if received):**
  - `Message-Authenticator` (RFC 3579) -- proxies forwarding from RADIUS/1.1 to UDP/TCP SHOULD re-add it.
  - `Message-Authentication-Code` and `MAC-Randomizer` (RFC 6218).
  - `Original-Packet-Code` (RFC 7930) -- redundant because `Token` is unique across all codes.

### 3.2 `Protocol-Error` and `Access-Reject` Updates (Sections 6.1 & 7.2)

- When unable to process `Access-Request` or `Accounting-Request`, a RADIUS/1.1 server MUST return `Protocol-Error` with `Error-Cause`: proxies MUST use `502` (`Request Not Routable (Proxy)`) or `505` (`Other Proxy Processing Error`); home servers MUST default to `506` (`Resources Unavailable`). Clients receiving `502`/`505`/`506` MUST re-route to a different server (MUST NOT resend over the same connection).
- **RFC 5176 update:** `Error-Cause` is now explicitly permitted (and RECOMMENDED where appropriate) in `Access-Reject` packets.

### 3.3 Verification Assertions

- Handshake rejects TLS < 1.3 and closes resumed `"radius/1.1"` tickets if `"radius/1.1"` is omitted.
- Encoder zeroes `Reserved-1` and `Reserved-2`, strips `Message-Authenticator` / `Original-Packet-Code`, and encodes `User-Password` and `Tunnel-Password` without MD5 obfuscation or salt.
- Proxy translator synthesizes `CHAP-Challenge` from legacy Request Authenticator when bridging to RADIUS/1.1.
