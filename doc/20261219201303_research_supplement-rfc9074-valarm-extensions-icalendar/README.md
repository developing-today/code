# Research Supplement: RFC 9074 VALARM Extensions for iCalendar

- **Track / Cells**: Track C (`C544-C546`)
- **Batch**: `21513-b410` (`code-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [RFC 9074: "VALARM" Extensions for iCalendar (Proposed Standard, August 2021; updates RFC 5545)](https://www.rfc-editor.org/info/rfc9074/)

## Overview

RFC 9074 extends the iCalendar (`RFC 5545`) `VALARM` subcomponent (used within `VEVENT` and `VTODO` components) to standardize alarm acknowledgment, snoozing, and proximity-based triggers across CalDAV (`RFC 4791`) clients and servers. Previously, clients relied on non-interoperable `X-` vendor properties to synchronize dismissed or snoozed reminders.

## Key Registered Properties and Values

- **`ACKNOWLEDGED` (Section 6.1)**: Records the UTC timestamp at which a calendar user last acknowledged (dismissed) a `VALARM`, allowing synced clients to suppress duplicate notifications across devices.
- **`PROXIMITY` (Section 8.1)**: Marks an alarm as having a location-based trigger paired with `STRUCTURED-LOCATION` values. The IANA Proximity Values Registry defines four standard values:
  - `ARRIVE`
  - `DEPART`
  - `CONNECT`
  - `DISCONNECT`
- **Snoozing via `RELATED-TO`**: Supports interoperable alarm snoozing by relating a temporary snooze `VALARM` (with an absolute UTC trigger) back to the original alarm component and removing the snooze alarm once completed.

## Specification and Design Takeaways

1. **Multi-Device Sync Interoperability**: Standardizing `ACKNOWLEDGED` and `RELATED-TO` snooze semantics eliminates custom `X-` property fragmentation in multi-client calendaring ecosystems.
2. **Modular Independent Adoption**: Extensions are structured so clients and servers can adopt acknowledgment, snoozing, and proximity triggers incrementally without breaking base `RFC 5545` parsers.
