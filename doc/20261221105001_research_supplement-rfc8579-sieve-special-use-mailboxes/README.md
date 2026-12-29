# Research Supplement: IETF RFC 8579 -- Sieve Email Filtering: Delivering to Special-Use Mailboxes

- **Track / Slice**: Track C (C646-C648)
- **Batch**: `21513-b487` (`offset-producer-seat`)
- **Base Commit**: `9b5080e80b27f93a350d08a10837bb9afd6c20c5`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: S. Bosch, _Sieve Email Filtering: Delivering to Special-Use Mailboxes_, IETF RFC 8579, Standards Track, May 2019, DOI `10.17487/RFC8579` ([RFC Editor](https://www.rfc-editor.org/rfc/rfc8579)); companion specifications RFC 6154 ([RFC 6154](https://www.rfc-editor.org/info/rfc6154)) and RFC 9042 ([RFC 9042](https://www.rfc-editor.org/info/rfc9042/))

## 1. Purpose: Bridging IMAP `SPECIAL-USE` to Server-Side Sieve Filtering

IMAP's `SPECIAL-USE` extension (`RFC 6154`) lets clients discover standard roles such as `\Junk`, `\Drafts`, `\Sent`, or `\Trash` without hard-coding localized folder names (e.g., `Spam` vs. `Junk`). Prior to RFC 8579, Sieve (`RFC 5228`) scripts had to target literal mailbox names, breaking whenever a user renamed or localized a special-use folder.

RFC 8579 extends Sieve with the **`"special-use"`** capability string, adding both a test (`specialuse_exists`) and a tagged argument (`:specialuse`) to `fileinto`.

## 2. Core Syntax and Semantics

| Extension Element                        | Behavior                                                                                                                                                                                                                                                                            |
| ---------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Capability string**                    | `"special-use"` (advertised by Sieve implementations supporting both `specialuse_exists` and `fileinto :specialuse`).                                                                                                                                                               |
| **`specialuse_exists` test (Section 3)** | Checks whether a mailbox (either a specific named mailbox or any mailbox in the user's store) exists, permits message delivery by the user in whose context the Sieve script runs (per RFC 5490 `mailboxexists` semantics), and has **all** listed special-use attributes assigned. |
| **`fileinto :specialuse` (Section 4)**   | Delivers the message to a mailbox bearing the requested special-use attribute (for example, `\Junk`); if no mailbox carries that attribute, delivery falls back to the explicit mailbox name argument provided to `fileinto` (such as `"Spam"`).                                    |

## 3. Interaction with `MAILBOXID` (RFC 9042) and Rule Generation

1. **Mutually exclusive targeting**: Under RFC 9042 (_Sieve Delivery by MAILBOXID_), specifying both `:mailboxid` and `:specialuse` on the same `fileinto` (or `:fcc`) rule is an error.
2. **Choosing `:specialuse` vs. `:mailboxid`**: RFC 9042 explicitly advises Sieve rule generators to prefer `:specialuse` whenever a rule targets a semantic role (such as routing spam-tagged mail to `\Junk`), reserving `:mailboxid` for arbitrary user-created folders whose immutable `OBJECTID` must survive renames.
