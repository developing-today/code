# Research Supplement: RFC 5464 -- The IMAP METADATA Extension

- **Batch / Seat**: `21513-b453` (`offset-producer-seat`)
- **Cells**: `C601-C603` (Track C -- Messaging & Mail Protocols)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [RFC 5464: The IMAP METADATA Extension](https://www.rfc-editor.org/info/rfc5464/) (C. Daboo, February 2009, Standards Track, DOI `10.17487/RFC5464`)

## 1. Hierarchical Annotation Data Model

RFC 5464 extends IMAP with key-value annotations attached either to individual mailboxes or to the server itself:

- **Namespace Partitioning**:
  - Entries are case-insensitive hierarchical paths under `/shared/...` (visible to authorized users according to ACLs) or `/private/...` (scoped to the authenticated user).
  - Standard registered entries include server-level `/shared/admin` (read-only URI such as `mailto:` or `tel:`), `/shared/comment`, `/shared/vendor/<vendor-token>`, and mailbox-level `/shared/comment` and `/private/comment`.
  - Invalid entry names MUST be rejected with a `BAD` response.

## 2. Protocol Commands & Options

Available in IMAP authenticated or selected state:

1. **`GETMETADATA`**:
   - Accepts a mailbox name (`""` for server-level annotations) and entry list.
   - Supports `MAXSIZE` (caps returned value octet length to prevent oversized payloads) and `DEPTH` (`0`, `1`, `infinity`) for hierarchical subtree traversal.
2. **`SETMETADATA`**:
   - Updates or deletes (`NIL`) one or more metadata entries on a mailbox or server, subject to server size and entry-count limits.
3. **`METADATA` Responses**:
   - Returns entry/value pairs in solicited responses, or entry names without values in unsolicited change notifications.

## 3. Engineering Takeaways for `developing-today/code`

- Partition extensible metadata namespaces explicitly into **shared vs. per-user private prefixes** with reserved vendor subtrees (`/vendor/<token>`) to avoid key collisions.
- Pair hierarchical read APIs with **depth bounds (`DEPTH`) and payload-size caps (`MAXSIZE`)** so clients can query metadata trees safely without unbounded response growth.
