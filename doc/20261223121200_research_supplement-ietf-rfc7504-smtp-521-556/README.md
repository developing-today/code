# IETF RFC 7504: SMTP `521` and `556` Reply Codes

- **Track**: Track E (`E772-E774`)
- **Batch**: `21513-b583` (`code-producer-seat`)
- **Primary Source**: J. Klensin, _SMTP 521 and 556 Reply Codes_, IETF Proposed Standard RFC 7504, June 2015, DOI `10.17487/RFC7504` (`https://www.rfc-editor.org/info/rfc7504/`). Updates RFC 1846 and RFC 5321 (Sections 4.2.2 and 4.2.3).
- **Companion Specification**: RFC 7505 (J. Levine & M. Delany, _A "Null MX" No Service Resource Record for Domains That Accept No Mail_, `MX 0 .`).

## 1. Purpose and Formalization

Many Internet hosts and domains do not accept email for technical, operational, or administrative reasons. Prior to RFC 7504, SMTP reply code `521` existed only in an Experimental specification (RFC 1846, September 1995), while relays encountering a domain advertising a Null MX record (`MX 0 .`, RFC 7505) lacked a dedicated permanent reply code distinguishing "domain accepts no mail" from generic `554` or policy rejections.

RFC 7504 formally ends the RFC 1846 experiment and adds two permanent negative completion reply codes to RFC 5321's function-group and numerical reply-code lists:

1. **`521` -- "Host does not accept mail"**
2. **`556` -- "Domain does not accept mail"**

## 2. Normative Semantics

### `521` (Connection-Opening Host Refusal)

- Reserved strictly for **connection-opening time**, replacing the normal `220` service-ready greeting to indicate that the host does not accept mail under any circumstances (for example, `S: 521 Server does not accept mail`).
- Distinct from `554` (which covers broad policy refusals for specific sources, destinations, or addresses).
- After sending `521`, if the client sends anything other than `QUIT`, the server may continue returning `521` or close the connection; when running a dummy listener to conserve resources, closing the connection after `521` is generally preferable.

### `556` (Relay / Command-Level Domain Refusal)

- Returned by an SMTP server or relay in response to a command such as `RCPT TO` (for example, `S: 556 Domain does not accept mail`) when it can determine without opening a connection -- notably via an RFC 7505 Null MX (`MX 0 .`) DNS record -- that the target domain accepts no mail.
- Clients MUST treat `556` as a permanent negative completion reply (immediate permanent failure for that command, with no retry loop).

## 3. Spec-Gen Invariants and Validation Checklist

- **No Retry on `521` or `556`**: Treat both `521` (at greeting) and `556` (at `RCPT TO`) as permanent failures; never queue for transient retry.
- **Greeting-Only Scope for `521`**: Do not emit `521` mid-session for per-recipient or per-sender policy rejections; use `554` or `556` as appropriate.
- **Null MX Pairing**: When an outbound MTA resolves a single `MX 0 .` RR per RFC 7505, fail fast and surface `556` to upstream SMTP submission/relay callers without falling back to `A`/`AAAA` records.
