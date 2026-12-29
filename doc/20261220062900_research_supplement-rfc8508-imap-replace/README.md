# Research Supplement: IETF RFC 8508 -- IMAP `REPLACE` Extension

- **Batch**: `21513-b430` (`code-producer-seat`)
- **Track / Cells**: Track C (`C571-C573`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - RFC 8508 (S. Brandt, January 2019, Standards Track, EXTRA WG, DOI: `10.17487/RFC8508`): https://www.rfc-editor.org/info/rfc8508/

## 1. Motivation: Replacing the Fragile Three-Command Sequence

Base IMAP4rev1 (RFC 3501) provides no atomic message replacement primitive, forcing draft-saving clients to issue three serial commands: `APPEND`, `[UID] STORE +FLAGS.SILENT \DELETED`, and `UID EXPUNGE`. That sequence cannot safely be pipelined, can strand duplicate revisions on network interruption, exposes intermediate states to concurrent clients, and can fail `APPEND` on a quota limit even when the pending `EXPUNGE` would free enough space.

RFC 8508 introduces the **`REPLACE`** and **`UID REPLACE`** commands (advertised via `CAPABILITY` token `REPLACE`, registered in IANA IMAP Capabilities).

## 2. Core Semantics and Invariants

`REPLACE <seq-num> <mailbox> [<flag-list>] [<date-time>] <literal>` (and its `UID REPLACE` counterpart) appends the new message literal to the named mailbox and removes the referenced message from the selected mailbox as a single client-visible action:

- **Net Quota Evaluation**: Quota impact of the appended message is evaluated within the context of the pending removal so only net quota consumption is checked.
- **No Implicit Inheritance**: Servers MUST NOT infer any inheritance of content, flags, or annotations from the replaced message.
- **Silent Deletion**: Servers MUST NOT emit a response code for the implicit `STORE +FLAGS \DELETED` step.
- **Atomicity & Security**: Implementers are encouraged to execute `REPLACE` atomically, eliminating intermediate message-store states that could confuse concurrent clients or be exploited.

## 3. Interactions with Other IMAP Extensions

- **IMAP Events in Sieve (RFC 6785)**: `REPLACE` triggers Sieve scripts identically to `APPEND`, with `imap.cause` set to `"APPEND"`.
- **CONDSTORE / QRESYNC (RFC 7162)**: Servers supporting both extensions MUST treat the removed message as if it were removed via `UID EXPUNGE` (RFC 7162 Sections 3.2.9 and 3.2.10).
- **MULTIAPPEND (RFC 3502)**: No interaction; RFC 8508 explicitly does not define replacing multiple messages concurrently.

## 4. Verification Checklist (Integrator)

- Confirm the RFC Editor URL above resolves cleanly.
- Confirm ASCII cleanliness (`git diff --check`) and zero forbidden closing keywords.
