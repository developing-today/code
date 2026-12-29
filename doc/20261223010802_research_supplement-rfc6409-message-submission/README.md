# Research Supplement: RFC 6409 (STD 72) -- Message Submission for Mail

- **Batch**: `21513-b561` (Track C, items `C745-C747`)
- **Primary References**:
  - [RFC 6409 Info Page (STD 72)](https://www.rfc-editor.org/info/rfc6409/)
  - [RFC 6409 Full Text](https://pike.lysator.liu.se/docs/ietf/rfc/64/rfc6409.xml)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Separation of Submission (MSA) from Relay (MTA)

RFC 6409 (STD 72, November 2011; obsoletes RFC 4409, later updated by RFC 8314 for mandatory TLS) formally separates email message submission by a Mail Submission Agent (MSA) from server-to-server relay by a Mail Transfer Agent (MTA). While inter-server relay remains on TCP port 25, RFC 6409 reserves TCP port 587 for message submission using ESMTP with stricter authentication, policy, and header-hygiene rules. Separating submission from relay allows operators to enforce per-user authentication, submission-rights checks, and rate limits without breaking open port-25 inter-domain mail exchange.

## 2. Mandatory MSA Requirements (Section 4)

An RFC 6409-compliant MSA must enforce three foundational rules:

1. **General Rejection Code (Section 4.1)**: Reject improper `MAIL`, `RCPT`, or `DATA` commands with SMTP reply code `554` unless a more specific code applies.
2. **Fully Qualified Domains (Section 4.2)**: Ensure all domains in the SMTP envelope (and in address header fields if the MSA inspects or alters message text beyond adding trace headers) are fully qualified, rejecting malformed references with `554`. Local conventions that expand single-level names (such as `sales` -> `sales.example.net`) should reject incomplete multi-level domains (such as `squeaky.sales`).
3. **Require Authentication (Section 4.3)**: By default, reject unauthenticated `MAIL` commands with reply code `530` unless authentication or authorization was already established (for example, via SMTP AUTH or a protected subnetwork).

## 3. Policy Enforcement and Message Fixup (Sections 6 & 8)

RFC 6409 enumerates optional and recommended MSA transformations that MTAs do not perform during relay:

- **Authorization**: Enforce submission rights on `MAIL FROM` (Section 6.1) and recipient permissions on `RCPT TO` using reply code `550` with enhanced status codes such as `5.7.1` (Section 6.2).
- **Header Completion and Security**: Add a valid `Sender` address if needed (Section 8.1), add or fix a missing/malformed `Date` field (Section 8.2), add or replace a missing/invalid `Message-ID` (Section 8.3, `SHOULD`), apply MIME transfer encoding (Section 8.4), and optionally sign (e.g., DKIM, Section 8.5) or encrypt (Section 8.6) the message per organizational policy.

## 4. Relevance to developing-today/code

For outbound notification and transactional mail pipelines in `developing-today/code`:

1. Always route application-generated email through authenticated submission endpoints (port 587 with `STARTTLS` or port 465 implicit TLS per RFC 8314) rather than raw port-25 relay.
2. Generate valid `Date` and `Message-ID` headers and fully qualified envelope domains client-side so MSAs do not have to guess or reject malformed submissions with `554`.
