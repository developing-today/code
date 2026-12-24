# Research Supplement: RFC 8449 -- Record Size Limit Extension for TLS (`record_size_limit`)

- **Batch**: `21513-b149` (`code-producer-seat`)
- **Track / Cells**: Track B (`B196`-`B198`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 8449: Record Size Limit Extension for TLS](https://www.rfc-editor.org/info/rfc8449/), which defines the `record_size_limit` extension (valid in all TLS versions, appearing in `ClientHello` and `EncryptedExtensions` in TLS 1.3) and formally deprecates RFC 6066's `max_fragment_length` extension.

## 2. Why `max_fragment_length` Was Deprecated (`B196`)

RFC 6066's `max_fragment_length` suffered from structural flaws that made it unsuitable for modern TLS and constrained/IoT deployments:

- **Coarse fixed enum**: Only 4 discrete values (512, 1024, 2048, 4096 bytes) were allowed, preventing PMTU-aligned tuning (such as ~1300-1400 byte records to avoid IP fragmentation on 1500-byte Ethernet links).
- **Forced symmetry**: A single negotiated limit constrained both directions, even though record-size limits are primarily a **receiver** buffer/atomicity constraint (senders can often stream larger records than constrained receivers can buffer for atomic AEAD decryption).
- **No server initiation**: Only the client could propose a limit; servers could not independently advertise their own receive buffer limit.

RFC 8449 Section 5 deprecates `max_fragment_length` (IANA TLS Extension Registry Recommended = `N`) in favor of `record_size_limit` (Recommended = `Y`).

## 3. `record_size_limit` Wire Semantics and TLS 1.3 Accounting (`B197`)

- **Asymmetric advertisement**: Each endpoint advertises a 16-bit unsigned integer (`uint16 RecordSizeLimit`) representing the maximum **plaintext** record size it is willing to **receive**. The peer MUST NOT send protected records whose plaintext exceeds the advertised limit.
- **Minimum and maximum bounds**:
  - Values below `64` octets are invalid: an endpoint receiving a `record_size_limit` < 64 MUST abort the handshake with an `illegal_parameter` alert.
  - Endpoints cannot use `record_size_limit` alone to raise the protocol maximum above $2^{14} = 16384$ octets (TLS 1.3 `RFC 8446` limit; larger records require separate explicit flag extensions such as [draft-mattsson-tls-super-jumbo-record-limit](https://www.ietf.org/archive/id/draft-mattsson-tls-super-jumbo-record-limit-01.html)).
- **TLS 1.3 inner plaintext content-type byte**: In TLS 1.3, the protected `TLSInnerPlaintext` includes the application content plus 1 octet for the `ContentType` plus any optional padding. That 1-octet `ContentType` counts **toward** `record_size_limit` (so an endpoint advertising `record_size_limit = 16385` in TLS 1.3 permits a full 16384-byte application payload plus the 1-byte content type). Implementations sending minimal padding always remain compliant.
- **Mutual exclusion**: If a server receives both `record_size_limit` and `max_fragment_length`, it MUST ignore `max_fragment_length` and negotiate `record_size_limit`.

## 4. Operational & Resumption Behavior (`B198`)

- **Renegotiated on resumption**: Record size limits apply only to records protected by keys from the handshake that negotiated them; on session resumption, the limit is renegotiated and may differ or be absent.
- **Head-of-line & TTFB tuning**: Advertising a smaller `record_size_limit` (e.g., ~1369-4096 bytes) on latency-sensitive links prevents large 16 KiB TLS records from delaying decryption until all TCP segments arrive (TLS record head-of-line blocking).

## 5. Actionable Engineering & Lint Takeaways

1. **Reject deprecated `max_fragment_length` in TLS policy lints**: Flag TLS configurations enabling RFC 6066 `max_fragment_length` and recommend RFC 8449 `record_size_limit`.
2. **Validate `record_size_limit` bounds (`>= 64`, `<= 16385` for TLS 1.3 / `<= 16384` for TLS 1.2)**: Enforce `illegal_parameter` rejection on out-of-range values and account for the 1-byte TLS 1.3 `ContentType` overhead.
3. **Never carry `record_size_limit` across resumed sessions without renegotiation**: Reset record framing limits per handshake.

## 6. References

- [RFC 8449: Record Size Limit Extension for TLS (RFC Editor)](https://www.rfc-editor.org/info/rfc8449/)
- [IETF Draft: Large Record Sizes for TLS and DTLS (RFC 8449 context)](https://www.ietf.org/archive/id/draft-mattsson-tls-super-jumbo-record-limit-01.html)
