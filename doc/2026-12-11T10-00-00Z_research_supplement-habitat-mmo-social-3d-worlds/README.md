# Supplement — Early Graphical Worlds, First MMOs, and User-Built 3D Social Platforms

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track A record, §1.4–1.5 & §2.1–2.8 — [`doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md`](../2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md)
- **Cells covered:** `A16`–`A18` (batch `21513-b11`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track A §1.4–1.5 and §2.1–2.8 survey the lineage from Lucasfilm's Habitat and first-generation MMOs (Meridian 59, Ultima Online, EverQuest) to user-programmable 3D social platforms (Second Life, Roblox, Minecraft, Garry's Mod, VRChat, Active Worlds, There.com, Furcadia). While the frozen Track A record captures high-level cultural history, four operational mechanisms that directly govern ID's world-runtime architecture deserve concrete extraction: (1) object-oriented state authority vs. client prediction from Habitat and Meridian 59, (2) hard spatial and script resource budgets from Second Life and VRChat, (3) strict client-server replication boundaries and language sandboxing from Roblox/Luau, and (4) region-chunk persistence isolation from Minecraft's Anvil format.

## 2. Habitat & first MMOs — authority, bandwidth, and emergent governance

### Lucasfilm's Habitat (Morningstar & Farmer, 1990)

In _The Lessons of Lucasfilm's Habitat_ (source S1), Morningstar and Farmer documented three architectural realities that still bind shared worlds:

- **Decouple presentation from authoritative state:** Habitat ran on 64 KB Commodore 64 clients over 300–1200 baud dial-up links while the Q-Link host maintained authoritative world state. Clients cached artwork locally and exchanged compact object-level messages rather than raw screen updates.
- **Data-driven object classes beat bespoke protocol verbs:** Treating every world item (doors, coins, tokens, avatars) as an instance of a typed class with a small set of standard verbs (`DO`, `GET`, `PUT`, `TALK`) allowed new world mechanics to ship without rewriting the host protocol (source S1).
- **Social governance cannot be engineered away:** Players immediately discovered economic exploits (such as buying and reselling vending-machine items for arbitrage) and formed self-governing institutions faster than host engineers could patch rules (source S1). For ID, this reinforces keeping moderation, rate limits, and world-owner governance capabilities explicit and auditable rather than implicit in app code.

### Meridian 59 and early MMO zone servers

Meridian 59 (open-sourced in 2012, source S2) demonstrated that a room-based authoritative server running a domain-specific scripting language (`Blakod`) could host persistent 3D spaces over dial-up by restricting visibility and broadcast domains to discrete rooms/zones. **Inference for ID:** Partitioning world broadcasts by explicit room or area subscriptions avoids $O(N^2)$ fan-out without requiring a single global tick loop.

## 3. User-built 3D platforms — quotas, sandboxing, and persistence boundaries

### Second Life — explicit spatial & script quotas

Second Life's Linden Scripting Language (LSL, source S3) and published simulator limits (source S4) show what happens when arbitrary users upload live scripts into shared regions:

- **Hard per-script memory and per-region prim budgets:** Every LSL script runs inside a bounded memory ceiling (16 KB for classic LSO, 64 KB for Mono) and every parcel/region enforces explicit Land Impact (prim) caps and throttles on HTTP requests, timers, and chat broadcasts (source S4).
- **Region crossings are stateful failure cliffs:** Moving an avatar and attached scripts across simulator boundaries requires serializing live script state and re-establishing network sessions — historically one of the hardest reliability seams in Second Life. **Inference for ID:** Keeping world state in an append-only, content-addressed journal rather than opaque in-memory VM heaps makes handoff between local P2P hosts and hosted hubs dramatically cleaner.

### Roblox & Luau — client-server authority and language-level sandboxing

Roblox enforces a strict client-server replication boundary (source S5) paired with **Luau**, a gradually typed, sandboxed dialect of Lua (source S6, S7):

- **Never trust the client (`FilteringEnabled`):** Clients cannot mutate server-authoritative `DataModel` state directly; they send typed `RemoteEvent` / `RemoteFunction` requests that server scripts validate before applying (source S5).
- **Read-only globals and isolated script environments:** Luau's sandbox isolates each script's global table, freezes shared library tables so one script cannot monkey-patch `string` or `table` for another, and removes unsafe OS/IO libraries at the runtime boundary (source S7). For ID's Roc and WebAssembly app hosts, this mirrors capability-only host imports with zero ambient globals.

### Minecraft Anvil & VRChat Udon / Avatar Performance Ranks

- **Region-chunk persistence (Minecraft Anvil, source S8):** Minecraft groups 16×16×384 block chunks into 32×32-chunk `.mca` region files with per-chunk compression and sector tables, keeping random spatial edits bounded to small disk regions instead of rewriting an entire world file. **Inference for ID:** Spatial worlds backed by ID's blob/journal store benefit from chunk-keyed snapshot checkpoints so cold joins load only nearby chunks.
- **Client-side resource grading (VRChat Udon & Avatar Performance Ranking, sources S9–S10):** VRChat compiles user world scripts into a restricted bytecode VM (**Udon**, source S9) and scores user-uploaded avatars into explicit performance tiers (`Excellent` through `Very Poor`, source S10) based on polygon count, skinned meshes, materials, and audio sources — letting each client choose its own safety/performance cutoff. **Inference for ID:** Exposing machine-readable resource cost declarations in `app.toml` / asset-slot manifests allows lightweight shells (TUI, browser, mobile) to enforce local comfort/performance thresholds automatically.

## 4. Comparative Matrix — Mechanisms Worth Adopting vs. Rejecting in ID

