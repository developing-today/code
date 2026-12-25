# Research Supplement: IETF RFC 6855 -- IMAP Support for UTF-8

- **Batch**: `21513-b575` (`code-producer-seat`)
- **Track / Items**: Track E (`E763-E765`)
- **Primary Sources**:
  - IETF RFC 6855 Info Page -- https://www.rfc-editor.org/info/rfc6855/
  - IETF EXTRA WG `draft-ietf-extra-6855bis-03` (RFC 6855bis / RFC 9755 lineage) -- https://www.ietf.org/archive/id/draft-ietf-extra-6855bis-03.html
- **Scope**: Additive documentation supplement (`compiled_by_producer: false`). Refs #21513, Refs #18437, Refs #20785.

## 1. Standards Lineage and Scope

Published in March 2013 by P. Resnick, C. Newman, and S. Shen (IETF EAI Working Group, Standards Track), RFC 6855 specifies IMAP4rev1 extensions permitting internationalized UTF-8 mailbox names, message headers, and search strings. It obsoletes experimental RFC 5738 and deprecates the experimental `UTF8=ALL`, `UTF8=APPEND`, and `UTF8=USER` capabilities. Subsequently, IMAP4rev2 (RFC 9051) incorporated UTF-8 support natively, and RFC 9755 (`draft-ietf-extra-6855bis`) obsoleted RFC 6855 to tighten interoperability and retire legacy syntax.

## 2. Capability Advertisement and Mutual Exclusion

RFC 6855 defines two IMAP capabilities:

- **`UTF8=ACCEPT`**: The server supports UTF-8 mailbox names and internationalized messages alongside legacy IMAP behavior until the client explicitly opts in.
- **`UTF8=ONLY`**: The server requires UTF-8 mode for commands that depend on internationalized names or messages, stops accepting modified UTF-7 mailbox names, and returns `NO [CANNOT]` on commands needing UTF-8 until the client enables UTF-8 mode.

A server MUST advertise at most one of `UTF8=ACCEPT` or `UTF8=ONLY` -- never both simultaneously. Regardless of which capability the server advertises, clients ALWAYS activate UTF-8 mode by sending `ENABLE UTF8=ACCEPT` (never `ENABLE UTF8=ONLY`).

## 3. State-Transition Rules and Command Constraints

- **Pre-`ENABLE UTF8=ACCEPT`**: Servers MUST NOT send raw UTF-8 octets in quoted strings and MUST reject `APPEND` commands containing 8-bit header bytes with a `NO` response.
- **Post-`ENABLE UTF8=ACCEPT`**: Clients MUST NOT supply a charset argument in `SEARCH` commands; servers MUST respond `BAD` if a client includes one.
- **Authentication Boundary**: RFC 6855 intentionally does not extend the `LOGIN` command for UTF-8 credentials; clients authenticating with non-ASCII usernames or passwords must use `AUTHENTICATE` with an appropriate SASL mechanism.
- **`APPEND` Extension & Evolution**: RFC 6855 introduced a `UTF8` data item wrapper for `APPEND` (`UTF8 (~{n}\r\n...)`) to transmit internationalized messages; this wrapper syntax was later removed in RFC 9755 in favor of direct literal handling once UTF-8 mode is enabled.
- **Client Cache Invalidation**: Upgraded clients transitioning to `UTF8=ACCEPT` must discard previously cached downgraded or legacy-encoded copies of messages and mailbox metadata to prevent stale or mangled presentation.

## 4. Protocol State-Machine Takeaways

1. **Explicit Capability Gating**: Protocol state machines must model `utf8_enabled` as a monotonic session flag toggled only by `ENABLE UTF8=ACCEPT`, with strict pre/post validation on `SEARCH` and `APPEND`.
2. **Mutual Exclusion Invariant**: Spec assertions should reject any server capability banner advertising both `UTF8=ACCEPT` and `UTF8=ONLY`.
3. **Cache Coherency Across Mode Upgrades**: Any client-side sync store must key or invalidate cached message representations across protocol-mode upgrades to avoid mixing downgraded RFC 6857 representations with native UTF-8 payloads.
