# Research Supplement: RFC 6154 -- IMAP LIST Extension for Special-Use Mailboxes

- **Batch / Seat**: `21513-b451` (`offset-producer-seat`)
- **Cells**: `C598-C600` (Track C -- Messaging & Mail Protocols)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [RFC 6154: IMAP LIST Extension for Special-Use Mailboxes](https://www.rfc-editor.org/info/rfc6154/) (B. Leiba, J. Nicolson, March 2011, Standards Track, DOI `10.17487/RFC6154`)

## 1. Problem Context & Protocol Purpose

IMAP message stores commonly designate specific mailboxes for recurring operational roles (drafts, sent mail, junk, trash, archive, flagged views), yet mailbox display names vary by locale, client convention, and provider. RFC 6154 standardizes special-use mailbox attributes returned in `LIST` responses so clients discover role semantics deterministically without guessing localized folder names.

## 2. Core Specification Mechanics

1. **Special-Use Mailbox Attributes**:
   - RFC 6154 defines standardized attributes including `\All`, `\Archive`, `\Drafts`, `\Flagged`, `\Junk`, `\Sent`, and `\Trash` (later extended with `\Important` in RFC 8457).
   - A server may attach zero, one, or multiple special-use attributes to a mailbox, and may expose attributes even when a client did not explicitly request them.
2. **Capabilities & Extended LIST Integration**:
   - Servers advertise `SPECIAL-USE` in `CAPABILITY` when supporting the `SPECIAL-USE` selection option and `SPECIAL-USE` return option in extended `LIST` (RFC 5258).
   - Using `LIST (SPECIAL-USE)` restricts output to mailboxes carrying at least one special-use attribute, while `RETURN (SPECIAL-USE)` instructs the server to include special-use attributes in the response.
3. **Optional Creation & Metadata Manipulation**:
   - Servers advertising `CREATE-SPECIAL-USE` allow clients to pass `(USE (...))` parameters on `CREATE`, returning the `USEATTR` response code if a requested attribute combination is unsupported or disallowed.
   - Section 4 defines the `/private/specialuse` IMAP METADATA entry for inspecting or updating special-use assignments on supporting servers.

## 3. Security & Operational Considerations

- Special-use attributes reveal functional roles (such as `\Drafts`, `\Junk`, or `\Trash`) regardless of mailbox name; protecting the IMAP channel against passive eavesdropping prevents disclosure of mailbox roles.
- Shared mailboxes require server-side policy checks before allowing users to assign or alter special-use attributes that could mislead other participants.

## 4. Engineering Takeaways for `developing-today/code`

- Separate **semantic role identifiers** from **user-facing display labels** so localization or user renames never break automation or routing rules.
- Expose explicit capability flags (`SPECIAL-USE`, `CREATE-SPECIAL-USE`) and typed rejection codes (`USEATTR`) so clients degrade gracefully when a backend does not support client-driven role assignment.
