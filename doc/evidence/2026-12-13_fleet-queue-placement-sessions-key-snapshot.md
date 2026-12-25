# Placement session D1/Turso key snapshot

- Checked: 2026-12-13T12:01:33Z
- Source: `placement_sessions_parity.py` at pushed code commit `1e80975c65a6`
- Command: `python3 -I scripts/fleet/placement_sessions_parity.py`
- Read path: existing D1 and Turso secret-backed clients; SELECT only
- Output: [aggregate JSON receipt](2026-12-13_fleet-queue-placement-sessions-key-snapshot.json)

D1 contained 8,875 placement session rows and Turso contained 1,404. The exact key sets had 1,404 common handles, 7,471 D1-only handles, and no Turso-only handles. Common rows matched on creation time, surface, and run ID; one row differed in state. The D1-only rows had valid creation dates from November 23 through December 13. Their daily totals are in the JSON receipt.

This snapshot advances row-level evidence for one live-state table. The D1-only population remains unexplained; the receipt does not establish why it differs or authorize copying or deleting records. No database writes occurred.

The focused test checks key-set arithmetic, common-field mismatch counts, input validation, read-only query selection, aggregate privacy, and receipt consistency.
