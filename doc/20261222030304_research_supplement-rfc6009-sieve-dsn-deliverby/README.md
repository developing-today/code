# Research Supplement: RFC 6009 -- Sieve Email Filtering: DSN and Deliver-By Extensions

- **Story**: developing-today/code #21513 (Refs #18437, #20785)
- **Track / Cells**: Track C (`C691-C693`)
- **Batch**: `21513-b520` (`code-producer-seat`)
- **Canonical Sources**:
  - RFC 6009 (Sieve Email Filtering: Delivery Status Notifications and Deliver-By Extensions): https://www.rfc-editor.org/rfc/rfc6009
  - RFC 3461 (Simple Mail Transfer Protocol (SMTP) Service Extension for Delivery Status Notifications): https://www.rfc-editor.org/rfc/rfc3461
  - RFC 2852 (Deliver By SMTP Service Extension): https://www.rfc-editor.org/rfc/rfc2852

## Overview

RFC 6009 specifies four Sieve (RFC 5228) extensions -- `envelope-dsn`, `envelope-deliverby`, `redirect-dsn`, and `redirect-deliverby` -- that allow Sieve mail-filtering scripts to inspect SMTP Delivery Status Notification (DSN, RFC 3461) and Deliver-By (RFC 2852) envelope parameters on incoming messages and set corresponding parameters on `redirect` actions.

## Capability Breakdown

1. **`envelope-dsn`**: Extends the Sieve `envelope` test with four additional `envelope-part` keywords:
   - `"notify"` (RCPT TO `NOTIFY` list: `NEVER`, `SUCCESS`, `FAILURE`, `DELAY`),
   - `"orcpt"` (RCPT TO `ORCPT` original recipient),
   - `"ret"` (MAIL FROM `RET` parameter: `FULL` or `HDRS`),
   - `"envid"` (MAIL FROM `ENVID` envelope identifier, decoded from xtext).
2. **`envelope-deliverby`**: Extends the `envelope` test with three Deliver-By keywords:
   - `"bytimeabs"` (computed RFC 3339 absolute delivery deadline),
   - `"bytimerel"` (remaining relative seconds at evaluation time),
   - `"bymode"` (`"notify"` or `"return"`), plus `"bytrace"` (`"trace"` or `""`).
3. **`redirect-dsn`**: Adds `:notify` (string) and `:ret` (`"FULL"` or `"HDRS"`) tagged arguments to the Sieve `redirect` action so forwarded messages propagate or override DSN behavior.
4. **`redirect-deliverby`**: Adds `:bytimeabs`, `:bytimerel`, `:bymode`, and `:bytrace` tagged arguments to `redirect` (requiring mutual exclusion between `:bytimeabs` and `:bytimerel`).

## Security and Interoperability Notes

- **Envelope Integrity**: Scripts inspecting `envid` or `orcpt` must account for xtext decoding (RFC 3461 Section 4) and avoid trusting unauthenticated sender-supplied DSN parameters for authorization decisions.
- **Redirect Amplification**: Implementations should restrict or clamp `:notify "SUCCESS"` and aggressive `:bytimerel` values on redirected mail to prevent bounce amplification or premature NDR loops.
