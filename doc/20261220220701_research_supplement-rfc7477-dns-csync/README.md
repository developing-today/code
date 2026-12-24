# Research Supplement: IETF RFC 7477 -- Child-to-Parent Synchronization in DNS (`CSYNC`)

- **Batch / Track**: `21513-b462` / Track E (`E613-E615`)
- **Tracking Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - W. Hardaker, "Child-to-Parent Synchronization in DNS", IETF RFC 7477 (Standards Track, March 2015): https://www.rfc-editor.org/info/rfc7477/
  - P. Thomassen, "Clarifications on CDS/CDNSKEY and CSYNC Consistency", IETF RFC 9975 (May 2026; updates RFC 7344 and RFC 7477): https://www.rfc-editor.org/info/rfc9975/

## 1. Purpose and Record Structure

RFC 7477 defines the `CSYNC` DNS resource record so a signed Child zone can signal a Parental Agent to synchronize delegation-related records (such as `NS` and glue `A`/`AAAA` records) from the Child into the Parent zone. Key RDATA fields include:

- **SOA Serial**: Minimum serial context used with the `soaminimum` flag to guard against stale replays.
- **Flags (16-bit bitfield)**:
  - `0x0001` (`immediate`): Allows the Parental Agent to process the `CSYNC` update immediately without waiting for extra delay windows.
  - `0x0002` (`soaminimum`): Requires the Child's `SOA` serial to be at least the serial carried in the `CSYNC` record.
  - Reserved/unknown bits MUST be `0` when published; Parental Agents MUST NOT process a `CSYNC` record carrying any unknown or unsupported flag bit.
- **Type Bit Map**: Encoded identically to the `NSEC` Type Bit Map (RFC 4034 Section 4.1), listing the exact RR types to synchronize. If any set bit denotes an RR type the Parental Agent does not understand, the agent MUST NOT act on the record.

## 2. Processing Invariants and DNSSEC Requirement

- **Mandatory DNSSEC `Secure` validation**: Parental Agents MUST NOT process any data from a `CSYNC` workflow unless all queried records validate as DNSSEC `"Secure"` (RFC 4034) and all required records are retrieved cleanly.
- **All-or-nothing atomicity**: Processing a `CSYNC` record and its referenced RR types is strictly atomic -- if querying any required record fails, the entire synchronization MUST be aborted (authenticated `NSEC`/`NSEC3` proof of non-existence counts as a successful empty query).
- **Consistency clarifications (RFC 9975)**: Replaces RFC 7477 Sections 3.1 and 4.2 nameserver-selection rules with multi-nameserver consistency requirements so replication lag or multi-provider discrepancies cannot trigger lame-delegation or `NS` breakage.

## 3. Scope Note

- This supplement is additive and documentation-only (`doc/`).
- No DNS client/server source code or zone files are modified.
