# Research Supplement: IETF RFC 4314 -- IMAP4 Access Control List (ACL) Extension

- **Track / Slice**: Track C (`C634-C636`)
- **Batch**: `21513-b478` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: A. Melnikov, _IMAP4 Access Control List (ACL) Extension_, IETF RFC 4314, Standards Track, December 2005 (revises RFC 2086), `https://www.rfc-editor.org/info/rfc4314/` (Datatracker history: `https://datatracker.ietf.org/doc/rfc4314/history/`)

## 1. Scope and Core Data Model

RFC 4314 specifies the IMAP4 Access Control List (ACL) extension, revising RFC 2086 to clarify right semantics, capability advertisement, and backwards compatibility. Each mailbox is associated with an ACL consisting of zero or more `<identifier, rights>` pairs:

- **Identifier**: A UTF-8 string naming an authentication identity, group, or negative right (prefixed with `-`). The special identifier `anyone` represents the universal identity, including anonymous users.
- **Rights**: A set of single-character access rights. Lowercase ASCII letters denote standard rights defined by the specification, whereas ASCII digits (`0`-`9`) are reserved for implementation-defined or site-specific rights.

## 2. Capability Advertisement and Fine-Grained Rights

Servers implementing RFC 4314 advertise `ACL` plus a `RIGHTS=<list>` capability indicating which of the new standard rights are supported:

- **`RIGHTS=` Requirement**: Conformant RFC 4314 implementations MUST include `t`, `e`, `x`, and `k` in their `RIGHTS=` capability advertisement.
- **Split Deletion and Creation Semantics**:
  - `t` -- modify the `\Deleted` message flag (`STORE \Deleted`).
  - `e` -- perform `EXPUNGE` (and expunge as part of `CLOSE`).
  - `x` -- `DELETE` or `RENAME` the mailbox itself.
  - `k` -- `CREATE` new child mailboxes under the mailbox (child mailboxes inherit the parent's ACL upon creation).
- **Legacy `d` Virtual Right**: To remain interoperable with RFC 2086 clients, RFC 4314 redefines `d` as a virtual macro representing `e`, `t`, and `x` together, rather than a standalone independent permission bit.

## 3. Command Authorization and Lifecycle Invariants

| Command                 | Minimum Required Rights                | Key Invariant                                                                                                                  |
| ----------------------- | -------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| `SETACL` / `DELETEACL`  | `a` (administer)                       | Mutates `<identifier, rights>` entries on the target mailbox.                                                                  |
| `GETACL` / `LISTRIGHTS` | `a` (administer)                       | Exposes full ACL entries or grantable/tied rights for an identifier.                                                           |
| `MYRIGHTS`              | Any of `l`, `r`, `i`, `k`, `x`, or `a` | Returns the effective rights granted to the currently authenticated user.                                                      |
| `DELETE` (mailbox)      | `x`                                    | MUST delete the mailbox's ACL along with the mailbox so stale permissions cannot leak to a recreated mailbox of the same name. |

## 4. Specification-Generation Relevance

When modeling hierarchical resource permissions or mail-store ACL engines:

1. **Macro-to-Atomic Expansion**: Separating atomic operations (`t`, `e`, `x`, `k`) while retaining a backwards-compatible macro (`d`) avoids privilege escalation where delete-message permission unintentionally grants mailbox-destruction permission.
2. **Negative Right Precedence**: Recording explicit `-identifier` entries cleanly models deny overrides on top of `anyone` or group grants.
3. **Teardown Hygiene**: Binding ACL deletion atomically to mailbox `DELETE` prevents ghost ACL inheritance when names are recycled.
