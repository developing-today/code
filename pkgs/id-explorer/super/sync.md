# Super · Shared world acceptance ledger

One official room lives behind the same-origin /api/super/world endpoint. The Worker authenticates the player, the room owns ordering, and a browser caches the last view. The durable log and current projection must agree after a process restart. The drawing loop must never depend on a round trip.

| Area        | Test oracle                                                                                                                                                                                                                       | Status  |
| ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------- |
| Admission   | Reject cross-origin connections, forged identity, excess connections and oversized messages. Public guests get an opaque server-issued identity.                                                                                  | Planned |
| Presence    | Two clients see each other's arrival, names, motion, activities, gestures, chat and departure. Chat travels as bounded plain text.                                                                                                | Planned |
| Storage     | One ordered event per accepted change. Project fixture revisions and player anchors in durable storage, compare after a restart.                                                                                                  | Planned |
| Concurrency | Stale fixture edits receive a conflict with current state. Closing an occupied room fails, including a player at the entrance.                                                                                                    | Planned |
| Disconnect  | Freeze other people and keep local play. Reconnect against last accepted position and check every sampled segment and elapsed budget. Reject invalid recovery without overwriting the local position until explicit confirmation. | Planned |
| Transit     | Permit line-speed travel only between valid stations on a started trip. Disconnect cannot complete an unobserved ride.                                                                                                            | Planned |
| Limits      | Bound payload, message rate, backlog, retention and fanout. Record scaling options and unresolved risks.                                                                                                                          | Planned |

Verification requires named-oracle tests, Worker deployment, two browsers, forced offline/online play and load measurements. Keep implementation evidence separate from production observations.
