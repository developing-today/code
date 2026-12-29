# RFC 10022: IMAP UIDBATCHES Extension

- **Source:** [RFC 10022](https://www.rfc-editor.org/info/rfc10022/)
- **DOI:** `10.17487/RFC10022`
- **Status:** Proposed Standard (IETF Standards Track, MAILMAINT WG / ART Area)
- **Published:** July 2026
- **Author:** D. Eggert (Ed., Apple)
- **Compatibility:** IMAP4rev1 (RFC 3501), IMAP4rev2 (RFC 9051), UIDONLY (RFC 9586)
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Overview and Motivation

The `UIDBATCHES` IMAP extension enables a client to ask a server to partition the currently selected mailbox into UID ranges of an approximate message count without relying on message sequence numbers. This is particularly important when operating in `UIDONLY` mode (RFC 9586), where sequence numbers are unavailable and clients otherwise have to download full UID sets or guess UID intervals to paginate large mailboxes efficiently.

Servers supporting this extension advertise the `UIDBATCHES` capability token in `CAPABILITY` responses.

## 2. Command Syntax and Untagged Response (Sections 3.1, 4)

### 2.1 ABNF Grammar

```abnf
message-batches = "UIDBATCHES" SP nz-number [SP nz-number ":" nz-number]
```

- First argument (`nz-number`): requested target batch size (messages per batch).
- Optional second argument (`nz-number ":" nz-number`): 1-based inclusive batch range (`first:last`) to return.

### 2.2 Untagged Response Format

```text
* UIDBATCHES (TAG "<tag>") <uid-range>*("," <uid-range>)
```

- Returned UID ranges are ordered in **descending UID order**, so batch 1 corresponds to the highest (most recent) UIDs in the mailbox.
- Each `uid-range` is formatted with the higher UID first or standard UID range syntax per RFC 10022 Section 4 in descending batch order.
- If the selected mailbox is empty, or if the requested batch range exceeds the available batches, the server still returns an empty untagged `UIDBATCHES` response (with the `(TAG "...")` correlator and no ranges) followed by a tagged `OK`.

## 3. Batch Sizing and Range Constraints (Sections 3.1.3-3.1.7)

| Rule                  | Normative Requirement                                                                                       | Error Response on Violation |
| --------------------- | ----------------------------------------------------------------------------------------------------------- | --------------------------- |
| Minimum batch size    | At least **500** messages per batch                                                                         | `NO [TOOFEW]`               |
| Upper bound per batch | Server **MUST NOT** include more messages in a batch than requested                                         | Server-enforced invariant   |
| Target fill ratio     | Server **SHOULD** aim for at least **90%** of the requested batch size for non-final batches                | Advisory quality target     |
| Final batch           | Lowest UIDs hold the remainder and may terminate at UID `1`                                                 | N/A                         |
| Boundary UIDs         | Returned boundary UIDs **MAY** reference non-existent UIDs                                                  | Valid behavior              |
| Batch range order     | `a:b` **MUST** be ordered lowest-to-highest (`a <= b`; e.g., `4:1` is invalid)                              | `BAD [CLIENTBUG]`           |
| Maximum span          | `num_batches * batch_size` **MUST NOT** exceed **100,000** messages (servers MUST support at least 100,000) | `NO [TOOMANY]`              |

## 4. Client Re-issuance Rate Limiting (Sections 3.1.1, 6)

Because computing UID partitions across large mailboxes can be expensive for mail stores, clients **MUST NOT** re-issue `UIDBATCHES` on the same selected mailbox unless at least one of the following holds:

1. A different mailbox has been selected.
2. More than `N / 2` messages have been expunged since the prior `UIDBATCHES` call (where `N` is the batch size).
3. More than `N / 2` new messages have arrived since the prior `UIDBATCHES` call.

Servers **SHOULD** monitor for excessive re-issuance and reject abusive requests with `NO [LIMIT]`.

## 5. Extension Interactions (Sections 3.2-3.4)

- **MESSAGELIMIT (RFC 9738):** Clients and servers MUST respect `MESSAGELIMIT` when fetching messages within the returned UID ranges.
- **PARTIAL (RFC 9394) and UIDONLY (RFC 9586):** `UIDBATCHES` complements `UIDONLY` by providing sequence-number-free pagination boundaries and pairs cleanly with `PARTIAL` for incremental mailbox synchronization.
- **SEARCHRES (RFC 5182):** `UIDBATCHES` **MUST NOT** store or overwrite the saved search result (`$`) variable.

## 6. IANA Registrations (Section 7)

- **IMAP Capabilities Registry:** Added `UIDBATCHES`.
- **IMAP Response Codes Registry:** Added `TOOMANY` and `TOOFEW`.

## 7. Implementation Checklist

1. Advertise `UIDBATCHES` only when the server can compute descending UID partitions supporting spans up to at least 100,000 messages.
2. Reject batch sizes `< 500` with `NO [TOOFEW]`, reversed batch ranges (`a > b`) with `BAD [CLIENTBUG]`, and spans exceeding the server's limit (`>= 100,000`) with `NO [TOOMANY]`.
3. Never return more than the requested number of messages in any single batch; target `>= 90%` fill on non-final batches.
4. Enforce per-session re-issuance throttling (`NO [LIMIT]`) and ensure `SEARCHRES` (`$`) state is untouched.
