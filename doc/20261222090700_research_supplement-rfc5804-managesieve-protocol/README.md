# IETF RFC 5804 -- A Protocol for Remotely Managing Sieve Scripts (ManageSieve)

- **Batch**: `21513-b532` (`code-producer-seat`, Track C, cells `C706-C708`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: A. Melnikov and T. Martin, "A Protocol for Remotely Managing Sieve Scripts", IETF RFC 5804, July 2010 (`https://datatracker.ietf.org/doc/html/rfc5804`)

## 1. Overview and Transport Model

RFC 5804 standardizes **ManageSieve**, a line-oriented client-server protocol (IANA TCP port `4190`, service name `sieve`) that allows mail clients and webmail interfaces to upload, syntax-check, list, activate, rename, and delete Sieve (RFC 5228) mail-filtering scripts stored on a mail delivery server.

Unlike IMAP or JMAP, ManageSieve is intentionally minimal and operates in two states:

1. **Unauthenticated State**: Server emits an initial capability banner; client may issue `STARTTLS`, `AUTHENTICATE`, `CAPABILITY`, `NOOP`, or `LOGOUT`.
2. **Authenticated State**: Client manages scripts within its mailbox/account namespace using UTF-8 script names and literal-framed UTF-8 script bodies (`{size+}\r\n<octets>`).

## 2. Capability Advertisement and Transport Security

Upon TCP connection (and again immediately after `STARTTLS` or a SASL security layer negotiation), the server sends a list of quoted capability pairs terminated by `OK`:

| Capability         | Meaning                                                                                                            |
| ------------------ | ------------------------------------------------------------------------------------------------------------------ |
| `"IMPLEMENTATION"` | Server software name and version string.                                                                           |
| `"SASL"`           | Space-separated list of supported SASL mechanisms (empty before `STARTTLS` if cleartext auth is disallowed).       |
| `"SIEVE"`          | Space-separated list of supported Sieve extensions (for example, `fileinto reject vacation imap4flags duplicate`). |
| `"STARTTLS"`       | Indicates TLS upgrade is available (absent once TLS is active).                                                    |
| `"MAXREDIRECTS"`   | Maximum number of `redirect` actions permitted per message.                                                        |
| `"NOTIFY"`         | Supported notification methods (RFC 5435 `enotify`).                                                               |
| `"VERSION"`        | Protocol version (`"1.0"` for RFC 5804).                                                                           |

Clients **must** discard cached pre-TLS capabilities after `STARTTLS` succeeds and re-read the post-TLS capability response to prevent downgrade attacks (MITM stripping `STARTTLS` or `SASL` mechanisms).

## 3. Core Script Management Commands

| Command        | Arguments                      | Semantics                                                                                                                                   |
| -------------- | ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------- |
| `HAVESPACE`    | `<scriptname> <size>`          | Checks whether uploading or replacing `<scriptname>` with `<size>` octets fits within user quota and server script-count limits.            |
| `PUTSCRIPT`    | `<scriptname> <scriptcontent>` | Parses, validates, and atomically stores `<scriptname>`; replaces an existing script of the same name only if syntax/extension checks pass. |
| `CHECKSCRIPT`  | `<scriptcontent>`              | Validates Sieve syntax and extension requirements without storing or modifying any script on the server.                                    |
| `LISTSCRIPTS`  | (none)                         | Lists all stored script names, appending `ACTIVE` to the single currently active script (if any).                                           |
| `SETACTIVE`    | `<scriptname>`                 | Atomically marks `<scriptname>` as the active script; passing the empty string `""` disables all active Sieve filtering.                    |
| `GETSCRIPT`    | `<scriptname>`                 | Returns the UTF-8 literal content of `<scriptname>`.                                                                                        |
| `DELETESCRIPT` | `<scriptname>`                 | Deletes an inactive script; deleting the currently active script fails with `NO (ACTIVE)` unless deactivated first.                         |
| `RENAMESCRIPT` | `<oldname> <newname>`          | Atomically renames a script, preserving its active status if it was active.                                                                 |

## 4. Response Codes and Atomicity Guarantees

Every command terminates with `OK`, `NO`, or `BYE`, optionally carrying a machine-readable response code in parentheses:

- `QUOTA/MAXSCRIPTS` and `QUOTA/MAXSIZE`: Quota rejection on `HAVESPACE` or `PUTSCRIPT`.
- `WARNINGS`: Command succeeded (`OK (WARNINGS)`) but the Sieve compiler emitted non-fatal warnings.
- `NONEXISTENT` / `ALREADYEXISTS` / `ACTIVE`: State preconditions on `GETSCRIPT`, `RENAMESCRIPT`, `SETACTIVE`, and `DELETESCRIPT`.
- `TRYLATER` / `TRANSITION-NEEDED` / `ENCRYPT-NEEDED`: Operational or security-policy rejections.

Because `PUTSCRIPT` validates before committing and `SETACTIVE` swaps the active pointer atomically, mail delivery agents (LMTP/LDA) never observe a half-written or syntactically broken script.

## 5. Verification Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Integrator verification: check Markdown formatting, verify RFC 5804 URL (`https://datatracker.ietf.org/doc/html/rfc5804`), and confirm port (`4190`), capability names, and command semantics match the RFC.
