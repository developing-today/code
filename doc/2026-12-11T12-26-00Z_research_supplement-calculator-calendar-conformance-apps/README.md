# Supplement — Starter Conformance Apps: Exact Decimal Calculators & iCalendar / TZDB Semantics

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track F record, §2.2 & §2.3 (`IDEA-0452`) — [`doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md`](../2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md)
- **Cells covered:** `F16`–`F18` (batch `21513-b16`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track F §2.2 and §2.3 position the **Calculator Family (5 apps)** and **Calendar Family (2 apps)** as foundational everyday conformance apps in the Starter Library (`IDEA-0452`). Both domains look deceptively simple at first glance yet harbor classic edge cases — binary floating-point rounding drift in calculators and DST spring-forward/fall-back recurrence bugs in calendars (mirroring live repo issues such as `#22399` and `#22420`). This supplement anchors both conformance suites in five primary specifications.

## 2. Calculator conformance — General Decimal Arithmetic (`F16`)

- **General Decimal Arithmetic Specification (source S5):** Defines exact base-10 arithmetic (the basis of IEEE 754-2008 decimal floating-point) with explicit context precision, deterministic rounding modes (`half-even`, `half-up`, `floor`, `ceiling`), preserved trailing-zero scale (`1.20 + 0.30 = 1.50`), and well-defined exceptional conditions (`Division by zero`, `Invalid operation`, `Overflow`, `Underflow`, `Inexact`).
- **Why binary `f64` fails everyday calculator conformance (inference for ID):** A basic or financial calculator backed by IEEE 754 binary `f64` produces `0.1 + 0.2 = 0.30000000000000004`, breaks equality checks in accounting/unit apps, and yields platform-divergent formatting unless normalized.
- **Conformance test vector design for ID's 5 calculator apps:**
  - Standard/Financial calculators: test exact base-10 addition/multiplication/tax rounding (`0.1 + 0.2 == 0.3`, `1.005` half-even vs half-up).
  - RPN / Scientific / Programmer calculators: test deterministic stack depth limits, overflow/underflow flags, and bit-width masking (`u8`/`u16`/`u32`/`u64`) identically across terminal, web, and native shells.

## 3. Calendar conformance — iCalendar (RFC 5545 & RFC 7986), IXDTF (RFC 9557), and IANA TZDB (`F17`–`F18`)

- **iCalendar Core Specification (RFC 5545, source S1):** Standardizes `VEVENT` / `VTODO` components, `DTSTART`/`DTEND`/`DURATION`, recurrence sets composed from **`RRULE` + `RDATE` − `EXDATE`**, and explicit timezone definitions (`VTIMEZONE`). Critically, RFC 5545 §3.3.5 specifies that floating local times (`20260308T023000`) and zoned times (`TZID=America/Chicago:20260308T023000`) behave differently across DST transitions:
  - **Spring-forward gap (non-existent local time):** RFC 5545 §3.3.5 advises shifting forward by the offset change (or applying an explicit documented policy) rather than silently dropping a valid `COUNT` occurrence.
  - **Fall-back overlap (ambiguous local time):** Must deterministically select the first occurrence unless an explicit UTC offset disambiguates it.
- **iCalendar Extensions (RFC 7986, source S2):** Adds modern interoperability properties (`UID` on calendars, `COLOR`, `IMAGE`, `CONFERENCE`, `REFRESH-INTERVAL`, `SOURCE`) needed for real-world calendar sharing and subscription feeds.
- **Internet Extended Date/Time Format — IXDTF (RFC 9557, source S3):** Extends RFC 3339 timestamps with bracketed IANA timezone annotations and calendar systems (e.g., `2026-03-08T01:30:00-06:00[America/Chicago]`), preserving both the exact UTC instant and the user's intended wall-clock zone in a single canonical string.
- **IANA Time Zone Database (source S4):** The authoritative global source of historical and future timezone offset/DST rules (`tzdb`). Because political DST rules change several times a year, **future recurring events must store wall-clock local time + IANA zone ID (not pre-computed UTC instants)** so a TZDB update automatically re-projects future meetings to the right local hour.

## 4. Conformance matrix for ID's Calendar Family (`F18`)

| Edge Case                    | Required Canonical Storage          | Conformance Assertion                                                                                       | Source |
| :--------------------------- | :---------------------------------- | :---------------------------------------------------------------------------------------------------------- | :----- |
| **DST spring-forward gap**   | Local wall-clock + IANA `TZID`      | Recurrence expansion preserves `COUNT` and applies deterministic shift/policy without dropping appointments | S1, S4 |
| **DST fall-back overlap**    | IXDTF (`offset` + `[IANA/Zone]`)    | Explicit offset disambiguates repeated local hour deterministically                                         | S3, S4 |
| **Composite recurrence set** | `RRULE` + `RDATE` + `EXDATE`        | `RDATE` additions and `EXDATE` exclusions compose identically on import/export                              | S1, S2 |
| **TZDB rule update**         | Re-project from wall-clock + `TZID` | Future recurring instances remain anchored to intended local wall-clock time                                | S4     |

## 5. Primary sources (all live-verified HTTP 200 on `2026-12-11`)

- **S1:** IETF RFC 5545 — _Internet Calendaring and Scheduling Core Object Specification (iCalendar)_: <https://datatracker.ietf.org/doc/html/rfc5545>
- **S2:** IETF RFC 7986 — _New Properties for iCalendar_: <https://datatracker.ietf.org/doc/html/rfc7986>
- **S3:** IETF RFC 9557 — _Date and Time on the Internet: Timestamps with Additional Information (IXDTF)_: <https://datatracker.ietf.org/doc/html/rfc9557>
- **S4:** IANA — _Time Zone Database (TZDB)_: <https://www.iana.org/time-zones>
- **S5:** Mike Cowlishaw / Speleotrove — _General Decimal Arithmetic Specification_: <https://speleotrove.com/decimal/decarith.html>
  | Edge Case | Required Canonical Storage | Conformance Assertion | Source |
  | :--- | :--- | :--- | :--- |
  | **DST spring-forward gap** | Local wall-clock + IANA `TZID` | Recurrence expansion preserves `COUNT` and applies deterministic shift/policy without dropping appointments | S1, S4 |
  | **DST fall-back overlap** | IXDTF (`offset` + `[IANA/Zone]`) | Explicit offset disambiguates repeated local hour deterministically | S3, S4 |
  | **Composite recurrence set** | `RRULE` + `RDATE` + `EXDATE` | `RDATE` additions and `EXDATE` exclusions compose identically on import/export | S1, S2 |
  | **TZDB rule update** | Re-project from wall-clock + `TZID` | Future recurring instances remain anchored to intended local wall-clock time | S4 |
- **S1:** IETF RFC 5545 — _Internet Calendaring and Scheduling Core Object Specification (iCalendar)_: <https://datatracker.ietf.org/doc/html/rfc5545>
- **S2:** IETF RFC 7986 — _New Properties for iCalendar_: <https://datatracker.ietf.org/doc/html/rfc7986>
- **S3:** IETF RFC 9557 — _Date and Time on the Internet: Timestamps with Additional Information (IXDTF)_: <https://datatracker.ietf.org/doc/html/rfc9557>
- **S4:** IANA — _Time Zone Database (TZDB)_: <https://www.iana.org/time-zones>
- **S5:** Mike Cowlishaw / Speleotrove — _General Decimal Arithmetic Specification_: <https://speleotrove.com/decimal/decarith.html>
