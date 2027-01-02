# Super • acceptance ledger

Epic #27657 · Baseline 04ea14c60d44 · 18 December 2026

[Current status of all 289 requirements](status.md) · [Verification log, screenshots and measured limits](verification.md) · [Detailed design and checks](granular-breakdown.md) · [2026-12-19 Improvement Program](2026-12-19_improvement-program.md) · [Cloudflare primitives evaluation (`S4.18`)](../2026-12-19T01-35-00Z_eval_cf_primitives/2026-12-19T01-35-00Z_eval_cf_primitives.md)

The five supplied drawings control the route, orientation and proportions. Implement an original social hotel with one shared official space. Treat optional ideas as explicit design targets. Keep secrets out of onboarding. Record evidence per check. A branch, a passing test and a live release are different milestones.

- [ ] #27658 — Hotel geometry, controls and accessible phone play. Test five supplied plan views, reception spawn, unobtrusive thresholds, occlusion, clamp, reachability and jump/run/fall physics. Check keyboard, small phone portrait and landscape, reduced motion and assistive input.
- [ ] #27659 — World persistence, social identity and presence. One official room. Validate two distinct identities, movement and chat bubbles, gestures and stickers, earned achievements, conflict handling, moderation, retention and restore after eviction. Verify empty-room-only changes.
- [ ] #27660 — Warehouse addresses, discovery and pneumatic travel. Validate sparse grid, one-time notices, invalid/negative and remote addresses, search, occupied map, saved walk-ins and irises, per-person discovery, cancellation and full camera choreography including return. Profile large coordinates.
- [x] #27661 — Backroom shared objects and interaction fidelity. **CLOSED (`COMPLETED`, `2026-12-23T08:53:48Z`):** merged `#29336`, `#29347`, and `#29356`; local `workerd` + Chromium Fleet runs (`51287461574`, `51288528253`, `51289701880`) verified two concurrent guests, 100 seeded pool shots/edits, collisions, rack, no scoring, board flip/transitions, fridge, desk, CRT/chair release, and touch route. Live rollout and physical-device checks remain tracked separately under `#27685` and `#27658`.
- [ ] #27662 — Atmosphere, room changes and field play. Test light paths and weather, birds, three skylights, positional music, dance nights, optional drinks, seating, gates, balls, nets and airborne escapes on all pitches.
- [ ] #27663 — Cabinet quality, launch, live watch and multiplayer. Curate playable machines, verify each launch, catalog completeness, shared play, live observation, safe embedding, preferences and empty-room rotation. Include warehouse duplicates and variants.
- [ ] #27664 — Graph-backed run history, rankings and app SDK. Trace settings, pause, next tick vs playing, resume, restart, input and full snapshots. Test seek/replay, trust labels, user consent, score verification and leaderboard coverage across games. Exclude pool.
- [ ] #27665 — Offline continuity and reconnect reconciliation. Inspect cache and deletion, grey and hide disconnected people, maintenance tubes, offline games and asterisk, rejected paths, server tick validation and explicit position recovery.
- [ ] #27667 — Graph capacity, large objects and query latency. Measure object and byte throughput and p50/p95/p99. Test 1M, 10M and 100M per shard, then target 10× observed ceiling. Compare sub-10 and sub-1ms local reads with distant network paths. Validate streaming, indexing, replication, quotas, fault recovery, and cost before load.
- [ ] #27668 — Skins, events, social services and instance access. Cover festival assets, music, item names, shop and crafting, reception feedback and mail, configurable booths, scheduled layouts, roles without NPCs, and isolated named instances with password/group, friend, allow and block policies.

> **Child-epic check (`2026-12-24`):** All 10 items above (`#27658`–`#27665`, `#27667`–`#27668`) are confirmed native `sub_issues` of `#27657`; only `#27661` is `CLOSED`, while the other 9 remain `OPEN`. Issue `#27666` (_"Daily codebase innovation & maintenance"_, `CLOSED` `NOT_PLANNED` `2026-12-18`) is unrelated and is intentionally excluded from this list.

## 289-item scorecard reconciliation (`2026-12-24`)

Two historical/current summaries of the same 289 requirements (`S1.1`–`S17.*` in [`granular-breakdown.md`](granular-breakdown.md)) use different dates and taxonomies:

