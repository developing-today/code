# Super · Hotel roles

18 December 2026 · [S16 decision](../../../doc/super/status.md#s16--characters) · [#27688](https://github.com/developing-today/code/issues/27688)

**Keep every service usable without a character.** This release has player-controlled visitors only (`NPC_COUNT_AT_LAUNCH = 0` and `getActiveNpcActors()` returns `[]`). A future host can demonstrate an interaction or offer an invitation. The visitor still chooses the action at the fixture. No autonomous actor, client-writable role packet or background job ships in this release; however, server-only volunteer role scaffolding is now implemented in [`themes/roles.mjs`](themes/roles.mjs) (`ROLES` with 6 roles: `receptionist`, `bartender`, `shopkeeper`, `referee`, `curator`, `guest`, `DEFAULT_ROLE = "guest"`; 15 `CAPABILITY_KEYS` in `ROLE_CAPABILITIES`; `isReservedServiceId` for `s-`, `isNpcId` for `npc`/`bot`/`ai` prefixes, `isNpcTarget`, `isValidRole`, `getCapabilitiesForRole`, `hasCapability`, `assertCapability` throwing `FORBIDDEN_ROLE_CAPABILITY` / HTTP `403`; and `createRoleRegistry`, `assignRole`, `revokeRole`) and persisted in `SuperWorld`'s SQLite `role_assignments(actor, role, granted_by, expires, rev)` table via server-only `getRole` / `setRoleAssignment` helpers in [`world.mjs`](world.mjs), which reject invalid, NPC and `s-` IDs and never copy client-supplied `role`, `badge` or `syncState` fields into presence.

## Identity, presence and authority

[SuperWorld](world.mjs) resolves an account at upgrade through `superRequest` (`u-`) or derives a guest ID from the browser key at hello (`g-`). A guest can replace that key. The socket attachment binds the actor to an accepted position. The visitor chooses a name, look and emote. None grants a job. The separate check for the Rally trophy illustrates why a costume cannot serve as a credential.

For a future release, use the following contract for every character.

| Field     | Decision                                                                                                                                                                                                                                                                                                                                                  |
| --------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Principal | Key by world, actor kind and stable ID. Reserve `s-` for services provisioned by the world alone. Reject service identity or grants from incoming profiles, game manifests and fixture edits. Human volunteers keep their visitor IDs.                                                                                                                    |
| Presence  | Project the same position, facing, appearance and emote fields. Add a server-issued role label and an accessible “Automated host” indicator independent of the skin. Anchor services beside fixtures outside walkways. They occupy no seat, collision footprint, socket, player count or turn. Volunteers count as occupants even when blocked or hidden. |
| Grant     | Bind actor, world, fixture ID, allowed verb, expiry and policy revision. Require a current assignment for every host verb. Deny unknown roles and stale grants after restart, sign-out or revocation. No inherited staff, moderation, payment or access rights.                                                                                           |
| Delivery  | Negotiate optional host presence separately from the visitor list. Send bounded changes on demand. Older clients ignore hosts. Drop stale offers on disconnect. Keep player chat, mail, safety reports, accounts and inventories out of host inputs. Use reviewed text with a dismiss control.                                                            |

A visitor action still uses the visitor's socket and ordinary validation. For future host actions, check the grant inside the world before dispatch. Log accepted public changes with actor, action, target and revision in a distinct event kind. Never emit synthetic player poses. [Curation](curation.mjs) counts recent pose authors, so synthetic players could bias the lineup.

## Three interactions

**Bartender.** At reception or the south bar, offer the existing [drink menu](atmosphere.mjs) on request. Only the drinker chooses a drink or seltzer. A host cannot alter another player's controls, inspect postcards or start a conversation on the player's behalf.

**Patch keeper.** At the [south shop](floor.mjs), demonstrate a recipe through [wardrobe](wardrobe.mjs). Stamps, dyes and stitches are local cosmetics. Proposed official duties under [#27687](https://github.com/developing-today/code/issues/27687) are to publish approved festival patterns and let signed-in visitors verify their own issue or exchange receipts. The world validates entitlement and issues receipts privately. A keeper can explain the result and cannot mint items. [Trading](https://github.com/developing-today/code/issues/27668) still requires server inventories, both parties' confirmation of the exact terms, proximity, expiry and an atomic exchange with a unique receipt. A retry returns that receipt. A stale offer changes neither inventory.

**Arcade host.** A proposed “Listening party” at the atrium keyboard gives visitors a reason to step outside for [rotation](https://github.com/developing-today/code/issues/27682). Offer an optional preview of the next lineup and a short local music remix without overwriting the shared tune. A single quiet invitation per proposed revision can be dismissed. No timer, lost reward, repeated prompt, movement command or interrupted cabinet session. The host stays outside. Anyone may stay indefinitely.

Today a nearby visitor closes the shutter. The server flushes queued poses, checks revision, transit, occupants and both blade paths, then calls `rotateArcade` inside the edit transaction. A closure can succeed without a new lineup. A disconnected visitor's blocked anchor can fall back to reception at hello. For a future hosted rotation, require a changed lineup and commit the swap and reopening together while vacant. Defer on occupancy, conflict or unsafe reconnect. Never use closing the room to relocate a visitor. Keep manual operation available without a host.

## Dependency audit

Reviewed all 280 rows of [S1–S15](../../../doc/super/status.md). No row requires an autonomous character. The table identifies the paths that must work with zero hosts. Existing gaps retain their separate acceptance criteria.

| Scope    | Evidence and boundary                                                                                                                   |
| -------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| S1.1–21  | [Authoring](new-cabinet.md), builds and releases require no host role or service asset.                                                 |
| S2.1–15  | [History](history.mjs) and [segments](segments.mjs) operate independently of service assignments. Derived indexes confer no privileges. |
| S3.1–24  | [Capacity](room-capacity.md) remains a human workload. A host must add no idle ticks or consume the 96-socket budget.                   |
| S4.1–18  | [World admission](world.mjs) uses the official binding. No new cloud dependency or public grant endpoint.                               |
| S5.1–20  | [Presence](sync.mjs), [safety](safety.mjs) and [mail](postcards.mjs) work directly between visitors.                                    |
| S6.1–10  | [Geometry](floor.mjs) and [event layouts](events.test.mjs) retain fixed footprints.                                                     |
| S7.1–27  | [Interact](main.mjs) dispatches by fixture. Official shop services and trade can ship before a keeper.                                  |
| S8.1–14  | [Movement](movement.test.mjs), camera and input stay under player control.                                                              |
| S9.1–14  | [Weather, birds and music](atmosphere.test.mjs) use local clocks and shared selections. Scenery needs no identity.                      |
| S10.1–17 | [Vacancy and lineup](curation.test.mjs) depend on real occupants and a shutter revision. A fixture can offer the listening party alone. |
| S11.1–20 | [Tables](table-authority.mjs) and [backroom](backroom.mjs) require no attendant or hints.                                               |
| S12.1–40 | [Registration](registration.test.mjs) and [transport](tube.test.mjs) use visitor permissions. Hosts reveal no hidden route.             |
| S13.1–14 | [Run logs](sdk.mjs) and [scores](scores.test.mjs) stay independent. No automated turns, votes or rankings.                              |
| S14.1–10 | [Recovery](world.test.mjs) works without a host. No queued offline grant, offer or exchange.                                            |
| S15.1–16 | [Themes](wardrobe.test.mjs) change presentation. Future instance access and entitlements require their own policy.                      |

## Checks before enabling any role

- **Identity oracle** — forge the label and ID, reuse an expired grant, switch worlds and restart. No protected action succeeds or leaks private content.
- **Parity oracle** — exercise the desk, shop, bar and shutter with zero hosts and an older client beside a newer one. Compare paths, fixture revisions, storage writes, visitor counts and inputs.
- **Rotation oracle** — race a queued entry, hidden visitor, occupied blade and reconnect against the swap. Verify deferral or one committed lineup, open exits and unchanged player positions.
- **Exchange oracle** — revoke consent, race duplicate offers and interrupt a commit. Both inventories and the single receipt agree after restart, or all remain unchanged.

These are proposed tests. The audit used source inspection and existing test definitions. It establishes no runtime results for future roles.
