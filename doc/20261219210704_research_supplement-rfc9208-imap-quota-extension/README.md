# Research Supplement: RFC 9208 IMAP QUOTA Extension

- **Track / Cells**: Track C (`C547-C549`)
- **Batch**: `21513-b412` (`code-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [RFC 9208: IMAP QUOTA Extension (Proposed Standard, March 2022; obsoletes RFC 2087)](https://www.rfc-editor.org/info/rfc9208/)

## Overview

RFC 9208 defines the updated `QUOTA` extension for IMAP (`RFC 3501` and IMAP4rev2 `RFC 9051`), obsoleting `RFC 2087` while preserving backward compatibility. It allows IMAP clients and administrators to discover quota roots, inspect current resource usage against administrative limits, and configure quota limits over IMAP.

## Capabilities, Commands, and Responses

- **Capability Advertisement**: Servers advertise `QUOTA` alongside supported resource-type capabilities prefixed with `QUOTA=RES-` (such as `QUOTA=RES-STORAGE` and `QUOTA=RES-MESSAGE`), backed by the IANA IMAP Quota Resource Types registry.
- **`GETQUOTA <quota-root>`**: Returns an untagged `QUOTA` response containing the quota root name followed by zero or more `(resource-name usage limit)` triplets (an empty list indicates no administrative limits on that root).
- **`GETQUOTAROOT <mailbox>`**: Returns an untagged `QUOTAROOT` response listing zero or more quota roots applicable to the mailbox, followed by an untagged `QUOTA` response for each listed root. The mailbox name does not need to exist yet, letting clients inspect which quota root would govern a newly created mailbox.
- **`SETQUOTA`**: Administrative command to update resource limits for a specified quota root, returning the updated untagged `QUOTA` response.

## Specification and Design Takeaways

1. **Decoupled Quota Roots vs Mailboxes**: Separating quota roots (e.g., `#user/alice` for `MESSAGE` limits and `!partition/sda4` for `STORAGE` limits) allows a single mailbox to inherit multiple independent administrative resource policies.
2. **Pre-Creation Quota Discovery**: Allowing `GETQUOTAROOT` on non-existent mailbox names lets clients surface quota constraints before attempting mailbox creation.
