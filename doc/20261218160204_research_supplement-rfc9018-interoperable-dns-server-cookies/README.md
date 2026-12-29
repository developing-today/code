# Research Supplement: RFC 9018 Interoperable DNS Server Cookies

- **Batch**: `21513-b354` (`code-producer-seat`)
- **Track / Cells**: Track E (`E469`-`E471`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: O. Sury, W. Toorop, and D. Eastlake 3rd, _Interoperable Domain Name System (DNS) Server Cookies_, RFC 9018, April 2021 -- https://www.rfc-editor.org/rfc/rfc9018

## 1. Motivation: Multi-Vendor Anycast Interoperability (E469)

RFC 7873 defined DNS Cookies (`EDNS0 Option 10`) but left the internal construction and length (8..32 bytes) of the **Server Cookie** implementation-defined. In real-world anycast deployments mixing heterogeneous DNS servers (e.g., BIND 9, Knot DNS, NSD, PowerDNS, Unbound) behind a single IP address, incompatible Server Cookie algorithms caused endless `BADCOOKIE` (`RCODE = 23`) storms even when all nodes shared the same secret key.

RFC 9018 updates RFC 7873 by specifying a single mandatory-to-implement, interoperable **16-byte** Server Cookie format (total EDNS0 `COOKIE` option payload = 24 bytes: 8-byte Client Cookie + 16-byte Server Cookie):

- **Server Cookie Layout (16 bytes total)**:
  1. **`Version`** (1 byte): `0x01` (fixed for RFC 9018 v1).
  2. **`Reserved`** (3 bytes): `0x00 0x00 0x00` (must be zero on generation; included in MAC input).
  3. **`Timestamp`** (4 bytes): Unsigned 32-bit big-endian Unix time in seconds (RFC 1982 serial-number arithmetic used for wrap-around comparison).
  4. **`Hash`** (8 bytes): `SipHash-2-4(Key = 128-bit Server Secret, Input = Client Cookie (8B) || Version (1B) || Reserved (3B) || Timestamp (4B) || Client IP (4B IPv4 or 16B IPv6))`.

## 2. Timestamp Freshness Windows and Secret Rollover (E470)

RFC 9018 defines strict validation windows for the 32-bit `Timestamp` field to prevent indefinite replay while tolerating modest clock skew across anycast clusters:

1. **Acceptance Window**:
   - Reject if `Timestamp` is more than **1 hour (`3600` s)** in the past OR more than **5 minutes (`300` s)** in the future relative to the server's current time (compared via RFC 1982 32-bit serial arithmetic).
2. **Proactive Refresh Threshold**:
   - If the Server Cookie is valid and its `Timestamp` is older than **30 minutes (`1800` s)** (or was authenticated with an old rollover secret), the server answers the query normally (`NOERROR`) AND issues a **freshly timestamped Server Cookie** in the response `OPT` record so the client never hits a `BADCOOKIE` round-trip.
3. **Key Rollover**:
   - Operators configure both a primary 128-bit secret and a previous secret during rollover; servers verify incoming cookies against the primary secret first, falling back to the previous secret, and always mint new cookies using the primary secret.

## 3. Constant-Time Verification and Spec-Gen Invariants (E471)

- **IPv4-Mapped IPv6 Handling**: Servers MUST pass the canonical 4-byte IPv4 address for IPv4 clients (never 16-byte `::ffff:a.b.c.d`) and the 16-byte IPv6 address for native IPv6 clients into SipHash-2-4 so multi-vendor nodes produce identical 8-byte tags.
- **Test Vectors (RFC 9018 Appendix A)**: RFC 9018 publishes exact SipHash-2-4 test vectors (client cookie, server secret, IPv4/IPv6 client IP, timestamp, expected 16-byte server cookie) for cross-implementation conformance testing.
- **DNS Server Test Targets**:
  1. Verify SipHash-2-4 Server Cookie generation matches RFC 9018 Appendix A test vectors byte-for-byte for both IPv4 (4-byte) and IPv6 (16-byte) client addresses.
  2. Verify incoming Server Cookie with `Timestamp` older than `now - 3600s` or newer than `now + 300s` is rejected (`BADCOOKIE`) even if the SipHash-2-4 tag matches.
  3. Verify incoming valid Server Cookie aged between `1800s` and `3600s` succeeds (`NOERROR`) and returns a refreshed Server Cookie with current `Timestamp`.
  4. Verify incoming Server Cookie with `Version != 0x01` or non-zero `Reserved` bytes fails v1 validation cleanly.
- **Primary Source**: O. Sury, W. Toorop, and D. Eastlake 3rd, _Interoperable Domain Name System (DNS) Server Cookies_, RFC 9018, April 2021 -- https://www.rfc-editor.org/rfc/rfc9018
