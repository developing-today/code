# RFC 9567: DNS Error Reporting via EDNS0 Report-Channel and `_er` QNAMEs

- **Track / Matrix Cells**: Track E (`E358`-`E360`)
- **Batch**: `21513-b271` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [RFC 9567: DNS Error Reporting](https://www.rfc-editor.org/info/rfc9567/)
  - [RFC Editor DNS Subject Index](https://www.rfc-editor.org/subjects/dns/)

## 1. Operational Problem and Architecture

DNS zone operators historically had no automated signal when validating resolvers failed to resolve or DNSSEC-validate records due to broken delegations, expired signatures, or stale secondary zones. RFC 9567 (Proposed Standard, April 2024) defines an opt-in, in-band feedback loop: an authoritative server advertises a monitoring agent domain via an unsolicited EDNS0 `Report-Channel` option, and a validating resolver reports Extended DNS Errors (RFC 8914) by issuing a standard DNS `TXT` query whose QNAME encodes the failure details.

## 2. Authoritative Server and EDNS0 Report-Channel Rules

- **Unsolicited Advertisement**: The authoritative server includes the EDNS0 `Report-Channel` option unsolicited in responses; resolvers MUST NOT send the `Report-Channel` option in outbound queries.
- **Single Option Limit**: An authoritative response MUST NOT contain more than one `Report-Channel` option.
- **Empty Agent Domain Opt-Out**: If the authoritative server returns an empty `AGENT DOMAIN` field in the `Report-Channel` option, the reporting resolver MUST NOT send DNS error reports for that response.

## 3. Report Query QNAME Construction

When an error occurs, the reporting resolver constructs a `TXT` query QNAME by concatenating six components in order:

```text
_er.<qtype>.<qname-labels>.<ede-code>._er.<agent-domain>
```

| Segment          | Encoding Rule                                                                                                                |
| ---------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| Leading `_er`    | Literal label `"_er"` marking the start of the report payload.                                                               |
| `<qtype>`        | Decimal QTYPE value from the failing query (e.g., `1` for `A`; multiple QTYPEs ordered and hyphen-separated such as `1-28`). |
| `<qname-labels>` | Non-null labels of the subject query name that triggered the error.                                                          |
| `<ede-code>`     | Decimal Extended DNS Error (RFC 8914) code in a single label.                                                                |
| Delimiter `_er`  | Literal label `"_er"` separating the report metadata from the agent domain.                                                  |
| `<agent-domain>` | Domain name received from the authoritative server's EDNS0 `Report-Channel` option.                                          |

## 4. Caching, Loop Prevention, and Security Controls

- **Response Caching**: The monitoring agent responds to the `TXT` query so the reporting resolver caches the response and naturally dampens duplicate error floods.
- **Cascading-Error Guard**: Resolving the report QNAME itself could encounter DNS errors; resolvers MUST enforce a maximum expense or recursion depth limit to prevent infinite reporting cascades.
- **Validation and Anti-Spoofing**: Resolvers MUST validate responses from the monitoring agent with no special exemptions and SHOULD transmit reports over TCP (RFC 7766) or other connection-oriented transports (or RFC 7873 DNS authentication tokens) to resist source-address spoofing.
- **Privacy**: Resolvers SHOULD use QNAME minimization (RFC 9156) when sending error reports, and operators should note that reports can reveal local resolver misconfigurations such as stale DNSSEC trust anchors.
  | Segment | Encoding Rule |
  |---|---|
  | Leading `_er` | Literal label `"_er"` marking the start of the report payload. |
  | `<qtype>` | Decimal QTYPE value from the failing query (e.g., `1` for `A`; multiple QTYPEs ordered and hyphen-separated such as `1-28`). |
  | `<qname-labels>` | Non-null labels of the subject query name that triggered the error. |
  | `<ede-code>` | Decimal Extended DNS Error (RFC 8914) code in a single label. |
  | Delimiter `_er` | Literal label `"_er"` separating the report metadata from the agent domain. |
  | `<agent-domain>` | Domain name received from the authoritative server's EDNS0 `Report-Channel` option. |
