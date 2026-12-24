# IETF RFC 3461: SMTP Service Extension for Delivery Status Notifications (`DSN`)

- Story: `developing-today/code#21513` (Track E, cells `E784-E786`; parent `#18437`, epic `#20785`)
- Primary Source: IETF RFC 3461, "Simple Mail Transfer Protocol (SMTP) Service Extension for Delivery Status Notifications (DSNs)", January 2003 (`https://datatracker.ietf.org/doc/html/rfc3461`; obsoletes RFC 1891)
- Supporting References: IETF RFC 3464 (Extensible Message Format for Delivery Status Notifications), IETF RFC 3463 (Enhanced Mail System Status Codes)

## 1. Purpose and Capability Advertisement

Traditional SMTP bounce handling leaves the sender with no control over _when_ notifications are sent, _how much_ of the original message is returned, or how to correlate an asynchronous bounce back to an original envelope recipient after forwarding/aliasing.

RFC 3461 defines the `DSN` ESMTP extension (advertised as `250-DSN` in `EHLO`) adding four envelope parameters split across `MAIL FROM` and `RCPT TO`:

- **`MAIL FROM` parameters**: `RET=<FULL|HDRS>` and `ENVID=<xtext>`
- **`RCPT TO` parameters**: `NOTIFY=<NEVER|SUCCESS,FAILURE,DELAY>` and `ORCPT=<addr-type>;<xtext>`

## 2. Parameter Semantics

| Command     | Parameter | Values / Syntax                                         | Semantics                                                                                               |
| ----------- | --------- | ------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| `MAIL FROM` | `RET`     | `FULL` or `HDRS`                                        | Requests whether a failed-delivery DSN returns the full message or headers only                         |
| `MAIL FROM` | `ENVID`   | `<xtext>` (<= 100 chars)                                | Opaque envelope correlation ID echoed back in the DSN's `Original-Envelope-Id` field                    |
| `RCPT TO`   | `NOTIFY`  | `NEVER`, or comma-list of `SUCCESS`, `FAILURE`, `DELAY` | Controls which delivery outcomes trigger a DSN (`NEVER` suppresses all DSNs, including bounces)         |
| `RCPT TO`   | `ORCPT`   | `rfc822;<xtext>`                                        | Preserves the original recipient address before alias/forwarding expansion so senders can match bounces |

Notes on `xtext` encoding: printable ASCII characters excluding `+`, `=`, and space; all other octets are hex-encoded as `+<HEX><HEX>` (e.g., `+2B` for `+`).

## 3. Relay Rules Across Non-DSN Hops

When an MTA holding a message with DSN parameters relays to a downstream MTA that does **not** advertise `DSN`:

1. It MUST strip `RET`, `ENVID`, `NOTIFY`, and `ORCPT` from the outgoing `MAIL FROM` / `RCPT TO` commands.
2. If `NOTIFY=SUCCESS` was requested for a recipient, the relaying MTA MUST immediately emit a `relayed` DSN (action `relayed`, status `2.x.x`) indicating delivery left the DSN-capable boundary.
3. If `NOTIFY=NEVER` was set, the MTA SHOULD still avoid generating bounces where feasible, though downstream non-DSN MTAs cannot honor `NEVER`.
4. **Loop Prevention**: DSN messages themselves MUST be sent with a null reverse-path (`MAIL FROM:<>`) so an undeliverable DSN never triggers a bounce loop.

## 4. Security and Anti-Abuse Guardrails

- **Privacy & Alias Leakage**: Mailing lists and privacy-preserving forwarders should avoid leaking expanded internal member addresses when honoring `NOTIFY=SUCCESS`; many public MX hosts intentionally ignore `NOTIFY=SUCCESS` from untrusted senders to prevent address harvesting.
- **Backscatter Mitigation**: Never generate asynchronous DSNs after accepting spam/spoofed mail; reject invalid recipients synchronously during the `RCPT TO` / `DATA` SMTP transaction (`5xx`) instead.

## 5. Relevance to `developing-today/code`

For transactional mailers in `developing-today/code`, emitting `ENVID` and `ORCPT` (when the submission MSA advertises `DSN`) provides deterministic bounce-to-job correlation without embedding fragile VERP tokens in every `MAIL FROM` address, while `RET=HDRS` prevents sensitive message bodies from echoing back in bounce payloads.
