# Research Supplement: RFC 6785 -- Support for IMAP Events in Sieve (`IMAPSieve`)

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track C (`C703-C705`)
- **Primary Standard**: IETF RFC 6785 (November 2012), _Support for Internet Message Access Protocol (IMAP) Events in Sieve_
- **Related Standards**: RFC 5228 (Sieve Base), RFC 5183 (Sieve Environment), RFC 5464 (IMAP METADATA), RFC 9051 (IMAP4rev2)
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and Motivation

Traditional Sieve (RFC 5228) executes strictly at **initial message delivery** (LMTP/MDA time). It cannot react when a user later drags a message into a `Junk` / `Spam` folder via IMAP `COPY`/`MOVE`, uploads a draft via `APPEND`, or toggles flags via `STORE`. RFC 6785 (`imapsieve`) extends both IMAP and Sieve so mailbox-scoped or server-wide Sieve scripts trigger automatically on IMAP mutation events -- widely used in Dovecot/Cyrus for real-time spam-filter training (`rspamd` / `sa-learn`) and automated flag workflows.

## 2. Triggering IMAP Events and Script Discovery

### 2.1 Supported IMAP Event Causes

1. **`APPEND`**: A client appends a new message to a mailbox.
2. **`COPY`** (and `MOVE` per RFC 6851): A message is copied/moved into a target mailbox.
3. **`FLAG`** (`STORE` / `UID STORE`): Message flags or keywords are added or removed.

### 2.2 Script Selection via IMAP `METADATA` (RFC 5464)

- **Mailbox-level script**: `/shared/imapsieve/script` (admin) or `/private/imapsieve/script` (user) on the target mailbox.
- **Server-level default script**: `/shared/imapsieve/script` or `/private/imapsieve/script` on the server entry (`""`).
- Servers advertise the `IMAPSIEVE=<url>` IMAP capability (pointing to ManageSieve or script URI) when enabled.

## 3. Sieve Capability and `environment` Variables (RFC 6785 Section 4)

Scripts reacting to IMAP events declare `require ["imapsieve", "environment"];`. RFC 6785 defines the following `environment` items:

| Environment Name    | Values / Semantics                                                                                  |
| :------------------ | :-------------------------------------------------------------------------------------------------- |
| `imap.user`         | Authenticated IMAP username (or authorization identity).                                            |
| `imap.email`        | Primary email address associated with the user (if known).                                          |
| `imap.cause`        | Event trigger cause: `"APPEND"`, `"COPY"`, or `"FLAG"`.                                             |
| `imap.mailbox`      | Name of the mailbox where the event occurred (UTF-8).                                               |
| `imap.changedflags` | Space-separated list of flags/keywords changed during a `"FLAG"` event (empty for `APPEND`/`COPY`). |

## 4. Restricted Actions, Non-Delivery Semantics, and Loop Prevention

1. **Disallowed Delivery-Only Actions**: Because the message is already inside an IMAP store rather than in SMTP/LMTP transit, `reject`, `ereject`, and `vacation` MUST NOT be executed in an `imapsieve` context (they are ignored or cause a compile/runtime error).
2. **Envelope Unavailable**: `envelope` tests (RFC 5228) are unavailable because SMTP `MAIL FROM` / `RCPT TO` are absent at IMAP event time.
3. **No Recursive Re-Triggering (Loop Prevention)**: Mutations performed **by** an `imapsieve` script itself (such as `fileinto`, `addflag`, `removeflag`, or `discard`) MUST NOT recursively fire another `imapsieve` script execution, preventing infinite mailbox-move or flag-toggle loops.
4. **Implicit `keep`**: In `imapsieve`, implicit `keep` means leaving the message in the target mailbox where the IMAP operation placed/modified it (unlike `discard`, which deletes/expunges it from that mailbox).

## 5. Implementation & Audit Checklist for Spec-Gen

- Guard `imapsieve` execution with a non-reentrant execution context flag so script-initiated `fileinto` / `setflag` actions never re-trigger `imapsieve`.
- Reject or disallow `reject`, `ereject`, `vacation`, and `envelope` in scripts invoked via `imapsieve`.
- Populate `imap.cause` (`APPEND` / `COPY` / `FLAG`), `imap.mailbox`, and `imap.changedflags` accurately via the `environment` extension.
- Ensure `MOVE` (RFC 6851) maps cleanly to `imap.cause == "COPY"` on the destination mailbox without firing spurious triggers on the expunged source.
