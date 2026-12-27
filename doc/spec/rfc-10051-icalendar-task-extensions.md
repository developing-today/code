# RFC 10051: Task Extensions to iCalendar

## Metadata

- **Document:** RFC 10051
- **Title:** Task Extensions to iCalendar
- **Status:** Proposed Standard (IETF Standards Track, CALEXT Working Group, ART Area)
- **Published:** October 2026
- **DOI:** `10.17487/RFC10051`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10051/
- **Authors:** A. Apthorp (DHL Express), M. Douglass (Bedework Commercial Services)
- **Updates:** RFC 5545 (iCalendar)
- **Key Normative References:** RFC 4791 (CalDAV), RFC 4918 (WebDAV), RFC 5234 (ABNF), RFC 5545 (iCalendar), RFC 5546 (iTIP), RFC 9073 (Event Publishing Extensions), RFC 9074 (VALARM Extensions), RFC 9253 (iCalendar Relationships)

## 1. Scope and Task Architecture

RFC 10051 updates RFC 5545 to extend the `VTODO` calendar component for structured process control, project management, and automated task orchestration (e.g., BPMS, dispatch, smart grids) alongside human to-do workflows. It defines a reference Task Architecture separating the **Task Generating System** (Organizer, Process Logic, Task Assignment Rules, Task Domain Data), **Calendar and Scheduling System** (CalDAV/iTIP server & CUA), and **Task Actors** (Organizers, Assignees, Candidates, Observers, Resources). Task typing and linking reuse RFC 9253 (`CONCEPT`, `LINK`, `REFID`, `RELATED-TO` with `DEPENDS-ON` and parent/child milestones).

## 2. Updates to RFC 5545 and RFC 9073

1. **Relaxed `VTODO` `DURATION` Constraint (Sec 11.1):** Drops RFC 5545 Section 3.6.2's requirement that `DURATION` in `VTODO` MUST be accompanied by `DTSTART` (`DUE` and `DURATION` remain mutually exclusive).
2. **Extended `VTODO` `STATUS` Values (Sec 11.2):** Adds **`PENDING`** (created and accepted, waiting on dependencies/start; new default state) and **`FAILED`** to `NEEDS-ACTION`, `COMPLETED`, `IN-PROCESS`, `CANCELLED`.
3. **Extended `VTODO` `PARTSTAT` Parameter (Sec 9.1):** Adds **`FAILED`** to `partstat-todo`.
4. **Component Grammar Updates (Sec 8):**
   - Adds `*statusc` (`VSTATUS`) to `VEVENT`, `VTODO`, `VJOURNAL`, `VFREEBUSY`, and `PARTICIPANT`.
   - Adds `ESTIMATED-DURATION` and `TASK-MODE` to `VTODO`.
   - Adds optional singleton `PERCENT-COMPLETE` and `REASON` properties to `PARTICIPANT` (RFC 9073).

## 3. New Component and Properties

### 3.1 `VSTATUS` Component (Sec 12.1)

Provides multiple date-stamped status records (with comments and codified reasons) on any calendar component (`VTODO`, `VEVENT`, `VJOURNAL`, `VFREEBUSY`, `PARTICIPANT`).

- **Required (exactly once):** `STATUS`.
- **Optional (at most once):** `DESCRIPTION`, `DTSTAMP` (SHOULD be set to preserve ordering), `REASON`, `SUBSTATE`, `SUMMARY`.
- **Optional (zero or more):** `COMMENT`, `STYLED-DESCRIPTION`, `iana-prop`.
- **Backward Compatibility & Authority:** Whenever `VSTATUS` is added, the parent component's `STATUS` property MUST also be updated. Only the Task Organizer (or server acting as Organizer's proxy) may modify or add overall `VSTATUS` and `STATUS`.

### 3.2 New Properties (Sec 10)

