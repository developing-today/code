# Research Supplement: RFC 5819 -- IMAP4 Extension for Returning STATUS Information in Extended LIST

- **Track / Cells**: Track C (`C604-C606`)
- **Batch**: `21513-b455` (`offset-producer-seat`)
- **Primary Source**: A. Melnikov & T. Sirainen, "IMAP4 Extension for Returning STATUS Information in Extended LIST", IETF RFC 5819 (Standards Track), March 2010, DOI `https://doi.org/10.17487/RFC5819` ([RFC Editor](https://www.rfc-editor.org/rfc/rfc5819))
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Capability Advertisement

Base IMAP4rev1 (RFC 3501) explicitly disallows wildcard mailbox patterns in the `STATUS` command, forcing clients that want message counts (`MESSAGES`, `RECENT`, `UNSEEN`, `UIDNEXT`, `UIDVALIDITY`) across many mailboxes to issue `LIST` followed by one `STATUS` command per mailbox. For users with dozens or hundreds of folders, this multiplies round trips and bandwidth overhead.

RFC 5819 builds on Extended `LIST` (RFC 5258, `LIST-EXTENDED`) by defining the `LIST-STATUS` IMAP4 capability. A server advertising `LIST-STATUS` supports a `STATUS` return option on the extended `LIST` command, allowing a client to retrieve mailbox listings and `STATUS` attributes in a single round trip.

## 2. Protocol Mechanics and Formal Syntax

- **Command syntax**:
  - Extends RFC 5258 `return-option` with:
    - `status-option = "STATUS" SP "(" status-att *(SP status-att) ")"`
  - Example: `C: A01 LIST "" "%" RETURN (STATUS (MESSAGES UNSEEN))`
- **Response ordering and semantics**:
  - For each selectable mailbox matching the `LIST` criteria, the server returns the `LIST` response followed by an untagged `STATUS` response containing the requested status data items.
  - Mailboxes marked `\Noselect` or `\NonExistent` MUST NOT have a `STATUS` response returned for them.
  - If the server fails to obtain `STATUS` information for a particular matching mailbox (for example, due to temporary access or backend errors), it still emits the `LIST` response and omits the `STATUS` response (or reports a `NO` status condition according to server policy) rather than aborting the entire `LIST` traversal.
- **Interaction with other `LIST` extensions**:
  - Combines cleanly with RFC 5258 selection options (such as `SUBSCRIBED`) and other return options (such as `CHILDREN` or `SPECIAL-USE` from RFC 6154), letting mail clients synchronize folder trees and unread badges in one command.

## 3. Security and Operational Considerations

- **Server resource amplification**: Combining wildcard `LIST` with `STATUS` shifts per-mailbox status lookup cost onto a single client command. Servers should enforce reasonable rate limits, timeouts, or caching for expensive status attributes (especially `UNSEEN` on large mailboxes) to prevent denial-of-service amplification.
- **Information disclosure**: `STATUS` responses must only be emitted for mailboxes the authenticated user is authorized to inspect; unauthorized or non-selectable mailboxes must not leak message counts or `UIDVALIDITY` values.

## 4. Verification Checklist for Integrator Review

- Verify that `https://www.rfc-editor.org/rfc/rfc5819` resolves to RFC 5819 (A. Melnikov & T. Sirainen, March 2010, Standards Track).
- Confirm the `LIST-STATUS` capability name, `RETURN (STATUS (...))` ABNF extension on RFC 5258, and `\Noselect` / `\NonExistent` exclusion behavior against RFC 5819 Sections 2-5.
