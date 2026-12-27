# RFC 9922: A Common YANG Data Model for Scheduling

## 1. Document Metadata

- **RFC Number:** RFC 9922
- **Title:** A Common YANG Data Model for Scheduling
- **Authors:** Q. Ma (Ed.), Q. Wu, M. Boucadair (Ed.), D. King
- **Published:** March 2026
- **Category:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** NETMOD Working Group / Operations and Management Area (OPS)
- **DOI:** `10.17487/RFC9922`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9922/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 2. Overview and Module Identity

RFC 9922 defines a reusable YANG 1.1 data model for representing one-shot, bounded-period, and recurring schedules across network management protocols (NETCONF/RESTCONF).

- **Module Name:** `ietf-schedule`
- **Revision:** `2026-03-10`
- **XML Namespace:** `urn:ietf:params:xml:ns:yang:ietf-schedule`
- **Prefix:** `schedule`
- **Imports:** `ietf-yang-types` (RFC 9911), `ietf-system` (RFC 7317)
- **IANA Registrations (Section 8):** Registers the XML namespace URI in the IETF XML Registry (RFC 3688) and `ietf-schedule` in the YANG Module Names Registry (RFC 6020).

## 3. Features, Typedefs, and Identities

### 3.1 YANG Features (Section 3.1)

- `basic-recurrence`: Indicates support for basic recurring schedule definitions.
- `icalendar-recurrence`: Indicates support for extended iCalendar-style recurrence rules (RFC 5545 semantics).

### 3.2 Typedefs

- `weekday`: Enumeration mapping `sunday = 0` through `saturday = 6`.
- `duration`: String encoding nominal iCalendar (RFC 5545) duration expressions using weeks (`W`), days (`D`), and time (`T` with `HH:MM:SS`), supporting optional leading `+` or `-` signs and intentionally excluding variable-length years (`Y`) and months (`M`).

### 3.3 Identities (Section 3.2)

- **`schedule-type`:** `one-shot`, `period`, `recurrence`
- **`frequency-type`:** `secondly`, `minutely`, `hourly`, `daily`, `weekly`, `monthly`, `yearly`
- **`schedule-state`:** `enabled`, `finished`, `disabled`, `out-of-date`, `conflicted`
- **`discard-action-type`:** `warning`, `error`, `silently-discard`

## 4. Reusable Groupings (Section 3.3)

RFC 9922 exports 11 composable YANG groupings so downstream modules can embed scheduling without redefining time semantics:

1. `generic-schedule-params`: Common metadata and guardrails including `time-zone-identifier`, `validity`, `max-allowed-start`, `min-allowed-start`, `max-allowed-end`, and `discard-action`.
2. `period-of-time`: Defines `period-start` plus a choice of `period-end` or non-negative `duration`.
3. `recurrence-basic`: Defines `frequency` (`frequency-type`) and `interval` (`1..max`).
4. `recurrence-utc`: Defines `start-time-utc`, `duration` (`uint32` seconds), and a choice of `utc-until` or `count`.
5. `recurrence-with-time-zone`: Time-zone-aware recurrence variant pairing local time semantics with `time-zone-identifier`.
6. `recurrence-utc-with-periods`: Extends UTC recurrence with `period-timeticks` (`yang:timeticks`, 1/100th second) bounded by frequency:
   - `secondly`: `100`
   - `minutely`: `6000`
   - `hourly`: `360000`
   - `daily`: `8640000`
   - `weekly`: `60480000`
   - `monthly`: `267840000`
   - `yearly`: `3162240000`
7. `recurrence-time-zone-with-periods`: Time-zone-aware recurrence with sub-period support.
8. `icalendar-recurrence`: Extended RFC 5545 recurrence rule fields: `bysecond` (`0..60`), `byminute`, `byhour`, `byday` (with signed ordinal `direction` in `-53..-1` or `1..53`), `bymonthday`, `byyearday`, `byyearweek`, `byyearmonth`, `bysetpos`, `workweek-start`, and `exception-dates`.
9. `schedule-status`: Operational state container reporting `schedule-state` and execution telemetry.
10. `schedule-status-with-time-zone`: Operational status variant with time-zone context.
11. `schedule-status-with-name`: Operational status variant keyed or annotated by schedule name.

## 5. Usage Restrictions and MIB Mapping (Sections 4 and 5)

- **Interval Ordering:** `period-start` MUST chronologically precede `period-end`.
- **Date Validity:** All timestamps MUST represent valid RFC 3339 dates.
- **Leap Seconds:** Leap second value `60` in `bysecond` SHOULD be supported unless the underlying clock/environment is leap-second-free.
- **Past Start Times:** Past start times SHOULD be ignored, or implementations MAY omit past occurrences according to local policy.
- **Legacy MIB Alignment (Section 5, Table 1):** Maps objects from `DISMAN-SCHEDULE-MIB` (RFC 3231) onto corresponding `ietf-schedule` leaves and groupings for migration from SNMP scheduling.

## 6. Security Considerations (Section 7)

- **Transport and Access Control:** Requires secure transport (SSH, TLS, or QUIC) with mutual authentication and Network Configuration Access Control Model (NACM, RFC 8341) enforcement.
- **Operational Risks:**
  - Time synchronization accuracy directly affects schedule firing and state transitions (`out-of-date`, `conflicted`).
  - High-frequency recurrence rules (for example, `secondly` with small intervals or large `period-timeticks` expansions) can induce CPU or state-table denial of service if not rate-limited or bounded by policy.
  - Implementations should maintain audit logging for schedule creation, modification, and discard actions.

## 7. Implementation Checklist for Repo Consumers

- Import `ietf-schedule` revision `2026-03-10` with prefix `schedule` when modeling scheduled network or system actions in YANG.
- Validate `period-start < period-end`, enforce frequency-specific `period-timeticks` upper bounds, and reject `Y`/`M` units in `duration`.
- Guard `icalendar-recurrence` and `basic-recurrence` behind their respective YANG feature flags.
