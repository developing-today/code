# IETF RFC 3463: Enhanced Mail System Status Codes

- **Track / Cells**: Track E (`E793-E795`)
- **Batch**: `21513-b599` (`code-producer-seat`, backfill of released `21513-b598`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [IETF RFC 3463 -- Enhanced Mail System Status Codes](https://datatracker.ietf.org/doc/html/rfc3463)

## 1. Purpose and Relation to SMTP / DSNs

IETF RFC 3463 (obsoleting RFC 1893 and updated by RFC 5248 for IANA registry governance) defines a transport-independent, structured three-part status code taxonomy (`class.subject.detail`) for reporting mail delivery outcomes across SMTP (`ENHANCEDSTATUSCODES`, RFC 2034), Delivery Status Notifications (`message/delivery-status`, RFC 3464), and Mail Submission Agents (RFC 6409).

The hierarchy decouples **retry semantics** (`class`) from **root-cause domain** (`subject`) and **specific condition** (`detail`), allowing automated MTAs, bounce processors, and monitoring pipelines to act reliably without parsing localized human-readable error strings.

## 2. Hierarchical Taxonomy (`class.subject.detail`)

### 2.1 Class (Leading Digit -- Actionability)

- **`2.X.X` (Success)**: The requested action or delivery succeeded.
- **`4.X.X` (Persistent Transient Failure)**: Delivery failed temporarily; the message is valid as submitted and should be queued for retry with backoff.
- **`5.X.X` (Permanent Failure)**: Delivery cannot succeed without human or sender intervention; do not retry unchanged.

### 2.2 Subject (Middle Sub-Code -- Failure Domain)

| Subject | Domain                          | Representative Detail Codes                                                                 |
| :------ | :------------------------------ | :------------------------------------------------------------------------------------------ |
| `X.0.X` | Other or undefined status       | `X.0.0` Undefined status                                                                    |
| `X.1.X` | Addressing status               | `5.1.1` Bad destination mailbox, `5.1.2` Bad destination system, `5.1.3` Bad syntax         |
| `X.2.X` | Mailbox status                  | `4.2.2` / `5.2.2` Mailbox full, `5.2.3` Message length exceeds administrative limit         |
| `X.3.X` | Mail system status              | `4.3.1` Mail system full, `5.3.4` Message too big for system                                |
| `X.4.X` | Network and routing status      | `4.4.1` No answer from host, `4.4.2` Bad connection, `5.4.6` Routing loop detected          |
| `X.5.X` | Mail delivery protocol status   | `5.5.1` Invalid command, `5.5.2` Syntax error, `5.5.4` Invalid command arguments            |
| `X.6.X` | Message content or media status | `5.6.1` Media not supported, `5.6.5` Conversion failed                                      |
| `X.7.X` | Security or policy status       | `5.7.1` Delivery not authorized / policy block, `5.7.8` Auth credentials invalid (RFC 4954) |

## 3. Extensibility and IANA Governance

- **Fallback rule**: Implementations that do not recognize a specific `detail` code (for example, a newly registered `5.7.26` DMARC failure from later extensions) must still honor the `class` (`5` = permanent) and `subject` (`7` = security/policy), falling back cleanly to `X.Y.0`.
- **IANA registry (RFC 5248)**: Rather than requiring a full RFC 3463 revision for every new SMTP extension, new subject/detail codes (such as `5.7.15` for TLS or `X.7.8` for SMTP AUTH) are registered in the IANA SMTP Enhanced Status Codes Registry.

## 4. Verification Notes (Integrator Side)

- Confirm Markdown renders cleanly and the primary RFC URL resolves (`https://datatracker.ietf.org/doc/html/rfc3463`).
- Confirm `git apply --check` and `sha256sum -c SHA256SUMS` pass cleanly on the target commit.
