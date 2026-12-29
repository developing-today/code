# Research Supplement: IETF RFC 2342 -- IMAP4 Namespace Extension

- **Track / Slice**: Track C (`C637-C639`)
- **Batch**: `21513-b480` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: M. Gahrns and C. Newman, _IMAP4 Namespace_, IETF RFC 2342, Standards Track (Proposed Standard), May 1998, `https://www.rfc-editor.org/subjects/imap/` (ABNF updated in RFC 4466 `https://www.rfc-editor.org/info/rfc4466/`; integrated into IMAP4rev2 RFC 9051 Section 5.1.2 `https://www.rfc-editor.org/info/rfc9051/`)

## 1. Purpose: Automatic Mailbox Prefix Discovery

IMAP4rev1 servers vary widely in how they organize mailbox hierarchies (for example, `INBOX.` vs. flat top-level folders, or separate prefixes for delegated and public folders). Without RFC 2342, clients required manual user configuration to locate personal folders, other users' mailboxes, and shared mailboxes. RFC 2342 introduces the `NAMESPACE` capability and command so clients can discover each namespace's **prefix** and **hierarchy delimiter** automatically.

## 2. The Three Standard Namespace Categories

The untagged `NAMESPACE` response returns three ordered namespace slots (each either a parenthesized list of `(prefix delimiter)` descriptors or `NIL` when unavailable):

| Response Position | Namespace Category            | Semantics                                                                                                                                                  |
| ----------------- | ----------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1st               | **Personal Namespace(s)**     | Mailboxes within the personal scope of the authenticated user on the connection; typically accessible only to that user.                                   |
| 2nd               | **Other Users' Namespace(s)** | Mailboxes belonging to other individual users to which the authenticated user may have delegated access (typically at most one per user on a server).      |
| 3rd               | **Shared Namespace(s)**       | Mailboxes intended to be shared among users that do not reside inside any single user's Personal Namespace (multiple shared namespaces may be advertised). |

## 3. Grammar Modernization and IMAP4rev2 Integration

- **RFC 4466 ABNF Update (April 2006)**: Rewrote the Section 6 ABNF of RFC 2342 to conform to RFC 4234 ABNF syntax and reference RFC 3501 non-terminals, with zero on-the-wire semantic changes.
- **RFC 9051 (IMAP4rev2)**: Incorporates the `NAMESPACE` model directly into the base IMAP4rev2 specification (Section 5.1.2), making automatic namespace discovery a first-class feature rather than an optional extension.

## 4. Specification-Generation Relevance

1. **Self-Describing Hierarchy Roots**: Exposing `(prefix, delimiter)` tuples per visibility scope (`personal`, `other_users`, `shared`) removes hardcoded path assumptions from client code generators.
2. **Nullable Capability Slots (`NIL`)**: Representing unsupported scopes as explicit `NIL` slots preserves positional wire stability while cleanly signaling which scopes a server does not expose.
