# Super · freight registration

S12.17–21 and S12.28–39 under #27660. A station is a right to return to the walk-in whose map the visitor opened. A bookmark is a local shortcut to a visited iris. Copying a bookmark never grants a return right.

## Protocol

The browser advertises registry version 1 in its existing authenticated hello. Only its private welcome and direct freight responses include discovered stations and whether the visitor has already seen the distance warning. The server never writes that list to shared fixtures, actor presence or the room broadcast. It records individual registered coordinates and warning decisions in the existing bounded event journal. The browser verifies the account expected for the tab and the actor attached to each response. A changed guest key cannot inherit another tagged profile. An older Worker which omits this capability keeps its pre-upgrade local behavior.

Opening the map first flushes movement. The authority validates the player's current location within 154 pixels of the intake or map, the 4×4 entry rule, transit state, and signed grid bounds. The first receipt says INITIALIZED, the first receipt at each other walk-in says REGISTERED and subsequent receipts say WELCOME. The immediate display uses the private snapshot. Confirmations never replace a selected person's or cabinet's details. A valid first destination beyond 100 on either axis sends a separate registration at prompt time, so dismissal still consumes the warning. Stored warnings are restored on other devices with the same authenticated identity. A completely offline display never grants server rights.

A return requires feet within 34 pixels of an iris and a matching receipt. An unrestricted outward shortcut still requires a previous discovery. Clients must clear an unverified path through the normal recovery flow. New map decisions never accept client arrays of stations.

## Upgrade behavior

An old connected client can still use a tube. Since it lacks a map-open packet, its validated outward departure confirms only the station it physically used. On reconnection in the warehouse, absent registry rows can be reconstructed from that actor's recent server-observed outward trips. The scan considers up to 256 trip records within the most recent 2,048 room events. A stranded older checkpoint beyond the origin block with no proof gets only an emergency return to 0,0. It cannot use that return to register another stop. A new opening replaces the rescue route with normal discovery.

Local markers and visit history stay on the original browser. Unproved legacy stations must be reopened to become server-confirmed. Old standalone warnings without an observed trip remain on that device until a later long request. Device loss before delivery, storage eviction and unavailable server history can therefore cause another warning.

## Capacity and verification

Each actor has at most 128 confirmed walk-ins. Opening promotes a stop. On overflow the oldest non-origin stop drops out while a discovered origin stays. The two account classes each hold up to 65,536 profiles and independently evict the least recently changed record on insertion. These are engineering bounds, not measured throughput. The separate local bookmark and visit cache retains its existing site-storage limits. Measure fresh insert counts, indexed reads, private welcome bytes and registration p95 before increasing these by 10×. For longer retention, use actor-partitioned receipts and paged station lists with a non-evicting warning flag. A single-row snapshot can remain the hot cache.

Six tests in registration.test.mjs exercise real Worker message handling over SQLite, cold restart, account isolation, forged destinations, older connections, sparse recovery, per-actor eviction and a fresh browser model. Verify on Fleet and with two independent browser profiles using the same signed-in account before claiming deployed behavior.
