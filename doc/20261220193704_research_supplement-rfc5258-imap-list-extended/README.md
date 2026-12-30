# Research Supplement: RFC 5258 -- IMAP4 LIST Command Extensions (`LIST-EXTENDED`)

- **Track / Cells**: Track C (`C607-C609`)
- **Batch**: `21513-b457` (`offset-producer-seat`)
- **Primary Source**: B. Leiba & A. Melnikov, "Internet Message Access Protocol version 4 - LIST Command Extensions", IETF RFC 5258 (Standards Track), June 2008, DOI `https://doi.org/10.17487/RFC5258` ([RFC Editor](https://www.rfc-editor.org/info/rfc5258/))
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Overview and Capability String

RFC 5258 defines the `LIST-EXTENDED` IMAP4 capability, modernizing the base RFC 3501 `LIST` command with an extensible option framework and multi-pattern matching. It serves as the foundation for downstream IMAP extensions such as `LIST-STATUS` (RFC 5819), `SPECIAL-USE` (RFC 6154), and `LIST-METADATA` (RFC 9590).

## 2. Core Protocol Extensions

1. **Extensible `LIST` syntax and multiple patterns**:
   - Introduces optional parenthesized selection options before the reference name and a `RETURN (...)` clause for return options after the mailbox pattern(s).
   - Allows passing a parenthesized list of multiple mailbox patterns in a single `LIST` command instead of issuing separate `LIST` requests.
2. **Selection options**:
   - `SUBSCRIBED`: Restricts results to subscribed mailboxes (supplementing `LSUB`, including subscribed mailboxes that do not currently exist).
   - `REMOTE`: Includes remote mailboxes in the listing.
   - `RECURSIVEMATCH`: Instructs the server to return parent mailboxes that match the pattern even if only their child mailboxes satisfy the selection criteria, attaching child match metadata.
3. **Return options**:
   - `SUBSCRIBED`: Requests `\Subscribed` flags on returned mailboxes without filtering out unsubscribed ones.
   - `CHILDREN`: Requests `\HasChildren` / `\HasNoChildren` flags (MUST be supported by all `LIST-EXTENDED` servers).
4. **New mailbox attributes and `CHILDINFO`**:
   - Adds `\NonExistent`, `\Subscribed`, `\Remote`, `\HasChildren`, and `\HasNoChildren` attributes, plus the `CHILDINFO` extended data item describing why a parent was included under `RECURSIVEMATCH`.

## 3. Response Consolidation Rules

- **Single response per mailbox**: Servers should emit at most one `LIST` response per matching mailbox name; clients are not expected to merge attributes split across duplicate `LIST` lines.
- **Additive attributes**: Attributes within a single `LIST` response combine additively (for example, `* LIST (\Subscribed \NonExistent) "/" "Fruit/Peach"` indicates a mailbox that is subscribed but does not currently exist).
- **Security model**: RFC 5258 inherits the security considerations of base IMAP4 `LIST`, `LSUB`, `RLIST`, and `RLSUB` commands without weakening mailbox access controls.

## 4. Verification Checklist for Integrator Review

- Verify that `https://www.rfc-editor.org/info/rfc5258/` resolves to RFC 5258 (B. Leiba & A. Melnikov, June 2008, Standards Track).
- Confirm the `LIST-EXTENDED` capability, selection/return options, new attributes (`\NonExistent`, `\Subscribed`, `\Remote`, `\HasChildren`, `\HasNoChildren`), and `CHILDINFO` semantics match RFC 5258.
