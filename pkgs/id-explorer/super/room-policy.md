# Super room and arcade policy

## Launch cast · S16.1–3

The official hotel opens at Reception and has no NPCs. A desk, cabinet, door or gate operates as a fixture. None takes a player slot or speaks as another visitor. The role definitions in `themes/roles.mjs` describe capabilities for users. A receptionist can manage mail, a referee can control pitch gates, and a curator can manage the arcade. Display names and costumes grant no permissions. The room rejects reserved actor IDs. No feature depends on spawning a character.

A future character would need an explicit actor type, its own visible label, disclosure in chat and replay, and a limited set of allowed actions. It must never inherit user credentials or private mail. The launch configuration keeps the active NPC list empty.

## Named room access · S15.7

The official hotel remains open without payment, a badge or a title. A verified owner can configure admission to a side room. A visitor must first qualify through public access, an allow list, an invitation or mutual friendship. A block overrides those routes. An owner can additionally require a password, a minimum coin balance, earned achievements and titles. All configured requirements apply together. A visitor cannot substitute a displayed badge, local save or client balance for the official record.

The coin requirement checks the current balance without spending it. It accepts no transferable proof or payment. The official world supplies the balance and credentials. Missing evidence denies entry. Policy changes recheck connected visitors. Owners retain management access to their own inactive rooms, and transfer invalidates the old room. These checks run on admission and policy changes. They do not continuously poll balances.

## Arcade clearance · S10.8–9 and S10.15

The shutter and notice provide a visible request to leave. Visitors may finish play, and the exit remains usable from inside. The request never teleports or evicts anyone. The server rejects closure while the room or doorway is occupied, including when another visitor enters during a close attempt. Dimming and reload follow the confirmed closure. A quieter future prompt could show the upcoming lineup in the hall, with a route back after the change. No countdown can override occupancy.

A successful open-to-closed transition samples up to 512 recent poses within the latest 2,048 events. Each visitor contributes one vote per game for up to four distinct games. The authority publishes up to 48 candidate IDs. Clients keep the core cabinets, use up to three eligible featured picks when a rotation exists, then use the ranked IDs and local catalog to fill 24 positions. Unknown or hidden games cannot supply a launch URL. The warehouse keeps its permanent addresses.

The regression suites are `places-server.test.mjs`, `curation.test.mjs` and `atmosphere.test.mjs`. They exercise the authority and client logic in isolation. Production rollout and physical accessibility checks are tracked separately.

## Role & capability matrix (`themes/roles.mjs`)

- **Roles & defaults**: `ROLES` freezes 6 values (`receptionist`, `bartender`, `shopkeeper`, `referee`, `curator`, `guest`) with `DEFAULT_ROLE = "guest"`, `NPC_COUNT_AT_LAUNCH = 0`, and `getActiveNpcActors()` returning a frozen empty array `[]`.
- **Capabilities (`CAPABILITY_KEYS`, 15 keys; `ROLE_CAPABILITIES` frozen boolean matrix)**:
  - `receptionist`: `canModerate`, `canServeDrinks`, `canManageMail`, `canTriageFeedback`.
  - `bartender`: `canServeDrinks`, `canOperateJukebox`, `canControlRave`.
  - `shopkeeper`: `canConfigureShop`, `canManageShopInventory`, `canPerformOfficialCraft`.
  - `referee`: `canRefSoccer`, `canControlPitchGates`.
  - `curator`: `canCurateArcade`, `canEditEventLayout`, `canModerate`, `canOperateJukebox`, `canControlRave`, `canManageRoles`, `canScheduleThemes`.
  - `guest`: none (`[]`).
- **Role lookup helpers**: `isValidRole(role)` checks membership in `ROLES`; `getCapabilitiesForRole(role)` returns the frozen `ROLE_CAPABILITIES[role]` map for valid roles and falls back to `ROLE_CAPABILITIES.guest`; `hasCapability(subjectOrRole, capability)` denies NPC/bot/AI and reserved service subjects before checking `ROLE_CAPABILITIES`; `assertCapability(subjectOrRole, capability, actionLabel)` throws an `Error` with `code: "FORBIDDEN_ROLE_CAPABILITY"`, `status: 403`, and `capability`.
- **Actor ID & registry guards**: `isReservedServiceId(id)` matches `/^s-/i`; `isNpcId(userId)` matches `/^(?:npc|bot)(?:$|[-_:\d])/i` and `/^ai(?:$|[-_:\d])/i`; `isNpcTarget(userId, context)` flags `context.isNpc`/`context.npc`, `context.kind` in `{"npc","bot","ai"}`, or NPC/bot/AI IDs on `userId`, `targetId`, `id`, or `actorId`. Internally, `isSafeUserId` (not exported) requires `1..96` chars, well-formed UTF-16, no prototype keys (`__proto__`, `constructor`, `prototype`, etc.), and no control/BiDi/surrogate/whitespace chars. `createRoleRegistry()` returns `{ npcCount, getRole, getCapabilities, hasCapability, assertCapability, assignRole, revokeRole, getNpcActors, listAssignments }` (plus non-enumerable `systemToken`), with standalone `assignRole(registry, targetUserId, nextRole, context)` and `revokeRole(registry, targetUserId, context)` delegates returning reason codes `npc_disabled`, `invalid_user`, `invalid_role`, `unauthorized`, `assigned`, `revoked`, or `invalid_registry` (with voluntary self-step-down enabled unless `allowSelfRevoke === false`).
