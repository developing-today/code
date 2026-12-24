# Research Supplement: IETF RFC 5465 -- The IMAP `NOTIFY` Extension

- **Track / Slice**: Track C (C643-C645)
- **Batch**: `21513-b484` (`code-producer-seat`)
- **Base Commit**: `8526ff8eaa0512d7a334aac0209e6070480c1c89`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: A. Gulbrandsen, C. King, and A. Melnikov, _The IMAP NOTIFY Extension_, IETF RFC 5465, Standards Track, February 2009, DOI `10.17487/RFC5465` ([RFC Editor](https://www.rfc-editor.org/info/rfc5465/))

## 1. Motivation: Beyond Single-Mailbox `IDLE`

In base IMAP4rev1 (`RFC 3501`) with `IDLE` (`RFC 2177`), a client receives push updates only for the single currently selected mailbox. Monitoring multiple folders (such as Inbox, Sent, and project folders) traditionally forced clients either to open multiple concurrent TCP/TLS connections or to poll `STATUS` repeatedly.

RFC 5465 introduces the **`NOTIFY`** command, allowing a client to declare on a single IMAP connection which **mailboxes** and which **event types** (drawn from RFC 5423 Internet Message Store Events) the server should push as unsolicited responses.

## 2. Mailbox Specifiers (Section 6)

`NOTIFY` groups target mailboxes using explicit specifiers:

| Specifier          | Scope & Semantics                                                                                                                                                                                                                        |
| ------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `SELECTED`         | Immediate notifications for the currently selected mailbox for all requested `<message-event>`s. Only applies when in the selected state.                                                                                                |
| `SELECTED-DELAYED` | Same selected-mailbox scope, but allows the server to defer returning certain `<message-event>`s (such as expunges/sequence changes) until the client issues a safe command, preventing unsolicited sequence-number shifts mid-pipeline. |
| `personal`         | All selectable mailboxes in the user's personal namespace(s) (per RFC 2342).                                                                                                                                                             |
| `inboxes`          | All mailboxes to which new mail is delivered (if a server cannot compute this set easily, it **MUST** treat `inboxes` as equivalent to `personal`).                                                                                      |
| `subscribed`       | All mailboxes currently subscribed to by the user; the server **MUST** reevaluate the set when subscriptions change.                                                                                                                     |
| `subtree`          | One or more named mailboxes plus all selectable subordinate mailboxes beneath them.                                                                                                                                                      |

## 3. Event Coupling, Response Ordering, and Access Control

1. **Mandatory event coupling**:
   - `MessageNew` and `MessageExpunge` (which includes `MessageExpire`) **MUST** always be specified together.
   - If `FlagChange` (covering `MessageRead`, `MessageTrash`, `FlagsSet`, `FlagsClear`) is requested, both `MessageNew` and `MessageExpunge` **MUST** also be specified.
2. **Response ordering with `ESEARCH` (`RFC 5267`)**:
   - When a dynamic search context is active, `EXISTS` and `FETCH` ordering is strictly constrained: `EXISTS` **MUST** precede `ESEARCH` responses, and when `NOTIFY` requests message attributes for new messages, `FETCH` responses for those attributes **MUST** follow `ESEARCH ADDTO` responses (combining attributes from `NOTIFY` and `SEARCH`/`SORT` into a single `FETCH` where possible to avoid duplicate data).
3. **ACL revocation (Section 5.9)**:
   - Even after `NOTIFY` succeeds, if the user subsequently loses ACL access to a monitored mailbox, the server **MUST** immediately stop monitoring and emitting notifications for that mailbox.
4. **Resource and filtering caveats**:
   - Clients are advised to limit the set of monitored mailboxes (avoiding blanket subscriptions across large shared namespaces) to prevent flooding mobile battery, network, and server resources.
   - Because `NOTIFY` lets clients fetch new messages immediately upon arrival, server-side Sieve (`RFC 5228`) filtering is recommended over client-side post-arrival deletion tools for sensitive messages.
