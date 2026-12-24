# Research Supplement: RFC 9073 -- Event Publishing Extensions to iCalendar (C538-C540)

- **Batch**: `21513-b406` (`code-producer-seat`)
- **Track**: Track C (`C538-C540`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Base SHA**: `8e9c9fcb75d1720e78df70117cc0a27db7df041d`
- **Primary Source**:
  - IETF RFC 9073 (Proposed Standard, August 2021, M. Douglass): https://www.rfc-editor.org/info/rfc9073/

## 1. Specification Summary

**RFC 9073** (_Event Publishing Extensions to iCalendar_, Standards Track, August 2021) extends **iCalendar (RFC 5545)** to represent richer event-publishing metadata directly inside calendar objects. It builds on properties such as `NAME` (RFC 7986) and adds structured components and properties for locations, participants, resources, and machine-readable payloads.

## 2. Key Components and Properties

1. **`STRUCTURED-DATA` Property**: Allows structured data directly pertinent to an event or task to be embedded with the calendar object rather than squeezed into unstructured `DESCRIPTION` prose.
2. **`VLOCATION` Component and `LOCATION-TYPE` Property**: Models structured location entities inside calendar components. `LOCATION-TYPE` (value type `TEXT`, supporting comma-separated values taken from Section 3 of RFC 4589) lets event producers differentiate multiple locations associated with one event (for example, venue vs. parking, or combined hotel and restaurant roles).
3. **`PARTICIPANT` Component and `CALENDAR-ADDRESS` Property**: Attaches structured participant metadata to events and tasks (`VEVENT`, `VTODO`). When `CALENDAR-ADDRESS` is present with a `cal-address` matching an `ATTENDEE` property, the participant is treated as schedulable while `PARTICIPANT` carries extended role and descriptive metadata.
4. **Extensibility and Interoperability**: RFC 9073 serves as a foundational component model reused by later iCalendar extensions (such as RFC 10051 Task Extensions to iCalendar), and restricts token characters to XML Name character-set constraints for cross-protocol portability.

## 3. Relevance to `developing-today/code`

- **Structured Scheduling and Event Metadata**: Calendar sync, event ingestion, or collaborative scheduling modules can preserve multi-location venues (`VLOCATION` + `LOCATION-TYPE`) and rich actor metadata (`PARTICIPANT` + `CALENDAR-ADDRESS`) without losing round-trip fidelity with RFC 5545 `ATTENDEE` fields.
