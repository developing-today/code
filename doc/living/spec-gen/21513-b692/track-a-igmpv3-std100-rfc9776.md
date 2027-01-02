# RFC 9776 (STD 100): Internet Group Management Protocol, Version 3 (IGMPv3)

- Batch: `21513-b692` (Track A: `A916-A918`)
- Issues: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source: [RFC 9776 / STD 100](https://www.rfc-editor.org/info/rfc9776/) -- _Internet Group Management Protocol, Version 3_ (B. Haberman, Ed., IETF PIM WG, March 2025, Internet Standard; updates RFC 2236, obsoletes RFC 3376)
- Related IANA Registry Policy: [RFC 9778 / BCP 57](https://www.rfc-editor.org/info/rfc9778/) (_IANA Considerations for Internet Group Management Protocols_, March 2025)

## 1. Scope and Transport Framing

IGMPv3 governs IPv4 multicast group membership signaling between hosts and neighboring multicast routers, adding source-specific filtering (`INCLUDE` and `EXCLUDE` modes) to support Source-Specific Multicast (SSM) and Any-Source Multicast (ASM) while incorporating verified errata from RFC 3376 (Appendix C: Errata 4375, 1501, 7339, 6725, and 5562).

| Field / Requirement               | Normative Value                                                                  |
| --------------------------------- | -------------------------------------------------------------------------------- |
| IPv4 Protocol Number              | `2` (IGMP)                                                                       |
| IPv4 TTL                          | `1` (routers and hosts MUST discard or ignore non-local hop counts as specified) |
| IPv4 Type of Service / Precedence | IP Precedence `0xc0` (Internetwork Control)                                      |
| IPv4 Options                      | IP Router Alert Option (RFC 2113) MUST be included in all IGMPv3 messages        |
| Checksum                          | Standard 16-bit one's complement sum over the entire IGMP message                |

## 2. Host Service Interface and Per-Interface State Derivation

Hosts expose the multicast service interface:

`IPMulticastListen(socket, interface, multicast-address, filter-mode, source-list)`

- **Minimum Source-List Capacity**: Implementations MUST support at least `64` source addresses in a socket's source list.
- **Per-Interface State Combination Rules**:
  - When **all** sockets on an interface for a given multicast group are in `INCLUDE` mode, the interface state MUST be `INCLUDE` with the union of all socket source lists. Implementations MUST NOT synthesize an `EXCLUDE` state when every socket is in `INCLUDE` mode.
  - When **at least one** socket on an interface for a group is in `EXCLUDE` mode, the interface state is `EXCLUDE` whose source list is the intersection of all `EXCLUDE` socket source lists minus the union of all `INCLUDE` socket source lists.
  - An interface with no active sockets for a group has logical state `INCLUDE({})` and retains no stored entry.

## 3. Wire Message Formats

### 3.1 Membership Query (`Type = 0x11`)

Sent by multicast routers to elicit membership state:

- **General Query**: Destination `224.0.0.1`, Group Address `0.0.0.0`, Number of Sources `0`.
- **Group-Specific Query**: Destination equals the queried multicast group, Number of Sources `0`.
- **Group-and-Source-Specific Query**: Destination equals the queried multicast group, Number of Sources `N > 0`.
- **Max Resp Code** (8-bit, units of 1/10 second):
  - If `< 128`: `Max Resp Time = Max Resp Code` (linear, 0.0 s to 12.7 s).
  - If `>= 128`: floating-point encoding `Max Resp Time = (mant | 0x10) << (exp + 3)` where bit 7 is `1`, bits 6..4 are `exp`, and bits 3..0 are `mant`.
- **S Flag (Suppress Router-Side Processing)**: Instructs receiving routers not to update normal timers on receipt of the query.
- **QRV (Querier's Robustness Variable)**: 3-bit field; values `1..7` propagate the querier's `Robustness Variable`, while `0` signals a value greater than `7` or unknown.
- **QQIC (Querier's Query Interval Code)**: 8-bit integer/floating-point code (same linear `< 128` / float `>= 128` encoding as `Max Resp Code`, in units of seconds).

### 3.2 Version 3 Membership Report (`Type = 0x22`)

- Sent to IPv4 destination `224.0.0.22` (all IGMPv3-capable multicast routers).
- **Unspecified Source Address (`0.0.0.0`)**: Hosts without an assigned IPv4 address MAY transmit reports with source `0.0.0.0`, and routers MUST accept such reports.
- **No Host Report Suppression**: Unlike IGMPv1/v2, IGMPv3 hosts do not suppress reports upon hearing another host's report, enabling router-side explicit tracking and simplifying switch snooping.
- **SSM Constraint**: SSM-aware hosts MUST NOT apply report suppression and SHOULD NOT transmit `IS_EX` or `TO_EX` records for addresses in the SSM range.
- **Group Record Types** (`Aux Data Len` MUST be `0` in standard IGMPv3; non-zero auxiliary words MUST be ignored by receivers):
  1. `1` (`MODE_IS_INCLUDE` / `IS_IN`): Current-state record indicating `INCLUDE` mode.
  2. `2` (`MODE_IS_EXCLUDE` / `IS_EX`): Current-state record indicating `EXCLUDE` mode.
  3. `3` (`CHANGE_TO_INCLUDE_MODE` / `TO_IN`): Filter-mode-change record switching to `INCLUDE`.
  4. `4` (`CHANGE_TO_EXCLUDE_MODE` / `TO_EX`): Filter-mode-change record switching to `EXCLUDE`.
  5. `5` (`ALLOW_NEW_SOURCES` / `ALLOW`): Source-list-change record adding wanted sources (or removing from exclude list).
  6. `6` (`BLOCK_OLD_SOURCES` / `BLOCK`): Source-list-change record removing wanted sources (or adding to exclude list).

## 4. Legacy Interoperability (IGMPv1 / IGMPv2)

| Received Query Condition                    | Interpreted Version                        |
| ------------------------------------------- | ------------------------------------------ |
| Length == 8 octets and `Max Resp Code == 0` | IGMPv1 (`0x12` Report)                     |
| Length == 8 octets and `Max Resp Code != 0` | IGMPv2 (`0x16` Report, `0x17` Leave Group) |
| Length >= 12 octets                         | IGMPv3 (`0x22` Report)                     |

- **Host Compatibility Mode**: Tracked per interface; falls back to IGMPv1 or IGMPv2 upon receiving an older Query and reverts to IGMPv3 when the Older Version Querier Present Timer expires.
- **Group Compatibility Mode (Router)**: Tracked per `(interface, group)` so a single legacy member downgrades only that group to IGMPv1/v2 semantics without disabling IGMPv3 for other groups on the same link.

## 5. Default Protocol Timers and Variables

| Variable                            | Default Value         | Normative Constraints                                     |
| ----------------------------------- | --------------------- | --------------------------------------------------------- |
| `Robustness Variable (RV)`          | `2`                   | MUST NOT be `0`; SHOULD NOT be `1`                        |
| `Query Interval (QI)`               | `125` s               | Interval between General Queries                          |
| `Query Response Interval (QRI)`     | `100` (`10` s)        | MUST be less than `QI`                                    |
| `Group Membership Interval (GMI)`   | `(RV * QI) + 2 * QRI` | Note: updated from RFC 3376 errata to `2 * QRI`           |
| `Last Member Query Interval (LMQI)` | `10` (`1` s)          | In 1/10-second units                                      |
| `Last Member Query Count (LMQC)`    | `RV` (`2`)            | Retransmission count for group/source queries             |
| `Last Member Query Time (LMQT)`     | `LMQI * LMQC`         | Wait duration before pruning unconfirmed state            |
| `Unsolicited Report Interval`       | `1` s                 | Maximum delay between state-change report retransmissions |

## 6. Conformance Checklist and Implementation Invariants

1. Enforce IPv4 `TTL = 1`, Precedence `0xc0`, and Router Alert option on every generated IGMPv3 packet.
2. Validate query length to disambiguate IGMPv1 (`8`, code `0`), IGMPv2 (`8`, code `!= 0`), and IGMPv3 (`>= 12`), silently ignoring malformed lengths (`9..11` or `< 8`).
3. Accept `0.0.0.0` source addresses on incoming `0x22` Reports on router interfaces.
4. Preserve per-interface `INCLUDE` mode whenever all local sockets are `INCLUDE`; never emit `IS_EX`/`TO_EX` for SSM groups.
5. Apply `GMI = (RV * QI) + 2 * QRI` and verify IANA registry allocations against BCP 57 (RFC 9778).

## Fleet Schedule & CI Cross-Reference

- Canonical schedule registry: [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (Surface 4 GitHub Actions cron workflows and Surface 7 Cloudflare Worker cron triggers audited cleanly at `380616c419ee`, zero drift).
- Scheduled repository checks covering living documentation and book builds: [`drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *` UTC, `workflow_dispatch`) and [`code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`name: code book docs`, `push` to `main`, cron `17 7 * * *` UTC, `workflow_dispatch`).