| Source                                                                                                                                        | Date / Baseline                                              | Counts (sum = 289)                              | Taxonomy & scope                                                                                                                                                                                                                                                                                                     |
| --------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------ | ----------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [`doc/2026-12-20T08-06-33Z_census_lean-system-inventory/census.md`](../2026-12-20T08-06-33Z_census_lean-system-inventory/census.md) (line 32) | 2026-12-20 (PR `#27676` / `#27705` / `#27680` snapshot)      | `118` implemented · `136` partial · `35` absent | Historical lean-system census counting code presence and early categories across the 289-item list; **superseded for acceptance tracking**.                                                                                                                                                                          |
| [`doc/super/status.md`](status.md) (verified programmatically at `f0e7197f4`)                                                                 | 2026-12-24 (escaped-pipe table parse of all 289 `S*.*` rows) | **`104` Yes · `184` Partial · `1` Open**        | Authoritative acceptance review: **`Yes`** = scoped requirement verified on this browser/Worker build; **`Partial`** = narrower capability, model test, or missing end-to-end evidence; **`Open`** = insufficient evidence (`S1.20` — completion criterion requiring every granular item to be `Yes` with evidence). |

`S1.20` remains **`Open`** until all 184 `Partial` items are verified `Yes` with evidence (the checkboxes below in _Walkthrough and release checks_ likewise remain unchecked wherever live rollout or physical-device proof is still owed).

## Routing new issues

#27657 has 100 direct children. Use `node doc/super/issue-tree.mjs audit` with an authenticated GitHub CLI to read native descendants, per-parent counts and open items. This inventory excludes issues linked only in text. Refresh before changing a link.

Use `node doc/super/issue-tree.mjs route graph 28171` to inspect the path for #28171. For new work, replace the area and issue number. The available areas are controls, presence, warehouse, backroom, atmosphere, cabinets, replay, offline, graph, rooms, delivery and profiles. Choose the closest matching area. Add `--apply` to attach a reviewed, unparented issue. The command checks the native path after writing, including after an ambiguous response. It never replaces a parent or changes dependency edges. An existing assignment to the selected area is a successful no-op. A full area or a conflicting assignment requires review.

## Walkthrough and release checks

An unchecked line is pending evidence, including where code already exists. Record the platform, exact revision, run or reproduction and any observed bound. For every limit, compare single-node optimization with partitioning, then attempt a tenfold improvement. Keep the issue open if a target has only a design.

### #27658 · Arrival and movement

- [ ] A new identity starts in the middle left at a desk. North stays up. Shortcuts work without a tutorial. Help, mail, feedback and bar services have clear scope.
- [ ] Compare the five drawings at reception, the plant hall, through the thin wall, beside the pool table and at the warehouse entrance. Never expose the secret route with a waypoint.
- [ ] Keyboard and simultaneous touch allow diagonal movement, run, action, jump and chat. Releasing or losing focus cancels held controls. Check two phone orientations and desktop at 200% zoom.
- [ ] Walls clamp a smooth camera. Doors remain traversable. Players cannot jump onto tables. Chairs allow risky landings and stagger responds to drinks.
- [ ] Verify seat clearance, focus return, readable labels, mute, reduced motion, collision bounds and performance on low-end hardware. Target 60 Hz drawing and 30 Hz fallback.

### #27659 · Shared public room

- [ ] Two independent visitors see names, ID-derived avatars, motion, chat bubbles, stickers, dances and verifiable achievements. Validate privacy notice, blocking and abuse controls.
- [ ] A third viewer sees persistent shared objects after every client disconnects. Simultaneous writes must converge without silent overwrites. Check reconnect and eviction.
- [ ] Record presence, pose and actions with bounded retention. Exclude authentication material, unsent drafts and unrelated page inputs. Explain what other visitors can retrieve.
- [ ] Never force evacuation. Close arcade only when empty, keep the den annex locked. Check boundary races at the authority.

### #27660 · Discoverable transport

- [ ] Turn left after entering the backroom, walk straight north to station 0,0. Map pillar offset permits two bodies. Inspect shelves, crates, duplicate cabinets, variants and ten-second walking distances.
- [ ] Unregistered tube normally inert. Repeated first interaction reveals map. Check INITIALIZED once, REGISTERED per new station, then WELCOME. Selection replaces the status.
- [ ] Search names, inspect colored busy machines and mini people, copy and bookmark locations. Index one representative per title. Verify bookmarked shortcuts require prior visit.
- [ ] Two-digit windows accept signed integers. Missing/negative coordinates share an error. First distance over 100 warns once even on dismiss. Verify both axes, dotted iris numbers and distant travel.
- [ ] Go walks to the tube. Sustained counter-steer or jiggle cancels. Confirm squeeze, door, lift, two turns, horizontal flight, head-first descent, underground tracking, iris delay and head-first emergence.
- [ ] Every outbound station reaches all valid irises. Return only to discovered stations. Ensure no collision at landing, no offline teleport and no huge-grid allocation.

