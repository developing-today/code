# Research Supplement: RFC 7873 Domain Name System (DNS) Cookies

- **Batch**: `21513-b352` (`code-producer-seat`)
- **Track / Cells**: Track E (`E466`-`E468`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: D. Eastlake 3rd and M. Andrews, _Domain Name System (DNS) Cookies_, RFC 7873, May 2016 -- https://www.rfc-editor.org/rfc/rfc7873

## 1. Threat Model and EDNS0 `COOKIE` Option Wire Format (E466)

RFC 7873 introduces **DNS Cookies**, a lightweight, stateless-on-server EDNS0 mechanism (`OPTION-CODE = 10`) that mitigates two classic UDP DNS attacks without requiring TCP handshakes or DNSSEC:

1. **Off-Path Cache Poisoning**: Adds 64 bits of per-(client, server) entropy (Client Cookie) on top of the 16-bit DNS Query ID and UDP source port, preventing blind off-path spoofing of replies.
2. **UDP Reflection / Amplification DoS**: Allows a DNS server to distinguish return-routable clients (which echo a valid Server Cookie) from spoofed source-IP traffic, letting the server rate-limit or reject unauthenticated large UDP replies.

### EDNS0 Option 10 Wire Format

- **Client-only request (first contact)**: `OPTION-CODE = 10`, `OPTION-LENGTH = 8`, payload = `Client Cookie` (8 bytes, pseudorandom function of client secret + server IP).
- **Request with Server Cookie / Server response**: `OPTION-CODE = 10`, `OPTION-LENGTH = 16..40` (typically `16` bytes: 8-byte `Client Cookie` + 8-byte `Server Cookie`; RFC 7873 allows Server Cookie lengths of 8 to 32 bytes, refined to fixed 8 bytes in RFC 9018).
- **Malformed Lengths**: Any `OPTION-LENGTH` other than `8` or `16..40` MUST be rejected with `FORMERR` (`RCODE = 1`).

## 2. Client-Server Handshake and `BADCOOKIE` (`RCODE = 23`) (E467)

1. **Initial Query**: Client sends an 8-byte `Client Cookie` (no `Server Cookie`).
2. **Server Reply**:
   - Server computes `Server Cookie = PRF(Server Secret, Client Cookie || Client IP)` (stateless; no per-client server table needed) and echoes `Client Cookie || Server Cookie` in the response `OPT` record.
   - If the server is configured to enforce cookies (e.g., under load) and receives an invalid/missing Server Cookie over UDP, it replies with extended **`BADCOOKIE` (`RCODE = 23`)**, empty Answer, and the fresh `Client Cookie || Server Cookie` so the legitimate client can retry immediately.
3. **Subsequent Queries**: Client caches the `Server Cookie` per server IP and sends both `Client Cookie || Server Cookie`. Server recomputes the expected `Server Cookie` in constant time; a match proves return-routability of the client IP.
4. **Client Verification**: On receiving a response, a cookie-aware client MUST verify that the echoed `Client Cookie` matches the one it sent; mismatches are discarded as spoofed packets.

## 3. Anycast Interoperability and Spec-Gen Invariants (E468)

- **Shared Server Secret Across Anycast Nodes**: All servers behind a shared anycast IP MUST synchronize their rotating Server Secret (and accept the previous secret during rollover windows) to avoid spurious `BADCOOKIE` loops; RFC 9018 standardizes the interoperable SipHash-2-4 Server Cookie format across implementations.
- **DNS Protocol Test Targets**:
  1. Verify EDNS0 Option 10 with `OPTION-LENGTH = 8` is accepted and receives a response echoing the exact 8-byte Client Cookie plus an 8-byte Server Cookie (`OPTION-LENGTH = 16`).
  2. Verify malformed Option 10 lengths (e.g., `OPTION-LENGTH = 4`, `12`, or `44`) return `FORMERR` (`RCODE = 1`).
  3. Verify a query over UDP with a stale/forged Server Cookie against a cookie-enforcing server returns `BADCOOKIE` (`RCODE = 23`) with a valid replacement Server Cookie, and immediate retry with that cookie succeeds (`NOERROR`).
  4. Verify a cookie-aware client silently discards a response whose echoed `Client Cookie` does not match its request.
- **Primary Source**: D. Eastlake 3rd and M. Andrews, *Domain Name System (DNS) Cookies*, RFC 7873, May 2016 -- https://www.rfc-editor.org/rfc/rfc7873
