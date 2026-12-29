# RFC 9738: IMAP MESSAGELIMIT Extension

## Document Metadata

| Field                | Value                                                                         |
| -------------------- | ----------------------------------------------------------------------------- |
| RFC Number           | RFC 9738                                                                      |
| Title                | IMAP MESSAGELIMIT Extension                                                   |
| Category             | Experimental                                                                  |
| Published            | March 2025                                                                    |
| Authors              | A. Melnikov (Isode), A. P. Achuthan (Yahoo), V. Nagulakonda (Yahoo), L. Alves |
| Working Group / Area | EXTRA / Applications and Real-Time (ART)                                      |
| Stream               | IETF                                                                          |
| DOI                  | 10.17487/RFC9738                                                              |
| Canonical URL        | https://www.rfc-editor.org/info/rfc9738/                                      |

## 1. Overview and Scope

RFC 9738 defines the `MESSAGELIMIT` extension for IMAP4rev1 (RFC 3501) and IMAP4rev2 (RFC 9051). It allows IMAP servers to advertise a ceiling on the maximum number of messages processed in a single `FETCH`, `SEARCH`, `STORE`, `COPY`, `MOVE` (and their `UID` variants), `APPEND` (with `MULTIAPPEND`, RFC 3502), or `UID EXPUNGE` command.

By advertising limits explicitly and returning resumable pagination state, servers bound per-command CPU and memory usage on large mailboxes while clients cleanly chunk operations without hitting opaque server errors.

## 2. Capability Advertisement and ABNF Syntax

Servers advertise one of two mutually scoped capabilities in `CAPABILITY` responses or response codes (registered in the IANA IMAP Capabilities registry):

- **`MESSAGELIMIT=<limit>`**: Enforces `<limit>` across `SEARCH`, `FETCH`, `STORE`, `COPY`, `MOVE` (plus `UID` variants), `APPEND`, and `UID EXPUNGE`.
- **`SAVELIMIT=<limit>`**: Enforces `<limit>` exclusively on `COPY` and `APPEND` (and their `UID` variants).

The advertised `<limit>` (`nz-number`) **SHOULD NOT be lower than 1000 messages**.

```abnf
capability     =/ "MESSAGELIMIT=" message-limit / "SAVELIMIT=" message-limit
message-limit   = nz-number
resp-text-code =/ "MESSAGELIMIT" SP message-limit [SP uniqueid]
```

## 3. Command Processing and `MESSAGELIMIT` Response Code

When a command exceeds the server's `<N>`-message limit, behavior depends on whether the command is atomic or resumable:

- **Highest-to-lowest UID processing**: Whenever a server returns a `MESSAGELIMIT` response code for partial processing, it is **REQUIRED** to process messages from **highest to lowest UID**, reporting `[MESSAGELIMIT <N> <LastUID>]` where `<LastUID>` is the lowest processed UID.
- **Atomic commands (`COPY`, `UID COPY`, `MULTIAPPEND APPEND`)**: MUST fail atomically with a tagged `NO [MESSAGELIMIT <N> <LastUID>]` response; zero messages are copied or appended.
- **Non-atomic resumable commands (`FETCH`, `SEARCH`, `STORE`, `MOVE`, `UID EXPUNGE` and UID variants)**:
  - `FETCH` / `SEARCH` / `STORE`: Return tagged `OK [MESSAGELIMIT <N> <LastUID>]` after processing the top `<N>` messages; clients resume with an updated range excluding `>= <LastUID>`.
  - `UID MOVE` / `UID EXPUNGE`: Because moved/expunged messages leave the mailbox, clients can repeat the exact same `UID MOVE` or `UID EXPUNGE` command until `MESSAGELIMIT` is no longer returned (sequence-based `MOVE` must update its sequence set).
- **Exempt commands**: Servers **MUST NOT** impose any message limit on plain `EXPUNGE`, `CLOSE`, or `STATUS UNSEEN`.
- **Coexistence with `EXPUNGEISSUED` (RFC 9051)**: If both `EXPUNGEISSUED` and `MESSAGELIMIT` must be reported, `EXPUNGEISSUED` MUST appear in the tagged `OK` response while `MESSAGELIMIT` MUST be sent in an untagged `* NO [MESSAGELIMIT <N> <LastUID>]` response.
- **Interaction with `PARTIAL` (RFC 9394)**: If a requested `PARTIAL` range exceeds `<N>`, the server rejects the command with tagged `NO [MESSAGELIMIT <N>]` and performs zero work.

## 4. `UIDAFTER` / `UIDBEFORE` Search Keys and Extension Interactions

RFC 9738 adds two `SEARCH` criteria that simplify converting a single UID boundary into a pipelined range:

- **`UIDAFTER <uid>`**: Equivalent to `UID <uid>+1:*`.
- **`UIDBEFORE <uid>`**: Equivalent to `UID 1:<uid>-1` (or empty set if `<uid>` is `1`).

Extension interactions:

- **`SEARCHRES` (RFC 5182) / IMAP4rev2**: When `SEARCH RETURN (SAVE)` hits `MESSAGELIMIT`, the server MUST truncate the `$` saved result set to the `<N>` processed messages.
- **`SORT` and `THREAD` (RFC 5256)**: Servers advertising `MESSAGELIMIT N` cannot run `THREAD` on mailboxes with `> N` messages, and cannot run `SORT` unless maintaining dedicated sort indices.

## 5. Deployment Rollout and Implementation Guidance

- **Phased compatibility rollout**: Because legacy clients on mailboxes with `> N` messages may fail on `COPY` or see silently truncated `FETCH`/`SEARCH` counts, servers should roll out `MESSAGELIMIT` gradually -- first advertising without enforcing, then enforcing a higher unadvertised hard limit (e.g., advertise 1000, enforce 10,000) while logging over-limit clients.
- **Client resumption**: Check `MESSAGELIMIT` / `SAVELIMIT` in `CAPABILITY` up front, chunk `COPY` and `APPEND` batches below `<N>`, and loop on `[MESSAGELIMIT <N> <LastUID>]` until complete.
