# IETF RFC 2034: SMTP Service Extension for Returning Enhanced Error Codes

- **Track / Cells**: Track E (`E790-E792`)
- **Batch**: `21513-b596` (`offset-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [IETF RFC 2034 -- SMTP ENHANCEDSTATUSCODES](https://datatracker.ietf.org/doc/html/rfc2034)

## 1. Motivation and Background

Classic three-digit SMTP reply codes (RFC 5321, e.g., `550`, `451`, `452`) are intentionally coarse: `550` can mean an unknown local user, a policy/spam block, a malformed recipient address, or a full mailbox, forcing clients and automated bounce processors to scrape brittle human-readable reply text.

IETF RFC 2034 defines the `ENHANCEDSTATUSCODES` Extended SMTP (ESMTP) service extension so servers prepend machine-readable, structured `class.subject.detail` status codes (from the IANA/RFC 3463 registry) to the text portion of all `2xx`, `4xx`, and `5xx` SMTP responses.

## 2. Extension Advertisement and Reply Format

### 2.1 EHLO Keyword

- **EHLO keyword**: `ENHANCEDSTATUSCODES` (takes no parameters).
- **No new commands or command parameters**: Once advertised in `EHLO`, the server includes enhanced status codes in its responses automatically; clients need not send any opt-in parameter.

### 2.2 Reply Syntax

Every `2xx`, `4xx`, and `5xx` reply line carries the enhanced status code immediately after the three-digit SMTP reply code and separator (` ` or `-`), followed by a single space and the human-readable text:

```text
250 2.1.5 Recipient <alice@example.com> OK
452 4.2.2 Mailbox full, try again later
550 5.1.1 User unknown in local recipient table
552 5.3.4 Message size exceeds fixed maximum message size
```

Important structural rules from RFC 2034 Section 4:

- **Class alignment**: The leading `class` digit (`2`, `4`, or `5`) **must** match the leading digit of the three-digit SMTP reply code (`2xx` -> `2.x.y`, `4xx` -> `4.x.y`, `5xx` -> `5.x.y`).
- **Multi-line replies**: In multi-line `2xx`, `4xx`, or `5xx` responses (excluding `EHLO` capability listings and `3xx` intermediate replies like `354`), **every** line carries the enhanced status code prefix so parsers never lose context across wrapped lines.
- **Excluded replies**: `EHLO` responses (`250-...`), `HELP` / `VRFY` informational lines where inappropriate, and `3xx` intermediate continuation responses (such as `354 Start mail input`) do not carry enhanced status codes.

## 3. Common Subject/Detail Categories (RFC 3463 Registry)

| Enhanced Code     | Meaning                                                 | Typical SMTP Code |
| :---------------- | :------------------------------------------------------ | :---------------- |
| `2.1.0` / `2.1.5` | Originator / destination address valid                  | `250`             |
| `4.2.2`           | Mailbox full (transient)                                | `452`             |
| `4.7.0`           | Temporary security/policy/greylisting deferral          | `451`             |
| `5.1.1`           | Bad destination mailbox address (user unknown)          | `550`             |
| `5.3.4`           | Message too big for system                              | `552`             |
| `5.7.1`           | Delivery not authorized / policy or DMARC/SPF rejection | `550`             |

## 4. Operational and Engineering Relevance

- **Structured bounce classification**: Mail relays and Delivery Status Notification (RFC 3461/3464) generators copy the `class.subject.detail` code directly into `Status:` fields of `message/delivery-status` reports, enabling accurate hard-bounce vs. soft-bounce handling without regex scraping.
- **Backward compatibility**: Legacy SMTP clients that ignore `ENHANCEDSTATUSCODES` simply treat the `X.Y.Z` token as the leading words of the reply text.

## 5. Verification Notes (Integrator Side)

- Confirm Markdown renders cleanly and the primary RFC URL resolves (`https://datatracker.ietf.org/doc/html/rfc2034`).
- Confirm `git apply --check` and `sha256sum -c SHA256SUMS` pass cleanly on the target commit.
