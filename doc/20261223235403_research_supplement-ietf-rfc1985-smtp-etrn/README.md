# Research Supplement: IETF RFC 1985 -- SMTP Service Extension for Remote Message Queue Starting (`ETRN`)

- **Track / Cells**: Track E (`E802-E804`)
- **Batch**: `21513-b606` (`offset-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - IETF RFC 1985 (August 1996, Proposed Standard): _SMTP Service Extension for Remote Message Queue Starting_: https://www.rfc-editor.org/info/rfc1985/

## 1. Motivation: Replacing the Unsafe `TURN` Command

In original SMTP (RFC 821), the `TURN` command allowed a client to reverse sender/receiver roles on an already-open TCP connection so a relay could immediately deliver queued mail back down the same session. Because `TURN` lacked verification of the requesting host's identity, an unauthorized client could impersonate another domain and siphon its queued mail.

RFC 1985 introduces the **`ETRN`** (Extended TURN) SMTP service extension (advertised as `ETRN` in the server's `EHLO` response). Instead of delivering mail over the requesting connection, `ETRN` simply asks the server to start processing its outbound mail queue for a named host; the server then delivers queued messages over a **separate, normal SMTP connection** using standard DNS/MX routing.

## 2. Command Syntax and Subdomain Option (`@`)

- **Standard form**: `ETRN <node-name>`, where `<node-name>` is a fully qualified domain name (which may correspond to a CNAME or MX target).
- **Subdomain / suffix form (Section 5.3)**: Prefixing the domain with `@` (e.g., `ETRN @foo.com`) requests the server to start queue processing for `foo.com` and any subdomains ending in `.foo.com`.

## 3. Reply Codes Defined in RFC 1985

| Code          | Meaning                                                                                 |
| :------------ | :-------------------------------------------------------------------------------------- |
| `250`         | OK, queuing for node `<x>` started (does not guarantee messages exist or have arrived). |
| `251`         | OK, no messages waiting for node `<x>`.                                                 |
| `252`         | OK, pending messages for node `<x>` started.                                            |
| `253`         | OK, `<n>` pending messages for node `<x>` started.                                      |
| `458`         | Unable to queue messages for node `<x>`.                                                |
| `459`         | Node `<x>` not allowed: `<reason>` (administrative policy refusal).                     |
| `500` / `501` | Syntax error / syntax error in parameters.                                              |

## 4. Security and Operational Considerations

- **No mail hijacking, but DoS amplification risk**: Because `ETRN` triggers outbound delivery via standard DNS/MX routing rather than over the caller's socket, it prevents mail interception. However, unrestricted `ETRN` commands (especially `@` wildcard subdomain flushes) can be abused to trigger repeated queue runs and resource exhaustion; servers should enforce per-client allowlists (returning `459` for unauthorized nodes) and rate limiting.
- **Minimal server behavior**: A minimal RFC 1985 server may start queue processing for all remote sites upon receiving `ETRN` and always return `250`, omitting `458` and detailed counts (`251`/`252`/`253`).