| Property             | Value Type            | Components               | Purpose & Allowed Values                                                                                            |
| -------------------- | --------------------- | ------------------------ | ------------------------------------------------------------------------------------------------------------------- |
| `ESTIMATED-DURATION` | `DURATION` (positive) | `VTODO`                  | Expected effort duration separate from the `DTSTART`..`DUE`/`DURATION` execution window; SHOULD be passed via iTIP. |
| `REASON`             | `URI`                 | `VSTATUS`, `PARTICIPANT` | Codified namespace URI explaining why task or attendee status changed (e.g., `https://example.com/reason/traffic`). |
| `SUBSTATE`           | `TEXT`                | `VSTATUS`                | Fine-grained status qualifier: `OK` (default), `ERROR`, `SUSPENDED`, or `iana-token`.                               |
| `TASK-MODE`          | `TEXT`                | `VTODO` (0..1)           | Server-side status automation mode on Organizer's copy (default if absent: `CLIENT`).                               |

### 3.3 `TASK-MODE` Automation Semantics (Sec 10.4)

- **`CLIENT`** (default): Server honors status set by the client.
- **`AUTOMATIC-COMPLETION`:** Server SHOULD set `VTODO` `STATUS:COMPLETED` (and add `VSTATUS`) once all Attendees have `PARTSTAT=COMPLETED`; failures remain client-handled.
- **`AUTOMATIC-FAILURE`:** Server SHOULD set `STATUS:FAILED` if any Attendee reports `PARTSTAT=FAILED` OR current time passes the effective due date (`DUE` or `DTSTART + DURATION`) before completion; completion remains client-handled.
- **`AUTOMATIC`:** Combines `AUTOMATIC-COMPLETION` and `AUTOMATIC-FAILURE`.
- **`SERVER`:** Server sets status using implementation-defined business rules as Attendee replies arrive or deadlines pass.

## 4. CalDAV Discovery and Error Handling (Sec 13)

- **Protected WebDAV Property:** `CALDAV:supported-task-mode-set` (namespace `urn:ietf:params:xml:ns:caldav`) on calendar home or calendar collections lists `<C:supported-task-mode>` elements (case-insensitive, uppercase preferred; SHOULD NOT be returned in `PROPFIND allprop`).
- **Unsupported Mode Rejection:** If a client stores a `VTODO` with an unsupported `TASK-MODE`, a supporting CalDAV server MUST return **HTTP `403 Forbidden`** with a `DAV:error` containing `<CALDAV:supported-task-mode/>`.

## 5. IANA Considerations and Security

- **Registrations:** Added `VSTATUS` to iCalendar `Components`; `ESTIMATED-DURATION`, `REASON`, `SUBSTATE`, `STATUS` (updated), `TASK-MODE` to `Properties`; `FAILED` to `Participation Statuses`. Created three new iCalendar registries (policy: Standards Action with Expert Review): **`STATUS Values`** (10 initial entries), **`SUBSTATE Values`** (`OK`, `ERROR`, `SUSPENDED`), and **`TASK-MODE Values`** (`AUTOMATIC-COMPLETION`, `AUTOMATIC-FAILURE`, `AUTOMATIC`, `CLIENT`, `SERVER`).
- **Security:** Inherits RFC 5545, RFC 5546, RFC 4791, and RFC 9253 security considerations.

## 6. Conformance Checklist

- [ ] Parse/serialize `VSTATUS`, `ESTIMATED-DURATION`, `REASON`, `SUBSTATE`, `TASK-MODE`, `VTODO` `STATUS` (`PENDING`/`FAILED`), and `PARTSTAT=FAILED`.
- [ ] Allow `DURATION` in `VTODO` without `DTSTART` while keeping `DUE` and `DURATION` mutually exclusive.
- [ ] Keep parent `STATUS` synchronized with overall `VSTATUS` updates and enforce Organizer/proxy authority.
- [ ] Implement `CALDAV:supported-task-mode-set` advertisement and HTTP `403` (`DAV:error` / `CALDAV:supported-task-mode`) on unsupported `TASK-MODE` values.
