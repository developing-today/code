# ID

ID is the project's identity and graph platform. It started as a peer-to-peer
file sharing tool and is now a local-first, federated, capability-based
application platform built on the Iroh networking stack. Its parts:

- **Content-addressed objects.** A file is stored under the hash of its
  bytes; a human-readable name points at the hash, so the same content is the
  same object on every node that holds it.
- **Worlds with Roc guests.** A world is a multiplayer program written in
  Roc, compiled to an import-free Wasm module and run by a host under the
  Plaza ABI. Guests have no direct access to the filesystem, the network, the
  clock or randomness; every effect goes through the capability protocol.
- **Capabilities.** World access is granted as capabilities: an invite minted
  by a host's admin, a per-world ceiling, and provider grants enforced on the
  host side. Reaching a node grants no authority on that node.
- **The directory.** A home-server directory holds accounts, groups, invites
  and keysets, recorded in an append-only journal.
- **The hosted edition.** A per-user edition of the same system as a
  Cloudflare Worker with one Durable Object per user. In the source tree at
  census it is a local-only scaffold, not a deployed service, and the ID book
  says so wherever it describes it.

The code is a Rust workspace of 17 packages under `pkgs/id/`, surveyed for
the ID book at commit `1ccb4a19457` on 2026-11-23.

## Current state (2026-11-30T11:28Z)

- **Live issue census (`2026-11-30T11:28Z`):** **123** live open ID-domain
  issues (`122` strict 3-label + `#12238`) with **23** acyclic native
  `blockedBy` edges (`0` cycles). All 26 stale closed blockers on `#10267`
  have been pruned live (`26→0`), leaving `#10192` as its sole open blocker.
  Note on ownership: `#9084` closed on `2026-11-30T05:13Z` and belongs to
  **PM-Stack** (`app/pm-stack`), not ID.
- The platform core is built and in daily use locally; the build-out is the
  merged list's Tier 4 (items 16–23). Store abstraction conformance fixtures
  (`#10191`, PR `#13194`), IndexedDB profile adoption (`#9082`), `#10155`
  (PR `#17150`), and `#10253` (PR `#17147`) are closed; production wiring
  continues under `#10192`.
- Hosted worlds and discovery chains have cleared their earlier head blocks:
  `#10693`, `#10698`, `#10706`, `#10708`, and `#3810` (PRs `#13201`,
  `#13212`) are closed; `#10697`, `#6276` (now unblocked), `#6277`, and
  `#10712` remain open.
- Scale measurement has closed five of its measurement slices (`#13083`–
  `#13087`); `#13088`, `#6281`, `#6304`, and `#5685` remain open.
- Offline web app initial slices (`#13918`, `#14774`) closed; remaining
  offline work tracks under `#17070`. The ID graph programme continues under
  epic [#13880](https://github.com/developing-today/code/issues/13880) (item
  15), and Bevy remains the adopted native reference shell (`#5781`, closed;
  item 22).

## Where its detail lives

- Book: the [ID book](https://developing-today.github.io/code/id/) — 107
  chapters, sources at `pkgs/id/book/`.
- Canonical issue map: the ID book's [current issue
  map](https://developing-today.github.io/code/id/research/current-issue-map.html)
  (consolidated single source retiring earlier overlapping maps).
- This programme's slice: the ID book's [high-level
  roadmap](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
  carries ID's share of the merged list (items 15–23 in full).
- Programme tracker: [#13240](https://github.com/developing-today/code/issues/13240);
  the ID-100 list of 2026-11-23 enqueued the programme's next hundred items.
- Merged-list items: 15–23 are ID-primary; ID also carries cross-links to
  items 3, 9, 11, 12, 13, 24, 25, 29 and 30.
