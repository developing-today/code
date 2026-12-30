# Research Supplement: RFC 7505 Null MX Resource Record

- **Batch**: `21513-b348` (`code-producer-seat`)
- **Track / Cells**: Track E (`E460`-`E462`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: J. Levine and M. Delany, _A "Null MX" No Service Resource Record for Domains That Accept No Mail_, RFC 7505, June 2015 -- https://www.rfc-editor.org/rfc/rfc7505

## 1. Motivation and Exact Wire/Zone Syntax (E460)

Under RFC 5321 Section 5.1, when a domain publishes no `MX` record, a sending MTA falls back to querying `A` and `AAAA` records for that domain and attempting SMTP delivery directly to those web/application hosts. For domains that serve HTTP or APIs but never accept email, this fallback wastes connection retries, queues bounces for days, and exposes non-mail hosts to SMTP probes.

RFC 7505 standardizes the **Null MX** convention:

```text
example.com.    IN MX 0 .
```

- **Preference**: `0` (mandatory by RFC 7505 Section 3; a single `MX` record with preference `0`).
- **Exchange**: `.` (the zero-length DNS root label, encoded as a single `0x00` octet on the wire).
- **Exclusivity Rule**: A domain advertising Null MX MUST NOT publish any other `MX` records alongside `MX 0 .`. If a domain publishes both `MX 0 .` and a non-root `MX` record, the configuration is malformed (RFC 7505 Section 3).

## 2. Client MTA Interpretation and Bounce Semantics (E461)

When an SMTP client performs an `MX` lookup for a recipient domain and receives `MX 0 .`:

1. **Immediate Permanent Failure (No `A`/`AAAA` Fallback)**: The client MUST treat the domain as accepting no mail and MUST NOT fall back to `A` or `AAAA` address records.
2. **Immediate Bounce Generation**: The MTA immediately returns a permanent non-delivery report (typically enhanced status code `5.1.10`, _Recipient address has null MX_, registered by RFC 7505 Section 4) rather than queueing for temporary retry (`4xx`).
3. **Mixed / Malformed `MX` RRset Handling**: If a misconfigured zone publishes `MX 0 .` alongside other `MX` records, RFC 7505 Section 3 notes the client MAY either treat the domain as accepting no mail or ignore the `MX 0 .` record and try the remaining exchanges (though treating it as invalid/non-deliverable is safest for strict validators).
4. **Non-Empty Preference**: Even if a zone erroneously publishes `MX 10 .`, the root label `.` can never have `A`/`AAAA` records, so RFC 7505 directs clients to treat any `MX` record pointing to `.` as non-deliverable.

## 3. Interaction with SPF, DMARC, and Spec-Gen Invariants (E462)

- **Complementary to SPF/DMARC**: Null MX governs **inbound** mail delivery (`RCPT TO` domain); it does not prevent spoofing of `MAIL FROM` or `From:` headers. Domains that neither send nor receive email pair `MX 0 .` with `v=spf1 -all` and `v=DMARC1; p=reject;`.
- **DNSSEC Negative Proof vs. Explicit Positive Record**: Because `MX 0 .` is an explicit positive `MX` RRset, it can be signed with `RRSIG` and cached cleanly for its `TTL` without relying on `NODATA` negative caching (`SOA` minimum TTL).
- **DNS & MTA Test Targets**:
  1. Verify a zone publishing `MX 0 .` suppresses all `A`/`AAAA` fallback queries during SMTP target resolution.
  2. Verify permanent failure status `5.1.10` is emitted immediately with zero retry deferral.
  3. Verify zone linter flags a domain publishing both `MX 0 .` and `MX 10 mail.example.com.` as an RFC 7505 violation.
  4. Verify wire encoding of the Null MX RDATA is exactly 3 octets: `0x00 0x00 0x00` (2-byte preference `0` + 1-byte root label `0x00`).
- **Primary Source**: J. Levine and M. Delany, _A "Null MX" No Service Resource Record for Domains That Accept No Mail_, RFC 7505, June 2015 -- https://www.rfc-editor.org/rfc/rfc7505

2. **Immediate Bounce Generation**: The MTA immediately returns a permanent non-delivery report (typically enhanced status code `5.1.10`, _Recipient address has null MX_, registered by RFC 7505 Section 4) rather than queueing for temporary retry (`4xx`).
