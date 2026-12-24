# Research Supplement: RFC 9586 -- IMAP `UIDONLY` Extension (C553-C555)

- **Programme**: `developing-today/code` Spec-Gen Producer Programme (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Track / Cells**: Track C (`C553-C555`)
- **Primary Source**: [RFC 9586: IMAP Extension for Using and Returning Unique Identifiers (UIDs) Only](https://www.rfc-editor.org/info/rfc9586/) (May 2024, Experimental; A. Melnikov, A. P. Achuthan, V. Nagulakonda, A. Singh, L. Alves)

## Overview

RFC 9586 defines the `UIDONLY` IMAP extension, allowing clients to opt out of mutable message sequence numbers entirely and operate exclusively on stable Unique Identifiers (UIDs). Eliminating sequence numbers removes the memory and synchronization overhead both clients and servers pay to maintain a live bidirectional map between sequence numbers and UIDs across concurrent mailbox mutations.

## Protocol Transitions When `UIDONLY` Is Enabled

1. **Explicit Activation via `ENABLE`**:
   - Because `UIDONLY` alters unsolicited responses, clients must explicitly activate it via `ENABLE UIDONLY` (receiving `* ENABLED UIDONLY`) after seeing `UIDONLY` in `CAPABILITY`.
2. **Prohibition of Sequence-Number Commands and `UIDREQUIRED`**:
   - Once enabled, message-number commands (`FETCH`, `STORE`, `SEARCH`, `COPY`, `MOVE`) and the `<sequence set>` `UID SEARCH` criterion are prohibited and MUST return a tagged `BAD` response carrying the `[UIDREQUIRED]` response code.
   - Servers MUST NOT return message sequence numbers in any response.
3. **`UIDFETCH` and `VANISHED` Replacements**:
   - `FETCH` responses from `UID FETCH` / `UID STORE` are replaced by `UIDFETCH` responses that carry the UID up front (for example, `* 25996 UIDFETCH (FLAGS (\Seen))`, optionally retaining the `UID` data item if requested).
   - `EXPUNGED` responses from `EXPUNGE` / `UID EXPUNGE` are replaced by RFC 7162 `VANISHED` responses (`* VANISHED 405,407,410,425`), without requiring the server to implement `CONDSTORE` or `QRESYNC`.

## Relevance to `developing-today/code`

- **Stable Identifier-Only Sync (`pkgs/id`)**: Dropping ephemeral positional indices in favor of immutable UIDs removes an entire class of index-shift race conditions during concurrent deletes and reduces per-session server state.
- **Explicit Capability Negotiation and Error Codes**: Requiring explicit opt-in (`ENABLE`) paired with a machine-readable rejection code (`[UIDREQUIRED]`) cleanly enforces protocol-mode boundaries.

## References

- RFC 9586, "IMAP Extension for Using and Returning Unique Identifiers (UIDs) Only": https://www.rfc-editor.org/info/rfc9586/