| Platform              | Mechanism                                        | Adopt / Adapt / Reject for ID | Concrete ID Mapping                                                        |
| --------------------- | ------------------------------------------------ | ----------------------------- | -------------------------------------------------------------------------- |
| Habitat (S1)          | Compact object-verb protocol + local asset cache | **Adopt**                     | Typed journal/graph commands + content-addressed blob cache                |
| Second Life (S3–S4)   | Per-script memory caps & per-region throttles    | **Adopt**                     | Explicit host fuel/memory/rate quotas in `app.toml` and hub admission      |
| Second Life (S4)      | Opaque live VM heap migration across regions     | **Reject**                    | Journal-replayed deterministic state instead of live heap serialization    |
| Roblox / Luau (S5–S7) | Server-validated RPCs + frozen-global sandbox    | **Adopt**                     | Capability-only host imports; zero ambient globals; server/host validation |
| Minecraft Anvil (S8)  | Spatial chunk-grouped region snapshots           | **Adapt**                     | Chunk-keyed snapshot blobs alongside append-only event journals            |
| VRChat (S9–S10)       | Client-selectable performance rank cutoffs       | **Adopt**                     | Declarative asset/shader cost metadata + shell-side fallback slots         |

## 5. Concrete Suggestions for ID Design & Follow-Up

1. **Declarative world-asset performance budgets (`app.toml` / asset slots):** Define a static cost header (blob byte ceiling, entity cap, audio-source cap) inspired by VRChat's performance ranking system so constrained shells can degrade gracefully without executing untrusted payloads.
2. **Spatial chunk snapshot convention for large worlds:** Specify an optional chunk-indexed snapshot layout over ID blobs (analogous to Minecraft's region files) so joining a long-lived world does not replay full history from genesis.

## 6. Verified Primary Sources

- **S1:** Chip Morningstar & F. Randall Farmer, _The Lessons of Lucasfilm's Habitat_ (1990) — <https://www.fudco.com/chip/lessons.html>
- **S2:** Meridian 59 open-source repository (`Blakod` server and client) — <https://github.com/Meridian59/Meridian59>
- **S3:** Linden Lab, _LSL Portal (Linden Scripting Language)_ — <https://wiki.secondlife.com/wiki/LSL_Portal>
- **S4:** Linden Lab, _Second Life Limits_ (script memory, prim, and throttle ceilings) — <https://wiki.secondlife.com/wiki/Limits>
- **S5:** Roblox Creator Documentation, _Client-Server Runtime_ — <https://create.roblox.com/docs/projects/client-server>
- **S6:** Roblox, _Luau Language Overview_ — <https://luau.org/>
- **S7:** Roblox, _Luau Sandboxing_ — <https://luau.org/sandbox/>
- **S8:** Minecraft Wiki, _Anvil File Format_ — <https://minecraft.wiki/w/Anvil_file_format>
- **S9:** VRChat Creator Documentation, _Udon Overview_ — <https://creators.vrchat.com/worlds/udon/>
- **S10:** VRChat Creator Documentation, _Avatar Performance Ranking System_ — <https://creators.vrchat.com/avatars/avatar-performance-ranking-system/>
  In _The Lessons of Lucasfilm's Habitat_ (source S1), Morningstar and Farmer documented three architectural realities that still bind shared worlds:
  | Platform | Mechanism | Adopt / Adapt / Reject for ID | Concrete ID Mapping |
  |---|---|---|---|
  | Habitat (S1) | Compact object-verb protocol + local asset cache | **Adopt** | Typed journal/graph commands + content-addressed blob cache |
  | Second Life (S3–S4) | Per-script memory caps & per-region throttles | **Adopt** | Explicit host fuel/memory/rate quotas in `app.toml` and hub admission |
  | Second Life (S4) | Opaque live VM heap migration across regions | **Reject** | Journal-replayed deterministic state instead of live heap serialization |
  | Roblox / Luau (S5–S7) | Server-validated RPCs + frozen-global sandbox | **Adopt** | Capability-only host imports; zero ambient globals; server/host validation |
  | Minecraft Anvil (S8) | Spatial chunk-grouped region snapshots | **Adapt** | Chunk-keyed snapshot blobs alongside append-only event journals |
  | VRChat (S9–S10) | Client-selectable performance rank cutoffs | **Adopt** | Declarative asset/shader cost metadata + shell-side fallback slots |
- **S1:** Chip Morningstar & F. Randall Farmer, _The Lessons of Lucasfilm's Habitat_ (1990) — <https://www.fudco.com/chip/lessons.html>
- **S3:** Linden Lab, _LSL Portal (Linden Scripting Language)_ — <https://wiki.secondlife.com/wiki/LSL_Portal>
- **S4:** Linden Lab, _Second Life Limits_ (script memory, prim, and throttle ceilings) — <https://wiki.secondlife.com/wiki/Limits>
- **S5:** Roblox Creator Documentation, _Client-Server Runtime_ — <https://create.roblox.com/docs/projects/client-server>
- **S6:** Roblox, _Luau Language Overview_ — <https://luau.org/>
- **S7:** Roblox, _Luau Sandboxing_ — <https://luau.org/sandbox/>
- **S8:** Minecraft Wiki, _Anvil File Format_ — <https://minecraft.wiki/w/Anvil_file_format>
- **S9:** VRChat Creator Documentation, _Udon Overview_ — <https://creators.vrchat.com/worlds/udon/>
- **S10:** VRChat Creator Documentation, _Avatar Performance Ranking System_ — <https://creators.vrchat.com/avatars/avatar-performance-ranking-system/>
