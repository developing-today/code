# RFC 9990: DMARC Aggregate Reporting

- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** DMARC / ART
- **Published:** May 2026
- **Editor:** A. Brotman (Comcast)
- **Obsoletes:** RFC 7489 (aggregate reporting sections)
- **Companion Documents:** RFC 9989 (DMARC Core), RFC 9991 (Failure Reporting)
- **DOI:** 10.17487/RFC9990
- **Canonical Source:** https://www.rfc-editor.org/info/rfc9990/

## 1. Overview and Scope

RFC 9990 specifies the XML schema, delivery mechanics, external-destination authorization protocol, and extensibility model for DMARC aggregate feedback reports. Reports are generated periodically (typically once per UTC day starting at 0000 UTC) by Mail Receivers and sent to URIs listed in the `rua` tag of a domain's DMARC Policy Record (RFC 9989).

Key rules:

- A separate report MUST be generated for each **DMARC Policy Domain** encountered during the reporting period, though a single report may contain multiple `record` elements covering distinct `RFC5322.From` subdomains that share that policy domain.
- Reports are scoped to a single policy configuration per report (if policy changed mid-period, senders MAY emit multiple reports or report the final observed configuration).
- Counts include all received messages, even if blocked by downstream filtering agents.

## 2. XML Document Structure (`urn:ietf:params:xml:ns:dmarc-2.0`)

Root element: `<feedback xmlns="urn:ietf:params:xml:ns:dmarc-2.0">` with required child order:

1. `version` (optional): MUST be `1.0` if present.
2. `report_metadata` (required): `org_name` (R), `email` (R), `extra_contact_info` (O, `@lang`), `report_id` (R), `date_range` (`begin`, `end` in UTC epoch seconds, non-overlapping periods), `error` (O, `@lang`), `generator` (O).
3. `policy_published` (required): `domain` (R), `p` (R), optional `sp`, `np`, `adkim` (`r`/`s`), `aspf` (`r`/`s`), `discovery_method` (`psl` or `treewalk`), `fo`, `testing` (`y`/`n`).
4. `extension` (optional): zero or more namespaced file-level extension elements (`<any processContents="lax">`).
5. `record` (one or more): strictly ordered children:
   - `row`: `source_ip` (RFC 3986 IPv4/IPv6), `count`, `policy_evaluated` (`disposition`: `none`/`pass`/`quarantine`/`reject`; aligned `dkim` and `spf`: `pass`/`fail`; optional `reason` list, REQUIRED whenever alignment fails and applied disposition differs from configured policy).
   - `identifiers`: `header_from` (R), `envelope_from` (O; may be empty on null reverse-path), `envelope_to` (O).
   - `auth_results`: uninterpreted `dkim*` (`domain`, **required** `selector`, `result` per RFC 8601 Sec 2.7.1, optional `human_result`) and `spf?` (`domain`, optional `scope` = `"mfrom"`, `result` per RFC 8601 Sec 2.7.2, optional `human_result`).
   - Optional record-level namespaced extension elements.

### 2.1 Policy Override Reasons (`reason.type`)

Allowed enum values: `local_policy`, `mailing_list`, `other`, `policy_test_mode` (exempted by `t=y`), `trusted_forwarder`.

### 2.2 Multiple DKIM Signatures Priority (Section 3.1.3)

When a message carries multiple DKIM signatures, reports SHOULD include at most **100 signatures** per `row`, prioritized in order:

1. Passing DKIM in strict alignment with `header_from`.
2. Passing DKIM in relaxed alignment with `header_from`.
3. Any other passing DKIM signatures.
4. Failing DKIM signatures.

## 3. Email Delivery Format & Identifiers (Section 3.5)

- **Transport:** SHOULD use TLS (SMTP+STARTTLS). Outbound report mail streams **MUST** themselves produce a DMARC-aligned `pass`.
- **Compression & Media Type:** XML payload SHOULD be GZIP-compressed (`application/gzip`, `.xml.gz`) or sent uncompressed (`text/xml`, `.xml`).
- **Attachment Filename ABNF:**
  `receiver "!" policy-domain "!" begin-timestamp "!" end-timestamp [ "!" unique-id ] "." ("xml" / "xml.gz")`
  Re-transmissions MUST reuse the exact original filename and identical `Report-ID` / `unique-id`.
- **Subject Header ABNF:**
  `Report Domain: <policy-domain> Submitter: <receiver> [Report-ID: <ridtxt>]`

## 4. Verifying External Destinations (Section 4)

When the Organizational Domain of a `rua` URI host (`destination host`) differs from the Organizational Domain of the DMARC Policy Record, the Mail Receiver **MUST** authorize the external destination before sending reports:

1. Construct `<policy-domain-A-label>._report._dmarc.<destination-host>` (abort if DNS length limits exceeded).
2. Query DNS TXT records at that name (transient DNS errors MAY defer delivery).
3. Parse returned TXT records as `tag=value` pairs; keep only records starting with `v=DMARC1` (trailing `;` optional).
4. If no valid record remains, MUST ignore the `rua` URI. (Wildcard `*._report._dmarc.<destination-host>` is permitted.)
5. If a confirming record includes a `rua` tag, override the destination URI ONLY if the overriding URI shares the exact same `destination host`; otherwise MUST NOT send to either the original or override URI.

## 5. Extensibility & IANA Considerations (Sections 5-6)

- **Extensibility:** Two `<any processContents="lax">` extension points (file-level `<extension>` and trailing record-level elements) MUST use extension-specific XML namespaces. Processors SHOULD ignore unknown extensions without error.
- **IANA Registrations:**
  - XML Namespace (`ns`): `urn:ietf:params:xml:ns:dmarc-2.0`
  - XML Schema (`schema`): `urn:ietf:params:xml:schema:dmarc-2.0` (Appendix A XSD)

## 6. Privacy and Security Considerations (Sections 7-8)

- Aggregate reports contain no individual user email addresses, individual client IPs, or message bodies.
- Multi-org PSDs not requiring DMARC face feedback-leakage risks if they publish `rua`; PSD DMARC feedback MUST be limited to aggregate reports (never failure reports).
- Report evaluators MUST harden GZIP decompressors and XML parsers against zip bombs, XML bombs, and malformed payloads, and guard against forged/high-volume report floods.
- Extensions are strongly discouraged from disclosing internal filtering/folder placement (Inbox vs. Spam).

## 7. Implementation Checklist

- [ ] Emit and validate XML against `urn:ietf:params:xml:ns:dmarc-2.0` (including required DKIM `selector`, `discovery_method`, `np`, `testing`, and `policy_test_mode`).
- [ ] Enforce one DMARC Policy Domain per report, cap DKIM results at 100 per `row` in priority order, and include `reason` whenever applied disposition overrides policy.
- [ ] Format attachment filenames, `Subject`, `Report-ID`, and GZIP (`application/gzip`) per Section 3.5.2, and DMARC-align outbound report streams.
- [ ] Implement external `rua` DNS TXT verification (`<domain>._report._dmarc.<dest>`) with same-host override validation.
- [ ] Protect ingestion pipelines with decompression size limits and hardened XML parsers.
