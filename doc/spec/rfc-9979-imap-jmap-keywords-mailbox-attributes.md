# RFC 9979: Registration of Further IMAP/JMAP Keywords and Mailbox Name Attributes

- **Document:** [RFC 9979](https://www.rfc-editor.org/info/rfc9979/)
- **Status:** Informational (IETF Stream; uses BCP 14 normative language)
- **Working Group / Area:** MAILMAINT / Applications and Real-Time (ART)
- **Published:** May 2026
- **DOI:** `10.17487/RFC9979`
- **Authors:** N. Jenkins (Fastmail), D. Eggert (Apple)
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Scope

RFC 9979 documents and registers with IANA 17 widely deployed IMAP (RFC 9051,
RFC 5788) and JMAP (RFC 8621) message keywords plus 3 IMAP/JMAP mailbox name
attributes (RFC 8457) to prevent namespace collisions and standardize cross-client
interoperability.

## 2. Registered IMAP/JMAP Message Keywords (Sections 3-7, 9.1)

All 17 keywords are `SHARED`, `Scope: BOTH` (IMAP and JMAP), Change Controller
`IESG`. Usage is `COMMON` for all except `$maskedemail` and `$new` (`LIMITED USE`).

### 2.1 Flag Color Bitmask (`$MailFlagBit0`, `$MailFlagBit1`, `$MailFlagBit2`, Section 3)

Encodes 7 distinct flag colors when `\Flagged` is set (bit pattern `111` is
unassigned):

| Bit 0 | Bit 1 | Bit 2 | Color  |
| ----- | ----- | ----- | ------ |
| `0`   | `0`   | `0`   | red    |
| `1`   | `0`   | `0`   | orange |
| `0`   | `1`   | `0`   | yellow |
| `1`   | `1`   | `0`   | green  |
| `0`   | `0`   | `1`   | blue   |
| `1`   | `0`   | `1`   | purple |
| `0`   | `1`   | `1`   | gray   |

- MUST be ignored if `\Flagged` is not set.
- Clients MUST clear all three keywords when clearing `\Flagged` and MUST NOT
  set any of them unless `\Flagged` is set or being set; servers MAY clear them
  when `\Flagged` is cleared. Clients SHOULD provide non-color accessibility cues.

### 2.2 Attachment, Memo, Subscription, and Thread/System Keywords (Sections 4-7)

| Keyword            | Setter / Action Type                                     | Normative Semantics & Mutual-Exclusion Rules                                                                                                                                                  |
| ------------------ | -------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `$hasattachment`   | Server on delivery (or client if neither set) / Advisory | Message has >=1 attachment; mutually exclusive with `$hasnoattachment`; MUST match JMAP `hasAttachment`.                                                                                      |
| `$hasnoattachment` | Server on delivery (or client if neither set) / Advisory | Message explicitly analyzed and has no attachments; mutually exclusive with `$hasattachment`; MUST match JMAP `hasAttachment`.                                                                |
| `$hasmemo`         | Client / Advisory                                        | Message has an associated `$memo` note-to-self in the same thread; mutually exclusive with `$memo`; MUST be kept in sync when memos are created/deleted.                                      |
| `$memo`            | Client / Advisory                                        | Note-to-self annotating another message in the same thread; mutually exclusive with `$hasmemo`; SHOULD reside in a `Memos` mailbox; clients MUST present as annotation, not standalone email. |
| `$canunsubscribe`  | Server on delivery / Advisory                            | Valid RFC 8058 one-click `List-Unsubscribe` header passed server reputation checks.                                                                                                           |
| `$unsubscribed`    | Client / Advisory                                        | User attempted list unsubscription; MUST NOT be set if the attempt definitely failed.                                                                                                         |
| `$autosent`        | Server on delivery / Advisory                            | System-generated auto-reply (e.g., vacation responder) sent on user's behalf.                                                                                                                 |
| `$followed`        | Client / Automatic action                                | User follows thread (RFC 8474 / RFC 8621 thread ID); mutually exclusive with `$muted`; if both appear on a thread, servers/clients MUST treat thread as followed.                             |
| `$muted`           | Client / Automatic action                                | User mutes thread; mutually exclusive with `$followed` (`$followed` wins on conflict); unmuting MUST clear from all messages in thread.                                                       |
| `$imported`        | Server on delivery / Advisory                            | Message imported/migrated from another mail system rather than normal delivery.                                                                                                               |
| `$istrusted`       | Server on delivery / Advisory                            | High-confidence verified sender (e.g., provider-to-customer); MUST NOT be set solely for passing SPF/DKIM/DMARC.                                                                              |
| `$maskedemail`     | Server on delivery / Advisory (`LIMITED USE`)            | Received via a privacy alias / masked email address.                                                                                                                                          |
| `$new`             | Server sets, client clears / Advisory (`LIMITED USE`)    | Emphasize message (e.g., awakened snoozed message); clients MUST clear upon user interaction.                                                                                                 |
| `$notify`          | Server on delivery, client may clear / Automatic action  | Clients SHOULD present a user notification unless user settings override.                                                                                                                     |

## 3. Registered Mailbox Name Attributes (Sections 8, 9.2)

Registered in `IMAP Mailbox Name Attributes` **without** an implied leading
backslash (unlike RFC 6154 Section 2):

- **`Snoozed`:** Stores temporarily snoozed messages until their awaken time
  (when the server moves them back and may set `$new`).
- **`Scheduled`:** Stores composed messages queued for future sending before
  transmission and move to `\Sent` (or deletion per server policy).
- **`Memos`:** Stores `$memo` annotation messages; supporting clients MUST NOT
  display its contents as regular standalone emails.

## 4. Security Considerations (Section 10)

- Misapplying `$istrusted` can mislead users into trusting phishing emails;
  servers MUST restrict it to strongly verified origins.
- A compromised account could abuse `$muted` to hide reply threads; account
  recovery workflows should audit and revert unauthorized mute flags.
- Clients rely on server integrity for all server-set advisory keywords.
