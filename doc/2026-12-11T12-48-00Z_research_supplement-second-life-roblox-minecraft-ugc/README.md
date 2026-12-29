# Supplement — Modern UGC Social Worlds: Second Life, Roblox, Minecraft, and VRChat

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track A record, §2 (`2.1`–`2.5`) — [`doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md`](../2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md)
- **Cells covered:** `A22`–`A24` (batch `21513-b17`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track A §2 surveys four generations of user-generated-content (UGC) social worlds — **Second Life**, **Roblox**, **Minecraft**, and **VRChat** — that solved a problem ID faces directly: letting untrusted authors publish interactive worlds, scripts, and assets that run safely for thousands of visitors without crashing the host or corrupting other users' state. This supplement documents the concrete runtime, replication, and sandboxing patterns from those four platforms.

## 2. Sandboxed world scripting — Second Life LSL, Roblox Luau & VRChat Udon (`A22`)

| Platform        | Scripting Runtime                                      | Isolation & Resource Bound                                                                                                       | Primary Trade-off                                                                                                      | Source |
| :-------------- | :----------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------- | :----- |
| **Second Life** | LSL (Linden Scripting Language) on Mono                | Event-driven state machines with strict per-script memory caps (`64 KiB` in Mono) and per-region script time budgets             | Keeps shared region servers alive under thousands of scripts, but forces awkward state splitting for complex apps      | S1     |
| **Roblox**      | Luau (gradually typed Lua 5.1 derivative)              | Custom bytecode VM with removed unsafe standard libraries (`io`, `os.execute`), per-place sandbox, and fast native type checking | High ergonomics and performance, but tightly coupled to Roblox's proprietary engine and centralized hosting            | S2     |
| **VRChat**      | Udon VM (graph or UdonSharp compiled to Udon bytecode) | Restricted instruction set with explicit allow-listed Unity API bindings and zero arbitrary .NET reflection                      | Safe client-side execution of untrusted world logic, at the cost of a smaller standard library and indirect heap model | S4     |

- **Lesson for ID:** ID's choice of pure **Roc** guests communicating strictly through declared host capabilities avoids both LSL's cramped memory ceiling and Udon's ad-hoc allow-list maintenance, because every external effect is mediated by the host platform ABI rather than bolted onto an imperative VM.

## 3. Authoritative client-server replication — Roblox's FilteringEnabled lesson (`A23`)

- **Roblox Client-Server Runtime (source S3):** Early Roblox allowed clients to mutate replicated scene objects directly, which led to widespread state desynchronization and unauthorized world edits. Roblox moved to a mandatory authoritative server model (`Client-Server Runtime`) where client-local scripts mutate only local presentation and communicate intent to server scripts strictly via typed `RemoteEvent` and `RemoteFunction` boundaries, which the server validates before updating replicated world state.
- **Inference for ID:** ID's `Ui.roc` presentation layer versus authoritative world/journal updates directly mirrors this boundary: clients submit typed intent actions over the transport envelope, and only validated state transitions enter the world's authoritative journal or hub broadcast.

## 4. Declarative world extensions — Minecraft Data Packs (`A24`)

- **Minecraft Data Packs (source S5):** Separate **declarative data extensions** (JSON recipes, loot tables, predicates, advancements, tags, world-gen noise settings, and mcfunction command lists) from native Java bytecode mods. Because Data Packs are pure structured data plus bounded command tables loaded per-world, they travel cleanly inside a world save without requiring clients to install binary mod loaders.
- **Inference for ID:** Supporting declarative, content-addressed world overlays (JSON/TOML/graph asset slots, themes, localization packs, and starter templates) alongside compiled Roc apps gives non-programmers a safe, portable customization tier that works across every ID shell without recompiling guest binaries.

## 5. Primary sources (all live-verified HTTP 200 on `2026-12-11`)

- **S1:** Second Life Wiki — _LSL Portal_: <https://wiki.secondlife.com/wiki/LSL_Portal>
- **S2:** Roblox — _Luau Language_: <https://luau.org/>
- **S3:** Roblox Creator Documentation — _Client-Server Runtime_: <https://create.roblox.com/docs/projects/client-server>
- **S4:** VRChat Creator Documentation — _Udon_: <https://creators.vrchat.com/worlds/udon/>
- **S5:** Minecraft Wiki — _Data pack_: <https://minecraft.wiki/w/Data_pack>
  | Platform | Scripting Runtime | Isolation & Resource Bound | Primary Trade-off | Source |
  | :--- | :--- | :--- | :--- | :--- |
  | **Second Life** | LSL (Linden Scripting Language) on Mono | Event-driven state machines with strict per-script memory caps (`64 KiB` in Mono) and per-region script time budgets | Keeps shared region servers alive under thousands of scripts, but forces awkward state splitting for complex apps | S1 |
  | **Roblox** | Luau (gradually typed Lua 5.1 derivative) | Custom bytecode VM with removed unsafe standard libraries (`io`, `os.execute`), per-place sandbox, and fast native type checking | High ergonomics and performance, but tightly coupled to Roblox's proprietary engine and centralized hosting | S2 |
  | **VRChat** | Udon VM (graph or UdonSharp compiled to Udon bytecode) | Restricted instruction set with explicit allow-listed Unity API bindings and zero arbitrary .NET reflection | Safe client-side execution of untrusted world logic, at the cost of a smaller standard library and indirect heap model | S4 |
- **S1:** Second Life Wiki — _LSL Portal_: <https://wiki.secondlife.com/wiki/LSL_Portal>
- **S2:** Roblox — _Luau Language_: <https://luau.org/>
- **S3:** Roblox Creator Documentation — _Client-Server Runtime_: <https://create.roblox.com/docs/projects/client-server>
- **S4:** VRChat Creator Documentation — _Udon_: <https://creators.vrchat.com/worlds/udon/>
- **S5:** Minecraft Wiki — _Data pack_: <https://minecraft.wiki/w/Data_pack>