### #27661 · Backroom

- [ ] Plain door, counter behind pool, two folding chairs, small chess table, empty corner, L counter with sink, powered empty fridge and a folding desk in the far corner.
- [ ] Pool has no points. Test cushion, pocket, manual placement, rack magnet, interrupted animation, spectator and competing shot. Ball positions survive reload.
- [ ] Two seated players share a legal chess game. Flip preserves the board. Verify recovery, castling, promotion, check and mate.
- [ ] Check fridge state, unplugged beige CRT over tower, mouse and pad, mechanical keyboard, trash, outlet and cable. Key depresses without booting.

### #27662 · Atmosphere

- [ ] South booths, couches, fireplaces, islands and windows. Plant corridor instrument, south jukebox, obstacle attenuation, weather and room mix with explicit audio controls.
- [ ] Three moving skylights, clouds, thunder, lightning, window birds, hawk, rare ambiguous shadows, day den and dance night. No motion or flashes when reduced effects selected.
- [ ] Two fields and four nets in the hall, mini court in arcade. Check three gates, retractable rails, jumping clearance and falls. Balls rebound at ground level and escape when high.
- [ ] Check drink sway, local effect, remote tell and recovery. Reconfigure furniture and den gate without trapping players.

### #27663 and #27664 · Apps

- [ ] Count two six-cabinet groups and three groups of four. Test paths beside and behind machines. Rotate from featured and usage data only while vacant.
- [ ] Open every curated title, check focus and return, compare warehouse coverage to Launchpad. Verify watch and join with a second account and differential settings at duplicate cabinets.
- [ ] Check SDK registration, leaderboard coverage, abuse-resistant scores, per-run seed, build, settings, snapshot, pause, resume, restart, manual tick, continuous play, input ordering, seeks and end. Compare replay state digests.
- [ ] Confirm client and server history, transcript integrity and a visible distinction between audited, self-reported and offline runs. No leaderboard on the shared pool table.

### #27665 and #27667 · Recovery and scale

- [ ] Disconnect during walking, travel and play. Freeze and grey or hide peers, cache allowed apps, mark offline plays, disable travel and retain local log controls.
- [ ] Validate every offline step and elapsed tick against the server anchor. Restore automatically on success. Offer explicit return and explain possible rollback on failure.
- [ ] Exercise tiny objects, large chunked media, indexed graph joins, cursor consistency, hot keys, replication and backup restore. Publish measured bytes/s, ops/s, concurrency, failure rate, latency distribution and costs.
- [ ] Compare 1M, 10M and 100M per shard, 10× beyond observed ceiling, under 10 ms and under 1 ms local reads. Separate cold network round trips from local work. Cover constrained clients, GPU hosts and geographically replicated clusters.

### #27668 · Extensibility

- [ ] Swap a festival theme without changing simulation or identity. Include tiles, sprites, sound, tracks and item names.
- [ ] Exercise shop trade, crafting, official services and event layouts. Define future roles without placing NPCs.
- [ ] Keep official traffic together. Test isolated named rooms, password verification, friend groups, allow and deny precedence, entitlement rules and independent hosting before opening creation.

### Release record

- [x] Inspect main, existing issue titles, Launchpad staging and Worker bindings. Dedicated worktree and epic established.
- [ ] Exercise unit and model checks on Fleet, review diff and upstream, merge tested slices, verify deployed revision, first paint, two sockets, interactions and rollback path.

## Automation & Schedule Registry

Scheduled workflows covering this area are indexed in the [Fleet Schedule Registry](../fleet-schedule-registry.md):

- [`fleet-delivery.yml`](../../.github/workflows/fleet-delivery.yml) (`push` to `main`, `7,37 * * * *` every 30 minutes at :07 and :37 UTC, `workflow_call`, and `workflow_dispatch`): Drives scheduled fleet delivery and automation dispatch.
- [`nix-ci.yml`](../../.github/workflows/nix-ci.yml) (`17 8 * * *` daily at 08:17 UTC and `workflow_dispatch`): Runs scheduled Nix flake builds and cross-package checks.
